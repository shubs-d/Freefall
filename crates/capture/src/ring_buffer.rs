//! ~3-second keyframe ring buffer, near-duplicate frame dropping, and `VisionTransport`
//! (`FilmstripTransport` default + `RealtimeTransport` native live-stream adapter).

use crate::EncodedFrame;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct TimestampedFrame {
    pub captured_at: Instant,
    pub frame: EncodedFrame,
}

/// Bounded ~3-second ring buffer of downscaled keyframes that drops near-duplicate frames.
#[derive(Debug)]
pub struct FrameRingBuffer {
    window: Duration,
    max_frames: usize,
    /// Minimum Hamming distance on 64-bit `dhash` OR `change_ratio` to keep a new keyframe.
    min_dhash_bits: u32,
    min_change_ratio: f32,
    frames: VecDeque<TimestampedFrame>,
}

impl Default for FrameRingBuffer {
    fn default() -> Self {
        Self::new(Duration::from_secs(3), 24)
    }
}

impl FrameRingBuffer {
    pub fn new(window: Duration, max_frames: usize) -> Self {
        Self {
            window,
            max_frames: max_frames.max(2),
            min_dhash_bits: 2,
            min_change_ratio: 0.015,
            frames: VecDeque::new(),
        }
    }

    /// Push a frame at `now`, pruning frames older than `window` and dropping near-duplicates
    /// (unless the buffer is empty). Returns `true` if kept as a new keyframe.
    pub fn push(&mut self, frame: EncodedFrame, now: Instant) -> bool {
        self.evict_stale(now);

        if let Some(last) = self.frames.back() {
            let hamming = (last.frame.dhash ^ frame.dhash).count_ones();
            if hamming < self.min_dhash_bits && frame.meta.change_ratio < self.min_change_ratio {
                return false;
            }
        }

        if self.frames.len() >= self.max_frames {
            self.frames.pop_front();
        }
        self.frames.push_back(TimestampedFrame {
            captured_at: now,
            frame,
        });
        true
    }

    /// Unconditionally record a post-action keyframe.
    pub fn push_forced(&mut self, frame: EncodedFrame, now: Instant) {
        self.evict_stale(now);
        if self.frames.len() >= self.max_frames {
            self.frames.pop_front();
        }
        self.frames.push_back(TimestampedFrame {
            captured_at: now,
            frame,
        });
    }

    pub fn latest(&self) -> Option<&EncodedFrame> {
        self.frames.back().map(|t| &t.frame)
    }

    /// Return up to `max_count` chronological frames ending with the latest keyframe
    /// (filmstrip for motion-sensitive turns).
    pub fn filmstrip(&self, max_count: usize) -> Vec<&EncodedFrame> {
        let n = self.frames.len();
        let skip = n.saturating_sub(max_count.max(1));
        self.frames.iter().skip(skip).map(|t| &t.frame).collect()
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    fn evict_stale(&mut self, now: Instant) {
        while self.frames.len() > 1 {
            let Some(front) = self.frames.front() else {
                break;
            };
            if now.saturating_duration_since(front.captured_at) > self.window {
                self.frames.pop_front();
            } else {
                break;
            }
        }
    }
}

/// Transport abstraction for delivering visual perception to a model (Section 4.2).
pub trait VisionTransport: Send + Sync + std::fmt::Debug {
    fn kind(&self) -> &'static str;
    /// Select which frames from `ring` should be attached to the next turn.
    /// When `motion_matters` is true (e.g. after scrolling/animations), includes a filmstrip.
    fn select_frames<'a>(
        &self,
        ring: &'a FrameRingBuffer,
        motion_matters: bool,
        max_provider_images: usize,
    ) -> Vec<&'a EncodedFrame>;
}

/// Default transport compatible with every vision model: sends the latest keyframe,
/// plus 2–3 recent filmstrip keyframes when motion matters and the model allows multiple images.
#[derive(Debug, Clone, Copy)]
pub struct FilmstripTransport {
    pub filmstrip_len: usize,
}

impl Default for FilmstripTransport {
    fn default() -> Self {
        Self { filmstrip_len: 3 }
    }
}

impl VisionTransport for FilmstripTransport {
    fn kind(&self) -> &'static str {
        "filmstrip"
    }

    fn select_frames<'a>(
        &self,
        ring: &'a FrameRingBuffer,
        motion_matters: bool,
        max_provider_images: usize,
    ) -> Vec<&'a EncodedFrame> {
        let cap = max_provider_images.max(1);
        let count = if motion_matters {
            self.filmstrip_len.min(cap).max(1)
        } else {
            1
        };
        ring.filmstrip(count)
    }
}

/// Native live-session transport adapter for providers advertising `native_video: true`
/// (e.g. Gemini Live Multimodal WebSocket sessions). Streams individual delta keyframes
/// continuously rather than resending historical filmstrips.
#[derive(Debug, Clone, Default)]
pub struct RealtimeTransport {
    pub target_fps: u8,
}

impl VisionTransport for RealtimeTransport {
    fn kind(&self) -> &'static str {
        "realtime"
    }

    fn select_frames<'a>(
        &self,
        ring: &'a FrameRingBuffer,
        _motion_matters: bool,
        _max_provider_images: usize,
    ) -> Vec<&'a EncodedFrame> {
        ring.latest().into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Keyframer, RawFrame};

    fn make_frame(val: u8) -> EncodedFrame {
        let mut rgba = vec![255u8; 64 * 64 * 4];
        for y in 0..32 {
            for x in 0..32 {
                let i = (y * 64 + x) * 4;
                rgba[i] = val;
                rgba[i + 1] = val;
                rgba[i + 2] = val;
            }
        }
        Keyframer::default()
            .encode(
                RawFrame {
                    width: 64,
                    height: 64,
                    rgba,
                    monitor: 0,
                    layout_version: 1,
                },
                None,
            )
            .expect("encode")
    }

    #[test]
    fn ring_drops_near_duplicates_evicts_old_and_builds_filmstrip() {
        let t0 = Instant::now();
        let mut ring = FrameRingBuffer::new(Duration::from_secs(3), 8);
        let f1 = make_frame(10);
        assert!(ring.push(f1.clone(), t0));
        // Duplicate frame -> dropped
        let mut dup = f1;
        dup.meta.change_ratio = 0.0;
        assert!(!ring.push(dup, t0 + Duration::from_millis(100)));
        assert_eq!(ring.len(), 1);

        let f2 = make_frame(120);
        let f3 = make_frame(240);
        assert!(ring.push(f2, t0 + Duration::from_millis(500)));
        assert!(ring.push(f3, t0 + Duration::from_millis(900)));
        assert_eq!(ring.len(), 3);

        let transport = FilmstripTransport { filmstrip_len: 3 };
        assert_eq!(transport.select_frames(&ring, false, 4).len(), 1);
        assert_eq!(transport.select_frames(&ring, true, 4).len(), 3);

        // Advance past 3s window -> evicts older frames
        let f4 = make_frame(40);
        assert!(ring.push(f4, t0 + Duration::from_secs(5)));
        assert_eq!(ring.len(), 2);
    }
}
