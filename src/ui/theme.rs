//! The seex palette and font plumbing, in the comic-book skin.
//!
//! Every colour and corner radius the pages ask for comes through here, so the
//! whole window — panels, rows, buttons, chips and the window chrome — shares
//! one look: warm paper, hot pink ink and thick black comic outlines.

use gpui::*;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// egui drew at 24pt for a 32px row; GPUI measures in pixels, so keep the same
/// reduction the old UI applied to every font size it asked for. The result is
/// rounded to whole pixels: a fractional size rasterises with blurry stems.
pub const FONT_SCALE_FROM_CURRENT: f32 = 0.75;

static DARK_MODE: AtomicBool = AtomicBool::new(false);
static THEME_PRESET: AtomicU8 = AtomicU8::new(0);

/// Corner radii. The comic skin rounds every panel and button like a stamped
/// sticker: buttons are 10, rows 10 and cards 18.
pub const RADIUS_SM: f32 = 10.0;
pub const RADIUS_MD: f32 = 12.0;
pub const RADIUS_LG: f32 = 18.0;

/// Width of the ink outline every comic panel and control carries.
pub const BORDER: f32 = 3.0;
/// Width of the outline list rows and chips carry, one step thinner so a
/// stack of them inside a panel does not turn into a wall of black.
pub const BORDER_SM: f32 = 2.0;
/// The window itself is a big comic panel: a thick ink outline around a
/// generously rounded corner, with the hard print shadow falling on the paper
/// outside it.
pub const WINDOW_RADIUS: f32 = 22.0;
pub const WINDOW_BORDER: f32 = 4.0;

/// The comic skin is the app's look on this branch: it restyles the whole
/// window, not just the accent colour.
pub fn is_comic() -> bool {
    true
}

pub fn set_dark_mode(dark: bool) {
    DARK_MODE.store(dark, Ordering::Relaxed);
}

pub fn is_dark_mode() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

pub fn detect_dark_mode() -> bool {
    matches!(dark_light::detect(), Ok(dark_light::Mode::Dark))
}

pub fn normalize_theme_name(theme: &str) -> String {
    match theme.to_ascii_lowercase().as_str() {
        "graphite" | "forest" | "amber" | "rose" | "violet" | "teal" | "cobalt" | "sunset"
        | "mint" | "indigo" | "coral" => theme.to_ascii_lowercase(),
        _ => "ocean".to_string(),
    }
}

pub fn theme_index(theme: &str) -> u8 {
    match normalize_theme_name(theme).as_str() {
        "graphite" => 1,
        "forest" => 2,
        "amber" => 3,
        "rose" => 4,
        "violet" => 5,
        "teal" => 6,
        "cobalt" => 7,
        "sunset" => 8,
        "mint" => 9,
        "indigo" => 10,
        "coral" => 11,
        _ => 0,
    }
}

pub fn set_theme_index(index: u8) {
    THEME_PRESET.store(index, Ordering::Relaxed);
}

pub fn current_theme_index() -> u8 {
    THEME_PRESET.load(Ordering::Relaxed)
}

pub fn scaled_font(size: f32) -> f32 {
    (size * FONT_SCALE_FROM_CURRENT).round()
}

fn rgb8(r: u8, g: u8, b: u8) -> Rgba {
    rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32)
}

/// The ink every outline, shadow and piece of text in the comic skin uses.
pub fn ink() -> Rgba {
    rgb8(0x22, 0x1b, 0x2c)
}

/// The warm paper the page sits on.
pub fn paper() -> Rgba {
    rgb8(0xfd, 0xf1, 0xe1)
}

/// The cream panels, cards and speech bubbles are cut from.
pub fn card() -> Rgba {
    rgb8(0xff, 0xfa, 0xf0)
}

/// The sunny yellow of comic bursts and highlight stickers.
pub fn yellow() -> Rgba {
    rgb8(0xff, 0xd2, 0x3f)
}

/// The accent colours the theme buttons pick between, in their comic-print
/// versions: bright, saturated inks that read well on cream paper.
const ACCENTS: [[u8; 3]; 12] = [
    [29, 141, 219],  // ocean
    [107, 100, 124], // graphite
    [36, 174, 106],  // forest
    [230, 148, 28],  // amber
    [240, 74, 134],  // rose
    [155, 93, 229],  // violet
    [0, 178, 178],   // teal
    [47, 107, 255],  // cobalt
    [255, 107, 61],  // sunset
    [47, 214, 163],  // mint
    [91, 91, 240],   // indigo
    [255, 93, 93],   // coral
];

pub fn primary() -> Rgba {
    let color = ACCENTS[(current_theme_index().min(11)) as usize];
    rgb8(color[0], color[1], color[2])
}

pub fn theme_tint() -> Rgba {
    card()
}

pub fn app_bg() -> Rgba {
    paper()
}

pub fn surface() -> Rgba {
    card()
}

pub fn row_bg() -> Rgba {
    rgb8(0xff, 0xfd, 0xf8)
}

pub fn border() -> Rgba {
    ink()
}

pub fn subtle_border() -> Rgba {
    ink()
}

pub fn success() -> Rgba {
    rgb8(31, 158, 96)
}

pub fn danger() -> Rgba {
    rgb8(224, 58, 82)
}

pub fn muted() -> Rgba {
    rgb8(106, 90, 112)
}

pub fn text_color() -> Rgba {
    ink()
}

pub fn field_bg() -> Rgba {
    rgb8(0xff, 0xfd, 0xf8)
}

pub fn widget_hover_bg() -> Rgba {
    rgb8(0xff, 0xe3, 0xee)
}

pub fn top_bar_button_bg() -> Rgba {
    rgb8(0xff, 0xf6, 0xe8)
}

pub fn top_bar_hover() -> Rgba {
    rgb8(0xff, 0xe3, 0xee)
}

/// A pastel sticker fill for chips: mostly white with a wash of the chip's
/// colour, opaque so the ink outline always has paper to sit on.
pub fn chip_bg(color: Rgba) -> Rgba {
    let wash = |channel: f32| channel * 0.22 + 0.78;
    Rgba {
        r: wash(color.r),
        g: wash(color.g),
        b: wash(color.b),
        a: 1.0,
    }
}

/// The filled part of a progress bar: strong enough to read as progress, light
/// enough that the message printed over it stays legible.
pub fn progress_fill() -> Rgba {
    Rgba {
        a: 0.85,
        ..primary()
    }
}

pub fn white() -> Rgba {
    rgb(0xffffff)
}

/// The hard offset print shadow every panel, button and row casts: no blur,
/// ink coloured, dropped down and to the right.
pub fn shadow_sm() -> Vec<BoxShadow> {
    hard_shadow(2.0)
}

pub fn shadow() -> Vec<BoxShadow> {
    hard_shadow(4.0)
}

pub fn shadow_lg() -> Vec<BoxShadow> {
    hard_shadow(5.0)
}

fn hard_shadow(offset: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: ink().into(),
        offset: point(px(offset), px(offset)),
        blur_radius: px(0.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

/// A `#RRGGBB` triple as the `Hsla` the colour picker works in.
pub fn hsla_of(color: [u8; 3]) -> Hsla {
    let packed = ((color[0] as u32) << 16) | ((color[1] as u32) << 8) | color[2] as u32;
    rgb(packed).into()
}

/// The reverse, dropping the alpha: the exporter and the config both store
/// three opaque bytes.
pub fn rgb_of(color: Hsla) -> [u8; 3] {
    let rgba: Rgba = color.into();
    let channel = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    [channel(rgba.r), channel(rgba.g), channel(rgba.b)]
}
