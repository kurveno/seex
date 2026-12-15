//! The seex palette and font plumbing, in the comic-book skin.
//!
//! Every colour and corner radius the pages ask for comes through here, so the
//! whole window — panels, rows, buttons, chips and the window chrome — shares
//! one look: warm paper, ink outlines and thick black comic borders.
//!
//! The six comic themes are picked from the collage art that inspired the
//! skin: pink, crimson, royal (blue + gold), sunset, mauve and neon.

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

/// One of the six comic themes: the id the config stores, its two labels, the
/// title-bar / selection ink, the sticker accent and the paper the page is
/// printed on.
struct ComicTheme {
    id: &'static str,
    en: &'static str,
    zh: &'static str,
    primary: [u8; 3],
    accent: [u8; 3],
    paper: [u8; 3],
}

const THEMES: [ComicTheme; 6] = [
    ComicTheme {
        id: "pink",
        en: "Pink",
        zh: "粉红",
        primary: [240, 74, 134],
        accent: [255, 210, 63],
        paper: [253, 241, 225],
    },
    ComicTheme {
        id: "crimson",
        en: "Crimson",
        zh: "绯红",
        primary: [217, 62, 84],
        accent: [255, 207, 112],
        paper: [253, 240, 230],
    },
    ComicTheme {
        id: "royal",
        en: "Royal",
        zh: "皇家",
        primary: [45, 95, 214],
        accent: [245, 191, 60],
        paper: [253, 244, 224],
    },
    ComicTheme {
        id: "sunset",
        en: "Sunset",
        zh: "日落",
        primary: [242, 107, 58],
        accent: [255, 210, 63],
        paper: [253, 240, 228],
    },
    ComicTheme {
        id: "mauve",
        en: "Mauve",
        zh: "藕紫",
        primary: [154, 90, 134],
        accent: [232, 197, 122],
        paper: [251, 242, 234],
    },
    ComicTheme {
        id: "neon",
        en: "Neon",
        zh: "霓虹",
        primary: [124, 77, 255],
        accent: [79, 216, 238],
        paper: [246, 240, 251],
    },
];

/// The six themes as `(id, English label, Chinese label)`, for the preset grid
/// on the More page.
pub const PRESETS: [(&str, &str, &str); 6] = [
    ("pink", "Pink", "粉红"),
    ("crimson", "Crimson", "绯红"),
    ("royal", "Royal", "皇家"),
    ("sunset", "Sunset", "日落"),
    ("mauve", "Mauve", "藕紫"),
    ("neon", "Neon", "霓虹"),
];

/// The canonical theme id for a stored name. The old twelve preset names are
/// folded onto the nearest of the six comic themes, so settings saved before
/// the comic skin still select a sensible palette.
pub fn normalize_theme_name(theme: &str) -> String {
    match theme.to_ascii_lowercase().as_str() {
        "pink" | "rose" => "pink",
        "crimson" | "coral" => "crimson",
        "royal" | "ocean" | "cobalt" | "indigo" => "royal",
        "sunset" | "amber" => "sunset",
        "mauve" | "graphite" | "forest" | "mint" => "mauve",
        "neon" | "violet" | "teal" => "neon",
        _ => "pink",
    }
    .to_string()
}

pub fn theme_index(theme: &str) -> u8 {
    let normalized = normalize_theme_name(theme);
    THEMES
        .iter()
        .position(|entry| entry.id == normalized)
        .unwrap_or(0) as u8
}

pub fn set_theme_index(index: u8) {
    THEME_PRESET.store(index, Ordering::Relaxed);
}

pub fn current_theme_index() -> u8 {
    THEME_PRESET.load(Ordering::Relaxed)
}

fn current_theme() -> &'static ComicTheme {
    &THEMES[(current_theme_index() as usize).min(THEMES.len() - 1)]
}

pub fn scaled_font(size: f32) -> f32 {
    (size * FONT_SCALE_FROM_CURRENT).round()
}

fn rgb8(r: u8, g: u8, b: u8) -> Rgba {
    rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32)
}

fn blend(over: Rgba, under: Rgba, amount: f32) -> Rgba {
    let mix = |a: f32, b: f32| a * (1.0 - amount) + b * amount;
    Rgba {
        r: mix(over.r, under.r),
        g: mix(over.g, under.g),
        b: mix(over.b, under.b),
        a: 1.0,
    }
}

/// The ink every outline, shadow and piece of text in the comic skin uses.
pub fn ink() -> Rgba {
    rgb8(0x22, 0x1b, 0x2c)
}

/// The warm paper the page sits on, tinted by the chosen theme.
pub fn paper() -> Rgba {
    let color = current_theme().paper;
    rgb8(color[0], color[1], color[2])
}

/// The cream panels, cards and speech bubbles are cut from: the theme's paper
/// lightened toward white.
pub fn card() -> Rgba {
    blend(paper(), white(), 0.55)
}

/// The sunny sticker colour of the current theme (yellow on pink / royal /
/// sunset, gold on crimson / mauve, cyan on neon).
pub fn accent() -> Rgba {
    let color = current_theme().accent;
    rgb8(color[0], color[1], color[2])
}

pub fn primary() -> Rgba {
    let color = current_theme().primary;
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
    blend(paper(), white(), 0.82)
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
    blend(paper(), white(), 0.82)
}

pub fn widget_hover_bg() -> Rgba {
    blend(primary(), white(), 0.82)
}

pub fn top_bar_button_bg() -> Rgba {
    blend(paper(), white(), 0.45)
}

pub fn top_bar_hover() -> Rgba {
    blend(primary(), white(), 0.82)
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
