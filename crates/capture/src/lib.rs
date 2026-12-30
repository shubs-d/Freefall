//! Capture abstraction, downscaling/JPEG encoding, perceptual diffing, settle detection,
//! ~3s ring buffer + filmstrip transport, zoom crops, privacy redaction, and local OCR.

pub mod ocr;
pub mod redact;
pub mod ring_buffer;

use base64::Engine as _;
use freefall_types::geometry::{CapturePx, ImageMapping, Rect, Size};
use freefall_types::{FrameId, FrameMeta};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use std::time::{Duration, Instant};

pub use ocr::{OcrWord, extract_ocr_words, find_ocr_target, is_tesseract_available};
pub use redact::redact_raw_frame;
pub use ring_buffer::{
    FilmstripTransport, FrameRingBuffer, RealtimeTransport, TimestampedFrame, VisionTransport,
};

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("capture backend error: {0}")]
    Backend(String),
    #[error("invalid raw frame buffer ({width}x{height}, {len} bytes)")]
    InvalidFrame { width: u32, height: u32, len: usize },
    #[error("geometry mapping failed: {0}")]
    Geometry(#[from] freefall_types::geometry::GeometryError),
    #[error("image encoding failed: {0}")]
    Encode(String),
}

/// Metadata about the currently focused OS window for policy evaluation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveWindowInfo {
    /// Stable across title changes, scoped to a desktop session.
    pub window_id: Option<String>,
    pub app: Option<String>,
    pub title: Option<String>,
    /// True on Windows when the foreground window belongs to an elevated (UIPI) process.
    pub is_elevated: bool,
}

/// Raw RGBA capture frame from a platform backend.
#[derive(Debug, Clone)]
pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub monitor: u32,
    pub layout_version: u64,
}

/// Downscaled, encoded keyframe ready for model providers and settle comparison.
#[derive(Debug, Clone)]
pub struct EncodedFrame {
    pub id: FrameId,
    pub meta: FrameMeta,
    pub mapping: ImageMapping,
    pub jpeg_bytes: Vec<u8>,
    pub jpeg_base64: String,
    pub dhash: u64,
    pub tile_luma: [u8; 64],
}

/// Platform capture backend trait.
pub trait CaptureBackend: Send + Sync + std::fmt::Debug {
    fn capture(&self) -> Result<RawFrame, CaptureError>;
    fn active_window_info(&self) -> ActiveWindowInfo;
}

/// Downscales raw captures, computes perceptual hashes + 8x8 tile luma, and encodes JPEG.
#[derive(Debug, Clone, Copy)]
pub struct Keyframer {
    pub max_long_edge: u32,
    pub jpeg_quality: u8,
}

impl Default for Keyframer {
    fn default() -> Self {
        Self {
            max_long_edge: 1280,
            jpeg_quality: 75,
        }
    }
}

impl Keyframer {
    pub fn encode(
        &self,
        raw: RawFrame,
        prev_tiles: Option<&[u8; 64]>,
    ) -> Result<EncodedFrame, CaptureError> {
        let expected_len = raw.width as usize * raw.height as usize * 4;
        if raw.rgba.len() != expected_len {
            return Err(CaptureError::InvalidFrame {
                width: raw.width,
                height: raw.height,
                len: raw.rgba.len(),
            });
        }
        let capture_size: Size<CapturePx> = Size::new(raw.width, raw.height);
        let mapping = ImageMapping::downscale(capture_size, self.max_long_edge)?;

        let rgba_img = RgbaImage::from_raw(raw.width, raw.height, raw.rgba).ok_or(
            CaptureError::InvalidFrame {
                width: raw.width,
                height: raw.height,
                len: expected_len,
            },
        )?;
        let dyn_img = DynamicImage::ImageRgba8(rgba_img);
        let scaled = if mapping.model.w == raw.width && mapping.model.h == raw.height {
            dyn_img.to_rgb8()
        } else {
            dyn_img
                .resize_exact(mapping.model.w, mapping.model.h, FilterType::Triangle)
                .to_rgb8()
        };

        let dhash = compute_dhash(&scaled);
        let tile_luma = compute_tile_luma(&scaled);
        let change_ratio = prev_tiles
            .map(|p| tile_change_ratio(p, &tile_luma))
            .unwrap_or(1.0);

        let mut jpeg_bytes = Vec::with_capacity(64 * 1024);
        let encoder = JpegEncoder::new_with_quality(&mut jpeg_bytes, self.jpeg_quality);
        scaled
            .write_with_encoder(encoder)
            .map_err(|e| CaptureError::Encode(e.to_string()))?;
        let jpeg_base64 = base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes);

        let id = FrameId::new();
        let meta = FrameMeta {
            id,
            monitor: raw.monitor,
            layout_version: raw.layout_version,
            capture_w: raw.width,
            capture_h: raw.height,
            model_w: mapping.model.w,
            model_h: mapping.model.h,
            change_ratio,
        };

        Ok(EncodedFrame {
            id,
            meta,
            mapping,
            jpeg_bytes,
            jpeg_base64,
            dhash,
            tile_luma,
        })
    }

    /// Encode a native-resolution zoom crop (`crop` in `CapturePx`, clamped to `raw` bounds)
    /// so the model can read small UI text without blowing up full-screen token costs.
    pub fn encode_crop(
        &self,
        raw: &RawFrame,
        crop: Rect<CapturePx>,
    ) -> Result<EncodedFrame, CaptureError> {
        let expected_len = raw.width as usize * raw.height as usize * 4;
        if raw.rgba.len() != expected_len {
            return Err(CaptureError::InvalidFrame {
                width: raw.width,
                height: raw.height,
                len: raw.rgba.len(),
            });
        }
        let cx = crop.x.clamp(0, i64::from(raw.width.saturating_sub(1)));
        let cy = crop.y.clamp(0, i64::from(raw.height.saturating_sub(1)));
        let max_w = (i64::from(raw.width) - cx).max(1) as u32;
        let max_h = (i64::from(raw.height) - cy).max(1) as u32;
        let cw = crop.w.clamp(1, max_w);
        let ch = crop.h.clamp(1, max_h);
        let clamped_crop = Rect::new(cx, cy, cw, ch);

        let capture_size: Size<CapturePx> = Size::new(raw.width, raw.height);
        let mapping = ImageMapping::for_crop(capture_size, clamped_crop, self.max_long_edge)?;

        let rgba_img = RgbaImage::from_raw(raw.width, raw.height, raw.rgba.clone()).ok_or(
            CaptureError::InvalidFrame {
                width: raw.width,
                height: raw.height,
                len: expected_len,
            },
        )?;
        let dyn_img = DynamicImage::ImageRgba8(rgba_img).crop_imm(cx as u32, cy as u32, cw, ch);
        let scaled = if mapping.model.w == cw && mapping.model.h == ch {
            dyn_img.to_rgb8()
        } else {
            dyn_img
                .resize_exact(mapping.model.w, mapping.model.h, FilterType::Triangle)
                .to_rgb8()
        };

        let dhash = compute_dhash(&scaled);
        let tile_luma = compute_tile_luma(&scaled);
        let mut jpeg_bytes = Vec::with_capacity(32 * 1024);
        let encoder = JpegEncoder::new_with_quality(&mut jpeg_bytes, self.jpeg_quality.max(82));
        scaled
            .write_with_encoder(encoder)
            .map_err(|e| CaptureError::Encode(e.to_string()))?;
        let jpeg_base64 = base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes);

        let id = FrameId::new();
        let meta = FrameMeta {
            id,
            monitor: raw.monitor,
            layout_version: raw.layout_version,
            capture_w: raw.width,
            capture_h: raw.height,
            model_w: mapping.model.w,
            model_h: mapping.model.h,
            change_ratio: 1.0,
        };

        Ok(EncodedFrame {
            id,
            meta,
            mapping,
            jpeg_bytes,
            jpeg_base64,
            dhash,
            tile_luma,
        })
    }
}

fn luma(rgb: &[u8]) -> u8 {
    ((u16::from(rgb[0]) * 77 + u16::from(rgb[1]) * 150 + u16::from(rgb[2]) * 29) >> 8) as u8
}

/// 64-bit difference hash computed over a 9x8 sample grid.
pub fn compute_dhash(img: &image::RgbImage) -> u64 {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return 0;
    }
    let raw = img.as_raw();
    let mut grid = [0u8; 9 * 8];
    for gy in 0..8u32 {
        let sy = ((gy * h) / 8).min(h - 1);
        for gx in 0..9u32 {
            let sx = ((gx * w) / 9).min(w - 1);
            let idx = ((sy * w + sx) * 3) as usize;
            grid[(gy * 9 + gx) as usize] = luma(&raw[idx..idx + 3]);
        }
    }
    let mut hash = 0u64;
    let mut bit = 0u32;
    for gy in 0..8 {
        for gx in 0..8 {
            if grid[gy * 9 + gx] < grid[gy * 9 + gx + 1] {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

/// 8x8 tile mean luminance summary for localized change & settle detection.
pub fn compute_tile_luma(img: &image::RgbImage) -> [u8; 64] {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return [0; 64];
    }
    sample_tiles(img.as_raw(), w, h, 3)
}

/// Sample redacted capture pixels directly for settle checks that need no JPEG.
pub fn raw_tile_luma(frame: &RawFrame) -> Result<[u8; 64], CaptureError> {
    let (w, h) = (frame.width, frame.height);
    let len = frame.rgba.len();
    if w == 0
        || h == 0
        || (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            != Some(len)
    {
        return Err(CaptureError::InvalidFrame {
            width: w,
            height: h,
            len,
        });
    }
    Ok(sample_tiles(&frame.rgba, w, h, 4))
}

fn sample_tiles(raw: &[u8], w: u32, h: u32, channels: usize) -> [u8; 64] {
    let mut sums = [0u64; 64];
    let mut counts = [0u64; 64];
    // Sample roughly 128 points per axis.
    let step_x = (w / 128).max(1) as usize;
    let step_y = (h / 128).max(1) as usize;
    for y in (0..h as usize).step_by(step_y) {
        let ty = ((y * 8) / h as usize).min(7);
        for x in (0..w as usize).step_by(step_x) {
            let tx = ((x * 8) / w as usize).min(7);
            let tile = ty * 8 + tx;
            let idx = (y * w as usize + x) * channels;
            sums[tile] += u64::from(luma(&raw[idx..idx + 3]));
            counts[tile] += 1;
        }
    }
    let mut out = [0u8; 64];
    for i in 0..64 {
        if let Some(avg) = sums[i].checked_div(counts[i]) {
            out[i] = avg as u8;
        }
    }
    out
}

/// Fraction of the 64 tiles whose mean luminance changed by at least `4` levels.
pub fn tile_change_ratio(prev: &[u8; 64], curr: &[u8; 64]) -> f32 {
    let changed = prev
        .iter()
        .zip(curr.iter())
        .filter(|(a, b)| a.abs_diff(**b) >= 4)
        .count();
    changed as f32 / 64.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleStatus {
    Waiting,
    Settled { waited_ms: u64 },
    TimedOut { waited_ms: u64 },
}

/// Pure state machine deciding when the screen has stopped changing after an action.
#[derive(Debug, Clone)]
pub struct SettleDetector {
    pub stable_threshold: f32,
    pub stable_duration: Duration,
    pub timeout: Duration,
    started_at: Instant,
    stable_since: Option<Instant>,
}

impl SettleDetector {
    pub fn start(
        stable_threshold: f32,
        stable_duration: Duration,
        timeout: Duration,
        now: Instant,
    ) -> Self {
        Self {
            stable_threshold,
            stable_duration,
            timeout,
            started_at: now,
            stable_since: None,
        }
    }

    pub fn observe(&mut self, change_ratio: f32, now: Instant) -> SettleStatus {
        let waited_ms = now.saturating_duration_since(self.started_at).as_millis() as u64;
        if change_ratio <= self.stable_threshold {
            let since = *self.stable_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= self.stable_duration {
                return SettleStatus::Settled { waited_ms };
            }
        } else {
            self.stable_since = None;
        }
        if now.saturating_duration_since(self.started_at) >= self.timeout {
            return SettleStatus::TimedOut { waited_ms };
        }
        SettleStatus::Waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_raw(w: u32, h: u32, rgb: [u8; 3]) -> RawFrame {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
        RawFrame {
            width: w,
            height: h,
            rgba,
            monitor: 0,
            layout_version: 1,
        }
    }

    #[test]
    fn raw_samples_track_changes_and_reject_truncated_frames() {
        let mut f = solid_raw(640, 360, [30, 70, 150]);
        let before = raw_tile_luma(&f).expect("valid test frame");
        f.rgba[..640 * 180 * 4].fill(255);
        let after = raw_tile_luma(&f).expect("valid test frame");
        assert_eq!(tile_change_ratio(&before, &after), 0.5);
        assert_eq!(
            after,
            Keyframer::default()
                .encode(f.clone(), None)
                .expect("valid test frame")
                .tile_luma
        );
        f.rgba.pop();
        assert!(raw_tile_luma(&f).is_err());
    }

    #[test]
    #[ignore = "manual release benchmark"]
    fn benchmark_settle_samples() {
        let f = solid_raw(1920, 1080, [50, 100, 200]);
        let kf = Keyframer {
            max_long_edge: 960,
            jpeg_quality: 68,
        };
        let frames = vec![f.clone(); 20];
        let start = Instant::now();
        for frame in frames {
            std::hint::black_box(kf.encode(frame, None).expect("valid test frame"));
        }
        let full = start.elapsed() / 20;
        let start = Instant::now();
        for _ in 0..200 {
            std::hint::black_box(
                raw_tile_luma(std::hint::black_box(&f)).expect("valid test frame"),
            );
        }
        eprintln!(
            "per 1080p settle sample: JPEG {full:?}, raw {:?}",
            start.elapsed() / 200
        );
    }

    #[test]
    fn encodes_and_detects_localized_change() {
        let kf = Keyframer::default();
        let f1 = kf
            .encode(solid_raw(1920, 1080, [20, 20, 20]), None)
            .expect("f1");
        assert_eq!((f1.meta.model_w, f1.meta.model_h), (1280, 720));
        assert!(!f1.jpeg_bytes.is_empty());

        let f2 = kf
            .encode(solid_raw(1920, 1080, [20, 20, 20]), Some(&f1.tile_luma))
            .expect("f2");
        assert_eq!(f2.meta.change_ratio, 0.0);

        // Paint a white box in top-left quadrant of a copy.
        let mut modified = solid_raw(1920, 1080, [20, 20, 20]);
        for y in 0..270 {
            for x in 0..480 {
                let i = ((y * 1920 + x) * 4) as usize;
                modified.rgba[i..i + 3].copy_from_slice(&[240, 240, 240]);
            }
        }
        let f3 = kf.encode(modified, Some(&f2.tile_luma)).expect("f3");
        assert!(f3.meta.change_ratio > 0.05);
    }

    #[test]
    fn settle_detector_settles_and_times_out() {
        let t0 = Instant::now();
        let mut det = SettleDetector::start(
            0.02,
            Duration::from_millis(120),
            Duration::from_millis(500),
            t0,
        );

        assert_eq!(
            det.observe(0.25, t0 + Duration::from_millis(50)),
            SettleStatus::Waiting
        );
        assert_eq!(
            det.observe(0.0, t0 + Duration::from_millis(100)),
            SettleStatus::Waiting
        );
        assert_eq!(
            det.observe(0.01, t0 + Duration::from_millis(230)),
            SettleStatus::Settled { waited_ms: 230 }
        );

        let mut det_timeout = SettleDetector::start(
            0.02,
            Duration::from_millis(120),
            Duration::from_millis(300),
            t0,
        );
        assert_eq!(
            det_timeout.observe(0.5, t0 + Duration::from_millis(310)),
            SettleStatus::TimedOut { waited_ms: 310 }
        );
    }
}
