//! The Settings page: appearance, language, fonts, updates and the donation QR,
//! gathered in one place now that collecting and exporting have their own tabs.

use gpui::*;

use crate::ui::app::SeexUi;

impl SeexUi {
    pub(crate) fn settings_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let left = div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(10.0))
            .child(self.preferences_panel(window, cx))
            .child(self.fonts_panel(window, cx));
        let right = div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(10.0))
            .child(self.about_panel(cx));

        div()
            .id("settings-scroll")
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .w_full()
                    .gap(px(18.0))
                    .child(left)
                    .child(right),
            )
            .into_any_element()
    }
}
