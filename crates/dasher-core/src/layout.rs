//! Interval allocation: split the model space [0, 1) among candidates
//! proportionally to weight, with a minimum-size clamp so every candidate
//! stays steerable.

use std::ops::Range;

/// Split `[0, 1)` into contiguous ranges proportional to `weights`, in order.
/// Every range is at least `min_frac` of the whole (after renormalisation),
/// so low-ranked candidates remain hittable by zooming.
pub fn layout(weights: &[f64], min_frac: f64) -> Vec<Range<f64>> {
    if weights.is_empty() {
        return Vec::new();
    }
    let sum: f64 = weights.iter().map(|w| w.max(0.0)).sum();
    let n = weights.len() as f64;
    // Degenerate all-zero weights: split evenly.
    let fracs: Vec<f64> = if sum <= 0.0 {
        vec![1.0 / n; weights.len()]
    } else {
        weights.iter().map(|w| w.max(0.0) / sum).collect()
    };
    // Clamp to the minimum, then renormalise. min_frac is capped so that the
    // clamped total can never exceed 1.
    let min_frac = min_frac.clamp(0.0, 1.0 / n);
    let clamped: Vec<f64> = fracs.iter().map(|f| f.max(min_frac)).collect();
    let total: f64 = clamped.iter().sum();

    let mut out = Vec::with_capacity(weights.len());
    let mut low = 0.0;
    for c in &clamped {
        let high = low + c / total;
        out.push(low..high);
        low = high;
    }
    // Guard against float drift on the last edge.
    if let Some(last) = out.last_mut() {
        last.end = 1.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn proportional_split() {
        let r = layout(&[1.0, 3.0], 0.0);
        assert_close(r[0].start, 0.0);
        assert_close(r[0].end, 0.25);
        assert_close(r[1].end, 1.0);
    }

    #[test]
    fn contiguous_and_covering() {
        let r = layout(&[5.0, 1.0, 2.0, 0.1], 0.02);
        assert_close(r[0].start, 0.0);
        for pair in r.windows(2) {
            assert_close(pair[0].end, pair[1].start);
        }
        assert_close(r.last().unwrap().end, 1.0);
    }

    #[test]
    fn min_clamp_applies() {
        let r = layout(&[1000.0, 1.0], 0.1);
        assert!(r[1].end - r[1].start >= 0.09, "tiny box got clamped up");
    }

    #[test]
    fn zero_weights_split_evenly() {
        let r = layout(&[0.0, 0.0, 0.0, 0.0], 0.01);
        for range in &r {
            assert_close(range.end - range.start, 0.25);
        }
    }

    #[test]
    fn empty_and_single() {
        assert!(layout(&[], 0.1).is_empty());
        let r = layout(&[7.0], 0.1);
        assert_close(r[0].start, 0.0);
        assert_close(r[0].end, 1.0);
    }

    #[test]
    fn excessive_min_frac_is_capped() {
        // 10 items with min 0.5 would demand 5.0 total; cap keeps it sane.
        let r = layout(&[1.0; 10], 0.5);
        assert_close(r.last().unwrap().end, 1.0);
        for range in &r {
            assert_close(range.end - range.start, 0.1);
        }
    }
}
