//! Placing EasyEDA STEP models on Allegro footprints.
//!
//! EasyEDA keeps a model in its own coordinates and records where it sits on the
//! footprint: the model's centre (`c_origin`), its height above the board (`z`) and a
//! rotation (`c_rotation`). EasyEDA centres the model's outline on `c_origin` and
//! rests its bottom on the board, so the Allegro mapping is: rotate by `c_rotation`,
//! then shift the rotated centre onto `c_origin` and the bottom onto `z`.
//!
//! The outline is the model's real extent: round bodies (capacitors, buzzers, LED
//! domes, coax connectors) are bounded by circles and surfaces whose extremes are
//! not vertices, so the outline comes from the tessellated surfaces, not from the
//! vertex list. It is taken after the rotation, tilted models included.

use crate::easyeda::ModelPlacement;

/// EasyEDA canvas unit (10 mil) in millimetres.
const PX_MM: f64 = 0.254;

/// Rotation (degrees) and offset (mm) for Allegro's STEP mapping.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StepTransform {
    pub rotation: [f64; 3],
    pub offset: [f64; 3],
}

impl StepTransform {
    pub fn is_identity(&self) -> bool {
        self.rotation
            .iter()
            .chain(self.offset.iter())
            .all(|v| v.abs() < 1e-9)
    }
}

/// Points that bound a STEP model, in the file's units (mm for EasyEDA models):
/// its tessellated surfaces, or its vertices when it cannot be tessellated.
pub fn model_points(data: &[u8]) -> Option<Vec<[f64; 3]>> {
    if let Some(mesh) = crate::cadence::step_mesh::tessellate(data) {
        if !mesh.positions.is_empty() {
            return Some(
                mesh.positions
                    .iter()
                    .map(|p| [p[0] as f64, p[1] as f64, p[2] as f64])
                    .collect(),
            );
        }
    }
    let (min, max) = vertex_bounds(data)?;
    Some(
        (0..8)
            .map(|i| {
                [
                    if i & 1 == 0 { min[0] } else { max[0] },
                    if i & 2 == 0 { min[1] } else { max[1] },
                    if i & 4 == 0 { min[2] } else { max[2] },
                ]
            })
            .collect(),
    )
}

/// Bounding box (min, max) of a STEP model's real extent ([`model_points`]).
pub fn step_bounds(data: &[u8]) -> Option<([f64; 3], [f64; 3])> {
    bounds_of(&model_points(data)?, [0.0; 3])
}

/// `point` turned by `rotation` (degrees about x, then y, then z), the way
/// Allegro and the preview apply a STEP mapping.
pub fn rotate(point: [f64; 3], rotation: [f64; 3]) -> [f64; 3] {
    let [rx, ry, rz] = rotation.map(f64::to_radians);
    let [x, y, z] = point;
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();
    let (y, z) = (y * cx - z * sx, y * sx + z * cx);
    let (x, z) = (x * cy + z * sy, -x * sy + z * cy);
    let (x, y) = (x * cz - y * sz, x * sz + y * cz);
    [x, y, z]
}

/// Bounding box of `points` turned by `rotation`.
pub fn bounds_of(points: &[[f64; 3]], rotation: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    if points.is_empty() {
        return None;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for &point in points {
        let point = rotate(point, rotation);
        for axis in 0..3 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    Some((min, max))
}

/// Bounding box of a STEP model's vertices. Falls back to all points when the
/// file has no vertex list.
fn vertex_bounds(data: &[u8]) -> Option<([f64; 3], [f64; 3])> {
    let text = String::from_utf8_lossy(data);
    let mut points: std::collections::HashMap<&str, [f64; 3]> = std::collections::HashMap::new();
    let mut vertices: Vec<&str> = Vec::new();
    for statement in text.split(';') {
        let statement = statement.trim();
        let Some(rest) = statement.strip_prefix('#') else {
            continue;
        };
        let Some((id, body)) = rest.split_once('=') else {
            continue;
        };
        let id = id.trim();
        let body = body.trim();
        if let Some(args) = body.strip_prefix("CARTESIAN_POINT") {
            if let Some(point) = parse_point(args) {
                points.insert(id, point);
            }
        } else if let Some(args) = body.strip_prefix("VERTEX_POINT") {
            if let Some(reference) = args.rsplit('#').next() {
                let reference = reference.trim_end_matches(|c: char| c == ')' || c.is_whitespace());
                vertices.push(reference);
            }
        }
    }
    let selected: Vec<[f64; 3]> = if vertices.is_empty() {
        points.values().copied().collect()
    } else {
        vertices
            .iter()
            .filter_map(|id| points.get(id).copied())
            .collect()
    };
    if selected.is_empty() {
        return None;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for point in selected {
        for axis in 0..3 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    Some((min, max))
}

fn parse_point(args: &str) -> Option<[f64; 3]> {
    let start = args.rfind('(')?;
    let end = args[start..].find(')')? + start;
    let values: Vec<f64> = args[start + 1..end]
        .split(',')
        .filter_map(|value| value.trim().parse::<f64>().ok())
        .collect();
    match values.as_slice() {
        [x, y, z] => Some([*x, *y, *z]),
        [x, y] => Some([*x, *y, 0.0]),
        _ => None,
    }
}

/// Allegro STEP mapping for an EasyEDA model on the footprint whose origin is
/// `package_origin` (EasyEDA canvas units). `points` bound the model
/// ([`model_points`]).
pub fn allegro_transform(
    placement: Option<&ModelPlacement>,
    package_origin: (f64, f64),
    points: Option<&[[f64; 3]]>,
) -> StepTransform {
    let (target_x, target_y, bottom, rotation) = match placement {
        Some(p) => (
            (p.origin_x - package_origin.0) * PX_MM,
            // EasyEDA's y axis points down, Allegro's up.
            -(p.origin_y - package_origin.1) * PX_MM,
            p.z * PX_MM,
            p.rotation.map(normalize_degrees),
        ),
        None => (0.0, 0.0, 0.0, [0.0; 3]),
    };
    // The turned model's outline: its centre goes onto c_origin, its bottom onto z.
    let offset = match points.and_then(|points| bounds_of(points, rotation)) {
        Some((min, max)) => {
            let (cx, cy) = ((min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0);
            [target_x - cx, target_y - cy, bottom - min[2]]
        }
        None => [target_x, target_y, bottom],
    };
    StepTransform {
        rotation,
        offset: offset.map(|v| round4(v) + 0.0),
    }
}

/// Where EasyEDA puts the model centre on the footprint (mm, Allegro axes).
pub fn model_centre_mm(placement: &ModelPlacement, package_origin: (f64, f64)) -> (f64, f64) {
    (
        (placement.origin_x - package_origin.0) * PX_MM,
        -(placement.origin_y - package_origin.1) * PX_MM,
    )
}

fn normalize_degrees(angle: f64) -> f64 {
    let a = angle.rem_euclid(360.0);
    if (a - 360.0).abs() < 1e-9 {
        0.0
    } else {
        round4(a)
    }
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: &str = "ISO-10303-21;\nDATA;\n#1=CARTESIAN_POINT('',(-1.01,-0.41,-0.71));\n#2=CARTESIAN_POINT('',(0.59,0.39,0.));\n#3=CARTESIAN_POINT('Axis',(50.,50.,50.));\n#4=VERTEX_POINT('',#1);\n#5=VERTEX_POINT('',#2);\nENDSEC;\n";

    fn corners(min: [f64; 3], max: [f64; 3]) -> Vec<[f64; 3]> {
        (0..8)
            .map(|i| {
                [
                    if i & 1 == 0 { min[0] } else { max[0] },
                    if i & 2 == 0 { min[1] } else { max[1] },
                    if i & 4 == 0 { min[2] } else { max[2] },
                ]
            })
            .collect()
    }

    #[test]
    fn bounds_use_vertices_only() {
        let (min, max) = step_bounds(STEP.as_bytes()).unwrap();
        assert_eq!(min, [-1.01, -0.41, -0.71]);
        assert_eq!(max, [0.59, 0.39, 0.0]);
    }

    #[test]
    fn rotated_off_centre_model_lands_on_its_origin() {
        // ESD5Z5.0 (C475685): model centre x = -0.21, rotated 180 degrees, origin on
        // the package origin, bottom 0.71 below the model origin.
        let placement = ModelPlacement {
            origin_x: 4000.0,
            origin_y: 3000.0,
            z: 0.0,
            rotation: [0.0, 0.0, 180.0],
        };
        let points = model_points(STEP.as_bytes()).unwrap();
        let t = allegro_transform(Some(&placement), (4000.0, 3000.0), Some(&points));
        assert_eq!(t.rotation, [0.0, 0.0, 180.0]);
        assert_eq!(t.offset, [-0.21, -0.01, 0.71]);
    }

    #[test]
    fn origin_offset_is_converted_and_y_flipped() {
        // CL10A475 (C19666): c_origin 3998.0435,3000.5 on a package at 4000,3000.
        let placement = ModelPlacement {
            origin_x: 3998.0435,
            origin_y: 3000.5,
            z: 0.0,
            rotation: [0.0; 3],
        };
        let points = corners([-0.8, -0.4, -0.4], [0.8, 0.4, 0.4]);
        let t = allegro_transform(Some(&placement), (4000.0, 3000.0), Some(&points));
        assert_eq!(t.offset, [-0.497, -0.127, 0.4]);
        assert_eq!(t.rotation, [0.0; 3]);
        assert!(!t.is_identity());
        assert!(allegro_transform(None, (0.0, 0.0), None).is_identity());
    }

    #[test]
    fn tilted_model_rests_on_the_board_centred_on_its_origin() {
        // A TO-92 drawn lying down (leads along +y), stood up by EasyEDA's 90
        // degree turn about x: its leads must end up below, the body above z.
        let placement = ModelPlacement {
            origin_x: 0.0,
            origin_y: 0.0,
            z: 0.0,
            rotation: [90.0, 0.0, 0.0],
        };
        let points = corners([-2.0, 0.0, -0.8], [2.0, 18.0, 0.8]);
        let t = allegro_transform(Some(&placement), (0.0, 0.0), Some(&points));
        let placed: Vec<[f64; 3]> = points
            .iter()
            .map(|&p| {
                let q = rotate(p, t.rotation);
                [q[0] + t.offset[0], q[1] + t.offset[1], q[2] + t.offset[2]]
            })
            .collect();
        let (min, max) = bounds_of(&placed, [0.0; 3]).unwrap();
        assert!(min[2].abs() < 1e-6, "bottom at {}", min[2]);
        assert!(((min[0] + max[0]) / 2.0).abs() < 1e-6);
        assert!(((min[1] + max[1]) / 2.0).abs() < 1e-6);
        assert!(max[2] > 17.9);
    }

    #[test]
    fn negative_angles_are_normalised() {
        let placement = ModelPlacement {
            origin_x: 0.0,
            origin_y: 0.0,
            z: 0.0,
            rotation: [0.0, 0.0, -90.0],
        };
        let t = allegro_transform(Some(&placement), (0.0, 0.0), None);
        assert_eq!(t.rotation, [0.0, 0.0, 270.0]);
    }
}
