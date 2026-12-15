//! The Collect page (`监听`): capture bar, clipboard history drawer, the
//! matched-components list as the hero, and the collapsible manual import / BOM
//! settings with the “next: export” action.
//!
//! The page is laid out for the normal workflow — copy LCSC part numbers from
//! the store and watch them land in the list — so the list takes all the height
//! the window gives it and the rare controls fold away until asked for.

use gpui::*;
use gpui_component::input::Textarea;

use crate::ui::app::{
    FileDialogKind, HintArea, InputSlot, ManualImportStatus, Page, SeexUi, copy_to_clipboard,
    first_line,
};
use crate::ui::{components, fonts, locale, theme};

const BODY: f32 = 20.0;
const SMALL: f32 = 14.0;
const HISTORY_LIST_HEIGHT: f32 = 170.0;
const MANUAL_IMPORT_HEIGHT: f32 = 120.0;

impl SeexUi {
    pub(crate) fn monitor_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut page = div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .gap(px(10.0))
            .child(self.capture_bar(cx));

        if self.show_history {
            page = page.child(self.history_panel(cx));
        }
        if self.show_manual_import {
            page = page.child(self.manual_import_panel(window, cx));
        }

        page = page
            .child(self.matched_panel(window, cx))
            .child(self.collect_footer(cx));
        page.into_any_element()
    }

    /// The state of the clipboard monitor, always visible at the top of the
    /// collect flow, with its pause button and the history toggle.
    fn capture_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (monitoring, history) = self
            .state
            .lock()
            .map(|state| (state.monitoring, state.history.len()))
            .unwrap_or((false, 0));
        let (label, color) = if monitoring {
            (locale::t("● Listening", "● 监听中"), theme::success())
        } else {
            (locale::t("● Paused", "● 已暂停"), theme::danger())
        };
        components::section(
            div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(14.0))
                        .bg(theme::chip_bg(color))
                        .border(px(theme::BORDER_SM))
                        .border_color(theme::border())
                        .font(fonts::display_font())
                        .text_size(px(BODY))
                        .text_color(theme::text_color())
                        .child(label),
                )
                .child(components::button(
                    "toggle-monitoring",
                    if monitoring {
                        locale::t("Pause", "暂停监听")
                    } else {
                        locale::t("Resume", "继续监听")
                    },
                    true,
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        if let Ok(mut state) = this.state.lock() {
                            let enabled = !state.monitoring;
                            state.set_monitoring(enabled);
                        }
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(SMALL))
                        .text_color(theme::muted())
                        .child(locale::t(
                            "Copy an LCSC part number and it lands in the list below.",
                            "复制立创商城的器件编号，会自动进入下方的匹配列表。",
                        )),
                )
                .child(components::hint(
                    components::button(
                        "toggle-history",
                        match locale::lang() {
                            crate::ui::locale::Lang::En => {
                                format!(
                                    "History ({history}) {}",
                                    if self.show_history { "▴" } else { "▾" }
                                )
                            }
                            crate::ui::locale::Lang::Zh => {
                                format!(
                                    "历史 ({history}) {}",
                                    if self.show_history { "▴" } else { "▾" }
                                )
                            }
                        },
                        true,
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.show_history = !this.show_history;
                            cx.notify();
                        }),
                    ),
                    locale::t(
                        "Show what the clipboard monitor has seen",
                        "查看剪贴板监听到的内容",
                    ),
                    HintArea::StatusBar,
                    cx,
                )),
        )
        .into_any_element()
    }

    /// What the clipboard monitor has seen, newest first — a drawer on the
    /// Collect page instead of a separate tab.
    fn history_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let history = self
            .state
            .lock()
            .map(|state| state.history.clone())
            .unwrap_or_default();

        let header = components::section_header_inline(
            locale::t("Clipboard history", "剪贴板历史"),
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(components::count_chip(history.len(), theme::primary()))
                .child(components::button(
                    "clear-history",
                    locale::t("Delete all", "全部删除"),
                    !history.is_empty(),
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        if let Ok(mut state) = this.state.lock() {
                            state.clear_history();
                        }
                        this.show_toast_info(locale::t("History cleared", "历史已清空"));
                        cx.notify();
                    }),
                )),
        );

        let mut list = div()
            .id("history-list")
            .flex()
            .flex_col()
            .w_full()
            .h(px(HISTORY_LIST_HEIGHT))
            .p(px(8.0))
            .rounded(px(theme::RADIUS_MD))
            .border(px(theme::BORDER_SM))
            .border_color(theme::subtle_border())
            .bg(theme::row_bg())
            .overflow_y_scroll();

        if history.is_empty() {
            list = list.child(components::empty_state(locale::t(
                "No history yet",
                "暂无历史记录",
            )));
        } else {
            for (index, (time, content)) in history.iter().enumerate() {
                let preview = first_line(content, 110);
                let mono = self.mono_family.clone();
                list = list.child(
                    div().mb(px(6.0)).child(components::row_frame(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .w_full()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(mono)
                                    .text_size(px(BODY))
                                    .text_color(theme::muted())
                                    .child(time.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_size(px(BODY))
                                    .text_color(theme::text_color())
                                    .child(preview),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(components::small_button(
                                        format!("copy-history-{index}"),
                                        locale::t("Copy", "复制"),
                                        {
                                            let copied = content.clone();
                                            cx.listener(
                                                move |this, _event: &ClickEvent, _window, cx| {
                                                    copy_to_clipboard(&copied);
                                                    this.show_toast_success(locale::t(
                                                        "Copied",
                                                        "已复制",
                                                    ));
                                                    cx.notify();
                                                },
                                            )
                                        },
                                    ))
                                    .child(components::small_button(
                                        format!("delete-history-{index}"),
                                        locale::t("Delete", "删除"),
                                        cx.listener(
                                            move |this, _event: &ClickEvent, _window, cx| {
                                                if let Ok(mut state) = this.state.lock() {
                                                    state.delete_history(index);
                                                }
                                                cx.notify();
                                            },
                                        ),
                                    )),
                            ),
                    )),
                );
            }
        }

        components::section(
            div()
                .flex()
                .flex_col()
                .w_full()
                .gap(px(10.0))
                .child(header)
                .child(list),
        )
        .into_any_element()
    }

    /// The collapsed-by-default manual import: a small textarea for pasting or
    /// typing LCSC ids.
    fn manual_import_panel(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let status = match &self.manual_import_status {
            Some(ManualImportStatus::Imported(count)) => Some(format!(
                "{} {}",
                count,
                locale::t("unique ID(s) imported.", "个唯一 ID 已导入。")
            )),
            Some(ManualImportStatus::NoIds) => {
                Some(locale::t("No LCSC component IDs found.", "未找到立创元件 ID。").to_string())
            }
            None => None,
        };

        let mut body = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .gap(px(12.0))
                    .child(components::panel_title(locale::t(
                        "Manual import",
                        "手动导入",
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .child(components::button(
                                "import-ids",
                                locale::t("Import IDs", "导入 ID"),
                                true,
                                cx.listener(|this, _event: &ClickEvent, window, cx| {
                                    this.import_ids(window, cx);
                                }),
                            ))
                            .child(components::button(
                                "close-manual-import",
                                locale::t("Close", "收起"),
                                true,
                                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                                    this.show_manual_import = false;
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div().w_full().h(px(MANUAL_IMPORT_HEIGHT)).child(
                    Textarea::new(&self.import_input)
                        .h(px(MANUAL_IMPORT_HEIGHT))
                        .text_size(px(22.0))
                        .font_weight(FontWeight::BOLD)
                        .border(px(theme::BORDER_SM))
                        .border_color(theme::border())
                        .rounded(px(theme::RADIUS_MD))
                        .shadow(theme::shadow_sm()),
                ),
            );
        if let Some(status) = status {
            body = body.child(
                div()
                    .text_size(px(BODY))
                    .text_color(theme::muted())
                    .child(status),
            );
        }
        components::section(body).into_any_element()
    }

    /// The matched list, filling the rest of the page, with its toolbar above.
    fn matched_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (items, bom_running, bom_result) = self
            .state
            .lock()
            .map(|state| {
                (
                    state.matched.clone(),
                    state.bom_running,
                    state.bom_last_result.clone(),
                )
            })
            .unwrap_or_default();
        let count = items.len();
        let export_label = if bom_running {
            locale::t("Exporting...", "导出中...")
        } else {
            locale::t("Export BOM CSV", "导出 BOM CSV")
        };

        let clear = if self.clear_confirm {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(BODY))
                        .text_color(theme::danger())
                        .child(locale::t("Sure?", "确定吗?")),
                )
                .child(components::button(
                    "clear-yes",
                    locale::t("Yes", "是"),
                    true,
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        if let Ok(mut state) = this.state.lock() {
                            state.clear_all();
                        }
                        this.clear_confirm = false;
                        this.show_toast_info(locale::t("Cleared all data", "已清空所有数据"));
                        cx.notify();
                    }),
                ))
                .child(components::button(
                    "clear-no",
                    locale::t("No", "否"),
                    true,
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        this.clear_confirm = false;
                        cx.notify();
                    }),
                ))
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .child(components::button(
                    "clear-all",
                    locale::t("Clear All", "清空全部"),
                    true,
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        this.clear_confirm = true;
                        cx.notify();
                    }),
                ))
        };

        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(10.0))
            .child(components::button(
                "copy-ids",
                locale::t("Copy IDs", "复制 ID"),
                true,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    this.copy_ids(cx);
                }),
            ))
            .child(components::button(
                "export-bom",
                export_label,
                count > 0 && !bom_running,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    crate::bom::spawn_save_matched(
                        std::sync::Arc::clone(&this.state),
                        crate::text_export::Format::Csv,
                    );
                    cx.notify();
                }),
            ))
            .child(components::button(
                "export-bom-markdown",
                locale::t("Export BOM Markdown", "导出 BOM Markdown"),
                count > 0 && !bom_running,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    crate::bom::spawn_save_matched(
                        std::sync::Arc::clone(&this.state),
                        crate::text_export::Format::Markdown,
                    );
                    cx.notify();
                }),
            ))
            .child(clear);

        let mut body = div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(components::panel_title(locale::t(
                                "Matched components",
                                "已匹配元件",
                            )))
                            .child(components::count_chip(count, theme::primary())),
                    )
                    .child(toolbar),
            );

        if let Some(result) = bom_result {
            let color = if bom_running {
                theme::muted()
            } else {
                theme::success()
            };
            body = body.child(div().text_size(px(BODY)).text_color(color).child(result));
        }

        let mut list = div()
            .id("matched-list")
            .flex()
            .flex_col()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll();
        if items.is_empty() {
            list = list.child(components::empty_state(locale::t(
                "No matches yet — copy an LCSC part number and it appears here.",
                "暂无匹配结果 —— 复制立创商城编号后会自动出现在这里。",
            )));
        } else {
            for (index, item) in items.iter().enumerate() {
                list = list.child(
                    div().mb(px(6.0)).child(components::row_frame(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .w_full()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(BODY))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::primary())
                                    .child(item.lcsc_id.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(components::small_button(
                                        format!("copy-matched-{index}"),
                                        locale::t("Copy", "复制"),
                                        {
                                            let id = item.lcsc_id.clone();
                                            cx.listener(
                                                move |this, _event: &ClickEvent, _window, cx| {
                                                    copy_to_clipboard(&id);
                                                    this.show_toast_success(locale::t(
                                                        "Copied",
                                                        "已复制",
                                                    ));
                                                    cx.notify();
                                                },
                                            )
                                        },
                                    ))
                                    .child(components::small_button(
                                        format!("delete-matched-{index}"),
                                        locale::t("Delete", "删除"),
                                        cx.listener(
                                            move |this, _event: &ClickEvent, _window, cx| {
                                                if let Ok(mut state) = this.state.lock() {
                                                    state.delete_matched(index);
                                                }
                                                cx.notify();
                                            },
                                        ),
                                    )),
                            ),
                    )),
                );
            }
        }
        body = body.child(list);

        // BOM settings (path + metadata language) fold away under the list.
        body = body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .gap(px(12.0))
                .child(components::hint(
                    components::small_button(
                        "toggle-bom-settings",
                        match (locale::lang(), self.show_bom_settings) {
                            (crate::ui::locale::Lang::En, false) => {
                                "BOM settings (path / language) ▾"
                            }
                            (crate::ui::locale::Lang::En, true) => {
                                "BOM settings (path / language) ▴"
                            }
                            (crate::ui::locale::Lang::Zh, false) => "BOM 设置（路径 / 语言）▾",
                            (crate::ui::locale::Lang::Zh, true) => "BOM 设置（路径 / 语言）▴",
                        }
                        .to_string(),
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.show_bom_settings = !this.show_bom_settings;
                            cx.notify();
                        }),
                    ),
                    locale::t(
                        "Change the BOM file path and metadata language",
                        "修改 BOM 文件路径与元数据语言",
                    ),
                    HintArea::StatusBar,
                    cx,
                )),
        );
        if self.show_bom_settings {
            body = body.child(self.bom_settings_rows(window, cx));
        }

        components::section_fill(body).into_any_element()
    }

    /// BOM export path + metadata language, the two settings the BOM buttons
    /// use.
    fn bom_settings_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let bom_language = self
            .state
            .lock()
            .map(|state| state.bom_language.clone())
            .unwrap_or_default();
        let path_input = self.input(InputSlot::MatchedPath, window, cx);

        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(components::fixed_label(locale::t(
                        "BOM export path:",
                        "BOM 导出路径:",
                    )))
                    .child(div().flex_1().child(components::form_input(&path_input)))
                    .child(components::button(
                        "browse-save-csv",
                        locale::t("Browse", "浏览"),
                        true,
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.start_file_dialog(FileDialogKind::SaveCsv, cx);
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(components::fixed_label(locale::t(
                        "Metadata language:",
                        "元数据语言:",
                    )))
                    .child(components::selectable(
                        "bom-chinese",
                        locale::t("Chinese", "中文"),
                        bom_language != "english",
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            if let Ok(mut state) = this.state.lock() {
                                state.set_bom_language("chinese".to_string());
                            }
                            this.mark_config_dirty();
                            cx.notify();
                        }),
                    ))
                    .child(components::selectable(
                        "bom-english",
                        locale::t("English", "英文"),
                        bom_language == "english",
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            if let Ok(mut state) = this.state.lock() {
                                state.set_bom_language("english".to_string());
                            }
                            this.mark_config_dirty();
                            cx.notify();
                        }),
                    )),
            )
    }

    /// The bottom line: the manual-import toggle/reveal and the primary “next:
    /// export” action.
    fn collect_footer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let count = self
            .state
            .lock()
            .map(|state| state.matched.len())
            .unwrap_or(0);
        div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .flex_shrink_0()
            .gap(px(12.0))
            .child(components::hint(
                components::button(
                    "toggle-manual-import",
                    match (locale::lang(), self.show_manual_import) {
                        (crate::ui::locale::Lang::En, false) => {
                            "＋ Manual import / paste IDs ▾".to_string()
                        }
                        (crate::ui::locale::Lang::En, true) => "Manual import ▴".to_string(),
                        (crate::ui::locale::Lang::Zh, false) => {
                            "＋ 手动导入 / 粘贴编号 ▾".to_string()
                        }
                        (crate::ui::locale::Lang::Zh, true) => "手动导入 ▴".to_string(),
                    },
                    true,
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        this.show_manual_import = !this.show_manual_import;
                        cx.notify();
                    }),
                ),
                locale::t(
                    "Paste or type LCSC part numbers to add them by hand",
                    "粘贴或输入立创编号，手动添加到列表",
                ),
                HintArea::StatusBar,
                cx,
            ))
            .child(div().flex_1())
            .child(components::hint(
                components::primary_button(
                    "next-export",
                    match locale::lang() {
                        crate::ui::locale::Lang::En => {
                            format!("Next: export EDA libraries ({count}) →")
                        }
                        crate::ui::locale::Lang::Zh => {
                            format!("下一步：导出 EDA 库 ({count}) →")
                        }
                    },
                    count > 0,
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        this.page = Page::Export;
                        cx.notify();
                    }),
                ),
                if count > 0 {
                    locale::t(
                        "Go to the export page with this list",
                        "带着当前匹配列表前往导出页",
                    )
                } else {
                    locale::t(
                        "Collect at least one LCSC part number first",
                        "请先收集至少一个立创编号",
                    )
                },
                HintArea::StatusBar,
                cx,
            ))
            .into_any_element()
    }

    fn import_ids(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.import_input.read(cx).value().to_string();
        let count = self
            .state
            .lock()
            .map(|mut state| {
                let imported = crate::extract::extract_lcsc_ids(&text);
                let count = imported.len();
                state.import_text(text);
                count
            })
            .unwrap_or(0);
        self.manual_import_status = Some(if count == 0 {
            ManualImportStatus::NoIds
        } else {
            ManualImportStatus::Imported(count)
        });
        self.import_input
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    fn copy_ids(&mut self, cx: &mut Context<Self>) {
        let ids = self
            .state
            .lock()
            .map(|state| state.get_unique_ids())
            .unwrap_or_default();
        if ids.is_empty() {
            self.show_toast_info(locale::t("No IDs to copy", "没有可复制的 ID"));
        } else {
            copy_to_clipboard(&ids.join("\n"));
            let count = ids.len();
            let message = match locale::lang() {
                crate::ui::locale::Lang::En => format!("Copied {count} IDs"),
                crate::ui::locale::Lang::Zh => format!("已复制 {count} 个 ID"),
            };
            self.show_toast_success(message);
        }
        cx.notify();
    }
}
