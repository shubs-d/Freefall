//! Native visual overlay scene graph and high-DPI `tiny-skia` + `cosmic-text` renderer.
//!
//! Draws ghost cursor, click ripples, highlight boxes, arrows, circles, anti-aliased
//! text callouts, and the floating Obsidian & Cyan Status Pill (Requirements R4 & R6).

use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache, Weight,
    Wrap,
};
use freefall_types::geometry::{CapturePx, Rect};
use std::sync::{Mutex, OnceLock};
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
    /// Top inset in logical pixels (defaults to `44.0` when `None`, clearing Waybar/top bars).
    pub top_margin: Option<f32>,
}

impl OverlayScene {
    pub fn clear_annotations(&mut self) {
        self.boxes.clear();
        self.arrows.clear();
        self.circles.clear();
        self.callouts.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.status == OverlayStatus::Idle
            && self.caption.as_deref().unwrap_or("").trim().is_empty()
            && self.cursor.is_none()
            && self.ripples.is_empty()
            && self.boxes.is_empty()
            && self.arrows.is_empty()
            && self.circles.is_empty()
            && self.callouts.is_empty()
    }
}

/// Platform overlay backend trait.
pub trait OverlayBackend: Send + std::fmt::Debug {
    fn present(&mut self, scene: &OverlayScene) -> Result<(), OverlayError>;
    fn hide(&mut self) -> Result<(), OverlayError>;
}

/// Cached system font engine + glyph rasterizer (initialized once per process).
struct TextEngine {
    font_system: FontSystem,
    swash_cache: SwashCache,
}

fn text_engine() -> &'static Mutex<TextEngine> {
    static ENGINE: OnceLock<Mutex<TextEngine>> = OnceLock::new();
    ENGINE.get_or_init(|| {
        Mutex::new(TextEngine {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
        })
    })
}

/// Render `scene` at 1× scale into premultiplied BGRA8 bytes (`width * height * 4`).
pub fn render_bgra(
    scene: &OverlayScene,
    width: u32,
    height: u32,
) -> (Vec<u8>, Vec<Rect<CapturePx>>) {
    render_bgra_scaled(scene, width, height, 1.0, scene.top_margin.unwrap_or(44.0))
}

/// Render `scene` at HiDPI `scale` into premultiplied BGRA8 bytes
/// (`(logical_w * scale) * (logical_h * scale) * 4`) with explicit `top_margin` clearance.
pub fn render_bgra_scaled(
    scene: &OverlayScene,
    logical_width: u32,
    logical_height: u32,
    scale: f32,
    top_margin: f32,
) -> (Vec<u8>, Vec<Rect<CapturePx>>) {
    let scale = scale.clamp(1.0, 4.0);
    let phys_w = ((logical_width.max(1) as f32) * scale).round().max(1.0) as u32;
    let phys_h = ((logical_height.max(1) as f32) * scale).round().max(1.0) as u32;
    let mut dirty = Vec::new();
    let Some(mut pixmap) = Pixmap::new(phys_w, phys_h) else {
        return (vec![], dirty);
    };

    if scene.is_empty() {
        return (vec![0u8; (phys_w * phys_h * 4) as usize], dirty);
    }

    let xform = Transform::from_scale(scale, scale);

    // 1. Highlight boxes (+ anti-aliased label badge)
    for b in &scene.boxes {
        let mut fill_paint = Paint::default();
        fill_paint.set_color(Color::from_rgba8(34, 211, 238, 30));
        if let Some(path) = rounded_rect_path(b.x, b.y, b.w.max(2.0), b.h.max(2.0), 8.0) {
            pixmap.fill_path(&path, &fill_paint, FillRule::Winding, xform, None);
            let mut stroke_paint = Paint::default();
            stroke_paint.set_color(Color::from_rgba8(34, 211, 238, 235));
            let stroke = Stroke {
                width: 2.0,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &stroke_paint, &stroke, xform, None);
            dirty.push(Rect::new(
                b.x.floor() as i64 - 4,
                b.y.floor() as i64 - 4,
                b.w.ceil() as u32 + 8,
                b.h.ceil() as u32 + 8,
            ));
            if let Some(ref lbl) = b.label
                && !lbl.is_empty()
            {
                draw_callout_badge(
                    &mut pixmap,
                    b.x,
                    (b.y - 30.0).max(top_margin),
                    lbl,
                    scale,
                    &mut dirty,
                );
            }
        }
    }

    // 2. Circles
    for c in &scene.circles {
        let mut pb = PathBuilder::new();
        pb.push_circle(c.x, c.y, c.radius.max(6.0));
        if let Some(path) = pb.finish() {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(34, 211, 238, 235));
            let stroke = Stroke {
                width: 2.5,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &p, &stroke, xform, None);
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
                    c.x + c.radius + 8.0,
                    c.y - 14.0,
                    lbl,
                    scale,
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
                let mut shadow = Paint::default();
                shadow.set_color(Color::from_rgba8(0, 0, 0, 120));
                let shadow_stroke = Stroke {
                    width: 5.0,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&path, &shadow, &shadow_stroke, xform, None);

                let mut p = Paint::default();
                p.set_color(Color::from_rgba8(34, 211, 238, 245));
                let stroke = Stroke {
                    width: 2.5,
                    line_cap: LineCap::Round,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&path, &p, &stroke, xform, None);
            }
            let ux = dx / len;
            let uy = dy / len;
            let head_len = 13.0f32;
            let head_half_w = 6.5f32;
            let bx = a.to_x - ux * head_len;
            let by = a.to_y - uy * head_len;
            let px = -uy;
            let py = ux;
            let mut hpb = PathBuilder::new();
            hpb.move_to(a.to_x, a.to_y);
            hpb.line_to(bx + px * head_half_w, by + py * head_half_w);
            hpb.line_to(bx - px * head_half_w, by - py * head_half_w);
            hpb.close();
            if let Some(head) = hpb.finish() {
                let mut hp = Paint::default();
                hp.set_color(Color::from_rgba8(34, 211, 238, 250));
                pixmap.fill_path(&head, &hp, FillRule::Winding, xform, None);
            }
            let min_x = a.from_x.min(a.to_x).floor() as i64 - 16;
            let min_y = a.from_y.min(a.to_y).floor() as i64 - 16;
            let max_x = a.from_x.max(a.to_x).ceil() as i64 + 16;
            let max_y = a.from_y.max(a.to_y).ceil() as i64 + 16;
            dirty.push(Rect::new(
                min_x,
                min_y,
                (max_x - min_x).max(1) as u32,
                (max_y - min_y).max(1) as u32,
            ));
            if let Some(ref lbl) = a.label
                && !lbl.is_empty()
            {
                draw_callout_badge(
                    &mut pixmap,
                    a.from_x - 8.0,
                    (a.from_y - 30.0).max(top_margin),
                    lbl,
                    scale,
                    &mut dirty,
                );
            }
        }
    }

    // 4. Text callouts
    for callout in &scene.callouts {
        draw_callout_badge(
            &mut pixmap,
            callout.x,
            callout.y,
            &callout.text,
            scale,
            &mut dirty,
        );
    }

    // 5. Click ripples
    for r in &scene.ripples {
        let mut pb = PathBuilder::new();
        pb.push_circle(r.x, r.y, r.radius.max(2.0));
        if let Some(path) = pb.finish() {
            let mut p = Paint::default();
            let a = (r.alpha.clamp(0.0, 1.0) * 230.0) as u8;
            p.set_color(Color::from_rgba8(34, 211, 238, a));
            let stroke = Stroke {
                width: 2.5,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &p, &stroke, xform, None);
            let rad = r.radius.ceil() as u32 + 4;
            dirty.push(Rect::new(
                r.x.floor() as i64 - i64::from(rad),
                r.y.floor() as i64 - i64::from(rad),
                rad * 2,
                rad * 2,
            ));
        }
    }

    // 6. Ghost cursor (soft cyan halo + crisp white pointer)
    if let Some((cx, cy)) = scene.cursor {
        let mut halo_pb = PathBuilder::new();
        halo_pb.push_circle(cx, cy, 18.0);
        if let Some(path) = halo_pb.finish() {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(34, 211, 238, 42));
            pixmap.fill_path(&path, &p, FillRule::Winding, xform, None);
        }
        let mut ring_pb = PathBuilder::new();
        ring_pb.push_circle(cx, cy, 11.0);
        if let Some(path) = ring_pb.finish() {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(34, 211, 238, 220));
            let stroke = Stroke {
                width: 2.0,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &p, &stroke, xform, None);
        }
        let mut arrow = PathBuilder::new();
        arrow.move_to(cx, cy);
        arrow.line_to(cx, cy + 16.0);
        arrow.line_to(cx + 4.5, cy + 12.0);
        arrow.line_to(cx + 7.5, cy + 18.0);
        arrow.line_to(cx + 10.0, cy + 16.8);
        arrow.line_to(cx + 7.0, cy + 10.8);
        arrow.line_to(cx + 12.2, cy + 10.8);
        arrow.close();
        if let Some(path) = arrow.finish() {
            let mut fill = Paint::default();
            fill.set_color(Color::from_rgba8(255, 255, 255, 248));
            pixmap.fill_path(&path, &fill, FillRule::Winding, xform, None);
            let mut outline = Paint::default();
            outline.set_color(Color::from_rgba8(11, 13, 16, 240));
            let stroke = Stroke {
                width: 1.2,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &outline, &stroke, xform, None);
        }
        dirty.push(Rect::new(
            cx.floor() as i64 - 22,
            cy.floor() as i64 - 22,
            48,
            48,
        ));
    }

    // 7. Floating Obsidian & Cyan Status Pill (cleared below Waybar / top bar)
    if scene.status != OverlayStatus::Idle || scene.caption.is_some() {
        draw_status_pill(
            &mut pixmap,
            logical_width,
            top_margin,
            scale,
            scene.status,
            scene.caption.as_deref(),
            &mut dirty,
        );
    }

    // Convert RGBA premultiplied -> BGRA premultiplied (Wayland ARGB8888 / Win32 / X11)
    let rgba = pixmap.data();
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        bgra.push(px[2]); // B
        bgra.push(px[1]); // G
        bgra.push(px[0]); // R
        bgra.push(px[3]); // A
    }
    (bgra, dirty)
}

fn draw_status_pill(
    pixmap: &mut Pixmap,
    logical_w: u32,
    top_margin: f32,
    scale: f32,
    status: OverlayStatus,
    caption: Option<&str>,
    dirty: &mut Vec<Rect<CapturePx>>,
) {
    let xform = Transform::from_scale(scale, scale);

    let (state_label, accent_rgba, border_rgba) = match status {
        OverlayStatus::Listening => (
            "LISTENING",
            (34u8, 211u8, 238u8, 255u8),
            (34u8, 211u8, 238u8, 85u8),
        ),
        OverlayStatus::Thinking => ("THINKING", (34, 211, 238, 255), (255, 255, 255, 32)),
        OverlayStatus::Acting => ("ACTING", (34, 211, 238, 255), (34, 211, 238, 70)),
        OverlayStatus::Guiding => ("GUIDING", (34, 211, 238, 255), (34, 211, 238, 85)),
        OverlayStatus::Paused => ("YOU HAVE CONTROL", (245, 158, 11, 255), (245, 158, 11, 130)),
        OverlayStatus::Stopped => ("STOPPED", (239, 68, 68, 255), (239, 68, 68, 110)),
        OverlayStatus::Idle => ("READY", (148, 163, 184, 255), (255, 255, 255, 28)),
    };

    let clean_caption = caption
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(state_label));

    let label_w = measure_text_width(state_label, 11.0, true, true);
    let stop_text = "Stop · Esc×2";
    let stop_btn_w = measure_text_width(stop_text, 10.5, true, true) + 26.0;
    let resume_btn_w = if status == OverlayStatus::Paused {
        measure_text_width("Resume", 11.0, false, true) + 20.0
    } else {
        0.0
    };

    let max_pill_w = (logical_w as f32 - 32.0).clamp(240.0, 560.0);
    let fixed_chrome_w = 16.0 // left pad
        + 22.0 // animated state indicator
        + 8.0
        + label_w
        + if clean_caption.is_some() { 22.0 } else { 12.0 } // divider + gaps
        + if resume_btn_w > 0.0 { resume_btn_w + 8.0 } else { 0.0 }
        + stop_btn_w
        + 10.0; // right pad

    let max_caption_w = (max_pill_w - fixed_chrome_w).max(0.0);
    let caption_display = clean_caption
        .filter(|_| max_caption_w >= 48.0)
        .map(|raw| truncate_to_width(raw, 13.0, false, max_caption_w));
    let caption_w = caption_display
        .as_deref()
        .map(|s| measure_text_width(s, 13.0, false, false))
        .unwrap_or(0.0);

    let pill_w = (fixed_chrome_w + caption_w).clamp(240.0, max_pill_w);
    let pill_h = 40.0f32;
    let pill_r = pill_h * 0.5;
    let pill_x = ((logical_w as f32) - pill_w) * 0.5;
    let pill_y = top_margin.max(8.0);

    // Soft outer drop shadow (3 layered passes for smooth falloff over light & dark apps)
    for (dy, spread, alpha) in [(4.0, 4.0, 34u8), (2.0, 2.0, 48u8), (1.0, 0.5, 64u8)] {
        if let Some(sp) = rounded_rect_path(
            pill_x - spread,
            pill_y + dy - spread * 0.4,
            pill_w + spread * 2.0,
            pill_h + spread * 1.4,
            pill_r + spread,
        ) {
            let mut p = Paint::default();
            p.set_color(Color::from_rgba8(0, 0, 0, alpha));
            pixmap.fill_path(&sp, &p, FillRule::Winding, xform, None);
        }
    }

    // Main Obsidian translucent capsule (`rgba(11, 13, 16, 0.90)`)
    if let Some(path) = rounded_rect_path(pill_x, pill_y, pill_w, pill_h, pill_r) {
        let mut fill = Paint::default();
        fill.set_color(Color::from_rgba8(11, 13, 16, 232));
        pixmap.fill_path(&path, &fill, FillRule::Winding, xform, None);

        // Subtle amber tint wash when Paused / You have control
        if status == OverlayStatus::Paused {
            let mut tint = Paint::default();
            tint.set_color(Color::from_rgba8(245, 158, 11, 22));
            pixmap.fill_path(&path, &tint, FillRule::Winding, xform, None);
        }

        // Crisp 1px inner border
        if let Some(inner) = rounded_rect_path(
            pill_x + 0.5,
            pill_y + 0.5,
            pill_w - 1.0,
            pill_h - 1.0,
            pill_r - 0.5,
        ) {
            let mut stroke_paint = Paint::default();
            stroke_paint.set_color(Color::from_rgba8(
                border_rgba.0,
                border_rgba.1,
                border_rgba.2,
                border_rgba.3,
            ));
            let stroke = Stroke {
                width: 1.0,
                ..Stroke::default()
            };
            pixmap.stroke_path(&inner, &stroke_paint, &stroke, xform, None);
        }
    }

    let cy = pill_y + pill_h * 0.5;
    let mut cursor_x = pill_x + 16.0;

    // Left: State indicator (dot / equalizer / rotating ring)
    draw_state_indicator(pixmap, cursor_x + 8.0, cy, status, accent_rgba, xform);
    cursor_x += 22.0 + 6.0;

    // Center part 1: Uppercase monospace state label
    draw_text_aa(
        pixmap,
        state_label,
        cursor_x,
        cy - 6.5,
        11.0,
        true,
        true,
        accent_rgba,
        scale,
    );
    cursor_x += label_w + 10.0;

    // Center part 2: 1px vertical divider + crisp Inter live intent caption
    if let Some(cap) = caption_display {
        if let Some(div) = tiny_skia::Rect::from_xywh(cursor_x, pill_y + 11.0, 1.0, pill_h - 22.0) {
            let mut dp = Paint::default();
            dp.set_color(Color::from_rgba8(255, 255, 255, 36));
            pixmap.fill_rect(div, &dp, xform, None);
        }
        cursor_x += 11.0;
        draw_text_aa(
            pixmap,
            &cap,
            cursor_x,
            cy - 7.5,
            13.0,
            false,
            false,
            (241, 245, 249, 255),
            scale,
        );
    }

    // Right: Stop button (+ Resume button when Paused)
    let btn_h = 26.0f32;
    let btn_y = pill_y + (pill_h - btn_h) * 0.5;
    let stop_x = pill_x + pill_w - stop_btn_w - 8.0;

    if status == OverlayStatus::Paused && resume_btn_w > 0.0 {
        let resume_x = stop_x - resume_btn_w - 6.0;
        if let Some(rp) = rounded_rect_path(resume_x, btn_y, resume_btn_w, btn_h, btn_h * 0.5) {
            let mut fill = Paint::default();
            fill.set_color(Color::from_rgba8(34, 211, 238, 42));
            pixmap.fill_path(&rp, &fill, FillRule::Winding, xform, None);
            let mut border = Paint::default();
            border.set_color(Color::from_rgba8(34, 211, 238, 170));
            pixmap.stroke_path(
                &rp,
                &border,
                &Stroke {
                    width: 1.0,
                    ..Stroke::default()
                },
                xform,
                None,
            );
        }
        draw_text_aa(
            pixmap,
            "Resume",
            resume_x + 10.0,
            cy - 6.5,
            11.0,
            false,
            true,
            (34, 211, 238, 255),
            scale,
        );
    }

    // High-contrast crimson Stop pill button (`rgba(239,68,68,0.16)` fill, `#EF4444` border)
    if let Some(sp) = rounded_rect_path(stop_x, btn_y, stop_btn_w, btn_h, btn_h * 0.5) {
        let mut fill = Paint::default();
        fill.set_color(Color::from_rgba8(239, 68, 68, 42));
        pixmap.fill_path(&sp, &fill, FillRule::Winding, xform, None);
        let mut border = Paint::default();
        border.set_color(Color::from_rgba8(239, 68, 68, 195));
        pixmap.stroke_path(
            &sp,
            &border,
            &Stroke {
                width: 1.0,
                ..Stroke::default()
            },
            xform,
            None,
        );
    }
    // Crisp stop square icon inside Stop button
    if let Some(sq) = rounded_rect_path(stop_x + 9.0, cy - 3.5, 7.0, 7.0, 1.5) {
        let mut sp = Paint::default();
        sp.set_color(Color::from_rgba8(239, 68, 68, 255));
        pixmap.fill_path(&sq, &sp, FillRule::Winding, xform, None);
    }
    draw_text_aa(
        pixmap,
        stop_text,
        stop_x + 20.0,
        cy - 6.0,
        10.5,
        true,
        true,
        (254, 202, 202, 255),
        scale,
    );

    dirty.push(Rect::new(
        pill_x.floor() as i64 - 8,
        pill_y.floor() as i64 - 8,
        pill_w.ceil() as u32 + 16,
        pill_h.ceil() as u32 + 16,
    ));
}

fn draw_state_indicator(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    status: OverlayStatus,
    accent: (u8, u8, u8, u8),
    xform: Transform,
) {
    let mut dot_paint = Paint::default();
    dot_paint.set_color(Color::from_rgba8(accent.0, accent.1, accent.2, accent.3));

    match status {
        OverlayStatus::Listening => {
            // Cyan dot + 3 crisp vertical equalizer bars
            for (dx, h) in [(-4.5f32, 7.0f32), (0.0, 12.0), (4.5, 8.5)] {
                if let Some(bar) = rounded_rect_path(cx + dx - 1.2, cy - h * 0.5, 2.4, h, 1.2) {
                    pixmap.fill_path(&bar, &dot_paint, FillRule::Winding, xform, None);
                }
            }
        }
        OverlayStatus::Thinking => {
            // Soft outer cyan ring + solid inner dot
            let mut ring_pb = PathBuilder::new();
            ring_pb.push_circle(cx, cy, 7.0);
            if let Some(ring) = ring_pb.finish() {
                let mut rp = Paint::default();
                rp.set_color(Color::from_rgba8(34, 211, 238, 120));
                pixmap.stroke_path(
                    &ring,
                    &rp,
                    &Stroke {
                        width: 1.8,
                        ..Stroke::default()
                    },
                    xform,
                    None,
                );
            }
            let mut core_pb = PathBuilder::new();
            core_pb.push_circle(cx, cy, 3.2);
            if let Some(core) = core_pb.finish() {
                pixmap.fill_path(&core, &dot_paint, FillRule::Winding, xform, None);
            }
        }
        OverlayStatus::Acting | OverlayStatus::Guiding => {
            // Soft cyan halo + solid active dot
            let mut halo_pb = PathBuilder::new();
            halo_pb.push_circle(cx, cy, 7.5);
            if let Some(halo) = halo_pb.finish() {
                let mut hp = Paint::default();
                hp.set_color(Color::from_rgba8(34, 211, 238, 55));
                pixmap.fill_path(&halo, &hp, FillRule::Winding, xform, None);
            }
            let mut core_pb = PathBuilder::new();
            core_pb.push_circle(cx, cy, 4.0);
            if let Some(core) = core_pb.finish() {
                pixmap.fill_path(&core, &dot_paint, FillRule::Winding, xform, None);
            }
        }
        OverlayStatus::Paused | OverlayStatus::Stopped | OverlayStatus::Idle => {
            let mut halo_pb = PathBuilder::new();
            halo_pb.push_circle(cx, cy, 7.0);
            if let Some(halo) = halo_pb.finish() {
                let mut hp = Paint::default();
                hp.set_color(Color::from_rgba8(accent.0, accent.1, accent.2, 48));
                pixmap.fill_path(&halo, &hp, FillRule::Winding, xform, None);
            }
            let mut core_pb = PathBuilder::new();
            core_pb.push_circle(cx, cy, 3.8);
            if let Some(core) = core_pb.finish() {
                pixmap.fill_path(&core, &dot_paint, FillRule::Winding, xform, None);
            }
        }
    }
}

fn draw_callout_badge(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    text: &str,
    scale: f32,
    dirty: &mut Vec<Rect<CapturePx>>,
) {
    let xform = Transform::from_scale(scale, scale);
    let text_w = measure_text_width(text, 12.0, false, true);
    let badge_w = (text_w + 20.0).clamp(48.0, 420.0);
    let badge_h = 26.0f32;
    let bx = x.max(4.0);
    let by = y.max(4.0);

    if let Some(path) = rounded_rect_path(bx, by, badge_w, badge_h, 8.0) {
        let mut bg = Paint::default();
        bg.set_color(Color::from_rgba8(11, 13, 16, 236));
        pixmap.fill_path(&path, &bg, FillRule::Winding, xform, None);

        let mut border = Paint::default();
        border.set_color(Color::from_rgba8(34, 211, 238, 190));
        pixmap.stroke_path(
            &path,
            &border,
            &Stroke {
                width: 1.2,
                ..Stroke::default()
            },
            xform,
            None,
        );
    }

    draw_text_aa(
        pixmap,
        text,
        bx + 10.0,
        by + 6.0,
        12.0,
        false,
        true,
        (241, 245, 249, 255),
        scale,
    );

    dirty.push(Rect::new(
        bx.floor() as i64 - 2,
        by.floor() as i64 - 2,
        badge_w.ceil() as u32 + 4,
        badge_h.ceil() as u32 + 4,
    ));
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn text_attrs(mono: bool, bold: bool) -> Attrs<'static> {
    let family = if mono {
        Family::Monospace
    } else {
        Family::SansSerif
    };
    let weight = if bold {
        Weight::SEMIBOLD
    } else {
        Weight::NORMAL
    };
    Attrs::new().family(family).weight(weight)
}

fn measure_text_width(text: &str, font_size: f32, mono: bool, bold: bool) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let Ok(mut engine) = text_engine().lock() else {
        return (text.chars().count() as f32) * font_size * 0.6;
    };
    let metrics = Metrics::new(font_size, font_size * 1.25);
    let mut buffer = Buffer::new(&mut engine.font_system, metrics);
    buffer.set_wrap(Wrap::None);
    buffer.set_text(text, &text_attrs(mono, bold), Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut engine.font_system, false);
    let mut max_w = 0.0f32;
    for run in buffer.layout_runs() {
        max_w = max_w.max(run.line_w);
    }
    if max_w > 0.5 {
        max_w
    } else {
        (text.chars().count() as f32) * font_size * 0.58
    }
}

fn truncate_to_width(text: &str, font_size: f32, mono: bool, max_width: f32) -> String {
    if measure_text_width(text, font_size, mono, false) <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "…";
        if measure_text_width(&cand, font_size, mono, false) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        "…".to_owned()
    } else {
        chars[..lo].iter().collect::<String>() + "…"
    }
}

/// Rasterizes anti-aliased text via `cosmic-text` directly into `pixmap` at HiDPI `scale`.
#[allow(clippy::too_many_arguments)]
fn draw_text_aa(
    pixmap: &mut Pixmap,
    text: &str,
    logical_x: f32,
    logical_y: f32,
    font_size: f32,
    mono: bool,
    bold: bool,
    rgba: (u8, u8, u8, u8),
    scale: f32,
) {
    if text.is_empty() {
        return;
    }
    let Ok(mut engine) = text_engine().lock() else {
        return;
    };
    let phys_size = font_size * scale;
    let metrics = Metrics::new(phys_size, phys_size * 1.25);
    let mut buffer = Buffer::new(&mut engine.font_system, metrics);
    buffer.set_wrap(Wrap::None);
    buffer.set_text(text, &text_attrs(mono, bold), Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut engine.font_system, false);

    let ox = (logical_x * scale).round() as i32;
    let oy = (logical_y * scale).round() as i32;
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();
    let color = TextColor::rgba(rgba.0, rgba.1, rgba.2, rgba.3);

    let TextEngine {
        font_system,
        swash_cache,
    } = &mut *engine;

    buffer.draw(font_system, swash_cache, color, |gx, gy, w, h, c| {
        if c.a() == 0 || w == 0 || h == 0 {
            return;
        }
        let sa = f32::from(c.a()) / 255.0;
        let sr = f32::from(c.r()) * sa;
        let sg = f32::from(c.g()) * sa;
        let sb = f32::from(c.b()) * sa;
        let inv_sa = 1.0 - sa;

        for dy in 0..(h as i32) {
            let py = oy + gy + dy;
            if py < 0 || py >= ph {
                continue;
            }
            for dx in 0..(w as i32) {
                let px = ox + gx + dx;
                if px < 0 || px >= pw {
                    continue;
                }
                let idx = ((py as usize) * (pw as usize) + (px as usize)) * 4;
                // Source-over premultiplied RGBA compositing
                let dr = f32::from(data[idx]);
                let dg = f32::from(data[idx + 1]);
                let db = f32::from(data[idx + 2]);
                let da = f32::from(data[idx + 3]);

                data[idx] = (sr + dr * inv_sa).clamp(0.0, 255.0) as u8;
                data[idx + 1] = (sg + dg * inv_sa).clamp(0.0, 255.0) as u8;
                data[idx + 2] = (sb + db * inv_sa).clamp(0.0, 255.0) as u8;
                data[idx + 3] = (sa * 255.0 + da * inv_sa).clamp(0.0, 255.0) as u8;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_cursor_box_arrow_circle_callout_and_caption() {
        let scene = OverlayScene {
            cursor: Some((100.0, 120.0)),
            ripples: vec![Ripple {
                x: 100.0,
                y: 120.0,
                radius: 22.0,
                alpha: 0.7,
            }],
            boxes: vec![HighlightBox {
                x: 200.0,
                y: 80.0,
                w: 140.0,
                h: 48.0,
                label: Some("Save".into()),
            }],
            arrows: vec![ArrowAnnotation {
                from_x: 50.0,
                from_y: 50.0,
                to_x: 200.0,
                to_y: 100.0,
                label: Some("Click here".into()),
            }],
            circles: vec![CircleAnnotation {
                x: 420.0,
                y: 220.0,
                radius: 28.0,
                label: Some("Crop".into()),
            }],
            callouts: vec![CalloutAnnotation {
                x: 320.0,
                y: 300.0,
                text: "Use this tool".into(),
            }],
            caption: Some("Opening browser to search docs".into()),
            status: OverlayStatus::Thinking,
            top_margin: Some(44.0),
        };
        let (buf, dirty) = render_bgra(&scene, 640, 480);
        assert_eq!(buf.len(), 640 * 480 * 4);
        assert!(dirty.len() >= 6);
        assert!(buf.iter().any(|&b| b != 0));
    }

    #[test]
    fn hidpi_status_pill_clears_top_margin_and_hides_when_idle() {
        let idle = OverlayScene::default();
        let (empty_buf, empty_dirty) = render_bgra_scaled(&idle, 640, 200, 2.0, 44.0);
        assert_eq!(empty_buf.len(), 1280 * 400 * 4);
        assert!(empty_dirty.is_empty());
        assert!(empty_buf.iter().all(|&b| b == 0));

        let active = OverlayScene {
            status: OverlayStatus::Paused,
            caption: Some("Physical input detected".into()),
            top_margin: Some(44.0),
            ..OverlayScene::default()
        };
        let (buf, dirty) = render_bgra_scaled(&active, 800, 200, 2.0, 44.0);
        assert_eq!(buf.len(), 1600 * 400 * 4);
        assert_eq!(dirty.len(), 1);
        // Pill starts at y = 44 (above y = 30 must remain completely transparent)
        let top_band_end = (24 * 2) * 1600 * 4;
        assert!(buf[..top_band_end].iter().all(|&b| b == 0));
        assert!(buf[top_band_end..].iter().any(|&b| b != 0));
    }
}
