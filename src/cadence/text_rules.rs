//! Footprint text rules, shared by the component and the pad generators.
//!
//! Every footprint carries the same text block table (the library's
//! `txtsize_single.prm`) and picks its blocks from the part's own dimensions:
//!
//! * pin numbers sit in the centre of their pad, in the largest block that
//!   fits the pad's width and height;
//! * the assembly reference designator sits in the centre of the body, in the
//!   largest block that fits the body and stays clear of the pin numbers;
//! * the silkscreen reference designator uses block 1 above the part;
//! * a footprint with a single pad shares the pad: reference designator in the
//!   upper half, pin number in the lower half;
//! * a pin number too large for a narrow, tall pad (fine-pitch rows) is turned
//!   to run along the pad;
//! * when a pad in the middle of the body (an exposed pad) has its number where
//!   the reference designator would go, the reference moves just above it.
//!
//! Allegro anchors text at its baseline; with `center` justification the
//! anchor is the middle of the baseline. All sizes here are millimetres.

/// `(x1, y1, x2, y2)`.
pub type Rect = (f64, f64, f64, f64);

const MIL: f64 = 0.0254;

/// One row of the text block table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextBlock {
    pub block: u32,
    pub height: f64,
    pub width: f64,
    pub char_space: f64,
    pub line_space: f64,
    /// Stroke ("photoplot") width.
    pub stroke: f64,
}

impl TextBlock {
    /// Width of `chars` characters.
    pub fn span(&self, chars: usize) -> f64 {
        chars as f64 * (self.width + self.char_space)
    }
}

/// Block, height, width, character space, line space and photoplot width in
/// mils. Blocks 1-6 are the library's own table; 7 and 8 are the small sizes
/// for 0402-class pads and bodies (not for silkscreen).
const TABLE_MIL: [(u32, f64, f64, f64, f64, f64); 8] = [
    (1, 35.0, 25.0, 6.0, 40.0, 6.0),
    (2, 40.0, 32.0, 8.0, 50.0, 6.0),
    (3, 50.0, 40.0, 10.0, 60.0, 8.0),
    (4, 60.0, 50.0, 12.0, 70.0, 10.0),
    (5, 80.0, 65.0, 16.0, 95.0, 12.0),
    (6, 25.0, 18.0, 5.0, 35.0, 4.0),
    (7, 16.0, 12.0, 3.0, 20.0, 3.0),
    (8, 12.0, 9.0, 2.0, 16.0, 2.0),
];

/// Block of the silkscreen reference designator.
pub const SILK_BLOCK: u32 = 1;
/// Blocks tried for pin numbers and the assembly reference designator,
/// smallest first.
const FIT_ORDER: [u32; 6] = [8, 7, 6, 1, 2, 3];

/// The whole table, in millimetres.
pub fn text_table() -> Vec<TextBlock> {
    TABLE_MIL
        .iter()
        .map(|&(block, h, w, cs, ls, pw)| TextBlock {
            block,
            height: h * MIL,
            width: w * MIL,
            char_space: cs * MIL,
            line_space: ls * MIL,
            stroke: pw * MIL,
        })
        .collect()
}

/// Row `block` of the table (block 1 for an unknown number).
pub fn text_block(block: u32) -> TextBlock {
    let table = text_table();
    table
        .iter()
        .copied()
        .find(|b| b.block == block)
        .unwrap_or(table[0])
}

/// SKILL calls that give the drawing the text block table.
pub fn table_script() -> Vec<String> {
    text_table()
        .iter()
        .map(|b| {
            format!(
                "seex_text_row({} {:.4} {:.4} {:.4} {:.4} {:.4})",
                b.block, b.height, b.width, b.char_space, b.line_space, b.stroke
            )
        })
        .collect()
}

/// A pad as the text rules see it: its centre and axis-aligned size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadBox {
    /// Characters of the pin number; `None` for a mechanical pin.
    pub number_chars: Option<usize>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl PadBox {
    /// `width` x `height` pad turned `rotation` degrees about its centre.
    pub fn new(
        number: Option<&str>,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        rotation: f64,
    ) -> Self {
        let turn = rotation.rem_euclid(180.0);
        let (w, h) = if turn < 1.0 || turn > 179.0 {
            (width, height)
        } else if (turn - 90.0).abs() < 1.0 {
            (height, width)
        } else {
            // Any other angle: the square that fits either way round.
            (width.min(height), width.min(height))
        };
        Self {
            number_chars: number.map(|n| n.chars().count().max(1)),
            x,
            y,
            w,
            h,
        }
    }
}

/// A text item: block, anchor (middle of the baseline), text height and
/// rotation (0 or 90 degrees, counter-clockwise).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedText {
    pub block: u32,
    pub x: f64,
    pub y: f64,
    pub height: f64,
    pub rotation: f64,
}

impl PlacedText {
    /// `block` text with its visual centre at `(cx, cy)`.
    fn centred(block: u32, cx: f64, cy: f64) -> Self {
        let height = text_block(block).height;
        Self {
            block,
            x: cx,
            y: cy - height / 2.0,
            height,
            rotation: 0.0,
        }
    }

    /// Like [`centred`](Self::centred), reading bottom to top: the baseline
    /// runs up the right-hand side of the text.
    fn centred_upright(block: u32, cx: f64, cy: f64) -> Self {
        let height = text_block(block).height;
        Self {
            block,
            x: cx + height / 2.0,
            y: cy,
            height,
            rotation: 90.0,
        }
    }
}

/// Where the pin numbers and the assembly reference designator go.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout {
    /// One entry per pad, in order; `None` for mechanical pins.
    pub pins: Vec<Option<PlacedText>>,
    pub assembly: PlacedText,
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
}

/// Largest block whose `chars` characters fit `w` x `h` and, centred on
/// `centre`, stay clear of every box in `clear`; `None` if no block does.
fn try_fit(chars: usize, w: f64, h: f64, centre: (f64, f64), clear: &[Rect]) -> Option<u32> {
    let mut best = None;
    for &block in &FIT_ORDER {
        let b = text_block(block);
        let fits = b.height <= h && b.span(chars) <= w;
        let area = text_box(block, chars, centre.0, centre.1);
        if fits && !clear.iter().any(|&c| overlaps(area, c)) {
            best = Some(block);
        }
    }
    best
}

/// [`try_fit`], or the smallest block if none fits.
fn fit(chars: usize, w: f64, h: f64, centre: (f64, f64), clear: &[Rect]) -> u32 {
    try_fit(chars, w, h, centre, clear).unwrap_or(FIT_ORDER[0])
}

/// Box a `chars` long text of `block` covers when centred on `(cx, cy)`.
fn text_box(block: u32, chars: usize, cx: f64, cy: f64) -> Rect {
    let b = text_block(block);
    let (half_w, half_h) = (b.span(chars) / 2.0, b.height / 2.0);
    (cx - half_w, cy - half_h, cx + half_w, cy + half_h)
}

/// Pin number of `chars` characters in the middle of `pad`, and the box it
/// covers. Level if a block fits the pad that way; otherwise along the pad's
/// long side.
fn pin_text(pad: &PadBox, chars: usize) -> (PlacedText, Rect) {
    if let Some(block) = try_fit(chars, pad.w * 0.8, pad.h * 0.75, (pad.x, pad.y), &[]) {
        return (
            PlacedText::centred(block, pad.x, pad.y),
            text_box(block, chars, pad.x, pad.y),
        );
    }
    if pad.h > pad.w {
        // Fine-pitch row: the number runs up the pad.
        let block = fit(chars, pad.h * 0.8, pad.w * 0.75, (pad.x, pad.y), &[]);
        let (x1, y1, x2, y2) = text_box(block, chars, 0.0, 0.0);
        return (
            PlacedText::centred_upright(block, pad.x, pad.y),
            (pad.x + y1, pad.y + x1, pad.x + y2, pad.y + x2),
        );
    }
    let block = FIT_ORDER[0];
    (
        PlacedText::centred(block, pad.x, pad.y),
        text_box(block, chars, pad.x, pad.y),
    )
}

/// Gap between the reference designator and a pin number it has to avoid.
const REF_GAP: f64 = 0.1;

/// Assembly reference designator of `chars` characters for `body`: in the
/// middle if the largest block that fits there is clear of the pin numbers
/// (`taken`), otherwise just above (or below) the pin number in the middle.
fn assembly_text(chars: usize, body: Rect, taken: &[Rect]) -> PlacedText {
    let (x1, y1, x2, y2) = body;
    let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let (w, h) = ((x2 - x1) * 0.9, (y2 - y1) * 0.8);
    let blocked: Vec<Rect> = taken
        .iter()
        .copied()
        .filter(|r| r.0 < cx && cx < r.2 && r.1 < cy && cy < r.3)
        .collect();
    if blocked.is_empty() {
        return PlacedText::centred(fit(chars, w, h, (cx, cy), taken), cx, cy);
    }
    let top = blocked.iter().map(|r| r.3).fold(f64::MIN, f64::max);
    let bottom = blocked.iter().map(|r| r.1).fold(f64::MAX, f64::min);
    for &block in FIT_ORDER.iter().rev() {
        let b = text_block(block);
        if b.height > h || b.span(chars) > w {
            continue;
        }
        let half = b.height / 2.0;
        for y in [top + REF_GAP + half, bottom - REF_GAP - half] {
            let area = text_box(block, chars, cx, y);
            let inside = area.1 >= y1 && area.3 <= y2;
            if inside && !taken.iter().any(|&t| overlaps(area, t)) {
                return PlacedText::centred(block, cx, y);
            }
        }
    }
    PlacedText::centred(FIT_ORDER[0], cx, cy)
}

fn pads_box(pads: &[PadBox]) -> Option<Rect> {
    let first = pads.first()?;
    let mut out = (
        first.x - first.w / 2.0,
        first.y - first.h / 2.0,
        first.x + first.w / 2.0,
        first.y + first.h / 2.0,
    );
    for p in pads {
        out.0 = out.0.min(p.x - p.w / 2.0);
        out.1 = out.1.min(p.y - p.h / 2.0);
        out.2 = out.2.max(p.x + p.w / 2.0);
        out.3 = out.3.max(p.y + p.h / 2.0);
    }
    Some(out)
}

/// Lay out the pin numbers and the assembly reference designator `refdes`
/// (as drawn in the library, e.g. `C*`) for `pads` and the component `body`.
pub fn layout(pads: &[PadBox], body: Option<Rect>, refdes: &str) -> TextLayout {
    // The placed reference is longer than the library label: "C*" becomes "C12".
    let ref_chars = refdes.chars().count() + 1;

    if let [pad] = pads {
        if let Some(chars) = pad.number_chars {
            // A single pad: reference above, pin number below.
            let ref_block = fit(ref_chars, pad.w * 0.9, pad.h * 0.4, (pad.x, pad.y), &[]);
            let pin_block = fit(chars, pad.w * 0.8, pad.h * 0.3, (pad.x, pad.y), &[]);
            return TextLayout {
                pins: vec![Some(PlacedText::centred(
                    pin_block,
                    pad.x,
                    pad.y - pad.h * 0.25,
                ))],
                assembly: PlacedText::centred(ref_block, pad.x, pad.y + pad.h * 0.22),
            };
        }
    }

    let mut taken: Vec<Rect> = Vec::new();
    let pins = pads
        .iter()
        .map(|pad| {
            let chars = pad.number_chars?;
            let (text, area) = pin_text(pad, chars);
            taken.push(area);
            Some(text)
        })
        .collect();

    let assembly = match body.or_else(|| pads_box(pads)) {
        Some(body) => assembly_text(ref_chars, body, &taken),
        None => PlacedText::centred(SILK_BLOCK, 0.0, 0.0),
    };
    TextLayout { pins, assembly }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn table_matches_the_library_parameter_file() {
        let table = text_table();
        assert_eq!(table.len(), 8);
        assert!(close(text_block(1).height, 0.889) && close(text_block(1).width, 0.635));
        assert!(close(text_block(7).height, 0.4064) && close(text_block(8).height, 0.3048));
        let script = table_script();
        assert_eq!(script.len(), 8);
        assert_eq!(
            script[0],
            "seex_text_row(1 0.8890 0.6350 0.1524 1.0160 0.1524)"
        );
    }

    #[test]
    fn chip_parts_pick_blocks_from_their_own_pads() {
        // 0402: 0.52 x 0.57 mm pads 0.96 mm apart.
        let pads = [
            PadBox::new(Some("1"), -0.48, 0.0, 0.52, 0.57, 0.0),
            PadBox::new(Some("2"), 0.48, 0.0, 0.52, 0.57, 0.0),
        ];
        let l = layout(&pads, Some((-0.9, -0.65, 0.9, 0.65)), "C*");
        let pin = l.pins[0].unwrap();
        assert_eq!(pin.block, 7);
        // Centred in the pad: the baseline half a text height below.
        assert!(close(pin.x, -0.48) && close(pin.y, -0.2032));
        assert_eq!(l.assembly.block, 8);
        assert!(close(l.assembly.x, 0.0) && close(l.assembly.y, -0.1524));

        // 0603: 0.9 x 0.95 mm pads.
        let pads = [
            PadBox::new(Some("1"), -0.78, 0.0, 0.9, 0.95, 0.0),
            PadBox::new(Some("2"), 0.78, 0.0, 0.9, 0.95, 0.0),
        ];
        let l = layout(&pads, Some((-1.5, -0.8, 1.5, 0.8)), "C*");
        assert_eq!(l.pins[1].unwrap().block, 6);
        // "C12" has to pass between the two pin numbers.
        assert_eq!(l.assembly.block, 8);

        // 1206: 1.15 x 1.8 mm pads.
        let pads = [
            PadBox::new(Some("1"), -1.48, 0.0, 1.15, 1.8, 0.0),
            PadBox::new(Some("2"), 1.48, 0.0, 1.15, 1.8, 0.0),
        ];
        let l = layout(&pads, Some((-2.35, -1.15, 2.35, 1.15)), "R*");
        assert_eq!(l.pins[0].unwrap().block, 1);
        assert_eq!(l.assembly.block, 6);
    }

    #[test]
    fn turned_pads_use_their_turned_size() {
        // 1.45 x 0.6 mm pad turned 90 degrees is 0.6 wide.
        let turned = PadBox::new(Some("1"), 0.0, 0.0, 1.45, 0.6, 90.0);
        assert!(close(turned.w, 0.6) && close(turned.h, 1.45));
        let flat = PadBox::new(Some("1"), 0.0, 0.0, 1.45, 0.6, 180.0);
        assert!(close(flat.w, 1.45) && close(flat.h, 0.6));
    }

    #[test]
    fn a_single_pad_shares_its_area() {
        // 2.2 x 1.5 mm test pad.
        let pads = [PadBox::new(Some("1"), 0.0, 0.0, 2.2, 1.5, 0.0)];
        let l = layout(&pads, None, "TP*");
        let pin = l.pins[0].unwrap();
        assert_eq!((l.assembly.block, pin.block), (7, 7));
        // Reference designator above the centre, pin number below.
        assert!(l.assembly.y + l.assembly.height / 2.0 > 0.0);
        assert!(pin.y + pin.height / 2.0 < 0.0);
    }

    #[test]
    fn fine_pitch_rows_turn_their_numbers() {
        // 0.2 x 0.85 mm pad of a 0.4 mm pitch row along the top of a QFN.
        let pads = [PadBox::new(Some("43"), 2.6, 3.42, 0.85, 0.2, 90.0)];
        let (text, area) = pin_text(&pads[0], 2);
        assert_eq!((text.block, text.rotation), (8, 90.0));
        // Centred on the pad: the baseline half a text height to the right.
        assert!(close(text.x, 2.6 + 0.1524) && close(text.y, 3.42));
        // The number is narrower than the pitch and stays on the pad's length.
        assert!(area.2 - area.0 < 0.4 && area.3 - area.1 < 0.85);
        // The same pad lying down keeps its number level.
        let (text, _) = pin_text(&PadBox::new(Some("1"), -3.42, 2.6, 0.85, 0.2, 0.0), 1);
        assert_eq!((text.block, text.rotation), (8, 0.0));
    }

    #[test]
    fn reference_moves_off_an_exposed_pad_number() {
        // 7 x 7 mm QFN body with a 3.1 mm exposed pad numbered 57 in the middle.
        let pads = [
            PadBox::new(Some("57"), 0.0, 0.0, 3.1, 3.1, 0.0),
            PadBox::new(Some("1"), -3.42, 2.6, 0.85, 0.2, 0.0),
        ];
        let l = layout(&pads, Some((-3.5, -3.5, 3.5, 3.5)), "U*");
        let pad_number = l.pins[0].unwrap();
        assert_eq!(pad_number.block, 2);
        // Above the "57", clear of it, and still a readable size.
        let number_top = pad_number.y + pad_number.height;
        assert!(l.assembly.y >= number_top + REF_GAP - 1e-9);
        assert_eq!(l.assembly.block, 3);
        assert!(close(l.assembly.x, 0.0));
    }

    #[test]
    fn mechanical_pins_get_no_number() {
        let pads = [
            PadBox::new(None, 0.0, 0.0, 3.0, 3.0, 0.0),
            PadBox::new(Some("1"), 5.0, 0.0, 1.0, 1.0, 0.0),
        ];
        let l = layout(&pads, None, "J*");
        assert!(l.pins[0].is_none() && l.pins[1].is_some());
    }
}
