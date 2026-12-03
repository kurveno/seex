//! The Cadence page: the parts on the left, the preview of the selected part in
//! the middle, the export to the Cadence library on the right.
//!
//! The preview converts the part the way the export does, so the Capture
//! symbol, the Allegro footprint and the 3D model shown are what the library
//! gets.

use std::sync::Arc;

use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::*;

use crate::cadence::preview::{Camera, ModelSource};
use crate::exporter::ExportRequest;
use crate::monitor::MonitorState;
use crate::ui::app::{FileDialogKind, InputSlot, PathField, SeexUi, first_line};
use crate::ui::locale::Lang;
use crate::ui::preview::{self, ASSEMBLY, BOUND, COPPER_TOP, MASK, PreviewState, PreviewTab, SILK};
use crate::ui::{components, fonts, locale, theme};

const BODY: f32 = 20.0;
const SMALL: f32 = 14.0;
const PARTS_WIDTH: f32 = 300.0;
const EXPORT_WIDTH: f32 = 390.0;

/// The five numbers of an export result.
fn metric_values(result: &str) -> Vec<(&'static str, String)> {
    let mut metrics: Vec<(&'static str, String)> = Vec::new();
    for line in result.lines().filter(|line| !line.trim().is_empty()) {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix("Elapsed:") {
            metrics.push(("Elapsed", value.trim().to_string()));
        } else if trimmed.contains("Total:") {
            for key in ["Total", "Success", "Skipped", "Failed"] {
                if let Some((_, value)) = trimmed.split_once(&format!("{key}:")) {
                    metrics.push((
                        key,
                        value.split('|').next().unwrap_or(value).trim().to_string(),
                    ));
                }
            }
        }
    }
    metrics
}

fn metric_labels() -> [&'static str; 5] {
    match locale::lang() {
        Lang::En => ["Elapsed", "Total", "Success", "Skipped", "Failed"],
        Lang::Zh => ["耗时", "总数", "成功", "跳过", "失败"],
    }
}

fn failed_ids(result: &str) -> Vec<String> {
    result
        .lines()
        .find(|line| line.trim().to_ascii_lowercase().starts_with("failed ids:"))
        .map(crate::extract::extract_lcsc_ids)
        .unwrap_or_default()
}

/// The reason a run failed, for the page to show.
fn failure_reason(result: &str) -> Option<String> {
    let mut lines = result.lines().map(str::trim).filter(|l| !l.is_empty());
    let status = lines.clone().find(|line| line.starts_with("Status:"))?;
    if !status.to_ascii_lowercase().contains("failed") {
        return None;
    }
    lines
        .find(|line| {
            ![
                "Status:",
                "Target:",
                "Elapsed:",
                "Failed IDs:",
                "Failed ids:",
                "Targets:",
                "Output directory:",
                "Library name:",
                "Parallel:",
                "Continue on error:",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
        })
        .map(ToOwned::to_owned)
}

/// Export request for `ids` with the current settings.
pub fn cadence_request(state: &MonitorState, ui: &SeexUi, ids: Vec<String>) -> ExportRequest {
    ExportRequest {
        ids,
        target: "cadence".to_string(),
        output_path: state.export_output_path.clone(),
        mode: state.export_cadence_mode.clone(),
        merge: state.export_merge,
        append: state.export_append,
        library_name: state.export_library_name.clone(),
        parallel: state.export_parallel,
        continue_on_error: state.export_continue_on_error,
        lcsc_english: state.export_lcsc_english,
        force: state.export_force,
        schematic_stroke_color: ui.schematic_stroke_color,
        schematic_fill_color: ui.schematic_fill_color,
        cadence_root: state.export_cadence_root.clone(),
        allegro_product: state.export_allegro_product.clone(),
        cadence_olb: state.export_cadence_olb.clone(),
        cadence_footprint_dir: state.export_cadence_footprint_dir.clone(),
        cadence_padstack_dir: state.export_cadence_padstack_dir.clone(),
        cadence_model_dir: state.export_cadence_model_dir.clone(),
        cadence_keep_model_logo: state.export_cadence_keep_model_logo,
        cadence_new_library: state.export_cadence_new_library,
        remove_model_logo: state.export_remove_model_logo,
    }
}

fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(BODY))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::text_color())
        .child(text.into())
}

fn muted_text(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .text_size(px(size))
        .text_color(theme::muted())
        .child(text.into())
}

/// The filled primary button the export actions use.
fn primary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    if enabled {
        components::selectable(id, label, true, on_click)
    } else {
        components::button(id, label, false, on_click)
    }
}

impl SeexUi {
    pub(crate) fn cadence_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_row()
            .size_full()
            .min_h(px(0.0))
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(PARTS_WIDTH))
                    .flex_shrink_0()
                    .h_full()
                    .child(self.parts_panel(window, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .child(self.preview_panel(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(EXPORT_WIDTH))
                    .flex_shrink_0()
                    .h_full()
                    .gap(px(10.0))
                    .child(div().flex_shrink_0().child(self.cadence_run_panel(cx)))
                    .child(self.cadence_settings_panel(window, cx)),
            )
            .into_any_element()
    }

    // -----------------------------------------------------------------------
    // Parts

    fn parts_panel(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let items = self
            .state
            .lock()
            .map(|state| state.matched.clone())
            .unwrap_or_default();
        if self
            .selected
            .as_ref()
            .is_none_or(|id| !items.iter().any(|item| &item.lcsc_id == id))
        {
            self.selected = items.first().map(|item| item.lcsc_id.clone());
        }

        let clear: AnyElement = if self.parts_clear_confirm {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(SMALL))
                        .text_color(theme::danger())
                        .child(locale::t("Clear?", "清空？")),
                )
                .child(components::small_button(
                    "parts-clear-yes",
                    locale::t("Yes", "是"),
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        if let Ok(mut state) = this.state.lock() {
                            state.clear_all();
                        }
                        this.preview.loader.forget_all();
                        this.selected = None;
                        this.parts_clear_confirm = false;
                        cx.notify();
                    }),
                ))
                .child(components::small_button(
                    "parts-clear-no",
                    locale::t("No", "否"),
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        this.parts_clear_confirm = false;
                        cx.notify();
                    }),
                ))
                .into_any_element()
        } else {
            components::small_button(
                "parts-clear",
                locale::t("Clear", "清空"),
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    let empty = this
                        .state
                        .lock()
                        .map(|state| state.matched.is_empty())
                        .unwrap_or(true);
                    if !empty {
                        this.parts_clear_confirm = true;
                    }
                    cx.notify();
                }),
            )
            .into_any_element()
        };

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .w_full()
            .child(title(locale::t("Parts", "器件")))
            .child(components::count_chip(items.len(), theme::primary()))
            .child(div().flex_1())
            .child(components::small_button(
                "parts-copy",
                locale::t("Copy IDs", "复制 ID"),
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    let ids = this
                        .state
                        .lock()
                        .map(|state| state.get_unique_ids())
                        .unwrap_or_default();
                    if !ids.is_empty() {
                        crate::ui::app::copy_to_clipboard(&ids.join("\n"));
                        let message = match locale::lang() {
                            Lang::En => format!("Copied {} IDs", ids.len()),
                            Lang::Zh => format!("已复制 {} 个 ID", ids.len()),
                        };
                        this.show_toast_success(message);
                    }
                    cx.notify();
                }),
            ))
            .child(clear);

        let status = self.parts_import_status.map(|count| {
            if count == 0 {
                locale::t("No LCSC numbers found", "未找到立创编号").to_string()
            } else {
                format!("+{count}")
            }
        });
        let mut import_row =
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(components::button(
                    "parts-add",
                    locale::t("Add parts", "添加器件"),
                    true,
                    cx.listener(|this, _event: &ClickEvent, window, cx| {
                        let text = this.parts_input.read(cx).value().to_string();
                        let count = crate::extract::extract_lcsc_ids(&text).len();
                        if let Ok(mut state) = this.state.lock() {
                            state.import_text(text);
                        }
                        this.parts_import_status = Some(count);
                        this.parts_input
                            .update(cx, |state, cx| state.set_value("", window, cx));
                        cx.notify();
                    }),
                ));
        if let Some(status) = status {
            import_row = import_row.child(muted_text(status, SMALL));
        }

        let mut list = div().flex().flex_col().gap(px(6.0)).w_full();
        if items.is_empty() {
            list = list.child(components::empty_state(locale::t(
                "No parts yet. Copy an LCSC number anywhere (the clipboard is watched) or paste numbers above.",
                "还没有器件。在任意位置复制立创编号（会自动监听剪贴板），或在上方粘贴编号。",
            )));
        }
        for (index, item) in items.iter().enumerate() {
            let id = item.lcsc_id.clone();
            let selected = self.selected.as_deref() == Some(id.as_str());
            let (name, detail, status) = match self.preview.loader.get(&id) {
                Some(PreviewState::Ready(p)) => (
                    p.part.title.clone(),
                    p.part.footprint_name.clone(),
                    Some(theme::success()),
                ),
                Some(PreviewState::Loading) => (
                    String::new(),
                    locale::t("loading…", "加载中…").to_string(),
                    Some(theme::muted()),
                ),
                Some(PreviewState::Failed(_)) => (
                    String::new(),
                    locale::t("preview failed", "预览失败").to_string(),
                    Some(theme::danger()),
                ),
                None => (String::new(), String::new(), None),
            };

            let mut top = div().flex().flex_row().items_center().gap(px(8.0)).w_full();
            if let Some(colour) = status {
                top = top.child(div().text_size(px(SMALL)).text_color(colour).child("●"));
            }
            top = top.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(BODY))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::primary())
                    .child(id.clone()),
            );
            if !name.is_empty() {
                top = top.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(BODY))
                        .text_color(theme::text_color())
                        .child(first_line(&name, 40)),
                );
            } else {
                top = top.child(div().flex_1());
            }
            let remove_id = id.clone();
            top = top.child(
                div()
                    .id(SharedString::from(format!("part-remove-{id}")))
                    .flex_shrink_0()
                    .px(px(6.0))
                    .text_size(px(BODY))
                    .text_color(theme::muted())
                    .cursor_pointer()
                    .hover(|style| style.text_color(theme::danger()))
                    .child("×")
                    .on_click(cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                        cx.stop_propagation();
                        this.preview.loader.forget(&remove_id);
                        if this.selected.as_deref() == Some(remove_id.as_str()) {
                            this.selected = None;
                        }
                        if let Ok(mut state) = this.state.lock() {
                            if state.matched.get(index).map(|m| &m.lcsc_id) == Some(&remove_id) {
                                state.delete_matched(index);
                            }
                        }
                        cx.notify();
                    })),
            );

            let mut row = div()
                .id(SharedString::from(format!("part-row-{id}")))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(theme::RADIUS_SM))
                .bg(if selected {
                    theme::chip_bg(theme::primary())
                } else {
                    theme::row_bg()
                })
                .border(px(1.0))
                .border_color(if selected {
                    theme::primary()
                } else {
                    theme::subtle_border()
                })
                .cursor_pointer()
                .child(top);
            if !detail.is_empty() {
                row = row.child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(SMALL))
                        .text_color(theme::muted())
                        .child(detail),
                );
            }
            let select_id = id.clone();
            list = list.child(row.on_click(cx.listener(
                move |this, _event: &ClickEvent, _window, cx| {
                    this.selected = Some(select_id.clone());
                    cx.notify();
                },
            )));
        }

        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .size_full()
            .min_h(px(0.0))
            .child(header)
            .child(
                div()
                    .w_full()
                    .h(px(76.0))
                    .child(Textarea::new(&self.parts_input).h(px(76.0))),
            )
            .child(import_row)
            .child(
                div()
                    .id("parts-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .overflow_y_scroll()
                    .child(list),
            );
        components::section_fill(body).into_any_element()
    }

    // -----------------------------------------------------------------------
    // Preview

    fn preview_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(id) = self.selected.clone() else {
            return components::section_fill(
                div().size_full().flex().items_center().justify_center().px(px(24.0)).child(muted_text(
                    locale::t(
                        "Select a part to preview the Capture symbol, the Allegro footprint and the 3D model exactly as they will be exported.",
                        "选择一个器件，预览导出后的 Capture 原理图符号、Allegro 封装和 3D 模型。",
                    ),
                    BODY,
                )
                .w_full()
                .text_center()),
            )
            .into_any_element();
        };
        if self.preview.view_part.as_deref() != Some(id.as_str()) {
            self.preview.view_part = Some(id.clone());
            self.preview.reset_views();
        }
        let request = self
            .state
            .lock()
            .map(|state| cadence_request(&state, self, vec![id.clone()]))
            .ok();
        if let Some(request) = &request {
            self.preview.loader.request(&id, request);
        }

        let loaded = match self.preview.loader.get(&id) {
            Some(PreviewState::Ready(loaded)) => Arc::clone(loaded),
            Some(PreviewState::Failed(err)) => {
                let err = err.clone();
                let retry_id = id.clone();
                return components::section_fill(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(title(id.clone()))
                        .child(
                            div()
                                .text_size(px(BODY))
                                .text_color(theme::danger())
                                .child(err),
                        )
                        .child(div().child(components::button(
                            "preview-retry",
                            locale::t("Try again", "重试"),
                            true,
                            cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                                this.preview.loader.forget(&retry_id);
                                cx.notify();
                            }),
                        ))),
                )
                .into_any_element();
            }
            _ => {
                return components::section_fill(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(title(id.clone()))
                        .child(muted_text(
                            locale::t(
                                "Converting the part the way the export does…",
                                "正在按导出流程转换器件…",
                            ),
                            BODY,
                        )),
                )
                .into_any_element();
            }
        };
        let part = &loaded.part;

        // Header: what the export writes and where.
        let mut heading = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(theme::scaled_font(34.0)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text_color())
                    .child(part.title.clone()),
            )
            .child(
                div()
                    .text_size(px(BODY))
                    .text_color(theme::primary())
                    .child(part.lcsc_id.clone()),
            );
        if !part.manufacturer.is_empty() {
            heading = heading.child(muted_text(part.manufacturer.clone(), BODY));
        }

        let olb = part
            .olb
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let footprint_state = if part.footprint_exists {
            locale::t("in library, linked", "库中已有，直接关联")
        } else {
            locale::t("new", "新建")
        };
        let (model_text, model_colour) = match &part.model_source {
            ModelSource::Library(path) => (
                format!(
                    "3D {} ({}){}",
                    part.model_file,
                    path.parent()
                        .and_then(|dir| dir.file_name())
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    locale::t(", from your 3D library", "，来自你的 3D 库")
                ),
                theme::success(),
            ),
            ModelSource::EasyEda { .. } if part.model_pending => (
                locale::t("3D downloading…", "3D 下载中……").to_string(),
                theme::muted(),
            ),
            ModelSource::EasyEda { logo_removed, .. } => (
                format!(
                    "3D {} {}{}",
                    part.model_file,
                    locale::t("from EasyEDA", "来自 EasyEDA"),
                    if *logo_removed {
                        locale::t(
                            ", plain body (logo and markings removed)",
                            "，纯色本体（已去除 Logo 和丝印）",
                        )
                    } else {
                        ""
                    }
                ),
                theme::primary(),
            ),
            ModelSource::None => (
                locale::t("No 3D model", "无 3D 模型").to_string(),
                theme::danger(),
            ),
        };
        let amber = Rgba {
            r: 214.0 / 255.0,
            g: 160.0 / 255.0,
            b: 40.0 / 255.0,
            a: 1.0,
        };
        let chips = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(components::chip(
                match part.symbol.as_ref().map(Vec::len) {
                    Ok(count) if count > 1 => format!(
                        "{} {olb} ({count} {})",
                        locale::t("Symbol →", "符号 →"),
                        locale::t("parts", "个部件")
                    ),
                    _ => format!("{} {olb}", locale::t("Symbol →", "符号 →")),
                },
                theme::primary(),
            ))
            .child(components::chip(
                format!(
                    "{} {} ({footprint_state})",
                    locale::t("Footprint", "封装"),
                    part.footprint_name
                ),
                if part.footprint_exists {
                    theme::success()
                } else {
                    theme::primary()
                },
            ))
            .child(components::chip(model_text, model_colour))
            .child(if part.ipc_lands {
                components::chip(
                    locale::t("IPC-7351B, density N", "IPC-7351B，密度 N"),
                    theme::success(),
                )
            } else {
                components::chip(
                    locale::t(
                        "Manufacturer lands + IPC-7351B rules",
                        "原厂焊盘 + IPC-7351B 规则",
                    ),
                    amber,
                )
            })
            .child(components::chip(
                format!("{} / {}", part.category, part.model_category),
                theme::muted(),
            ));

        // Tabs and view tools.
        let mut tools = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(8.0));
        for (tab, label) in [
            (
                PreviewTab::Symbol,
                locale::t("Symbol (Capture)", "原理图符号 (Capture)"),
            ),
            (
                PreviewTab::Footprint,
                locale::t("Footprint (Allegro)", "封装 (Allegro)"),
            ),
            (PreviewTab::Model, locale::t("3D model", "3D 模型")),
        ] {
            tools = tools.child(components::selectable(
                SharedString::from(format!("preview-tab-{tab:?}")),
                label,
                self.preview.tab == tab,
                cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                    this.preview.tab = tab;
                    cx.notify();
                }),
            ));
        }
        tools = tools.child(div().w(px(12.0)));
        match self.preview.tab {
            PreviewTab::Footprint => {
                let layers = self.preview.layers;
                let toggles: [(u8, bool, &'static str, (u8, u8, u8)); 6] = [
                    (0, layers.copper, locale::t("Copper", "铜皮"), COPPER_TOP),
                    (1, layers.mask, locale::t("Mask", "阻焊"), MASK),
                    (2, layers.silk, locale::t("Silk", "丝印"), SILK),
                    (3, layers.assembly, locale::t("Assembly", "装配"), ASSEMBLY),
                    (4, layers.bound, locale::t("Place bound", "占位框"), BOUND),
                    (
                        5,
                        layers.numbers,
                        locale::t("Pin numbers", "引脚号"),
                        (200, 200, 200),
                    ),
                ];
                for (index, on, label, swatch) in toggles {
                    let toggle = components::selectable(
                        SharedString::from(format!("layer-{index}")),
                        label,
                        on,
                        cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                            let layers = &mut this.preview.layers;
                            let value = match index {
                                0 => &mut layers.copper,
                                1 => &mut layers.mask,
                                2 => &mut layers.silk,
                                3 => &mut layers.assembly,
                                4 => &mut layers.bound,
                                _ => &mut layers.numbers,
                            };
                            *value = !*value;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .ml(px(8.0))
                            .w(px(10.0))
                            .h(px(10.0))
                            .rounded(px(2.0))
                            .bg(preview::color(swatch)),
                    );
                    tools = tools.child(toggle);
                }
            }
            PreviewTab::Model => {
                for (index, label, yaw, pitch) in [
                    (0, locale::t("Iso", "等轴"), -0.6, 0.75),
                    (1, locale::t("Top", "顶视"), 0.0, 1.57),
                    (2, locale::t("Bottom", "底视"), 0.0, -1.55),
                    (3, locale::t("Front", "前视"), 0.0, 0.0),
                ] {
                    tools = tools.child(components::small_button(
                        SharedString::from(format!("camera-{index}")),
                        label,
                        cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                            this.preview.camera = Camera {
                                yaw,
                                pitch,
                                ..Camera::default()
                            };
                            cx.notify();
                        }),
                    ));
                }
            }
            PreviewTab::Symbol => {
                // A multi-part symbol: one button per section, as Capture names
                // them (U?A, U?B, ...).
                let count = part.symbol.as_ref().map(Vec::len).unwrap_or(0);
                if count > 1 {
                    let current = self.preview.section.min(count - 1);
                    for index in 0..count {
                        let letter = section_letter(index);
                        tools = tools.child(components::selectable(
                            SharedString::from(format!("section-{index}")),
                            format!("{} {letter}", locale::t("Part", "部件")),
                            current == index,
                            cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                                this.preview.section = index;
                                this.preview.symbol = preview::View2d::default();
                                cx.notify();
                            }),
                        ));
                    }
                }
            }
        }

        let canvas = self.preview_canvas(&loaded);
        let error = match self.preview.tab {
            PreviewTab::Symbol => part.symbol.as_ref().err().cloned(),
            PreviewTab::Footprint => part.footprint.as_ref().err().cloned(),
            PreviewTab::Model if part.model_pending => None,
            PreviewTab::Model => part.model.as_ref().err().cloned(),
        };

        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .size_full()
            .min_h(px(0.0))
            .child(heading);
        if !part.description.is_empty() {
            body = body.child(muted_text(first_line(&part.description, 140), SMALL));
        }
        body = body.child(chips);
        // What the export will change or could not settle (renamed pins, pads listed
        // as no-connects, pin numbers to fix by hand), before anything is written.
        if !part.notes.is_empty() {
            let mut notes = div()
                .id("preview-notes")
                .flex()
                .flex_col()
                .gap(px(2.0))
                .w_full()
                .max_h(px(110.0))
                .overflow_y_scroll()
                .p(px(8.0))
                .rounded(px(theme::RADIUS_SM))
                .bg(theme::field_bg())
                .child(muted_text(
                    format!(
                        "{} ({})",
                        locale::t("Export notes", "导出提示"),
                        part.notes.len()
                    ),
                    SMALL,
                ));
            for note in &part.notes {
                notes = notes.child(
                    div()
                        .text_size(px(SMALL))
                        .text_color(amber)
                        .child(note.clone()),
                );
            }
            body = body.child(notes);
        }
        body = body.child(tools);
        if part.model_pending && self.preview.tab == PreviewTab::Model {
            body = body.child(muted_text(
                locale::t(
                    "Downloading the 3D model from EasyEDA… the footprint is shown meanwhile.",
                    "正在从 EasyEDA 下载 3D 模型……先显示封装。",
                )
                .to_string(),
                SMALL,
            ));
        }
        if let Some(error) = error {
            body = body.child(
                div()
                    .text_size(px(SMALL))
                    .text_color(theme::danger())
                    .child(error),
            );
        }
        body = body.child(
            div()
                .id("preview-canvas")
                .flex_1()
                .min_h(px(160.0))
                .w_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                        this.preview.mouse_down(event);
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                        this.preview.mouse_down(event);
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                        this.preview.mouse_down(event);
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                        this.preview.mouse_up();
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Right,
                    cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                        this.preview.mouse_up();
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Middle,
                    cx.listener(|this, _event: &MouseUpEvent, _window, cx| {
                        this.preview.mouse_up();
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                    if this.preview.mouse_move(event) {
                        cx.notify();
                    }
                }))
                .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _window, cx| {
                    this.preview.scroll(event);
                    cx.notify();
                }))
                .child(canvas),
        );
        components::section_fill(body).into_any_element()
    }

    /// The canvas for the active tab.
    fn preview_canvas(&self, loaded: &Arc<preview::LoadedPreview>) -> AnyElement {
        let font = fonts::ui_font(self.font_latin.clone(), self.han_fallbacks.clone());
        let bounds = self.preview.bounds.clone();
        let loaded = Arc::clone(loaded);
        match self.preview.tab {
            PreviewTab::Symbol => {
                let view = self.preview.symbol;
                let section = self.preview.section;
                preview::preview_canvas(bounds, font, move |rect, window, cx, font| {
                    let symbol = loaded.part.symbol.as_ref().ok().and_then(|sections| {
                        sections.get(section.min(sections.len().saturating_sub(1)))
                    });
                    if let Some(symbol) = symbol {
                        preview::paint_symbol(rect, window, cx, font, symbol, &view);
                    }
                })
                .into_any_element()
            }
            PreviewTab::Footprint => {
                let view = self.preview.footprint;
                let layers = self.preview.layers;
                let hover = self.preview.hover;
                preview::preview_canvas(bounds, font, move |rect, window, cx, font| {
                    if let Ok(footprint) = &loaded.part.footprint {
                        preview::paint_footprint(
                            rect, window, cx, font, footprint, &view, &layers, hover,
                        );
                    }
                })
                .into_any_element()
            }
            PreviewTab::Model => {
                let camera = self.preview.camera;
                let cache = self.preview.model.clone();
                let dark = theme::is_dark_mode();
                let moving = self.preview.drag.is_some();
                preview::preview_canvas(bounds, font, move |rect, window, _cx, _font| {
                    preview::paint_model(rect, window, &loaded, &camera, &cache, dark, moving);
                })
                .into_any_element()
            }
        }
    }

    // -----------------------------------------------------------------------
    // Export

    fn cadence_run_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (count, running, result, progress) = self
            .state
            .lock()
            .map(|state| {
                (
                    state.matched.len(),
                    state.export_running,
                    state.export_last_result.clone(),
                    state.export_progress.as_ref().map(|progress| {
                        (progress.current, progress.total, progress.message.clone())
                    }),
                )
            })
            .unwrap_or((0, false, None, None));
        let selected = self.selected.clone();

        let buttons = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(10.0))
            .child(primary_button(
                "export-all",
                format!("{} ({count})", locale::t("Export all", "全部导出")),
                count > 0 && !running,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    this.start_cadence_export(None);
                    cx.notify();
                }),
            ))
            .child(components::button(
                "export-selected",
                locale::t("Export selected", "导出选中"),
                selected.is_some() && !running,
                cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                    if let Some(id) = this.selected.clone() {
                        this.start_cadence_export(Some(id));
                    }
                    cx.notify();
                }),
            ))
            .child(components::button(
                "reexport-symbol",
                locale::t("Re-export symbol", "重新导出符号"),
                selected.is_some() && !running,
                cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                    if let Some(id) = this.selected.clone() {
                        this.start_cadence_reexport(id);
                    }
                    cx.notify();
                }),
            ));

        let mut body = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(10.0))
            .child(title(locale::t("Export to Cadence", "导出到 Cadence")))
            .child(buttons);

        if let Some((current, total, message)) = progress {
            let value = if total > 0 {
                current as f32 / total as f32
            } else {
                0.0
            };
            body = body.child(
                div()
                    .flex()
                    .w_full()
                    .child(components::progress_bar(value, message)),
            );
        }

        if let Some(result) = &result {
            let metrics = metric_values(result);
            let mut row = div().flex().flex_row().flex_wrap().gap(px(8.0));
            for (index, label) in metric_labels().iter().enumerate() {
                let key = ["Elapsed", "Total", "Success", "Skipped", "Failed"][index];
                let value = metrics
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| value.clone())
                    .unwrap_or_else(|| "0".to_string());
                let colour = if key == "Elapsed" || key == "Success" {
                    theme::success()
                } else if key == "Failed" && value != "0" {
                    theme::danger()
                } else {
                    theme::text_color()
                };
                row = row.child(components::chip(format!("{label} {value}"), colour));
            }
            body = body.child(row);

            if let Some(reason) = failure_reason(result) {
                body = body.child(
                    div()
                        .text_size(px(SMALL))
                        .text_color(theme::danger())
                        .child(reason),
                );
            }

            let failed = failed_ids(result);
            if !failed.is_empty() {
                let mut chips = div().flex().flex_row().flex_wrap().gap(px(6.0));
                for id in &failed {
                    chips = chips.child(components::chip(id.clone(), theme::danger()));
                }
                let copy = failed.join("\n");
                body = body.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(muted_text(locale::t("Failed IDs", "失败 ID"), SMALL))
                        .child(components::small_button(
                            "copy-failed",
                            locale::t("Copy", "复制"),
                            cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                                crate::ui::app::copy_to_clipboard(&copy);
                                this.show_toast_success(locale::t("Copied", "已复制"));
                                cx.notify();
                            }),
                        )),
                );
                body = body.child(chips);
            }

            if !running {
                body = body.child(div().child(components::small_button(
                    "export-details",
                    if self.show_export_details {
                        locale::t("Hide details", "隐藏详情")
                    } else {
                        locale::t("Details", "详情")
                    },
                    cx.listener(|this, _event: &ClickEvent, _window, cx| {
                        this.show_export_details = !this.show_export_details;
                        cx.notify();
                    }),
                )));
                if self.show_export_details {
                    body = body.child(
                        div()
                            .id("export-details")
                            .max_h(px(220.0))
                            .w_full()
                            .overflow_y_scroll()
                            .p(px(8.0))
                            .rounded(px(theme::RADIUS_SM))
                            .bg(theme::field_bg())
                            .font_family(self.mono_family.clone())
                            .text_size(px(13.0))
                            .text_color(theme::text_color())
                            .child(result.clone()),
                    );
                }
            }
        }

        components::section(body).into_any_element()
    }

    fn start_cadence_export(&mut self, only: Option<String>) {
        let request = {
            let Ok(state) = self.state.lock() else {
                return;
            };
            let ids = only
                .map(|id| vec![id])
                .unwrap_or_else(|| state.get_unique_ids());
            cadence_request(&state, self, ids)
        };
        crate::exporter::spawn_export(std::sync::Arc::clone(&self.state), request);
    }

    /// Replace the selected part's symbol in its library with a fresh export, even
    /// though the part is already there. The footprint, padstacks and 3D model in
    /// the library are left as they are.
    fn start_cadence_reexport(&mut self, id: String) {
        let request = {
            let Ok(state) = self.state.lock() else {
                return;
            };
            let mut request = cadence_request(&state, self, vec![id]);
            request.mode = "symbol".to_string();
            request.force = true;
            request.cadence_new_library = false;
            request
        };
        crate::exporter::spawn_export(std::sync::Arc::clone(&self.state), request);
    }

    fn cadence_settings_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (mode, keep_logo, force, continue_on_error, english) = self
            .state
            .lock()
            .map(|state| {
                (
                    state.export_cadence_mode.clone(),
                    state.export_cadence_keep_model_logo,
                    state.export_force,
                    state.export_continue_on_error,
                    state.export_lcsc_english,
                )
            })
            .unwrap_or_default();
        for (slot, value) in std::mem::take(&mut self.pending_inputs) {
            let input = self.input(slot, window, cx);
            input.update(cx, |state, cx| state.set_value(value, window, cx));
        }
        let parallel_input = self.input(InputSlot::Parallel, window, cx);
        let root_input = self.input(InputSlot::CadenceRoot, window, cx);
        let product_input = self.input(InputSlot::AllegroProduct, window, cx);

        let new_library = self
            .state
            .lock()
            .map(|state| state.export_cadence_new_library)
            .unwrap_or_default();
        let mut library = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(title(locale::t("Output locations", "输出位置")));
        for (field, id, label) in [
            (
                PathField::Symbols,
                "browse-symbols",
                if new_library {
                    locale::t(
                        "Symbol library (.olb) - new library",
                        "符号库 (.olb) - 新建库",
                    )
                } else {
                    locale::t(
                        "Symbol library (.olb) - merge into",
                        "符号库 (.olb) - 合并到",
                    )
                },
            ),
            (
                PathField::Footprints,
                "browse-footprints",
                locale::t("Footprints (.dra / .psm)", "封装 (.dra / .psm)"),
            ),
            (
                PathField::Padstacks,
                "browse-padstacks",
                locale::t("Padstacks (.pad)", "焊盘 (.pad)"),
            ),
            (
                PathField::Models,
                "browse-models",
                locale::t("3D models (.step)", "3D 模型 (.step)"),
            ),
        ] {
            let input = self.input(field.input_slot(), window, cx);
            let dialog = match field {
                PathField::Symbols if !new_library => FileDialogKind::PickOlb,
                _ => FileDialogKind::PickCadenceFolder(field),
            };
            library = library.child(muted_text(label, SMALL)).child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().child(Input::new(&input).h(px(30.0))))
                    .child(components::button(
                        id,
                        locale::t("Browse", "浏览"),
                        true,
                        cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                            this.start_file_dialog(dialog);
                            cx.notify();
                        }),
                    )),
            );
            if field == PathField::Symbols {
                let mut modes = div().flex().flex_row().flex_wrap().gap(px(8.0));
                for (value, mode_id, mode_label) in [
                    (
                        false,
                        "cadence-olb-merge",
                        locale::t("Merge into existing library", "合并到现有库"),
                    ),
                    (
                        true,
                        "cadence-olb-new",
                        locale::t("Create a new library", "自动新建库"),
                    ),
                ] {
                    modes = modes.child(components::selectable(
                        mode_id,
                        mode_label,
                        new_library == value,
                        cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                            if let Ok(mut state) = this.state.lock() {
                                state.export_cadence_new_library = value;
                            }
                            this.mark_config_dirty();
                            cx.notify();
                        }),
                    ));
                }
                library = library.child(modes);
            }
        }
        library = library.child(muted_text(
            if new_library {
                locale::t(
                    "A new library is created at this path; if the file already exists, a new one named <name>_<date>_<time>.olb is made next to it. 3D models all go into one folder, told apart by file name; models already in it are reused.",
                    "在此路径新建库；若文件已存在，则在旁边新建 <名称>_<日期>_<时间>.olb。3D 模型统一存放在一个文件夹，以文件名区分；已有的模型直接复用。",
                )
            } else {
                locale::t(
                    "Symbols are added to this library; parts already in it are kept. If numbered category libraries sit next to it (01_Resistors.olb, 07_ICs.olb ...), each part goes into the one of its kind instead. 3D models all go into one folder, told apart by file name; models already in it are reused.",
                    "符号加入此库，库中已有的器件保留。若旁边有编号分类库（01_Resistors.olb、07_ICs.olb ……），每个器件改为加入对应类别的库。3D 模型统一存放在一个文件夹，以文件名区分；已有的模型直接复用。",
                )
            },
            SMALL,
        ));

        let mut scope = div().flex().flex_row().flex_wrap().gap(px(8.0));
        for (value, label) in [
            ("full", locale::t("Everything", "全部")),
            ("symbol", locale::t("Symbol", "符号")),
            ("footprint", locale::t("Footprint", "封装")),
            ("3d", "3D"),
        ] {
            scope = scope.child(components::selectable(
                SharedString::from(format!("cadence-scope-{value}")),
                label,
                mode == value,
                cx.listener(move |this, _event: &ClickEvent, _window, cx| {
                    if let Ok(mut state) = this.state.lock() {
                        state.set_export_cadence_mode(value.to_string());
                    }
                    this.mark_config_dirty();
                    cx.notify();
                }),
            ));
        }

        let toggles = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(8.0))
            .child(components::selectable(
                "cadence-plain-3d",
                locale::t("Plain 3D body", "3D 纯色本体"),
                !keep_logo,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    if let Ok(mut state) = this.state.lock() {
                        state.export_cadence_keep_model_logo =
                            !state.export_cadence_keep_model_logo;
                    }
                    this.mark_config_dirty();
                    cx.notify();
                }),
            ))
            .child(components::selectable(
                "cadence-force",
                locale::t("Force rebuild", "强制重建"),
                force,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    if let Ok(mut state) = this.state.lock() {
                        let next = !state.export_force;
                        state.set_export_force(next);
                    }
                    this.mark_config_dirty();
                    cx.notify();
                }),
            ))
            .child(components::selectable(
                "cadence-continue",
                locale::t("Continue on error", "出错继续"),
                continue_on_error,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    if let Ok(mut state) = this.state.lock() {
                        let next = !state.export_continue_on_error;
                        state.set_export_continue_on_error(next);
                    }
                    this.mark_config_dirty();
                    cx.notify();
                }),
            ))
            .child(components::selectable(
                "cadence-english",
                locale::t("English metadata", "英文元数据"),
                english,
                cx.listener(|this, _event: &ClickEvent, _window, cx| {
                    if let Ok(mut state) = this.state.lock() {
                        let english = !state.export_lcsc_english;
                        state.set_export_lcsc_english(english);
                    }
                    this.mark_config_dirty();
                    cx.notify();
                }),
            ));

        let options = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(title(locale::t("Options", "选项")))
            .child(muted_text(locale::t("Export", "导出内容"), SMALL))
            .child(scope)
            .child(toggles)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(muted_text(locale::t("Parallel jobs", "并行任务数"), BODY))
                    .child(
                        div()
                            .w(px(80.0))
                            .child(Input::new(&parallel_input).h(px(30.0))),
                    ),
            );

        let tools = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(title(locale::t("Cadence tools", "Cadence 工具")))
            .child(muted_text(
                locale::t("Cadence folder", "Cadence 目录"),
                SMALL,
            ))
            .child(Input::new(&root_input).h(px(30.0)))
            .child(muted_text(
                locale::t("Allegro product", "Allegro 产品"),
                SMALL,
            ))
            .child(Input::new(&product_input).h(px(30.0)));

        let body = div()
            .id("cadence-settings-scroll")
            .flex()
            .flex_col()
            .gap(px(16.0))
            .size_full()
            .overflow_y_scroll()
            .child(library)
            .child(options)
            .child(tools);
        components::section_fill(body).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::failure_reason;

    #[test]
    fn names_the_reason_a_run_failed() {
        let failed = "Status: Failed\nTarget: Cadence\nElapsed: 0.01s\n\
            io error: Access is denied. (os error 5)\nTargets: Full\n\
            Output directory: C:/libs\nLibrary name: conn";
        assert_eq!(
            failure_reason(failed).as_deref(),
            Some("io error: Access is denied. (os error 5)")
        );
    }

    #[test]
    fn says_nothing_about_a_run_that_worked() {
        let ok = "Status: Success\nTarget: Cadence\nElapsed: 1.00s\n\
            export Cadence batch complete. Total: 1 | Skipped: 0 | Success: 1 | Failed: 0";
        assert_eq!(failure_reason(ok), None);
    }
}

/// Section letters as Capture numbers them: A..Z, then AA, AB, ...
fn section_letter(index: usize) -> String {
    let mut index = index;
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (index % 26) as u8);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap_or_default()
}
