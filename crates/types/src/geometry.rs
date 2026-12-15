//! Coordinate spaces and the conversions between them.
//!
//! Coordinate mix-ups are a classic source of computer-use bugs, so every space
//! is a distinct type parameter and there are no implicit conversions. Phase 0
//! covers the model-image <-> capture-pixel mapping (downscale, zoom crops,
//! normalized model conventions). Multi-monitor desktop mapping (`DesktopPhys`,
//! `DesktopLogical`, DPI) lands with the platform backends in Phase 1.

use serde::{Deserialize, Serialize};
use std::marker::PhantomData;

/// Marker trait for coordinate spaces.
pub trait Space: Copy + Clone + std::fmt::Debug + PartialEq + Default {}

/// Pixels of the (possibly downscaled or cropped) image that was sent to the model.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ModelPx;
/// Physical pixels of one monitor's capture buffer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CapturePx;
impl Space for ModelPx {}
impl Space for CapturePx {}

/// A point in space `S`. Coordinates are continuous (f64); pixel `(i, j)` covers
/// `[i, i+1) x [j, j+1)` and its centre is `(i + 0.5, j + 0.5)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point<S: Space> {
    pub x: f64,
    pub y: f64,
    #[serde(skip)]
    _s: PhantomData<S>,
}

impl<S: Space> Point<S> {
    pub const fn new(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            _s: PhantomData,
        }
    }
}

/// An integer size in space `S`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size<S: Space> {
    pub w: u32,
    pub h: u32,
    #[serde(skip)]
    _s: PhantomData<S>,
}

impl<S: Space> Size<S> {
    pub const fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            _s: PhantomData,
        }
    }
    pub fn contains(&self, p: Point<S>) -> bool {
        p.x >= 0.0 && p.y >= 0.0 && p.x < f64::from(self.w) && p.y < f64::from(self.h)
    }
    fn clamp(&self, p: Point<S>) -> Point<S> {
        // Keep strictly inside the last pixel.
        let max_x = (f64::from(self.w) - 1e-6).max(0.0);
        let max_y = (f64::from(self.h) - 1e-6).max(0.0);
        Point::new(p.x.clamp(0.0, max_x), p.y.clamp(0.0, max_y))
    }
}

/// An integer rectangle in space `S` (origin top-left).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect<S: Space> {
    pub x: i64,
    pub y: i64,
    pub w: u32,
    pub h: u32,
    #[serde(skip)]
    _s: PhantomData<S>,
}

impl<S: Space> Rect<S> {
    pub const fn new(x: i64, y: i64, w: u32, h: u32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            _s: PhantomData,
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum GeometryError {
    #[error("zero-sized image or crop")]
    Empty,
    #[error("crop {0:?} is outside the capture bounds")]
    CropOutOfBounds(Rect<CapturePx>),
    #[error("model coordinate ({x}, {y}) is not finite or outside the convention's range")]
    BadModelCoordinate { x: f64, y: f64 },
}

/// How a model expresses coordinates in its output. Declared per model profile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoordinateConvention {
    /// Absolute pixels of the image the model received, `(x, y)`.
    #[default]
    ImagePixels,
    /// Normalized to `0..=scale` on each axis, `(x, y)` order (e.g. scale 1000).
    NormalizedXY { scale: u32 },
    /// Normalized to `0..=scale`, but `(y, x)` order (some models emit y first).
    NormalizedYX { scale: u32 },
}

impl CoordinateConvention {
    /// Convert a raw `(a, b)` pair from model output into model-image pixels.
    pub fn to_model_px(
        &self,
        a: f64,
        b: f64,
        image: Size<ModelPx>,
    ) -> Result<Point<ModelPx>, GeometryError> {
        if !a.is_finite() || !b.is_finite() {
            return Err(GeometryError::BadModelCoordinate { x: a, y: b });
        }
        let (w, h) = (f64::from(image.w), f64::from(image.h));
        let p = match *self {
            CoordinateConvention::ImagePixels => {
                // Allow a 1px tolerance at the far edge, then clamp.
                if a < -1.0 || b < -1.0 || a > w + 1.0 || b > h + 1.0 {
                    return Err(GeometryError::BadModelCoordinate { x: a, y: b });
                }
                Point::new(a, b)
            }
            CoordinateConvention::NormalizedXY { scale }
            | CoordinateConvention::NormalizedYX { scale } => {
                let s = f64::from(scale.max(1));
                let (nx, ny) = match self {
                    CoordinateConvention::NormalizedYX { .. } => (b, a),
                    _ => (a, b),
                };
                if nx < 0.0 || ny < 0.0 || nx > s || ny > s {
                    return Err(GeometryError::BadModelCoordinate { x: nx, y: ny });
                }
                Point::new(nx / s * w, ny / s * h)
            }
        };
        Ok(image.clamp(p))
    }
}

/// Maps between a model image and the capture buffer it was derived from.
///
/// The model image is `crop` (a sub-rectangle of the capture, the full frame for
/// normal keyframes, a small region for zoom crops) scaled to `model` size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImageMapping {
    pub capture: Size<CapturePx>,
    pub crop: Rect<CapturePx>,
    pub model: Size<ModelPx>,
}

impl ImageMapping {
    /// Full-frame mapping that downscales so the long edge is at most `max_long_edge`,
    /// preserving aspect ratio. Never upscales.
    pub fn downscale(capture: Size<CapturePx>, max_long_edge: u32) -> Result<Self, GeometryError> {
        let crop = Rect::new(0, 0, capture.w, capture.h);
        Self::for_crop(capture, crop, max_long_edge)
    }

    /// Mapping for a zoom crop of the capture, scaled so the crop's long edge is at
    /// most `max_long_edge` (crops smaller than that are kept at native resolution).
    pub fn for_crop(
        capture: Size<CapturePx>,
        crop: Rect<CapturePx>,
        max_long_edge: u32,
    ) -> Result<Self, GeometryError> {
        if capture.w == 0 || capture.h == 0 || crop.w == 0 || crop.h == 0 || max_long_edge == 0 {
            return Err(GeometryError::Empty);
        }
        let in_bounds = crop.x >= 0
            && crop.y >= 0
            && crop.x + i64::from(crop.w) <= i64::from(capture.w)
            && crop.y + i64::from(crop.h) <= i64::from(capture.h);
        if !in_bounds {
            return Err(GeometryError::CropOutOfBounds(crop));
        }
        let long = crop.w.max(crop.h);
        let model = if long <= max_long_edge {
            Size::new(crop.w, crop.h)
        } else {
            let s = f64::from(max_long_edge) / f64::from(long);
            let w = (f64::from(crop.w) * s).round().max(1.0) as u32;
            let h = (f64::from(crop.h) * s).round().max(1.0) as u32;
            Size::new(w.min(max_long_edge), h.min(max_long_edge))
        };
        Ok(Self {
            capture,
            crop,
            model,
        })
    }

    fn scale(&self) -> (f64, f64) {
        (
            f64::from(self.crop.w) / f64::from(self.model.w),
            f64::from(self.crop.h) / f64::from(self.model.h),
        )
    }

    /// Model-image point -> capture-pixel point. Uses per-axis scale factors
    /// (rounding can make them differ slightly) and clamps to the crop.
    pub fn model_to_capture(&self, p: Point<ModelPx>) -> Point<CapturePx> {
        let p = self.model.clamp(p);
        let (sx, sy) = self.scale();
        let x = self.crop.x as f64 + p.x * sx;
        let y = self.crop.y as f64 + p.y * sy;
        let crop_size: Size<CapturePx> = Size::new(self.crop.w, self.crop.h);
        let local = crop_size.clamp(Point::new(x - self.crop.x as f64, y - self.crop.y as f64));
        Point::new(local.x + self.crop.x as f64, local.y + self.crop.y as f64)
    }

    /// Capture-pixel point -> model-image point, or `None` if it falls outside the crop.
    pub fn capture_to_model(&self, p: Point<CapturePx>) -> Option<Point<ModelPx>> {
        let lx = p.x - self.crop.x as f64;
        let ly = p.y - self.crop.y as f64;
        if lx < 0.0 || ly < 0.0 || lx >= f64::from(self.crop.w) || ly >= f64::from(self.crop.h) {
            return None;
        }
        let (sx, sy) = self.scale();
        Some(self.model.clamp(Point::new(lx / sx, ly / sy)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn cap(w: u32, h: u32) -> Size<CapturePx> {
        Size::new(w, h)
    }

    #[test]
    fn downscale_4k_to_1280() {
        let m = ImageMapping::downscale(cap(3840, 2160), 1280).expect("valid");
        assert_eq!((m.model.w, m.model.h), (1280, 720));
        let p = m.model_to_capture(Point::new(640.0, 360.0));
        assert_eq!((p.x, p.y), (1920.0, 1080.0));
    }

    #[test]
    fn small_frames_are_not_upscaled() {
        let m = ImageMapping::downscale(cap(1024, 768), 1280).expect("valid");
        assert_eq!((m.model.w, m.model.h), (1024, 768));
    }

    #[test]
    fn odd_aspect_ratio_rounds_and_maps_per_axis() {
        // 2560x1080 ultrawide -> 1280x540 exactly; 1366x768 -> long edge 1366 > 1280.
        let m = ImageMapping::downscale(cap(1366, 768), 1280).expect("valid");
        assert_eq!(m.model.w, 1280);
        assert_eq!(m.model.h, 720); // 768 * 1280/1366 = 719.6 -> 720
        let far = m.model_to_capture(Point::new(1279.999, 719.999));
        assert!(far.x < 1366.0 && far.y < 768.0);
        assert!(far.x > 1365.0 && far.y > 767.0);
    }

    #[test]
    fn zoom_crop_maps_into_crop_region() {
        let m = ImageMapping::for_crop(cap(3840, 2160), Rect::new(1000, 500, 400, 200), 1280)
            .expect("valid");
        assert_eq!(
            (m.model.w, m.model.h),
            (400, 200),
            "small crops stay native"
        );
        let p = m.model_to_capture(Point::new(0.0, 0.0));
        assert_eq!((p.x, p.y), (1000.0, 500.0));
        assert!(m.capture_to_model(Point::new(999.0, 600.0)).is_none());
    }

    #[test]
    fn crop_out_of_bounds_is_rejected() {
        let e = ImageMapping::for_crop(cap(100, 100), Rect::new(50, 50, 60, 10), 1280);
        assert!(matches!(e, Err(GeometryError::CropOutOfBounds(_))));
        let e = ImageMapping::for_crop(cap(100, 100), Rect::new(-1, 0, 10, 10), 1280);
        assert!(matches!(e, Err(GeometryError::CropOutOfBounds(_))));
        assert_eq!(
            ImageMapping::downscale(cap(0, 10), 1280),
            Err(GeometryError::Empty)
        );
    }

    #[test]
    fn normalized_conventions() {
        let img: Size<ModelPx> = Size::new(1280, 720);
        let xy = CoordinateConvention::NormalizedXY { scale: 1000 };
        let p = xy.to_model_px(500.0, 250.0, img).expect("ok");
        assert_eq!((p.x, p.y), (640.0, 180.0));
        let yx = CoordinateConvention::NormalizedYX { scale: 1000 };
        let q = yx.to_model_px(250.0, 500.0, img).expect("ok");
        assert_eq!((q.x, q.y), (640.0, 180.0));
        assert!(xy.to_model_px(1001.0, 0.0, img).is_err());
        assert!(xy.to_model_px(f64::NAN, 0.0, img).is_err());
        let edge = xy.to_model_px(1000.0, 1000.0, img).expect("edge ok");
        assert!(
            img.contains(edge),
            "edge values are clamped inside the image"
        );
    }

    #[test]
    fn image_pixels_convention_bounds() {
        let img: Size<ModelPx> = Size::new(100, 50);
        let c = CoordinateConvention::ImagePixels;
        assert!(c.to_model_px(100.5, 50.5, img).is_ok());
        assert!(c.to_model_px(102.0, 10.0, img).is_err());
        assert!(c.to_model_px(-2.0, 10.0, img).is_err());
    }

    proptest! {
        /// capture -> model -> capture stays within one source pixel (scale factor).
        #[test]
        fn roundtrip_within_one_source_pixel(
            w in 1u32..8000, h in 1u32..8000, max_edge in 64u32..2048,
            fx in 0.0f64..1.0, fy in 0.0f64..1.0,
        ) {
            let m = ImageMapping::downscale(cap(w, h), max_edge).expect("downscale");
            prop_assert!(m.model.w.max(m.model.h) <= max_edge);
            prop_assert!(m.model.w >= 1 && m.model.h >= 1);
            let p = Point::<CapturePx>::new(fx * f64::from(w) * 0.999_999, fy * f64::from(h) * 0.999_999);
            let mp = m.capture_to_model(p).expect("capture_to_model");
            let back = m.model_to_capture(mp);
            let (sx, sy) = (f64::from(w) / f64::from(m.model.w), f64::from(h) / f64::from(m.model.h));
            prop_assert!((back.x - p.x).abs() <= sx.max(1.0));
            prop_assert!((back.y - p.y).abs() <= sy.max(1.0));
        }

        /// Any in-range model coordinate lands inside the capture crop.
        #[test]
        fn model_points_always_land_in_crop(
            w in 16u32..6000, h in 16u32..6000,
            cx in 0.0f64..0.5, cy in 0.0f64..0.5, cw in 0.1f64..0.5, ch in 0.1f64..0.5,
            nx in 0.0f64..=1000.0, ny in 0.0f64..=1000.0,
        ) {
            let crop = Rect::new(
                (cx * f64::from(w)) as i64, (cy * f64::from(h)) as i64,
                ((cw * f64::from(w)) as u32).max(1), ((ch * f64::from(h)) as u32).max(1),
            );
            let m = ImageMapping::for_crop(cap(w, h), crop, 1280).expect("for_crop");
            let mp = CoordinateConvention::NormalizedXY { scale: 1000 }.to_model_px(nx, ny, m.model).expect("to_model_px");
            let p = m.model_to_capture(mp);
            prop_assert!(p.x >= crop.x as f64 && p.x < (crop.x + i64::from(crop.w)) as f64);
            prop_assert!(p.y >= crop.y as f64 && p.y < (crop.y + i64::from(crop.h)) as f64);
        }
    }
}
