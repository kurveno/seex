//! The Libraries page (`库管理`): pick a folder, let seex scan the Altium,
//! KiCad and Cadence libraries inside, inspect their parts, remove a part from
//! a library, or send parts / the library back to Export.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::*;
use gpui_component::scroll::ScrollableElement as _;

use crate::library_catalog::{LibraryEntry, LibraryPart};
use crate::ui::app::{FileDialogKind, HintArea, InputSlot, Page, SeexUi, copy_to_clipboard};
use crate::ui::{components, locale, theme};

const BODY: f32 = 20.0;
const SMALL: f32 = 14.0;
const LIST_PANEL_WIDTH: f32 = 360.0;

fn target_label(target: &str) -> &'static str {
    match target {
        "kicad" => "KiCad",
        "cadence" => "Cadence",
        _ => "Altium",
    }
}

fn target_color(target: &str) -> Rgba {
    match target {
        "kicad" => theme::success(),
        "cadence" => theme::accent(),
        _ => theme::primary(),
    }
}

fn checkbox(
    id: impl Into<ElementId>,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(26.0))
        .flex_shrink_0()
        .rounded(px(7.0))
        .bg(if checked {
            theme::primary()
        } else {
            theme::field_bg()
        })
        .border(px(theme::BORDER_SM))
        .border_color(theme::border())
        .cursor_pointer()
        .text_size(px(17.0))
        .text_color(if checked {
            theme::white()
        } else {
            theme::text_color()
        })
        .child(if checked { "✓" } else { "" })
        .on_click(on_click)
}

fn danger_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let element = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(36.0))
        .px(px(14.0))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::danger())
        .border(px(theme::BORDER))
        .border_color(theme::border())
        .shadow(theme::shadow_sm())
        .font(crate::ui::fonts::display_font())
        .text_size(px(18.0))
        .text_color(theme::white())
        .cursor_pointer()
        .child(label.into());
    if enabled {
        element
            .hover(|style| style.opacity(0.88))
            .on_click(on_click)
    } else {
        element.opacity(0.5)
    }
}

fn count_parts(count: usize) -> String {
    match locale::lang() {
        crate::ui::locale::Lang::En => {
            format!("{count} {}", if count == 1 { "part" } else { "parts" })
        }
        crate::ui::locale::Lang::Zh => format!("{count} 个元件"),
    }
}

fn count_libraries(count: usize) -> String {
    match locale::lang() {
        crate::ui::locale::Lang::En => format!(
            "{count} {}",
            if count == 1 { "library" } else { "libraries" }
        ),
        crate::ui::locale::Lang::Zh => format!("{count} 个库"),
    }
}

fn count_components(count: usize) -> String {
    match locale::lang() {
        crate::ui::locale::Lang::En => {
            format!(
                "{count} {}",
                if count == 1 {
                    "component"
                } else {
                    "components"
                }
            )
        }
        crate::ui::locale::Lang::Zh => format!("{count} 个元件"),
    }
}

fn compact_label(label: impl Into<SharedString>) -> Div {
    div()
        .w(px(132.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .text_size(px(BODY))
        .text_color(theme::muted())
        .child(label.into())
}

fn part_matches(part: &LibraryPart, query: &str) -> bool {
    part.id.to_lowercase().contains(query)
        || part.name.to_lowercase().contains(query)
        || part.description.to_lowercase().contains(query)
}

fn entry_matches(entry: &LibraryEntry, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    entry.name.to_lowercase().contains(query)
        || entry
            .directory
            .to_string_lossy()
            .to_lowercase()
            .contains(query)
        || entry.parts.iter().any(|part| part_matches(part, query))
}

fn chosen_parts<'a>(entry: &'a LibraryEntry, checked: &BTreeSet<String>) -> Vec<&'a LibraryPart> {
    if checked.is_empty() {
        entry.parts.iter().collect()
    } else {
        entry
            .parts
            .iter()
            .filter(|part| checked.contains(&part.key()))
            .collect()
    }
}

fn chosen_ids(entry: &LibraryEntry, checked: &BTreeSet<String>) -> Vec<String> {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for part in chosen_parts(entry, checked) {
        let id = part.id.trim();
        if !id.is_empty() {
            ids.insert(id.to_ascii_uppercase());
        }
    }
    ids.into_iter().collect()
}

fn location_text(entry: &LibraryEntry, root: &str) -> String {
    if !root.trim().is_empty()
        && let Ok(relative) = entry.directory.strip_prefix(Path::new(root.trim()))
    {
        let text = relative.to_string_lossy().replace('\\', "/");
        if text.is_empty() {
            return ".".to_string();
        }
        return text;
    }
    crate::monitor::normalize_path_string(&entry.directory.to_string_lossy())
}

impl SeexUi {
    pub(crate) fn libraries_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.library_folder.trim().is_empty()
            && !self.library_catalog_loaded
            && !self
                .library_scan
                .lock()
                .map(|scan| scan.running)
                .unwrap_or(false)
        {
            self.begin_library_scan();
        }
        if self.library_remove_confirm && self.library_part_checked.is_empty() {
            self.library_remove_confirm = false;
        }

        let folder = self.library_folder.trim().to_string();
        let folder_bar = if folder.is_empty() {
            None
        } else {
            Some(self.library_folder_bar(cx))
        };

        let body = if folder.is_empty() {
            components::section_fill(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h_full()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(26.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::text_color())
                            .child(locale::t(
                                "Choose a folder with your libraries",
                                "选择一个存放库的文件夹",
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(BODY))
                            .text_color(theme::muted())
                            .child(locale::t(
                                "seex scans Altium, KiCad and Cadence libraries inside it and shows them here.",
                                "seex 会扫描里面的 Altium、KiCad 和 Cadence 库并列出来。",
                            )),
                    )
                    .child(components::primary_button(
                        "library-empty-choose",
                        locale::t("Choose library folder…", "选择库文件夹…"),
                        true,
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.start_file_dialog(FileDialogKind::LibraryFolder, cx);
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
        } else if !Path::new(&folder).is_dir() {
            components::section_fill(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h_full()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(26.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::text_color())
                            .child(locale::t("That folder does not exist", "这个文件夹不存在")),
                    )
                    .child(
                        div()
                            .text_size(px(BODY))
                            .text_color(theme::muted())
                            .child(locale::t(
                                "Choose another folder above.",
                                "请在上方重新选择文件夹。",
                            )),
                    ),
            )
            .into_any_element()
        } else if !self.library_catalog_loaded {
            components::section_fill(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .h_full()
                    .min_h(px(0.0))
                    .gap(px(8.0))
                    .child(components::panel_title(locale::t("Libraries", "库")))
                    .child(components::empty_state(locale::t(
                        "Scanning the folder for libraries…",
                        "正在扫描文件夹里的库…",
                    ))),
            )
            .into_any_element()
        } else {
            let list = self.library_list_panel(window, cx);
            let detail = if self.library_merge_open {
                self.library_merge_panel(window, cx)
            } else {
                self.library_detail_panel(cx)
            };
            div()
                .flex()
                .flex_row()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(LIST_PANEL_WIDTH))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .min_h(px(0.0))
                        .child(list),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .min_h(px(0.0))
                        .child(detail),
                )
                .into_any_element()
        };

        let mut page = div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .gap(px(10.0));
        if let Some(bar) = folder_bar {
            page = page.child(bar);
        }
        page.child(body).into_any_element()
    }

    fn library_folder_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let folder = crate::monitor::normalize_path_string(self.library_folder.trim());
        let has_folder = !folder.is_empty();
        let path_text = if has_folder {
            folder.clone()
        } else {
            locale::t(
                "No folder chosen yet — pick where your libraries live",
                "还没有选择文件夹 —— 选一个存放库的目录",
            )
            .to_string()
        };
        let path_color = if has_folder {
            theme::text_color()
        } else {
            theme::muted()
        };
        let choose = if has_folder {
            components::button(
                "library-choose-folder",
                locale::t("Choose folder…", "选择文件夹…"),
                true,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    this.start_file_dialog(FileDialogKind::LibraryFolder, cx);
                    cx.notify();
                }),
            )
        } else {
            components::primary_button(
                "library-choose-folder",
                locale::t("Choose folder…", "选择文件夹…"),
                true,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    this.start_file_dialog(FileDialogKind::LibraryFolder, cx);
                    cx.notify();
                }),
            )
        };
        let refresh = components::hint(
            components::button(
                "library-refresh",
                locale::t("Rescan", "重新扫描"),
                has_folder,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    this.begin_library_scan();
                    cx.notify();
                }),
            ),
            if has_folder {
                locale::t("Scan this folder again", "重新扫描这个文件夹")
            } else {
                locale::t("Choose a folder first", "请先选择文件夹")
            },
            HintArea::StatusBar,
            cx,
        );

        components::section(
            div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(SMALL))
                                .text_color(theme::muted())
                                .child(locale::t("Scan folder", "扫描文件夹")),
                        )
                        .child(
                            div()
                                .text_size(px(BODY))
                                .font_weight(FontWeight::BOLD)
                                .text_color(path_color)
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(path_text),
                        ),
                )
                .child(div().flex_shrink_0().child(choose))
                .child(div().flex_shrink_0().child(refresh)),
        )
        .into_any_element()
    }

    fn library_list_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let query = self.library_query.trim().to_lowercase();
        let filter = self.library_target_filter.clone();
        let entries: Vec<LibraryEntry> = self
            .library_catalog
            .iter()
            .filter(|entry| {
                (filter == "all" || entry.target == filter) && entry_matches(entry, &query)
            })
            .cloned()
            .collect();
        let checked_count = self.library_checked.len();
        let root = self.library_folder.trim().to_string();
        let search = self.input(InputSlot::LibrarySearch, window, cx);
        let search_input = components::form_input_compact(&search);

        let mut list = div()
            .id("library-list")
            .flex()
            .flex_col()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .gap(px(6.0))
            .overflow_y_scrollbar();

        if entries.is_empty() {
            let message = if self.library_catalog.is_empty() {
                locale::t(
                    "No libraries found in this folder.",
                    "这个文件夹里没有找到库。",
                )
            } else {
                locale::t("No library matches this search.", "没有匹配的库。")
            };
            list = list.child(components::empty_state(message));
        }

        for entry in &entries {
            let selected = self.library_selected.as_deref() == Some(&entry.key);
            let checked = self.library_checked.contains(&entry.key);
            let key_for_check = entry.key.clone();
            let key_for_select = entry.key.clone();
            let location = location_text(entry, &root);
            let summary = format!(
                "{} · {}",
                target_label(&entry.target),
                count_parts(entry.parts.len())
            );
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .gap(px(8.0))
                .pr(px(16.0))
                .child(components::hint(
                    checkbox(
                        format!("lib-check-{}", entry.key),
                        checked,
                        cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                            if this.library_checked.contains(&key_for_check) {
                                this.library_checked.remove(&key_for_check);
                            } else {
                                this.library_checked.insert(key_for_check.clone());
                            }
                            cx.notify();
                        }),
                    ),
                    locale::t(
                        "Tick libraries to merge them into a new one",
                        "勾选多个库，可合并成一个新库",
                    ),
                    HintArea::StatusBar,
                    cx,
                ))
                .child(
                    div()
                        .id(format!("lib-row-{}", entry.key))
                        .flex()
                        .flex_row()
                        .items_center()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(8.0))
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(theme::RADIUS_SM))
                        .bg(if selected {
                            theme::widget_hover_bg()
                        } else {
                            theme::row_bg()
                        })
                        .border(px(theme::BORDER_SM))
                        .border_color(theme::border())
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                            this.library_selected = Some(key_for_select.clone());
                            this.library_part_checked.clear();
                            this.library_remove_confirm = false;
                            this.library_merge_open = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(1.0))
                                .child(
                                    div()
                                        .text_size(px(BODY))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(theme::text_color())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(entry.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(SMALL))
                                        .text_color(theme::muted())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(summary),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme::muted())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(location),
                                ),
                        )
                        .child(div().flex_shrink_0().child(components::chip(
                            target_label(&entry.target),
                            target_color(&entry.target),
                        ))),
                );
            if !entry.failed_ids.is_empty() {
                row = row.child(components::chip(
                    format!("{}!", entry.failed_ids.len()),
                    theme::danger(),
                ));
            }
            list = list.child(row);
        }

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .gap(px(8.0))
            .child(components::panel_title(locale::t("Libraries", "库")))
            .child(components::count_chip(entries.len(), theme::primary()))
            .child(div().flex_1());
        let filter_row = div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .gap(px(6.0))
            .children(
                [
                    ("lib-filter-all", "All", "全部", "all"),
                    ("lib-filter-altium", "Altium", "Altium", "altium"),
                    ("lib-filter-kicad", "KiCad", "KiCad", "kicad"),
                    ("lib-filter-cadence", "Cadence", "Cadence", "cadence"),
                ]
                .into_iter()
                .map(|(id, en, zh, value)| {
                    let value = value.to_string();
                    let selected = filter == value;
                    let click_value = value.clone();
                    div().flex_1().min_w(px(0.0)).child(
                        div()
                            .id(id)
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(30.0))
                            .w_full()
                            .rounded(px(theme::RADIUS_SM))
                            .border(px(theme::BORDER_SM))
                            .border_color(theme::border())
                            .bg(if selected {
                                theme::primary()
                            } else {
                                theme::field_bg()
                            })
                            .text_size(px(SMALL))
                            .text_color(if selected {
                                theme::white()
                            } else {
                                theme::text_color()
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                                this.library_target_filter = click_value.clone();
                                this.library_catalog_loaded = true;
                                cx.notify();
                            }))
                            .child(locale::t(en, zh)),
                    )
                }),
            );

        let mut body = div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .gap(px(8.0))
            .child(header)
            .child(search_input)
            .child(filter_row)
            .child(list);
        if !self.library_catalog.is_empty() {
            body = body.child(components::hint(
                components::button(
                    "library-merge-open",
                    match locale::lang() {
                        crate::ui::locale::Lang::En => {
                            format!("Merge ticked ({checked_count})…")
                        }
                        crate::ui::locale::Lang::Zh => {
                            format!("合并勾选 ({checked_count})…")
                        }
                    },
                    checked_count >= 2,
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        let first = this
                            .library_checked
                            .iter()
                            .filter_map(|key| {
                                this.library_catalog.iter().find(|entry| &entry.key == key)
                            })
                            .next()
                            .cloned();
                        if let Some(first) = first {
                            this.library_merge_name = format!("{}_merged", first.name.trim());
                            this.library_merge_folder = crate::monitor::normalize_path_string(
                                &first.directory.to_string_lossy(),
                            );
                            this.refresh_input(InputSlot::LibraryMergeName);
                            this.refresh_input(InputSlot::LibraryMergeFolder);
                            this.library_merge_open = true;
                            this.library_remove_confirm = false;
                            cx.notify();
                        }
                    }),
                ),
                if checked_count >= 2 {
                    locale::t(
                        "Combine the ticked libraries into a new library (sources kept)",
                        "把勾选的库合并成一个新库（源库保留）",
                    )
                } else {
                    locale::t(
                        "Tick at least two libraries to merge them",
                        "勾选至少两个库才能合并",
                    )
                },
                HintArea::StatusBar,
                cx,
            ));
        }
        components::section_fill(body).into_any_element()
    }

    fn library_detail_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let entry = self
            .library_selected
            .as_ref()
            .and_then(|key| self.library_catalog.iter().find(|entry| &entry.key == key))
            .cloned();
        let Some(entry) = entry else {
            let message = if self.library_catalog.is_empty() {
                locale::t(
                    "Pick another folder above, or export a library first.",
                    "在上方换一个文件夹，或者先去导出一个库。",
                )
            } else {
                locale::t(
                    "Select a library on the left to see its components.",
                    "在左侧选择一个库，查看里面的元件。",
                )
            };
            return components::section_fill(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .h_full()
                    .min_h(px(0.0))
                    .gap(px(8.0))
                    .child(components::panel_title(locale::t(
                        "Library details",
                        "库详情",
                    )))
                    .child(components::empty_state(message)),
            )
            .into_any_element();
        };

        let query = self.library_query.trim().to_lowercase();
        let all_parts = &entry.parts;
        let has_match =
            !query.is_empty() && all_parts.iter().any(|part| part_matches(part, &query));
        let visible_parts: Vec<(usize, &LibraryPart)> = all_parts
            .iter()
            .enumerate()
            .filter(|(_, part)| !has_match || part_matches(part, &query))
            .collect();
        let checked = self.library_part_checked.clone();
        let selected_parts = entry
            .parts
            .iter()
            .filter(|part| checked.contains(&part.key()))
            .count();
        let has_ids = entry.parts.iter().any(|part| !part.id.trim().is_empty());
        let id_width = 96.0_f32;
        let name_width = if has_ids { 170.0_f32 } else { 240.0_f32 };
        let path_text = crate::monitor::normalize_path_string(&entry.directory.to_string_lossy());
        let read_only = entry.target == "cadence";

        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_wrap()
            .w_full()
            .gap(px(8.0))
            .child(components::panel_title(entry.name.clone()))
            .child(components::chip(
                target_label(&entry.target),
                target_color(&entry.target),
            ))
            .child(components::count_chip(entry.parts.len(), theme::primary()));
        if !entry.failed_ids.is_empty() {
            header = header.child(components::chip(
                match locale::lang() {
                    crate::ui::locale::Lang::En => {
                        format!("{} failed", entry.failed_ids.len())
                    }
                    crate::ui::locale::Lang::Zh => {
                        format!("{} 失败", entry.failed_ids.len())
                    }
                },
                theme::danger(),
            ));
        }
        header = header.child(div().flex_1());
        if entry.target == "kicad" {
            let name = entry.name.clone();
            let dir = entry.directory.clone();
            header = header.child(components::hint(
                components::button(
                    "library-register-kicad",
                    locale::t("Register in KiCad", "注册到 KiCad"),
                    true,
                    cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                        match crate::kicad::register::register_library(&name, &dir) {
                            Some(note) => {
                                if note.to_ascii_lowercase().contains("not registered") {
                                    this.show_toast_error(note);
                                } else {
                                    this.show_toast_success(note);
                                }
                            }
                            None => this.show_toast_info(locale::t(
                                "No KiCad configuration found.",
                                "未找到 KiCad 配置。",
                            )),
                        }
                        cx.notify();
                    }),
                ),
                locale::t(
                    "Write this library into KiCad's variable and library tables",
                    "把这个库写入 KiCad 的变量与库表",
                ),
                HintArea::StatusBar,
                cx,
            ));
        }
        {
            let path = path_text.clone();
            header = header.child(components::hint(
                components::button(
                    "library-open-folder",
                    locale::t("Open folder", "打开文件夹"),
                    true,
                    cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                        if let Err(error) = crate::ui::pages::export::open_folder(&path) {
                            this.show_toast_error(format!(
                                "{}{error}",
                                locale::t("Folder not found: ", "目录不存在：")
                            ));
                        }
                        cx.notify();
                    }),
                ),
                locale::t(
                    "Open this library's folder in the file manager",
                    "在文件管理器中打开这个库的文件夹",
                ),
                HintArea::StatusBar,
                cx,
            ));
        }

        // ---- main actions ----
        let chosen = chosen_ids(&entry, &checked);
        let chosen_count = chosen.len();
        let mut actions = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_wrap()
            .w_full()
            .gap(px(8.0));

        {
            let target = entry.target.clone();
            let dir_text = path_text.clone();
            let name = entry.name.clone();
            actions = actions.child(components::hint(
                components::primary_button(
                    "library-update",
                    locale::t("Add / update parts…", "添加 / 更新元件…"),
                    true,
                    cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                        if let Ok(mut state) = this.state.lock() {
                            state.set_export_target(target.clone());
                            state.set_export_output_path(dir_text.clone());
                            state.export_library_name = name.clone();
                        }
                        this.refresh_input(InputSlot::ExportPath);
                        this.refresh_input(InputSlot::LibraryName);
                        this.page = Page::Export;
                        this.show_toast_info(locale::t(
                            "Export settings point to this library — new parts will be added to it.",
                            "导出设置已指向该库，新元件会加进去。",
                        ));
                        cx.notify();
                    }),
                ),
                locale::t(
                    "Open Export with this library's target, folder and name filled in",
                    "前往导出页，并填好这个库的目标、目录与名称",
                ),
                HintArea::StatusBar,
                cx,
            ));
        }
        {
            let joined = chosen.join("\n");
            actions = actions.child(components::hint(
                components::button(
                    "library-copy-ids",
                    match locale::lang() {
                        crate::ui::locale::Lang::En => format!("Copy IDs ({chosen_count})"),
                        crate::ui::locale::Lang::Zh => format!("复制编号 ({chosen_count})"),
                    },
                    !chosen.is_empty(),
                    cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                        if joined.trim().is_empty() {
                            this.show_toast_info(locale::t("No IDs to copy", "没有可复制的编号"));
                        } else {
                            copy_to_clipboard(&joined);
                            let count = chosen_count;
                            this.show_toast_success(match locale::lang() {
                                crate::ui::locale::Lang::En => format!("Copied {count} IDs"),
                                crate::ui::locale::Lang::Zh => format!("已复制 {count} 个编号"),
                            });
                        }
                        cx.notify();
                    }),
                ),
                if chosen.is_empty() {
                    locale::t(
                        "These components have no LCSC IDs to copy",
                        "这些元件没有立创编号可复制",
                    )
                } else {
                    locale::t(
                        "Copies the ticked parts (or all parts when none is ticked)",
                        "复制勾选的编号（未勾选时复制全部）",
                    )
                },
                HintArea::StatusBar,
                cx,
            ));
        }
        {
            let joined = chosen.join("\n");
            let count = chosen.len();
            actions = actions.child(components::hint(
                components::button(
                    "library-send-collect",
                    locale::t("Send to Collect", "发送到收集"),
                    !chosen.is_empty(),
                    cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                        if joined.trim().is_empty() {
                            return;
                        }
                        if let Ok(mut state) = this.state.lock() {
                            state.import_text(joined.clone());
                        }
                        this.page = Page::Monitor;
                        this.show_toast_success(match locale::lang() {
                            crate::ui::locale::Lang::En => {
                                format!("Sent {count} IDs to Collect")
                            }
                            crate::ui::locale::Lang::Zh => {
                                format!("已把 {count} 个编号发送到收集列表")
                            }
                        });
                        cx.notify();
                    }),
                ),
                if chosen.is_empty() {
                    locale::t(
                        "These components have no LCSC IDs to send",
                        "这些元件没有立创编号可发送",
                    )
                } else {
                    locale::t(
                        "Put the ticked parts (or all) into the Collect list",
                        "把勾选的（或全部）编号发到收集列表",
                    )
                },
                HintArea::StatusBar,
                cx,
            ));
        }

        // ---- parts table ----
        let visible_keys: Vec<String> = visible_parts.iter().map(|(_, part)| part.key()).collect();
        let visible_all_selected =
            !visible_keys.is_empty() && visible_keys.iter().all(|key| checked.contains(key));
        let select_all_keys = visible_keys.clone();
        let mut table_header = div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .gap(px(8.0))
            .px(px(4.0))
            .pr(px(16.0))
            .child(checkbox(
                "library-part-check-all",
                visible_all_selected,
                cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                    let all = select_all_keys
                        .iter()
                        .all(|key| this.library_part_checked.contains(key));
                    for key in &select_all_keys {
                        if all {
                            this.library_part_checked.remove(key);
                        } else {
                            this.library_part_checked.insert(key.clone());
                        }
                    }
                    this.library_remove_confirm = false;
                    cx.notify();
                }),
            ))
            .child(if has_ids {
                div()
                    .w(px(id_width))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_size(px(SMALL))
                    .text_color(theme::muted())
                    .child(locale::t("ID", "编号"))
                    .into_any_element()
            } else {
                div().into_any_element()
            })
            .child(
                div()
                    .w(px(name_width))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .text_size(px(SMALL))
                    .text_color(theme::muted())
                    .child(locale::t("Name", "名称")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .whitespace_nowrap()
                    .text_size(px(SMALL))
                    .text_color(theme::muted())
                    .child(locale::t("Description", "描述")),
            );
        if selected_parts > 0 {
            let remove_label = match locale::lang() {
                crate::ui::locale::Lang::En => format!("Remove ({selected_parts})…"),
                crate::ui::locale::Lang::Zh => format!("移除 ({selected_parts})…"),
            };
            if read_only {
                table_header = table_header.child(components::hint(
                    danger_button("library-remove-open", &remove_label, false, |_, _, _| {}),
                    locale::t(
                        "Cadence libraries can only be read here",
                        "Cadence 库在这里只能查看，不能直接修改",
                    ),
                    HintArea::StatusBar,
                    cx,
                ));
            } else {
                table_header = table_header.child(components::hint(
                    danger_button(
                        "library-remove-open",
                        &remove_label,
                        true,
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.library_remove_confirm = true;
                            cx.notify();
                        }),
                    ),
                    locale::t(
                        "Remove the ticked components from this library",
                        "把这个库里勾选的元件移除",
                    ),
                    HintArea::StatusBar,
                    cx,
                ));
            }
        }

        let mut rows = div()
            .id("library-parts")
            .flex()
            .flex_col()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scrollbar();
        if visible_parts.is_empty() {
            rows = rows.child(components::empty_state(locale::t(
                "No components in this library.",
                "这个库里还没有元件。",
            )));
        }
        for (index, part) in &visible_parts {
            let row_key = part.key();
            let part_checked = checked.contains(&row_key);
            let toggle_key = row_key.clone();
            let mut row = div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .gap(px(8.0))
                .px(px(4.0))
                .pr(px(16.0))
                .py(px(4.0))
                .rounded(px(theme::RADIUS_SM))
                .border_b(px(1.0))
                .border_color(theme::subtle_border())
                .child(checkbox(
                    format!("library-part-{index}"),
                    part_checked,
                    cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                        if this.library_part_checked.contains(&toggle_key) {
                            this.library_part_checked.remove(&toggle_key);
                        } else {
                            this.library_part_checked.insert(toggle_key.clone());
                        }
                        this.library_remove_confirm = false;
                        cx.notify();
                    }),
                ))
                .child(if has_ids {
                    div()
                        .w(px(id_width))
                        .flex_shrink_0()
                        .text_size(px(BODY))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::primary())
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(if part.id.trim().is_empty() {
                            "—".to_string()
                        } else {
                            part.id.clone()
                        })
                        .into_any_element()
                } else {
                    div().into_any_element()
                })
                .child(
                    div()
                        .w(px(name_width))
                        .flex_shrink_0()
                        .text_size(px(BODY))
                        .text_color(theme::text_color())
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(if part.name.trim().is_empty() {
                            "—".to_string()
                        } else {
                            part.name.clone()
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(BODY))
                        .text_color(theme::muted())
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(part.description.clone()),
                );
            if part.failed {
                row = row.child(components::chip(
                    locale::t("failed", "失败"),
                    theme::danger(),
                ));
            }
            rows = rows.child(row);
        }

        let confirm_bar = if self.library_remove_confirm && selected_parts > 0 && !read_only {
            let entry_for_remove = entry.clone();
            let parts_for_remove: Vec<LibraryPart> = entry
                .parts
                .iter()
                .filter(|part| checked.contains(&part.key()))
                .cloned()
                .collect();
            let ids_count = parts_for_remove.len();
            let name = entry.name.clone();
            let entry_key = entry.key.clone();
            let removed_keys: BTreeSet<String> =
                parts_for_remove.iter().map(|part| part.key()).collect();
            let removed_ids: BTreeSet<String> = parts_for_remove
                .iter()
                .filter_map(|part| {
                    let id = part.id.trim().to_ascii_uppercase();
                    (!id.is_empty()).then_some(id)
                })
                .collect();
            Some(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .gap(px(10.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(theme::RADIUS_SM))
                    .bg(theme::chip_bg(theme::danger()))
                    .border(px(theme::BORDER_SM))
                    .border_color(theme::danger())
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(SMALL))
                            .text_color(theme::text_color())
                            .child(match locale::lang() {
                                crate::ui::locale::Lang::En => format!(
                                    "Remove {} from {name}? Their symbol and matching footprint files (if present) are deleted from disk; this cannot be undone.",
                                    count_components(ids_count)
                                ),
                                crate::ui::locale::Lang::Zh => format!(
                                    "从 {name} 移除 {} 吗？对应的符号和封装文件会从磁盘删除，操作不可撤销。",
                                    count_components(ids_count)
                                ),
                            }),
                    )
                    .child(components::button(
                        "library-remove-cancel",
                        locale::t("Cancel", "取消"),
                        true,
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.library_remove_confirm = false;
                            cx.notify();
                        }),
                    ))
                    .child(danger_button(
                        "library-remove-confirm",
                        locale::t("Remove now", "确认移除"),
                        true,
                        cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                            match crate::library_edit::remove_parts(
                                &entry_for_remove,
                                &parts_for_remove,
                            ) {
                                Ok(_) => {
                                    // Update the open library in place; no full
                                    // rescan, so the page and selection stay put.
                                    if let Some(current) = this
                                        .library_catalog
                                        .iter_mut()
                                        .find(|entry| entry.key == entry_key)
                                    {
                                        current
                                            .parts
                                            .retain(|part| !removed_keys.contains(&part.key()));
                                        current.failed_ids.retain(|id| {
                                            !removed_ids.contains(&id.trim().to_ascii_uppercase())
                                        });
                                        current.files.retain(|path| path.exists());
                                    }
                                    this.library_part_checked
                                        .retain(|key| !removed_keys.contains(key));
                                    this.library_remove_confirm = false;
                                    this.show_toast_success(match locale::lang() {
                                        crate::ui::locale::Lang::En => format!(
                                            "Removed {} from {name}",
                                            count_components(ids_count)
                                        ),
                                        crate::ui::locale::Lang::Zh => format!(
                                            "已从 {name} 移除 {}",
                                            count_components(ids_count)
                                        ),
                                    });
                                }
                                Err(error) => {
                                    this.library_remove_confirm = false;
                                    this.show_toast_error(error.to_string());
                                }
                            }
                            cx.notify();
                        }),
                    )),
            )
        } else {
            None
        };

        let path_hint = if entry.has_manifest {
            locale::t("exported by seex", "seex 导出")
        } else {
            locale::t("found on disk", "本地发现")
        };
        let mut body = div()
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .gap(px(8.0))
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(SMALL))
                            .text_color(theme::muted())
                            .child(if entry.exported_at.is_empty() {
                                format!("{path_text}  ·  {}", locale::t(path_hint, path_hint))
                            } else {
                                format!(
                                    "{path_text}  ·  {}  ·  {}",
                                    locale::t(path_hint, path_hint),
                                    entry.exported_at
                                )
                            }),
                    ),
            )
            .child(actions);
        if let Some(bar) = confirm_bar {
            body = body.child(bar);
        }
        if read_only {
            body = body.child(
                div()
                    .text_size(px(SMALL))
                    .text_color(theme::muted())
                    .child(locale::t(
                        "Cadence libraries can only be viewed here. Use OrCAD Capture to edit them.",
                        "Cadence 库在这里只能查看；需要修改请在 OrCAD Capture 里操作。",
                    )),
            );
        }
        body = body
            .child(div().w_full().h(px(1.0)).bg(theme::subtle_border()))
            .child(table_header)
            .child(rows);

        components::section_fill(body).into_any_element()
    }

    fn library_merge_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sources: Vec<LibraryEntry> = self
            .library_checked
            .iter()
            .filter_map(|key| self.library_catalog.iter().find(|entry| &entry.key == key))
            .cloned()
            .collect();
        let same_target = sources.len() >= 2
            && sources
                .windows(2)
                .all(|pair| pair[0].target == pair[1].target);
        let target = sources
            .first()
            .map(|entry| entry.target.clone())
            .unwrap_or_default();
        let mut id_counts: BTreeMap<String, usize> = BTreeMap::new();
        for source in &sources {
            for id in source.part_ids() {
                *id_counts.entry(id).or_default() += 1;
            }
        }
        let duplicates = id_counts.values().filter(|count| **count > 1).count();
        let task = self
            .library_task
            .lock()
            .map(|task| task.clone())
            .unwrap_or_default();
        let name_input = self.input(InputSlot::LibraryMergeName, window, cx);
        let folder_input = self.input(InputSlot::LibraryMergeFolder, window, cx);
        let name_ok = crate::library_catalog::valid_library_name(&self.library_merge_name);
        let folder_ok = !self.library_merge_folder.trim().is_empty();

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
                    .w_full()
                    .gap(px(8.0))
                    .child(components::panel_title(locale::t(
                        "Merge libraries",
                        "合并库",
                    )))
                    .child(components::chip(
                        target_label(&target),
                        target_color(&target),
                    ))
                    .child(div().flex_1())
                    .child(components::button(
                        "library-merge-cancel",
                        locale::t("Cancel", "取消"),
                        true,
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.library_merge_open = false;
                            cx.notify();
                        }),
                    )),
            );

        // source list
        let mut source_list = div().flex().flex_col().w_full().gap(px(4.0));
        for source in &sources {
            source_list = source_list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .gap(px(8.0))
                    .child(components::chip(
                        target_label(&source.target),
                        target_color(&source.target),
                    ))
                    .child(
                        div()
                            .text_size(px(BODY))
                            .font_weight(FontWeight::BOLD)
                            .child(source.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(SMALL))
                            .text_color(theme::muted())
                            .child(crate::monitor::normalize_path_string(
                                &source.directory.to_string_lossy(),
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(SMALL))
                            .text_color(theme::muted())
                            .child(count_parts(source.parts.len())),
                    ),
            );
        }
        body = body.child(components::section(
            div()
                .flex()
                .flex_col()
                .w_full()
                .gap(px(6.0))
                .child(components::section_header_inline(
                    locale::t("Sources", "来源库"),
                    div()
                        .text_size(px(SMALL))
                        .text_color(theme::muted())
                        .child(count_libraries(sources.len())),
                ))
                .child(source_list),
        ));

        if !same_target {
            body = body.child(
                div()
                    .text_size(px(BODY))
                    .text_color(theme::danger())
                    .child(locale::t(
                        "Only libraries of the same EDA target can be merged directly (Altium or KiCad).",
                        "只能合并相同 EDA 目标的库（Altium 或 KiCad）；Cadence 暂不支持离线合并。",
                    )),
            );
        } else {
            body = body.child(div().text_size(px(BODY)).text_color(theme::muted()).child(
                match locale::lang() {
                    crate::ui::locale::Lang::En => format!(
                        "{} duplicate part IDs will be kept once; sources stay untouched.",
                        duplicates
                    ),
                    crate::ui::locale::Lang::Zh => {
                        format!(
                            "{} 个重复编号合并后只保留一份，源库不会被修改。",
                            duplicates
                        )
                    }
                },
            ));
        }

        body = body
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .gap(px(10.0))
                    .child(compact_label(locale::t("New name:", "新库名称:")))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(components::form_input(&name_input)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .gap(px(10.0))
                    .child(compact_label(locale::t("Output folder:", "输出文件夹:")))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(components::form_input(&folder_input)),
                    )
                    .child(components::button(
                        "library-merge-browse",
                        locale::t("Browse", "浏览"),
                        true,
                        cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.start_file_dialog(FileDialogKind::LibraryMergeFolder, cx);
                            cx.notify();
                        }),
                    )),
            );

        if task.running {
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .w_full()
                    .child(components::progress_bar(
                        0.3,
                        locale::t("Merging…", "正在合并…"),
                    )),
            );
        }

        body = body.child(
            div()
                .w_full()
                .text_size(px(SMALL))
                .text_color(theme::muted())
                .child(locale::t(
                    "The merged library is written next to the output folder name; nothing existing is overwritten.",
                    "合并结果会按新库名称写到输出文件夹里；不会覆盖已有文件。",
                )),
        );

        let enabled = same_target && name_ok && folder_ok && !task.running;
        let entries_for_task = sources.clone();
        let name_for_task = self.library_merge_name.trim().to_string();
        let folder_for_task = self.library_merge_folder.trim().to_string();
        let task_state = Arc::clone(&self.library_task);
        let merged_ids: BTreeSet<String> =
            sources.iter().flat_map(|entry| entry.part_ids()).collect();
        let merged_count = merged_ids.len();
        body = body.child(div().flex().flex_row().w_full().child(components::hint(
            components::primary_button(
                "library-merge-run",
                locale::t("Merge into new library", "合并并生成新库"),
                enabled,
                cx.listener(move |_this, _event: &ClickEvent, _window, cx| {
                    let name = name_for_task.clone();
                    let folder = folder_for_task.trim().trim_matches('"').to_string();
                    let entries = entries_for_task.clone();
                    let out_dir = PathBuf::from(&folder);
                    let task = Arc::clone(&task_state);
                    let merged_name = name.clone();
                    if let Ok(mut state) = task.lock() {
                        if state.running {
                            return;
                        }
                        state.running = true;
                    }
                    let out_text = crate::monitor::normalize_path_string(&folder);
                    std::thread::spawn(move || {
                        let result =
                            crate::library_catalog::merge_libraries(&entries, &name, &out_dir);
                        if let Ok(mut state) = task.lock() {
                            state.running = false;
                            state.version += 1;
                            match result {
                                Ok(_) => {
                                    state.success = true;
                                    state.message = format!(
                                        "{}: {} — {}",
                                        locale::t("Merged into new library", "已合并为新库"),
                                        merged_name,
                                        match locale::lang() {
                                            crate::ui::locale::Lang::En => {
                                                format!("{merged_count} parts")
                                            }
                                            crate::ui::locale::Lang::Zh => {
                                                format!("{merged_count} 个元件")
                                            }
                                        }
                                    );
                                    state.out_dir = out_text;
                                }
                                Err(error) => {
                                    state.success = false;
                                    state.message = error.to_string();
                                }
                            }
                        }
                    });
                    cx.notify();
                }),
            ),
            if same_target {
                locale::t(
                    "Create the merged library (source libraries are kept)",
                    "生成合并后的新库（源库保留）",
                )
            } else {
                locale::t(
                    "Pick libraries with the same EDA target first",
                    "请选择同一个 EDA 目标的库",
                )
            },
            HintArea::StatusBar,
            cx,
        )));

        components::section_fill(body).into_any_element()
    }
}
