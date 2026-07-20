//! Zooming dynamics: the continuous steer-to-zoom loop that makes Dasher
//! Dasher. Pure math over the model interval — no GUI types.
//!
//! Model space for the current stage is `[0, 1]`; the visible world is the
//! sub-interval `View`. Screen y maps linearly onto the view; pointer x
//! controls zoom rate (right of the crosshair zooms in, left zooms out).

use std::ops::Range;

#[derive(Debug, Clone)]
pub struct DynamicsParams {
    /// Base zoom rate in log-units per second at full deflection.
    pub base_rate: f64,
    /// User speed multiplier (the UI slider).
    pub speed: f64,
    /// Horizontal crosshair position as a fraction of canvas width (0..1).
    pub crosshair_x: f64,
    /// No-motion band around the crosshair, as a fraction of canvas width.
    pub dead_zone: f64,
    /// A view smaller than this fraction of a box no longer needs to shrink
    /// further to commit (prevents runaway zoom into empty space).
    pub commit_view_max: f64,
}

impl Default for DynamicsParams {
    fn default() -> Self {
        Self {
            base_rate: 2.6,
            speed: 1.0,
            crosshair_x: 0.15,
            dead_zone: 0.04,
            commit_view_max: 0.85,
        }
    }
}

/// The visible sub-interval of the current stage's `[0, 1]` model space.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub low: f64,
    pub high: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            low: 0.0,
            high: 1.0,
        }
    }
}

impl View {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn size(&self) -> f64 {
        self.high - self.low
    }

    /// Map a model coordinate to a screen fraction (0 = top, 1 = bottom).
    pub fn to_screen(&self, t: f64) -> f64 {
        (t - self.low) / self.size()
    }

    /// Map a screen fraction back to a model coordinate.
    pub fn to_model(&self, frac: f64) -> f64 {
        self.low + frac * self.size()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StepOutcome {
    /// Nothing decisive happened this frame.
    None,
    /// The view zoomed fully inside candidate `i`: commit it. The caller
    /// applies the commit and resets the view for the next stage.
    Commit(usize),
    /// The view zoomed out past the whole stage: the caller should undo the
    /// last transition (rate-limited).
    ZoomedOutRoot,
}

/// Advance the view by one frame.
///
/// `px`, `py` are the pointer position as canvas fractions (x: 0 = left,
/// 1 = right; y: 0 = top, 1 = bottom); `ranges` is the current stage layout.
pub fn step(
    view: &mut View,
    ranges: &[Range<f64>],
    px: f64,
    py: f64,
    dt: f64,
    p: &DynamicsParams,
) -> StepOutcome {
    let px = px.clamp(0.0, 1.0);
    let py = py.clamp(0.0, 1.0);
    let dt = dt.clamp(0.0, 0.1); // guard against huge frame gaps

    // Signed deflection from the crosshair, with a dead zone, normalised to
    // [-1, 1], then signed-squared for a gentle centre and fast edges.
    let raw = px - p.crosshair_x;
    let deflection = if raw.abs() <= p.dead_zone {
        0.0
    } else if raw > 0.0 {
        (raw - p.dead_zone) / (1.0 - p.crosshair_x - p.dead_zone).max(1e-6)
    } else {
        (raw + p.dead_zone) / (p.crosshair_x - p.dead_zone).max(1e-6)
    };
    let drive = deflection * deflection.abs(); // signed square
    let rate = p.base_rate * p.speed * drive;

    if rate != 0.0 {
        // Zoom about the model point under the pointer so it stays put on
        // screen, which is what makes steering feel like flying toward text.
        let target = view.to_model(py);
        let new_size = (view.size() * (-rate * dt).exp()).min(1.0);
        view.low = target - py * new_size;
        view.high = view.low + new_size;

        // Keep the view inside [0, 1] (matters while zooming out).
        if view.low < 0.0 {
            view.high -= view.low;
            view.low = 0.0;
        }
        if view.high > 1.0 {
            view.low -= view.high - 1.0;
            view.high = 1.0;
            view.low = view.low.max(0.0);
        }
    }

    if rate < 0.0 && view.size() >= 1.0 - 1e-9 {
        return StepOutcome::ZoomedOutRoot;
    }

    // Commit when the whole view sits inside one candidate's interval.
    if view.size() <= p.commit_view_max {
        for (i, r) in ranges.iter().enumerate() {
            if view.low >= r.start - 1e-9 && view.high <= r.end + 1e-9 {
                return StepOutcome::Commit(i);
            }
        }
    }
    StepOutcome::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::layout;

    const DT: f64 = 1.0 / 60.0;

    /// Steer with the pointer held at (px, py) until an outcome or timeout.
    fn steer(
        view: &mut View,
        ranges: &[Range<f64>],
        px: f64,
        py: f64,
        max_secs: f64,
        p: &DynamicsParams,
    ) -> StepOutcome {
        let steps = (max_secs / DT) as usize;
        for _ in 0..steps {
            match step(view, ranges, px, py, DT, p) {
                StepOutcome::None => continue,
                other => return other,
            }
        }
        StepOutcome::None
    }

    #[test]
    fn steering_into_a_box_commits_it() {
        let p = DynamicsParams::default();
        let ranges = layout(&[1.0, 2.0, 1.0], 0.0); // middle box: [0.25, 0.75)
        let mut view = View::new();
        // Aim at the centre of the middle box, pointer far right (fast zoom).
        let outcome = steer(&mut view, &ranges, 1.0, 0.5, 10.0, &p);
        assert_eq!(outcome, StepOutcome::Commit(1));
    }

    #[test]
    fn steering_top_and_bottom_commit_edge_boxes() {
        let p = DynamicsParams::default();
        let ranges = layout(&[1.0, 1.0, 1.0, 1.0], 0.0);
        let mut view = View::new();
        assert_eq!(
            steer(&mut view, &ranges, 1.0, 0.05, 10.0, &p),
            StepOutcome::Commit(0)
        );
        view.reset();
        assert_eq!(
            steer(&mut view, &ranges, 1.0, 0.95, 10.0, &p),
            StepOutcome::Commit(3)
        );
    }

    #[test]
    fn tiny_clamped_boxes_are_reachable_by_zooming() {
        let p = DynamicsParams::default();
        // One giant and one clamped-tiny box, like an unmatched refinement letter.
        let ranges = layout(&[1000.0, 1.0], 0.004);
        let mut view = View::new();
        let tiny_centre = (ranges[1].start + ranges[1].end) / 2.0;
        // Keep the pointer on the tiny box's (moving) screen position.
        for _ in 0..(30.0 / DT) as usize {
            let py = view.to_screen(tiny_centre).clamp(0.0, 1.0);
            match step(&mut view, &ranges, 1.0, py, DT, &p) {
                StepOutcome::Commit(i) => {
                    assert_eq!(i, 1);
                    return;
                }
                StepOutcome::ZoomedOutRoot => panic!("zoomed out instead"),
                StepOutcome::None => {}
            }
        }
        panic!("never committed the tiny box");
    }

    #[test]
    fn pointer_left_of_crosshair_zooms_out_to_root() {
        let p = DynamicsParams::default();
        let ranges = layout(&[1.0, 1.0], 0.0);
        // Straddle the box boundary so no commit is pending, then back out.
        let mut view = View {
            low: 0.3,
            high: 0.7,
        };
        let outcome = steer(&mut view, &ranges, 0.0, 0.5, 10.0, &p);
        assert_eq!(outcome, StepOutcome::ZoomedOutRoot);
        assert!((view.size() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn dead_zone_freezes_the_world() {
        let p = DynamicsParams::default();
        let ranges = layout(&[1.0, 1.0], 0.0);
        let mut view = View {
            low: 0.2,
            high: 0.6,
        };
        let before = view.clone();
        for _ in 0..600 {
            assert_eq!(
                step(&mut view, &ranges, p.crosshair_x, 0.9, DT, &p),
                StepOutcome::None
            );
        }
        assert_eq!(view, before);
    }

    #[test]
    fn no_instant_commit_when_stage_has_one_box() {
        let p = DynamicsParams::default();
        let ranges = layout(&[1.0], 0.0); // single full-width candidate
        let mut view = View::new();
        // Pointer at the crosshair: nothing moves, and the full-size view must
        // not auto-commit the [0,1) box.
        assert_eq!(
            step(&mut view, &ranges, p.crosshair_x, 0.5, DT, &p),
            StepOutcome::None
        );
    }

    #[test]
    fn frame_rate_independence() {
        let p = DynamicsParams::default();
        let ranges = layout(&[1.0, 2.0, 1.0], 0.0);
        // Same trajectory at 60fps and 240fps should commit the same box.
        let mut v60 = View::new();
        let out60 = steer(&mut v60, &ranges, 1.0, 0.5, 10.0, &p);
        let mut v240 = View::new();
        let mut out240 = StepOutcome::None;
        for _ in 0..(10.0 / (DT / 4.0)) as usize {
            match step(&mut v240, &ranges, 1.0, 0.5, DT / 4.0, &p) {
                StepOutcome::None => continue,
                other => {
                    out240 = other;
                    break;
                }
            }
        }
        assert_eq!(out60, out240);
    }
}
