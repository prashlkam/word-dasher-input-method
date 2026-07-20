//! Painting the zooming canvas: candidate boxes, labels and the crosshair.

use std::ops::Range;

use dasher_core::{Candidate, CandidateKind, DynamicsParams, View};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke};

use crate::input::PointerState;

pub struct CanvasOutput {
    /// Steering position as canvas fractions, if the pointer is active.
    pub pointer: Option<(f64, f64)>,
    /// Index of a candidate the user clicked this frame.
    pub clicked: Option<usize>,
}

/// Screen rectangles for the currently visible candidates.
fn boxes(ranges: &[Range<f64>], view: &View, rect: Rect) -> Vec<(usize, Rect)> {
    let mut out = Vec::new();
    for (i, r) in ranges.iter().enumerate() {
        let top = view.to_screen(r.start);
        let bottom = view.to_screen(r.end);
        if bottom <= 0.0 || top >= 1.0 {
            continue; // fully outside the view
        }
        let y0 = rect.top() + (top.max(0.0) as f32) * rect.height();
        let y1 = rect.top() + (bottom.min(1.0) as f32) * rect.height();
        // Dasher look: boxes anchor to the right edge and extend further left
        // the larger (= more probable, more zoomed-in) they are.
        let frac = ((bottom - top).min(1.0)) as f32;
        let width = rect.width() * (0.30 + 0.62 * frac);
        let x0 = rect.right() - width;
        out.push((
            i,
            Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(rect.right(), y1)),
        ));
    }
    out
}

fn color_for(c: &Candidate, idx: usize) -> Color32 {
    let hsv = |h: f32, s: f32, v: f32| Color32::from(egui::ecolor::Hsva::new(h, s, v, 1.0));
    match &c.kind {
        // Letters: a stable rainbow across the alphabet, alternating value so
        // neighbours stay distinguishable.
        CandidateKind::Letter(ch) => {
            let i = (*ch as u32).saturating_sub('a' as u32) as f32;
            let v = if idx.is_multiple_of(2) { 0.42 } else { 0.32 };
            hsv(0.55 + 0.35 * (i / 26.0), 0.45, v)
        }
        // Words: green when unused, shifting toward warm orange as the usage
        // count grows — heavily used words visibly "glow".
        CandidateKind::Word(_) => {
            let heat = (c.usage.min(10) as f32) / 10.0;
            hsv(0.33 - 0.24 * heat, 0.55 + 0.25 * heat, 0.34 + 0.18 * heat)
        }
        CandidateKind::Punct(_) => hsv(0.5, 0.5, 0.35),
        CandidateKind::AcceptPrefix => hsv(0.78, 0.5, 0.4),
        CandidateKind::More => Color32::from_gray(70),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut egui::Ui,
    candidates: &[Candidate],
    ranges: &[Range<f64>],
    view: &View,
    params: &DynamicsParams,
    pointer: &mut PointerState,
    paused: bool,
    dt: f32,
) -> CanvasOutput {
    let size = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 0.0, Color32::from_gray(18));

    let screen_boxes = boxes(ranges, view, rect);
    for (i, b) in &screen_boxes {
        let c = &candidates[*i];
        // 1px vertical gap between boxes keeps the column readable.
        let body = Rect::from_min_max(
            Pos2::new(b.left(), b.top() + 0.5),
            Pos2::new(b.right(), (b.bottom() - 0.5).max(b.top() + 0.5)),
        );
        painter.rect_filled(body, 3.0, color_for(c, *i));

        let h = body.height();
        if h >= 7.0 {
            let font = FontId::proportional(h.clamp(9.0, 26.0).min(h * 0.8));
            let mut label = c.label();
            if let CandidateKind::Word(_) = c.kind {
                if c.usage > 0 {
                    label = format!("{label}  ×{}", c.usage);
                }
            }
            painter.text(
                Pos2::new(body.left() + 8.0, body.center().y),
                Align2::LEFT_CENTER,
                label,
                font,
                Color32::from_gray(235),
            );
        }
    }

    // Crosshair: the zoom origin. Boxes crossing this line are being entered.
    let cx = rect.left() + rect.width() * params.crosshair_x as f32;
    let cy = rect.center().y;
    let stroke = Stroke::new(1.5_f32, Color32::from_gray(160));
    painter.line_segment(
        [Pos2::new(cx, rect.top()), Pos2::new(cx, rect.bottom())],
        stroke,
    );
    painter.line_segment([Pos2::new(cx - 14.0, cy), Pos2::new(cx + 14.0, cy)], stroke);

    let ptr = pointer.resolve(ui, rect, dt);

    // Keyboard steering: show the virtual pointer.
    if pointer.keyboard_active() {
        let v = pointer.virt();
        let p = Pos2::new(
            rect.left() + v.x * rect.width(),
            rect.top() + v.y * rect.height(),
        );
        painter.circle_filled(p, 6.0, Color32::from_rgb(255, 200, 60));
    }

    if paused {
        painter.text(
            rect.center_top() + egui::vec2(0.0, 24.0),
            Align2::CENTER_CENTER,
            "paused — press Space or move & steer with the mouse",
            FontId::proportional(16.0),
            Color32::from_gray(140),
        );
    }

    // Click-to-select: find the box under the click.
    let clicked = if response.clicked() {
        response.interact_pointer_pos().and_then(|p| {
            screen_boxes
                .iter()
                .find(|(_, b)| b.contains(p))
                .map(|(i, _)| *i)
        })
    } else {
        None
    };

    CanvasOutput {
        pointer: ptr,
        clicked,
    }
}
