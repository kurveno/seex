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
        let columns = div()
            .flex()
            .flex_row()
            .w_full()
            .gap(px(18.0))
            .child(div().flex_1().child(self.preferences_panel(cx)))
            .child(div().flex_1().child(self.updates_panel(cx)));

        let mut page = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(10.0))
            .child(columns)
            .child(self.language_panel(window, cx))
            .child(self.fonts_panel(window, cx));

        if self.show_donate {
            page = page.child(self.donation_row());
        }

        div()
            .id("settings-scroll")
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(page)
            .into_any_element()
    }
}
