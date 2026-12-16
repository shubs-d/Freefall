//! Privacy redaction on raw capture buffers BEFORE downscaling or JPEG encoding (Section 6).
//!
//! Blurs/blacks out configured screen rectangles or deny-listed window regions so
//! sensitive pixels never enter the ring buffer, audit log, or outbound provider requests.

use crate::RawFrame;
use freefall_types::geometry::{CapturePx, Rect};

/// Solidly black-out (`[12, 16, 24, 255]`) every rectangle in `regions` on `raw` in place.
/// Returns the count of redacted rectangles that intersected the frame.
pub fn redact_raw_frame(raw: &mut RawFrame, regions: &[Rect<CapturePx>]) -> usize {
    if regions.is_empty() || raw.width == 0 || raw.height == 0 {
        return 0;
    }
    let fw = i64::from(raw.width);
    let fh = i64::from(raw.height);
    let mut applied = 0usize;

    for r in regions {
        let x0 = r.x.max(0).min(fw);
        let y0 = r.y.max(0).min(fh);
        let x1 = (r.x + i64::from(r.w)).max(0).min(fw);
        let y1 = (r.y + i64::from(r.h)).max(0).min(fh);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        applied += 1;
        for y in y0..y1 {
            let row_offset = (y as usize) * (raw.width as usize) * 4;
            for x in x0..x1 {
                let idx = row_offset + (x as usize) * 4;
                if idx + 4 <= raw.rgba.len() {
                    raw.rgba[idx..idx + 4].copy_from_slice(&[12, 16, 24, 255]);
                }
            }
        }
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_intersecting_region_before_encoding() {
        let mut raw = RawFrame {
            width: 16,
            height: 16,
            rgba: vec![250u8; 16 * 16 * 4],
            monitor: 0,
            layout_version: 1,
        };
        let count = redact_raw_frame(
            &mut raw,
            &[Rect::new(4, 4, 8, 8), Rect::new(100, 100, 10, 10)],
        );
        assert_eq!(count, 1);

        // Inside (6, 6) is scrubbed; outside (1, 1) is untouched.
        let inside = (6 * 16 + 6) * 4;
        assert_eq!(&raw.rgba[inside..inside + 4], &[12, 16, 24, 255]);
        let outside = (16 + 1) * 4;
        assert_eq!(&raw.rgba[outside..outside + 4], &[250, 250, 250, 250]);
    }
}
