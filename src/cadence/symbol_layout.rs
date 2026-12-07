//! IPC-2612-1 symbol layout for ICs: a rectangle on the 0.1" grid with power pins
//! on top, ground pins at the bottom, inputs on the left and outputs on the right.
//! Pins are 0.1" apart and 0.3" long. Works in EasyEDA px (10 mil, Y up), the
//! units of the converted symbol.

use crate::kicad::{KiPin, KiRectangle, KiSymbol, PinType};

const GRID: f64 = 10.0;
const PIN_LENGTH: f64 = 30.0;
/// Width of one pin-name character inside the body.
const CHAR_WIDTH: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// Direction from a pin's connection point towards the body.
fn direction(pin: &KiPin) -> (f64, f64) {
    let angle = (((180 + pin.rotation) % 360 + 360) % 360) as f64;
    let (sin, cos) = angle.to_radians().sin_cos();
    (cos.round(), sin.round())
}

fn drawn_side(pin: &KiPin) -> Side {
    match direction(pin) {
        (x, _) if x > 0.0 => Side::Left,
        (x, _) if x < 0.0 => Side::Right,
        (_, y) if y < 0.0 => Side::Top,
        _ => Side::Bottom,
    }
}

pub fn is_ground(name: &str) -> bool {
    let name = name.trim().to_ascii_uppercase();
    let name = name.trim_start_matches(['/', '~']);
    name.starts_with("GND")
        || name.ends_with("GND")
        || name == "GROUND"
        || name == "COMMON"
        || name.starts_with("VSS")
        || name.starts_with("VEE")
        || name.starts_with("V-")
        || matches!(
            name,
            "EP" | "EPAD" | "PAD" | "TAB" | "THERMAL PAD" | "EXPOSED PAD" | "0V"
        )
}

/// The side IPC-2612-1 puts a pin on.
fn ipc_side(pin: &KiPin) -> Side {
    if is_ground(&pin.name) {
        return Side::Bottom;
    }
    match pin.pin_type {
        PinType::PowerIn => Side::Top,
        PinType::PowerOut
        | PinType::Output
        | PinType::OpenCollector
        | PinType::OpenEmitter
        | PinType::TriState => Side::Right,
        PinType::Input => Side::Left,
        // Bidirectional, passive and unconnected pins stay on the side they were
        // drawn on when it is a side one; the others are placed to balance the
        // two columns (see `ipc2612_layout`).
        _ => match drawn_side(pin) {
            Side::Right => Side::Right,
            Side::Left => Side::Left,
            other => other,
        },
    }
}

fn number_key(number: &str) -> (u64, String) {
    let digits: String = number.chars().filter(|c| c.is_ascii_digit()).collect();
    (digits.parse().unwrap_or(u64::MAX), number.to_string())
}

fn round_up(value: f64) -> f64 {
    (value / GRID).ceil() * GRID
}

/// A symbol drawn as a plain box: rectangles (or closed axis-aligned outlines),
/// small pin-1 dots and text only. Anything else (a relay's coil and contacts, a
/// transistor, an opto-coupler) shows how the part works, and the drawing is kept.
pub fn is_box_symbol(symbol: &KiSymbol) -> bool {
    let mut boxes = 0;
    let mut check = |rects: &[KiRectangle],
                     circles: &[crate::kicad::KiCircle],
                     arcs: usize,
                     polylines: &[crate::kicad::KiPolyline]| {
        boxes += rects.len();
        if arcs > 0 || circles.iter().any(|c| c.radius > 6.0) {
            return false;
        }
        polylines.iter().all(|p| {
            let points = &p.points;
            let closed = points.len() >= 4
                && points
                    .first()
                    .zip(points.last())
                    .is_some_and(|(a, b)| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5);
            let axis = points
                .windows(2)
                .all(|w| (w[0].0 - w[1].0).abs() < 0.5 || (w[0].1 - w[1].1).abs() < 0.5);
            if closed && axis && points.len() <= 6 {
                boxes += 1;
                true
            } else {
                false
            }
        })
    };
    let mut plain = check(
        &symbol.rectangles,
        &symbol.circles,
        symbol.arcs.len(),
        &symbol.polylines,
    );
    for unit in &symbol.units {
        plain &= check(
            &unit.rectangles,
            &unit.circles,
            unit.arcs.len(),
            &unit.polylines,
        );
    }
    plain && boxes > 0
}

/// Redraw an IC symbol the IPC-2612-1 way. Returns a note for the report, or
/// `None` when the symbol has too few pins to be worth it.
pub fn ipc2612_layout(symbol: &mut KiSymbol) -> Option<String> {
    let mut pins: Vec<KiPin> = symbol.pins.clone();
    for unit in &symbol.units {
        pins.extend(unit.pins.iter().cloned());
    }
    if pins.len() < 3 {
        return None;
    }

    let mut sides: [Vec<KiPin>; 4] = Default::default();
    let mut flexible = Vec::new();
    for pin in pins {
        let side = ipc_side(&pin);
        let neutral_on_top_or_bottom = matches!(side, Side::Top | Side::Bottom)
            && !is_ground(&pin.name)
            && pin.pin_type != PinType::PowerIn;
        if neutral_on_top_or_bottom {
            flexible.push(pin);
        } else {
            sides[side as usize].push(pin);
        }
    }
    // Signal pins EasyEDA drew along the top or bottom of the package go to the
    // shorter of the left and right columns, keeping the symbol compact.
    // In one block per side, in pin-number order, so port groups stay together.
    flexible.sort_by(|a, b| number_key(&a.number).cmp(&number_key(&b.number)));
    let (left, right) = (
        sides[Side::Left as usize].len() as i64,
        sides[Side::Right as usize].len() as i64,
    );
    let count = flexible.len() as i64;
    let to_left = ((right - left + count + 1) / 2).clamp(0, count) as usize;
    for (i, pin) in flexible.into_iter().enumerate() {
        let side = if i < to_left { Side::Left } else { Side::Right };
        sides[side as usize].push(pin);
    }
    // Keep the order the pins were drawn in: top to bottom, left to right.
    for (index, list) in sides.iter_mut().enumerate() {
        let vertical = index == Side::Left as usize || index == Side::Right as usize;
        list.sort_by(|a, b| {
            let (ka, kb) = if vertical {
                (-a.pos_y, -b.pos_y)
            } else {
                (a.pos_x, b.pos_x)
            };
            ka.total_cmp(&kb)
                .then_with(|| number_key(&a.number).cmp(&number_key(&b.number)))
        });
    }
    let [left, right, top, bottom] = &sides;
    let longest = |list: &Vec<KiPin>| {
        list.iter()
            .map(|p| p.name.trim().chars().count())
            .max()
            .unwrap_or(0) as f64
            * CHAR_WIDTH
    };
    let rows = left.len().max(right.len()) as f64;
    let columns = top.len().max(bottom.len()) as f64;
    let width = round_up(
        (longest(left) + longest(right) + columns * GRID + 4.0 * GRID).max((columns + 1.0) * GRID),
    )
    .max(4.0 * GRID);
    let mut height = (rows + 1.0) * GRID;
    if columns > 0.0 {
        height = height.max(round_up(longest(top) + longest(bottom) + 3.0 * GRID));
    }
    let height = round_up(height).max(2.0 * GRID);

    // Body from (0, 0) to (width, -height); pins 0.1" apart, 0.3" long.
    let mut placed = Vec::new();
    let place = |pin: &KiPin, x: f64, y: f64, rotation: i32| {
        let mut pin = pin.clone();
        pin.pos_x = x;
        pin.pos_y = y;
        pin.rotation = rotation;
        pin.length = PIN_LENGTH;
        pin
    };
    for (i, pin) in left.iter().enumerate() {
        placed.push(place(pin, -PIN_LENGTH, -GRID * (i as f64 + 1.0), 180));
    }
    for (i, pin) in right.iter().enumerate() {
        placed.push(place(pin, width + PIN_LENGTH, -GRID * (i as f64 + 1.0), 0));
    }
    let first_column = |count: usize| ((width / GRID - (count as f64 - 1.0)) / 2.0).floor() * GRID;
    let x0 = first_column(top.len());
    for (i, pin) in top.iter().enumerate() {
        placed.push(place(pin, x0 + GRID * i as f64, PIN_LENGTH, 90));
    }
    let x0 = first_column(bottom.len());
    for (i, pin) in bottom.iter().enumerate() {
        placed.push(place(pin, x0 + GRID * i as f64, -height - PIN_LENGTH, 270));
    }

    symbol.pins = placed;
    symbol.units.clear();
    symbol.rectangles = vec![KiRectangle {
        x1: 0.0,
        y1: 0.0,
        x2: width,
        y2: -height,
        stroke_width: 0.0,
        fill: false,
    }];
    symbol.circles.clear();
    symbol.arcs.clear();
    symbol.polylines.clear();
    symbol.texts.clear();
    Some(format!(
        "symbol laid out per IPC-2612-1: {} power on top, {} ground at the bottom, {} on the left, {} on the right",
        top.len(),
        bottom.len(),
        left.len(),
        right.len()
    ))
}
