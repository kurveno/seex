//! EasyEDA's recorded 3D model placement, in a target's own frame.
//!
//! EasyEDA does not author every STEP model in its footprint's frame: it stores where the
//! model sits on the footprint — its centre (`c_origin`), its height above the board (`z`)
//! and a rotation (`c_rotation`) — and applies that when it draws the model. The Cadence
//! export has always honoured that record; KiCad and Altium used to ignore it and instead
//! rebuilt the geometry around the model's own bounding box, which only works while the
//! model happens to be centred on the footprint and resting on the board.
//!
//! This module turns the record into a transform for the target tools, so those two keep
//! the model as authored and place it with the tool's own model fields, the way Cadence
//! does. The outline comes from the tessellated surfaces (round bodies are bounded by arcs
//! whose extremes are not vertices), falling back to the vertices.

use crate::easyeda::ModelPlacement;

/// Where the model ends up, in millimetres: rotation in degrees, offset from the
/// footprint origin. Z is up; X/Y follow the tool's footprint frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub rotation: [f64; 3],
    pub offset: [f64; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Frame {
    /// KiCad's `.kicad_mod` frame: Y points down, like EasyEDA's canvas.
    Kicad,
    /// Altium's `.PcbLib` frame. Its model record takes the angle without negation
    /// (see `crate::util::altium_model_rotation_z`).
    Altium,
}

/// Points that bound a STEP model, in the file's units (mm for EasyEDA models).
pub fn outline(data: &[u8]) -> Option<Vec<[f64; 3]>> {
    crate::cadence::step_place::model_points(data)
}

/// The transform for a target, from EasyEDA's placement record.
///
/// `centre` is the model's centre relative to the footprint origin in millimetres, Y
/// down as EasyEDA writes its canvas; `bottom` is the height of the model's underside
/// above the board. The rotation is EasyEDA's `c_rotation`.
pub fn from_easyeda(
    rotation: [f64; 3],
    centre: [f64; 2],
    bottom: f64,
    points: Option<&[[f64; 3]]>,
    frame: Frame,
) -> Placement {
    // The angle the tool applies, so the outline below is measured in the pose the
    // viewer will show.
    let rz = match frame {
        Frame::Kicad => -rotation[2],
        Frame::Altium => rotation[2],
    };
    let rotation = [rotation[0], rotation[1], rz];
    let bounds = points.and_then(|points| bounds_after_rotation(points, rotation));
    let mut offset = match bounds {
        Some((min, max)) => [
            centre[0] - (min[0] + max[0]) / 2.0,
            centre[1] - (min[1] + max[1]) / 2.0,
            bottom - min[2],
        ],
        None => [centre[0], centre[1], bottom],
    };
    // EasyEDA's height sinks some models into the board (its own record for a TO-92 is five
    // millimetres below it). A body cannot be inside the board, so a model that would hang
    // below it is set down on the surface instead — the same correction the Cadence export
    // applies before it hands a model to Allegro.
    if let Some((min, _)) = bounds
        && min[2] + offset[2] < 0.0
    {
        offset[2] = -min[2];
    }
    Placement {
        rotation,
        offset: offset.map(round4),
    }
}

/// [`from_easyeda`] for a `ComponentData` payload, which carries the record as
/// `model_3d.placement`.
pub fn from_component(
    component: &crate::easyeda::ComponentData,
    data: &[u8],
    frame: Frame,
) -> Placement {
    let points = outline(data);
    let (rotation, centre, bottom) = match component.model_3d.as_ref().and_then(|m| m.placement) {
        Some(placement) => (
            placement.rotation.map(round4),
            centre_mm(&placement, component),
            placement.z * 0.254,
        ),
        None => ([0.0; 3], [0.0; 2], 0.0),
    };
    from_easyeda(rotation, centre, bottom, points.as_deref(), frame)
}

/// The model's centre on the footprint, in millimetres and EasyEDA's Y-down frame.
pub fn centre_mm(
    placement: &ModelPlacement,
    component: &crate::easyeda::ComponentData,
) -> [f64; 2] {
    [
        (placement.origin_x - component.package_bbox_x) * 0.254,
        (placement.origin_y - component.package_bbox_y) * 0.254,
    ]
}

fn bounds_after_rotation(points: &[[f64; 3]], rotation: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    if points.is_empty() {
        return None;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for point in points {
        let turned = crate::cadence::step_place::rotate(*point, rotation);
        for axis in 0..3 {
            min[axis] = min[axis].min(turned[axis]);
            max[axis] = max[axis].max(turned[axis]);
        }
    }
    Some((min, max))
}

fn round4(value: f64) -> f64 {
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box 10 x 4 x 2 mm, authored with its corner at the origin.
    fn box_points() -> Vec<[f64; 3]> {
        let mut points = Vec::new();
        for x in [0.0, 10.0] {
            for y in [0.0, 4.0] {
                for z in [0.0, 2.0] {
                    points.push([x, y, z]);
                }
            }
        }
        points
    }

    #[test]
    fn a_model_is_centred_on_easyedas_origin_and_rests_at_its_height() {
        let points = box_points();
        // EasyEDA says the centre is 3mm right of the footprint origin and 7mm up,
        // with the underside 1mm above the board.
        let placement = from_easyeda([0.0; 3], [3.0, -7.0], 1.0, Some(&points), Frame::Kicad);
        // The box's own centre is (5, 2, 1), so it moves by (-5, -2) onto EasyEDA's
        // point, and up by the 1mm EasyEDA leaves under the model.
        assert_eq!(placement.offset, [-2.0, -9.0, 1.0]);
        assert_eq!(placement.rotation, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn kicad_negates_the_angle_and_altium_keeps_it() {
        let points = box_points();
        let kicad = from_easyeda(
            [0.0, 0.0, 90.0],
            [0.0, 0.0],
            0.0,
            Some(&points),
            Frame::Kicad,
        );
        let altium = from_easyeda(
            [0.0, 0.0, 90.0],
            [0.0, 0.0],
            0.0,
            Some(&points),
            Frame::Altium,
        );
        assert_eq!(kicad.rotation, [0.0, 0.0, -90.0]);
        assert_eq!(altium.rotation, [0.0, 0.0, 90.0]);
        // Same physical box, turned the other way: its bounds swap, so the two
        // offsets differ in the axis they compensate.
        assert_ne!(kicad.offset, altium.offset);
        assert_eq!(kicad.offset[2], altium.offset[2]);
    }

    #[test]
    fn without_an_outline_easyedas_placement_is_used_as_is() {
        let placement = from_easyeda([0.0, 0.0, 30.0], [1.5, -2.5], 0.8, None, Frame::Altium);
        assert_eq!(placement.offset, [1.5, -2.5, 0.8]);
        assert_eq!(placement.rotation, [0.0, 0.0, 30.0]);
    }

    #[test]
    fn a_model_is_never_left_sunk_into_the_board() {
        // C124482 (TO-92) records its underside five millimetres below the board, which would
        // bury the part; it has to rest on the surface instead.
        let points = box_points();
        let placement = from_easyeda([0.0; 3], [0.0; 2], -5.0, Some(&points), Frame::Altium);
        assert_eq!(placement.offset[2], 0.0);

        // A model with an honest height still keeps it.
        let placement = from_easyeda([0.0; 3], [0.0; 2], 1.0, Some(&points), Frame::Altium);
        assert_eq!(placement.offset[2], 1.0);
    }

    #[test]
    fn a_tilted_placement_keeps_all_three_angles() {
        let points = box_points();
        let placement = from_easyeda(
            [10.0, 20.0, 30.0],
            [0.0, 0.0],
            0.0,
            Some(&points),
            Frame::Altium,
        );
        assert_eq!(placement.rotation, [10.0, 20.0, 30.0]);
    }
}
