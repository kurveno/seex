//! Polygon helpers for custom-shaped pads.
//!
//! Allegro has no polygon pad figure: a custom pad becomes a padstack whose
//! copper, mask and paste pads are *shape symbols* (`.ssm`). The pin sits at the
//! symbol origin, which must lie on the copper (routing connects there), so the
//! origin is moved to a point well inside the outline.

/// The outline without repeated points (also not the first point repeated at the end).
pub fn clean(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    const EPS: f64 = 1e-6;
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for &p in points {
        if out
            .last()
            .is_none_or(|q| (p.0 - q.0).abs() > EPS || (p.1 - q.1).abs() > EPS)
        {
            out.push(p);
        }
    }
    while out.len() > 1 {
        let (first, last) = (out[0], out[out.len() - 1]);
        if (first.0 - last.0).abs() <= EPS && (first.1 - last.1).abs() <= EPS {
            out.pop();
        } else {
            break;
        }
    }
    out
}

/// Twice the signed area: positive for a counter-clockwise outline (Y up).
fn signed_area2(points: &[(f64, f64)]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum()
}

/// Even-odd point-in-polygon test.
pub fn contains(points: &[(f64, f64)], p: (f64, f64)) -> bool {
    let n = points.len();
    let mut inside = false;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (points[i], points[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Distance from `p` to the nearest edge of the outline.
pub fn edge_distance(points: &[(f64, f64)], p: (f64, f64)) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 {
                (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
            ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// A point well inside the outline (approximately the centre of its largest
/// inscribed circle) and its distance to the outline. Grid search, refined twice.
/// Where the copper is equally wide over a stretch (an arc), the point nearest
/// the middle of the pad wins, so symmetric pads get symmetric pins.
pub fn interior_point(points: &[(f64, f64)]) -> Option<((f64, f64), f64)> {
    let points = clean(points);
    if points.len() < 3 {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y) in &points {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    const STEPS: usize = 40;
    let middle = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let mut best: Option<((f64, f64), f64)> = None;
    let (mut cx, mut cy) = middle;
    let (mut hw, mut hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
    for _ in 0..3 {
        for i in 0..=STEPS {
            for j in 0..=STEPS {
                let p = (
                    cx - hw + 2.0 * hw * i as f64 / STEPS as f64,
                    cy - hh + 2.0 * hh * j as f64 / STEPS as f64,
                );
                if !contains(&points, p) {
                    continue;
                }
                let d = edge_distance(&points, p);
                if best.is_none_or(|(_, bd)| d > bd) {
                    best = Some((p, d));
                }
            }
        }
        let ((bx, by), _) = best?;
        (cx, cy) = (bx, by);
        hw *= 4.0 / STEPS as f64;
        hh *= 4.0 / STEPS as f64;
    }
    // Of the points nearly as deep inside (97 %), the one nearest the middle.
    let (_, deepest) = best?;
    let from_middle = |p: (f64, f64)| (p.0 - middle.0).hypot(p.1 - middle.1);
    const FINE: usize = 120;
    for i in 0..=FINE {
        for j in 0..=FINE {
            let p = (
                x0 + (x1 - x0) * i as f64 / FINE as f64,
                y0 + (y1 - y0) * j as f64 / FINE as f64,
            );
            if !contains(&points, p) {
                continue;
            }
            let d = edge_distance(&points, p);
            if d >= 0.97 * deepest && best.is_none_or(|(bp, _)| from_middle(p) < from_middle(bp)) {
                best = Some((p, d));
            }
        }
    }
    best
}

/// The outline grown by `by` mm on every side (shrunk for a negative value).
/// Mitred corners, bevelled where a mitre would reach past four times `by`.
pub fn offset(points: &[(f64, f64)], by: f64) -> Vec<(f64, f64)> {
    let points = clean(points);
    let n = points.len();
    if n < 3 || by == 0.0 {
        return points;
    }
    // Outward normal of edge i (points[i] -> points[i + 1]).
    let ccw = signed_area2(&points) > 0.0;
    let normal = |i: usize| {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-12);
        if ccw {
            (dy / len, -dx / len)
        } else {
            (-dy / len, dx / len)
        }
    };
    let mut out = Vec::with_capacity(n + 4);
    for i in 0..n {
        let n0 = normal((i + n - 1) % n);
        let n1 = normal(i);
        let p = points[i];
        let dot = n0.0 * n1.0 + n0.1 * n1.1;
        let limit = 4.0 * by.abs();
        let scale = by / (1.0 + dot).max(1e-9);
        let (mx, my) = ((n0.0 + n1.0) * scale, (n0.1 + n1.1) * scale);
        if (mx * mx + my * my).sqrt() <= limit {
            out.push((p.0 + mx, p.1 + my));
        } else {
            out.push((p.0 + n0.0 * by, p.1 + n0.1 * by));
            out.push((p.0 + n1.0 * by, p.1 + n1.1 * by));
        }
    }
    out
}

/// Size (width, height) of a symmetric box around the origin that holds the
/// outline: Allegro wants a shape pad's figure size to cover the symbol.
pub fn symmetric_extent(points: &[(f64, f64)]) -> (f64, f64) {
    let mx = points.iter().map(|p| p.0.abs()).fold(0.0, f64::max);
    let my = points.iter().map(|p| p.1.abs()).fold(0.0, f64::max);
    (2.0 * mx + 0.01, 2.0 * my + 0.01)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arc_pad() -> Vec<(f64, f64)> {
        // Quarter ring 1.155..1.654 mm with x, y >= 0.1 (a 4013 mic ground pad).
        let mut pts = Vec::new();
        for i in 0..=40 {
            let a = (3.46 + (86.54 - 3.46) * i as f64 / 40.0).to_radians();
            pts.push((1.654 * a.cos(), 1.654 * a.sin()));
        }
        for i in 0..=40 {
            let a = (85.03 - (85.03 - 4.97) * i as f64 / 40.0).to_radians();
            pts.push((1.155 * a.cos(), 1.155 * a.sin()));
        }
        pts.push(pts[0]);
        pts
    }

    #[test]
    fn clean_drops_repeats_and_closing_point() {
        let pts = [(0.0, 0.0), (0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.0)];
        assert_eq!(clean(&pts), vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]);
    }

    #[test]
    fn interior_point_of_an_arc_is_on_the_copper() {
        let pts = arc_pad();
        let ((x, y), d) = interior_point(&pts).unwrap();
        let r = (x * x + y * y).sqrt();
        // The bounding-box centre (0.88, 0.88) lies inside the ring's hole;
        // the interior point must be on the arc, about mid radius.
        assert!(contains(&clean(&pts), (x, y)));
        assert!((r - 1.4045).abs() < 0.03, "r = {r}");
        assert!(d > 0.22 && d < 0.26, "clearance {d}");
        // A symmetric arc gets its pin on the axis of symmetry (45 degrees).
        assert!(
            (y.atan2(x).to_degrees() - 45.0).abs() < 2.0,
            "at ({x}, {y})"
        );
    }

    #[test]
    fn offset_grows_a_square_evenly() {
        let sq = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let grown = offset(&sq, 0.05);
        assert_eq!(grown.len(), 4);
        assert!((grown[0].0 + 0.05).abs() < 1e-9 && (grown[0].1 + 0.05).abs() < 1e-9);
        assert!((grown[2].0 - 1.05).abs() < 1e-9 && (grown[2].1 - 1.05).abs() < 1e-9);
        // Same result for a clockwise outline.
        let cw: Vec<_> = sq.iter().rev().copied().collect();
        let grown_cw = offset(&cw, 0.05);
        assert!(
            grown_cw
                .iter()
                .any(|p| (p.0 - 1.05).abs() < 1e-9 && (p.1 - 1.05).abs() < 1e-9)
        );
    }

    #[test]
    fn offset_arc_keeps_the_ring_shape() {
        let pts = arc_pad();
        let grown = offset(&pts, 0.05);
        for &(x, y) in &grown {
            let r = (x * x + y * y).sqrt();
            assert!(r > 1.104 && r < 1.706, "r = {r}");
        }
    }

    #[test]
    fn extent_is_symmetric() {
        let (w, h) = symmetric_extent(&[(-0.2, 0.1), (0.6, -0.3)]);
        assert!((w - 1.21).abs() < 1e-9 && (h - 0.61).abs() < 1e-9);
    }
}
