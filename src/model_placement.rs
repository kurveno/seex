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

/// A pad the model has to sit on, in millimetres and EasyEDA's Y-down frame.
#[derive(Debug, Clone, Copy)]
pub struct PadRef {
    pub at: [f64; 2],
    pub size: [f64; 2],
    pub hole: Option<f64>,
}

/// What the fit against the pads settled on.
#[derive(Debug, Clone, Copy)]
pub struct Choice {
    pub placement: Placement,
    /// Degrees added to the recorded Z rotation: 0, 90, 180 or 270.
    pub turned_by: f64,
    /// The model was re-centred on the pads instead of on EasyEDA's record.
    pub recentred: bool,
    /// Mean distance by which the model's contacts miss the pads, in millimetres.
    pub miss_mm: f64,
}

/// Millimetres of slack before a rotation or a re-centring is preferred over the record.
/// Below it the difference is the noise of measuring a tessellated outline.
const FIT_MARGIN_MM: f64 = 0.2;
/// Contact band: points this close to the model's lowest point are its contacts.
const CONTACT_BAND_MM: f64 = 0.6;

/// Choose a placement that actually puts the model on its pads.
///
/// EasyEDA's record is right for most parts but not all of them: C53155323 (a TO-251)
/// records a 90 degree turn while its leads and pads already run the same way, so taking
/// the record at face value stands the part across its pads. The record is therefore
/// treated as the first candidate: the recorded rotation and its 90/180/270 turns are each
/// tried against the footprint, the model's contacts are scored against the pads, and the
/// recorded one wins unless another fits clearly better.
pub fn choose(
    rotation: [f64; 3],
    centre: [f64; 2],
    bottom: f64,
    points: Option<&[[f64; 3]]>,
    pads: &[PadRef],
    frame: Frame,
) -> Choice {
    let recorded = from_easyeda(rotation, centre, bottom, points, frame);
    let Some(points) = points.filter(|points| !points.is_empty()) else {
        return Choice {
            placement: recorded,
            turned_by: 0.0,
            recentred: false,
            miss_mm: 0.0,
        };
    };
    if pads.is_empty() {
        return Choice {
            placement: recorded,
            turned_by: 0.0,
            recentred: false,
            miss_mm: 0.0,
        };
    }

    let recorded_miss = contact_score(points, &recorded, pads);
    let mut best = Choice {
        placement: recorded,
        turned_by: 0.0,
        recentred: false,
        miss_mm: recorded_miss,
    };
    for quarter in 1..4 {
        let turned = [
            rotation[0],
            rotation[1],
            rotation[2] + quarter as f64 * 90.0,
        ];
        let placement = from_easyeda(turned, centre, bottom, Some(points), frame);
        let miss = contact_score(points, &placement, pads);
        if miss + FIT_MARGIN_MM < best.miss_mm {
            best = Choice {
                placement,
                turned_by: quarter as f64 * 90.0,
                recentred: false,
                miss_mm: miss,
            };
        }
    }

    // Still well off the pads: the recorded centre itself may be wrong (EasyEDA has been
    // seen putting a model a metre away from its part). Centre the model on the pads.
    if best.miss_mm > CONTACT_BAND_MM {
        let pads_centre = [
            pads.iter().map(|pad| pad.at[0]).sum::<f64>() / pads.len() as f64,
            pads.iter().map(|pad| pad.at[1]).sum::<f64>() / pads.len() as f64,
        ];
        for quarter in 0..4 {
            let turned = [
                rotation[0],
                rotation[1],
                rotation[2] + quarter as f64 * 90.0,
            ];
            let placement = from_easyeda(turned, pads_centre, bottom, Some(points), frame);
            let miss = contact_score(points, &placement, pads);
            if miss + FIT_MARGIN_MM < best.miss_mm {
                best = Choice {
                    placement,
                    turned_by: quarter as f64 * 90.0,
                    recentred: true,
                    miss_mm: miss,
                };
            }
        }
    }

    Choice {
        placement: best.placement,
        turned_by: best.turned_by,
        recentred: best.recentred,
        miss_mm: round4(best.miss_mm),
    }
}

/// How far the model's contacts miss the pads, in millimetres (mean over the pads, and
/// zero while a contact touches the pad it belongs to).
pub fn contact_score(points: &[[f64; 3]], placement: &Placement, pads: &[PadRef]) -> f64 {
    if points.is_empty() || pads.is_empty() {
        return 0.0;
    }
    let placed: Vec<[f64; 3]> = points
        .iter()
        .map(|point| {
            let turned = crate::cadence::step_place::rotate(*point, placement.rotation);
            [
                turned[0] + placement.offset[0],
                turned[1] + placement.offset[1],
                turned[2] + placement.offset[2],
            ]
        })
        .collect();
    let lowest = placed
        .iter()
        .map(|point| point[2])
        .fold(f64::INFINITY, f64::min);
    let contacts: Vec<[f64; 2]> = placed
        .iter()
        .filter(|point| point[2] <= lowest + CONTACT_BAND_MM)
        .map(|point| [point[0], point[1]])
        .collect();
    if contacts.is_empty() {
        return f64::INFINITY;
    }
    let total: f64 = pads
        .iter()
        .map(|pad| {
            let nearest = contacts
                .iter()
                .map(|contact| {
                    ((contact[0] - pad.at[0]).powi(2) + (contact[1] - pad.at[1]).powi(2)).sqrt()
                })
                .fold(f64::INFINITY, f64::min);
            // A contact anywhere on the pad is a fit; only the miss beyond the pad counts.
            let reach = (pad.size[0].abs().powi(2) + pad.size[1].abs().powi(2)).sqrt() / 2.0;
            (nearest - reach).max(0.0)
        })
        .sum();
    total / pads.len() as f64
}

/// [`choose`] for a `ComponentData` payload, which carries the record as
/// `model_3d.placement`.
pub fn choose_for_component(
    component: &crate::easyeda::ComponentData,
    data: &[u8],
    pads: &[PadRef],
    frame: Frame,
) -> Choice {
    let points = outline(data);
    let (rotation, centre, bottom) = record(component);
    choose(rotation, centre, bottom, points.as_deref(), pads, frame)
}

/// EasyEDA's recorded rotation, centre and height for a payload's model.
pub fn record(component: &crate::easyeda::ComponentData) -> ([f64; 3], [f64; 2], f64) {
    match component
        .model_3d
        .as_ref()
        .and_then(|model| model.placement)
    {
        Some(placement) => (
            placement.rotation.map(round4),
            centre_mm(&placement, component),
            placement.z * 0.254,
        ),
        None => ([0.0; 3], [0.0; 2], 0.0),
    }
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

    fn pads_row(along_x: bool, pitch: f64, count: usize) -> Vec<PadRef> {
        (0..count)
            .map(|index| {
                let offset = (index as f64 - (count as f64 - 1.0) / 2.0) * pitch;
                PadRef {
                    at: if along_x {
                        [offset, 0.0]
                    } else {
                        [0.0, offset]
                    },
                    size: [2.0, 2.0],
                    hole: None,
                }
            })
            .collect()
    }

    /// A model with three leads in a row along X, like a TO-251.
    fn three_leads_along_x() -> Vec<[f64; 3]> {
        let mut points = Vec::new();
        for lead in [-2.3, 0.0, 2.3] {
            for (dx, dy) in [(-0.2, -0.2), (0.2, -0.2), (-0.2, 0.2), (0.2, 0.2)] {
                points.push([lead + dx, dy, -7.9]);
            }
            points.push([lead, 0.0, 7.4]);
        }
        points
    }

    #[test]
    fn a_recorded_turn_that_does_not_fit_the_pads_is_dropped() {
        // C53155323: the record says "turned 90 degrees", the leads and the pads already
        // run the same way, so the record stands the part across its pads.
        let points = three_leads_along_x();
        let pads = pads_row(true, 2.3, 3);
        let choice = choose(
            [0.0, 0.0, 90.0],
            [0.0, 0.0],
            -6.5,
            Some(&points),
            &pads,
            Frame::Kicad,
        );
        // The turn has to square the three-lead row with the pads, which it does at 0 or
        // 180 degrees; the leads look the same either way.
        assert_ne!(choice.turned_by, 0.0, "the record was not kept");
        assert_eq!(
            choice.placement.rotation[2].rem_euclid(180.0),
            0.0,
            "leads square with the pads"
        );
        assert!(choice.miss_mm < 0.5, "miss was {}", choice.miss_mm);
    }

    #[test]
    fn a_record_that_already_fits_is_kept() {
        let points = three_leads_along_x();
        let pads = pads_row(true, 2.3, 3);
        let choice = choose(
            [0.0, 0.0, 0.0],
            [0.0, 0.0],
            0.0,
            Some(&points),
            &pads,
            Frame::Kicad,
        );
        assert_eq!(choice.turned_by, 0.0);
        assert!(choice.miss_mm < 0.5);
    }

    #[test]
    fn a_model_far_from_its_pads_is_recentred() {
        let points = three_leads_along_x();
        let pads = pads_row(true, 2.3, 3);
        let choice = choose(
            [0.0, 0.0, 0.0],
            [40.0, 40.0],
            0.0,
            Some(&points),
            &pads,
            Frame::Kicad,
        );
        assert!(choice.recentred, "it has to move onto the pads");
        assert!(choice.miss_mm < 0.5, "miss was {}", choice.miss_mm);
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
