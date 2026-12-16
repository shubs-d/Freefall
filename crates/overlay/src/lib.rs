//! Native visual overlay scene graph and pure-Rust `tiny-skia` renderer.
//!
//! Draws ghost cursor, click ripples, highlight boxes, arrows, circles, text callouts,
//! and the top status/intent banner (Requirement R4 & R6).

use freefall_types::geometry::{CapturePx, Rect};
use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Debug, thiserror::Error)]
pub enum OverlayError {
    #[error("overlay backend error: {0}")]
    Backend(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayStatus {
    #[default]
    Idle,
    Listening,
    Thinking,
    Acting,
    Guiding,
    Paused,
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ripple {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub alpha: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HighlightBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArrowAnnotation {
    pub from_x: f32,
    pub from_y: f32,
    pub to_x: f32,
    pub to_y: f32,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CircleAnnotation {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CalloutAnnotation {
    pub x: f32,
    pub y: f32,
    pub text: String,
}

/// Visual state rendered onto each display's transparent overlay.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverlayScene {
    pub cursor: Option<(f32, f32)>,
    pub ripples: Vec<Ripple>,
    pub boxes: Vec<HighlightBox>,
    pub arrows: Vec<ArrowAnnotation>,
    pub circles: Vec<CircleAnnotation>,
    pub callouts: Vec<CalloutAnnotation>,
    pub caption: Option<String>,
    pub status: OverlayStatus,
}

impl OverlayScene {
    pub fn clear_annotations(&mut self) {
        self.boxes.clear();
        self.arrows.clear();
        self.circles.clear();
        self.callouts.clear();
    }
}

/// Platform overlay backend trait.
pub trait OverlayBackend: Send + std::fmt::Debug {
    fn present(&mut self, scene: &OverlayScene) -> Result<(), OverlayError>;
    fn hide(&mut self) -> Result<(), OverlayError>;
}

/// Render `scene` into premultiplied BGRA8 bytes (`width * height * 4`) and return
/// bounding rectangles of drawn elements (for capture masking / dirty updates).
pub fn render_bgra(
    scene: &OverlayScene,
    width: u32,
    height: u32,
) -> (Vec<u8>, Vec<Rect<CapturePx>>) {
    let mut dirty = Vec::new();
    let Some(mut pixmap) = Pixmap::new(width.max(1), height.max(1)) else {
        return (vec![], dirty);
    };

    // 1. Highlight boxes (+ optional label badge)
    for b in &scene.boxes {
        let mut fill_paint = Paint::default();
        fill_paint.set_color(Color::from_rgba8(56, 189, 248, 36));
        if let Some(rect) = tiny_skia::Rect::from_xywh(b.x, b.y, b.w.max(2.0), b.h.max(2.0)) {
            pixmap.fill_rect(rect, &fill_paint, Transform::identity(), None);
            let mut pb = PathBuilder::new();
            pb.push_rect(rect);
            if let Some(path) = pb.finish() {
                let mut stroke_paint = Paint::default();
                stroke_paint.set_color(Color::from_rgba8(56, 189, 248, 230));
                let stroke = Stroke {
                    width: 2.5,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&path, &stroke_paint, &stroke, Transform::identity(), None);
            }
            dirty.push(Rect::new(
                b.x.floor() as i64 - 4,
                b.y.floor() as i64 - 4,
                b.w.ceil() as u32 + 8,
                b.h.ceil() as u32 + 8,
            ));
            if let Some(ref lbl) = b.label
                && !lbl.is_empty()
            {
                draw_callout_badge(&mut pixmap, b.x, (b.y - 24.0).max(4.0), lbl, &mut dirty);
            }
        }
    }

    // 2. Circles
    for c in &scene.circles {
        let mut pb = PathBuilder::new();
        pb.push_circle(c.x, c.y, c.radius.max(6.0));
        if let Some(path) = pb.finish() {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(250, 204, 21, 235));
            let stroke = Stroke {
                width: 3.0,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &p, &stroke, Transform::identity(), None);
            let rad = c.radius.ceil() as u32 + 6;
            dirty.push(Rect::new(
                c.x.floor() as i64 - i64::from(rad),
                c.y.floor() as i64 - i64::from(rad),
                rad * 2,
                rad * 2,
            ));
            if let Some(ref lbl) = c.label
                && !lbl.is_empty()
            {
                draw_callout_badge(
                    &mut pixmap,
                    c.x + c.radius + 6.0,
                    c.y - 10.0,
                    lbl,
                    &mut dirty,
                );
            }
        }
    }

    // 3. Arrows (shaft + arrowhead pointing at `(to_x, to_y)`)
    for a in &scene.arrows {
        let dx = a.to_x - a.from_x;
        let dy = a.to_y - a.from_y;
        let len = (dx * dx + dy * dy).sqrt();
        if len >= 2.0 {
            let mut pb = PathBuilder::new();
            pb.move_to(a.from_x, a.from_y);
            pb.line_to(a.to_x, a.to_y);
            if let Some(path) = pb.finish() {
                let mut p = Paint::default();
                p.set_color(Color::from_rgba8(249, 115, 22, 240));
                let stroke = Stroke {
                    width: 3.5,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&path, &p, &stroke, Transform::identity(), None);
            }
            let ux = dx / len;
            let uy = dy / len;
            let head_len = 14.0f32;
            let head_half_w = 7.0f32;
            let bx = a.to_x - ux * head_len;
            let by = a.to_y - uy * head_len;
            let px = -uy;
            let py = ux;
            let mut hpb = PathBuilder::new();
            hpb.move_to(a.to_x, a.to_y);
            hpb.line_to(bx + px * head_half_w, by + py * head_half_w);
            hpb.line_to(bx - px * head_half_w, by - py * head_half_w);
            hpb.close();
            if let Some(hpath) = hpb.finish() {
                let mut p = Paint::default();
                p.set_color(Color::from_rgba8(249, 115, 22, 245));
                pixmap.fill_path(&hpath, &p, FillRule::Winding, Transform::identity(), None);
            }
            let min_x = a.from_x.min(a.to_x).floor() as i64 - 16;
            let min_y = a.from_y.min(a.to_y).floor() as i64 - 16;
            let max_x = a.from_x.max(a.to_x).ceil() as i64 + 16;
            let max_y = a.from_y.max(a.to_y).ceil() as i64 + 16;
            dirty.push(Rect::new(
                min_x,
                min_y,
                (max_x - min_x).max(4) as u32,
                (max_y - min_y).max(4) as u32,
            ));
            if let Some(ref lbl) = a.label
                && !lbl.is_empty()
            {
                draw_callout_badge(
                    &mut pixmap,
                    a.from_x,
                    (a.from_y - 22.0).max(4.0),
                    lbl,
                    &mut dirty,
                );
            }
        }
    }

    // 4. Standalone text callouts
    for c in &scene.callouts {
        if !c.text.is_empty() {
            draw_callout_badge(&mut pixmap, c.x, c.y, &c.text, &mut dirty);
        }
    }

    // 5. Click ripples
    for r in &scene.ripples {
        let mut pb = PathBuilder::new();
        pb.push_circle(r.x, r.y, r.radius.max(2.0));
        if let Some(path) = pb.finish() {
            let a = (r.alpha.clamp(0.0, 1.0) * 230.0) as u8;
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(56, 189, 248, a));
            let stroke = Stroke {
                width: 2.5,
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &p, &stroke, Transform::identity(), None);
            let rad = r.radius.ceil() as u32 + 4;
            dirty.push(Rect::new(
                r.x.floor() as i64 - i64::from(rad),
                r.y.floor() as i64 - i64::from(rad),
                rad * 2,
                rad * 2,
            ));
        }
    }

    // 6. Status pill + intent caption at top center
    let status_prefix = match scene.status {
        OverlayStatus::Idle => None,
        OverlayStatus::Listening => Some("LISTENING"),
        OverlayStatus::Thinking => Some("THINKING"),
        OverlayStatus::Acting => Some("ACTING"),
        OverlayStatus::Guiding => Some("GUIDE"),
        OverlayStatus::Paused => Some("YOU HAVE CONTROL"),
        OverlayStatus::Stopped => Some("STOPPED"),
    };
    let banner = match (status_prefix, scene.caption.as_deref()) {
        (Some(s), Some(c)) if !c.is_empty() => Some(format!("{s}: {c}")),
        (Some(s), _) => Some(s.to_owned()),
        (None, Some(c)) if !c.is_empty() => Some(c.to_owned()),
        _ => None,
    };
    if let Some(text) = banner {
        let clipped: String = text.chars().take(68).collect();
        let scale = 2.0f32;
        let text_w = clipped.chars().count() as f32 * 6.0 * scale;
        let pill_w = (text_w + 24.0).min((width as f32 - 16.0).max(40.0));
        let pill_h = 28.0f32;
        let px = ((width as f32 - pill_w) * 0.5).max(8.0);
        let py = 12.0f32;

        if let Some(rect) = tiny_skia::Rect::from_xywh(px, py, pill_w, pill_h) {
            let mut bg = Paint::default();
            let bg_col = match scene.status {
                OverlayStatus::Listening => Color::from_rgba8(22, 101, 52, 225),
                OverlayStatus::Guiding => Color::from_rgba8(30, 64, 175, 228),
                OverlayStatus::Paused => Color::from_rgba8(180, 83, 9, 225),
                OverlayStatus::Stopped => Color::from_rgba8(185, 28, 28, 225),
                _ => Color::from_rgba8(15, 23, 42, 220),
            };
            bg.set_color(bg_col);
            pixmap.fill_rect(rect, &bg, Transform::identity(), None);

            draw_bitmap_text(
                &mut pixmap,
                &clipped,
                px + 12.0,
                py + 7.0,
                scale,
                Color::from_rgba8(248, 250, 252, 255),
            );
            dirty.push(Rect::new(
                px.floor() as i64,
                py.floor() as i64,
                pill_w.ceil() as u32,
                pill_h.ceil() as u32,
            ));
        }
    }

    // 7. Ghost cursor arrow
    if let Some((cx, cy)) = scene.cursor {
        let mut pb = PathBuilder::new();
        pb.move_to(cx, cy);
        pb.line_to(cx, cy + 20.0);
        pb.line_to(cx + 5.0, cy + 15.0);
        pb.line_to(cx + 12.0, cy + 15.0);
        pb.close();
        if let Some(path) = pb.finish() {
            let mut fill = Paint::default();
            fill.set_color(Color::from_rgba8(56, 189, 248, 240));
            pixmap.fill_path(&path, &fill, FillRule::Winding, Transform::identity(), None);

            let mut outline = Paint::default();
            outline.set_color(Color::from_rgba8(15, 23, 42, 255));
            let stroke = Stroke {
                width: 1.5,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &outline, &stroke, Transform::identity(), None);
            dirty.push(Rect::new(
                cx.floor() as i64 - 2,
                cy.floor() as i64 - 2,
                20,
                26,
            ));
        }
    }

    // Convert premultiplied RGBA -> premultiplied BGRA.
    let mut bgra = pixmap.take();
    let (chunks, _) = bgra.as_chunks_mut::<4>();
    for px in chunks {
        px.swap(0, 2);
    }
    (bgra, dirty)
}

fn draw_callout_badge(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    text: &str,
    dirty: &mut Vec<Rect<CapturePx>>,
) {
    let clipped: String = text.chars().take(48).collect();
    let scale = 1.6f32;
    let pad = 8.0f32;
    let w = clipped.chars().count() as f32 * 6.0 * scale + pad * 2.0;
    let h = 7.0 * scale + pad * 1.4;
    let bx = x.clamp(4.0, (pixmap.width() as f32 - w - 4.0).max(4.0));
    let by = y.clamp(4.0, (pixmap.height() as f32 - h - 4.0).max(4.0));

    if let Some(rect) = tiny_skia::Rect::from_xywh(bx, by, w, h) {
        let mut bg = Paint::default();
        bg.set_color(Color::from_rgba8(15, 23, 42, 232));
        pixmap.fill_rect(rect, &bg, Transform::identity(), None);

        draw_bitmap_text(
            pixmap,
            &clipped,
            bx + pad,
            by + pad * 0.7,
            scale,
            Color::from_rgba8(250, 204, 21, 255),
        );
        dirty.push(Rect::new(
            bx.floor() as i64,
            by.floor() as i64,
            w.ceil() as u32 + 2,
            h.ceil() as u32 + 2,
        ));
    }
}

fn draw_bitmap_text(pixmap: &mut Pixmap, text: &str, x: f32, y: f32, scale: f32, color: Color) {
    let mut paint = Paint::default();
    paint.set_color(color);
    for (idx, ch) in text.chars().enumerate() {
        let rows = glyph_5x7(ch.to_ascii_uppercase());
        let gx = x + idx as f32 * 6.0 * scale;
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 == 1
                    && let Some(r) = tiny_skia::Rect::from_xywh(
                        gx + rx as f32 * scale,
                        y + ry as f32 * scale,
                        scale,
                        scale,
                    )
                {
                    pixmap.fill_rect(r, &paint, Transform::identity(), None);
                }
            }
        }
    }
}

/// Minimal 5x7 ASCII bitmap font (5 columns MSB..LSB per row, 7 rows).
fn glyph_5x7(c: char) -> [u8; 7] {
    match c {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x04],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        ' ' => [0x00; 7],
        _ => [0x00, 0x0E, 0x01, 0x06, 0x04, 0x00, 0x04],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_cursor_box_arrow_circle_callout_and_caption() {
        let scene = OverlayScene {
            cursor: Some((100.0, 100.0)),
            ripples: vec![Ripple {
                x: 100.0,
                y: 100.0,
                radius: 16.0,
                alpha: 0.9,
            }],
            boxes: vec![HighlightBox {
                x: 200.0,
                y: 200.0,
                w: 80.0,
                h: 40.0,
                label: Some("STEP 1".into()),
            }],
            arrows: vec![ArrowAnnotation {
                from_x: 120.0,
                from_y: 120.0,
                to_x: 195.0,
                to_y: 195.0,
                label: Some("CLICK HERE".into()),
            }],
            circles: vec![CircleAnnotation {
                x: 400.0,
                y: 180.0,
                radius: 24.0,
                label: None,
            }],
            callouts: vec![CalloutAnnotation {
                x: 320.0,
                y: 260.0,
                text: "CROP HANDLE".into(),
            }],
            caption: Some("Clicking Save".into()),
            status: OverlayStatus::Guiding,
        };
        let (bgra, dirty) = render_bgra(&scene, 640, 360);
        assert_eq!(bgra.len(), 640 * 360 * 4);
        assert!(dirty.len() >= 6);

        // Top-left corner (0,0) is transparent.
        assert_eq!(bgra[3], 0);
        // Inside highlight box (240, 220) has non-zero alpha.
        let box_idx = (220 * 640 + 240) * 4;
        assert!(bgra[box_idx + 3] > 0);
    }
}
