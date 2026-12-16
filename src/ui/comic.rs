//! Pieces that make the comic skin cover the whole window: the halftone paper
//! backdrop painted behind every page, and the matching palette for the
//! gpui-component widgets (text boxes, popovers, pickers, scrollbars).

use gpui::*;
use gpui_component::Theme as KitTheme;

use crate::ui::theme;

/// The halftone dot screen printed over the paper behind the pages: a 26px
/// diagonal grid of pink dots, swelling into bigger dots toward the top-right
/// and bottom-left corners the way a comic printer lets the tone crowd a panel.
pub fn backdrop() -> impl IntoElement {
    canvas(
        |bounds, _window, _cx| bounds,
        |bounds, _, window, _cx| {
            let pink = theme::primary();
            let width = bounds.size.width.as_f32();
            let height = bounds.size.height.as_f32();
            let spacing = 26.0_f32;
            let mut row = 0usize;
            let mut y = spacing * 0.5;
            while y < height {
                let inset = if row % 2 == 0 { 0.0 } else { spacing * 0.5 };
                let mut x = spacing * 0.5 + inset;
                while x < width {
                    let to_tr = ((width - x).powi(2) + y.powi(2)).sqrt();
                    let to_bl = (x.powi(2) + (height - y).powi(2)).sqrt();
                    let near = to_tr.min(to_bl);
                    let swell = if near < 280.0 {
                        (1.0 - near / 280.0).powi(2)
                    } else {
                        0.0
                    };
                    let diameter = 3.6 + swell * 5.2;
                    let alpha = 0.16 + swell * 0.22;
                    let color: Hsla = Rgba { a: alpha, ..pink }.into();
                    window.paint_quad(PaintQuad {
                        bounds: Bounds::new(
                            bounds.origin + point(px(x - diameter * 0.5), px(y - diameter * 0.5)),
                            size(px(diameter), px(diameter)),
                        ),
                        corner_radii: Corners::all(px(diameter * 0.5)),
                        background: color.into(),
                        border_widths: Edges::default(),
                        border_color: transparent_black(),
                        border_style: BorderStyle::default(),
                    });
                    x += spacing;
                }
                y += spacing;
                row += 1;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A quieter halftone screen for the accent-coloured title bar: ink dots in a
/// denser grid, so the bar reads as printed paper rather than flat colour.
pub fn title_backdrop() -> impl IntoElement {
    canvas(
        |bounds, _window, _cx| bounds,
        |bounds, _, window, _cx| {
            let ink = theme::ink();
            let width = bounds.size.width.as_f32();
            let height = bounds.size.height.as_f32();
            let spacing = 18.0_f32;
            let mut row = 0usize;
            let mut y = spacing * 0.5;
            while y < height {
                let inset = if row % 2 == 0 { 0.0 } else { spacing * 0.5 };
                let mut x = spacing * 0.5 + inset;
                while x < width {
                    let diameter = 3.0_f32;
                    let color: Hsla = Rgba { a: 0.16, ..ink }.into();
                    window.paint_quad(PaintQuad {
                        bounds: Bounds::new(
                            bounds.origin + point(px(x - diameter * 0.5), px(y - diameter * 0.5)),
                            size(px(diameter), px(diameter)),
                        ),
                        corner_radii: Corners::all(px(diameter * 0.5)),
                        background: color.into(),
                        border_widths: Edges::default(),
                        border_color: transparent_black(),
                        border_style: BorderStyle::default(),
                    });
                    x += spacing;
                }
                y += spacing;
                row += 1;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Which pictogram a title-bar window button carries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowControlIcon {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// One of the three chunky window buttons in the comic title bar. Clicking it
/// drives the window library directly (`minimize_window`, `zoom_window`,
/// `remove_window`), which works the same on every platform. The minimize and
/// maximize icons are drawn as shapes rather than font glyphs so they come out
/// the same visual size as the × instead of the tiny "□" glyph.
pub fn window_control(
    id: &'static str,
    icon: WindowControlIcon,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let danger = icon == WindowControlIcon::Close;
    let hover_bg = if danger {
        theme::danger()
    } else {
        theme::accent()
    };
    let hover_fg = if danger {
        theme::white()
    } else {
        theme::text_color()
    };
    let ink = theme::border();
    let marker: AnyElement = match icon {
        WindowControlIcon::Minimize => div()
            .w(px(15.0))
            .h(px(3.0))
            .rounded(px(1.5))
            .bg(ink)
            .into_any_element(),
        WindowControlIcon::Maximize => div()
            .size(px(15.0))
            .rounded(px(2.0))
            .border(px(2.5))
            .border_color(ink)
            .into_any_element(),
        WindowControlIcon::Restore => div()
            .relative()
            .size(px(17.0))
            .child(
                div()
                    .absolute()
                    .left(px(1.0))
                    .top(px(1.0))
                    .size(px(11.0))
                    .rounded(px(1.5))
                    .border(px(2.0))
                    .border_color(ink),
            )
            .child(
                div()
                    .absolute()
                    .right(px(1.0))
                    .bottom(px(1.0))
                    .size(px(11.0))
                    .rounded(px(1.5))
                    .border(px(2.0))
                    .border_color(ink),
            )
            .into_any_element(),
        WindowControlIcon::Close => div()
            .font(crate::ui::fonts::display_font())
            .text_size(px(18.0))
            .child("✕")
            .into_any_element(),
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::card())
        .border(px(theme::BORDER_SM))
        .border_color(theme::border())
        .shadow(theme::shadow_sm())
        .text_color(theme::text_color())
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
        .on_click(on_click)
        .child(marker)
}

/// Pushes the comic palette into the gpui-component theme, so the widgets the
/// kit draws itself — inputs, the manual-import textarea, popovers, the colour
/// picker, sliders and scrollbars — match the hand-drawn chrome around them.
pub fn apply_kit(cx: &mut App) {
    let ink: Hsla = theme::border().into();
    let card: Hsla = theme::card().into();
    let paper: Hsla = theme::app_bg().into();
    let white: Hsla = theme::white().into();
    let yellow: Hsla = theme::accent().into();
    let text: Hsla = theme::text_color().into();
    let muted: Hsla = theme::muted().into();
    let pink: Hsla = theme::primary().into();
    let pink_soft: Hsla = theme::widget_hover_bg().into();
    let primary: Rgba = theme::primary();
    let pink_active: Hsla = Rgba {
        r: primary.r * 0.86,
        g: primary.g * 0.86,
        b: primary.b * 0.86,
        a: 1.0,
    }
    .into();
    let danger: Hsla = theme::danger().into();
    let success: Hsla = theme::success().into();

    KitTheme::update(cx, move |kit| {
        kit.radius = px(theme::RADIUS_MD);
        kit.radius_lg = px(theme::RADIUS_LG);
        kit.shadow = true;
        kit.font_size = px(20.0);
        kit.scrollbar_mode = gpui_component::scroll::ScrollbarMode::Always;

        let colors = &mut kit.colors;
        colors.background = paper;
        colors.foreground = text;
        colors.border = ink;
        colors.input = ink;
        colors.ring = pink;
        colors.caret = ink;
        colors.window_border = ink;

        colors.primary = pink;
        colors.primary_foreground = white;
        colors.primary_hover = pink_soft;
        colors.primary_active = pink_active;

        colors.secondary = yellow;
        colors.secondary_foreground = ink;
        colors.secondary_hover = pink_soft;
        colors.secondary_active = yellow;

        colors.muted = card;
        colors.muted_foreground = muted;
        colors.accent = pink_soft;
        colors.accent_foreground = ink;

        colors.popover = card;
        colors.popover_foreground = text;
        colors.overlay = ink;

        colors.tab = card;
        colors.tab_active = pink;
        colors.tab_active_foreground = white;
        colors.tab_foreground = ink;
        colors.tab_bar = card;
        colors.title_bar = pink;
        colors.title_bar_border = ink;
        colors.status_bar = card;
        colors.status_bar_border = ink;

        colors.danger = danger;
        colors.danger_foreground = white;
        colors.danger_hover = pink_soft;
        colors.success = success;
        colors.success_foreground = white;
        colors.warning = yellow;
        colors.warning_foreground = ink;

        colors.list = card;
        colors.list_hover = pink_soft;
        colors.list_active = pink_soft;
        colors.list_active_border = ink;
        colors.selection = pink_soft;
        colors.caret = ink;

        colors.scrollbar = card;
        colors.scrollbar_thumb = ink;
        colors.scrollbar_thumb_hover = pink;

        colors.slider_bar = pink;
        colors.slider_thumb = ink;
        colors.switch = pink;
        colors.switch_thumb = card;
    });
}
