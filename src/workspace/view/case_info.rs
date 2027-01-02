//! 命例元信息（名称、标签、备注）模态弹窗视图与只读起盘来源卡片。

use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row};
use zhiji_ui::{Button, ColorToken, color, font, input, label, regular_label};

use super::{Workspace, WorkspaceHost};
use crate::i18n::{LocalizedEl, t};
use crate::session::{CaseSource, DivinationKind};
use crate::workspace::case_info::{CaseInfoEditor, CaseInfoRevision, parse_tags};
use crate::workspace::input::model::{LUNAR_DAYS, lunar_month_label, shichen_range};

pub(crate) const TITLE_FIELD: &str = "case-info-title";
pub(crate) const TAGS_FIELD: &str = "case-info-tags";
pub(crate) const NOTE_FIELD: &str = "case-info-note";
pub(crate) const PREFILL_BUTTON: &str = "case-info-prefill";

/// 只读起盘来源的结构化展示模型，便于视图和测试共用同一文案逻辑。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SourceSummary {
    pub(crate) heading: String,
    pub(crate) lines: Vec<String>,
    pub(crate) can_prefill: bool,
}

/// 将任意 `CaseSource` 或缺省来源格式化为用户可读的中文说明。
pub(crate) fn format_source(source: Option<&CaseSource>) -> SourceSummary {
    match source {
        Some(CaseSource::Solar {
            date_time,
            place,
            timezone,
            longitude,
            late_zi_next,
        }) => {
            let mut lines = vec![format!("{}：{date_time}", t("时间"))];
            if let Some(place) = place {
                lines.push(format!("{}：{place}", t("出生地")));
            }
            if let Some(longitude) = longitude {
                let hemi = if *longitude < 0.0 {
                    t("西经")
                } else {
                    t("东经")
                };
                lines.push(format!("{}：{hemi} {:.5}°", t("经度"), longitude.abs()));
            }
            if let Some(timezone) = timezone {
                lines.push(format!("{}：{timezone}", t("时区")));
            }
            lines.push(t(if *late_zi_next {
                "晚子时按次日计算"
            } else {
                "晚子时按当日计算"
            }));
            SourceSummary {
                heading: t("公历"),
                lines,
                can_prefill: true,
            }
        }
        Some(CaseSource::Lunar {
            year,
            month,
            leap,
            day,
            hour_branch,
        }) => {
            let month_text = lunar_month_label(*month, *leap);
            let day_text = day
                .checked_sub(1)
                .and_then(|idx| LUNAR_DAYS.get(usize::from(idx)))
                .copied()
                .unwrap_or("");
            let mut lines = vec![format!("{year} 年 {month_text}{day_text}")];
            if let Some(branch) = zhiji_core::Branch::from_index(*hour_branch) {
                lines.push(format!("{}时（{}）", branch.name(), shichen_range(branch)));
            }
            SourceSummary {
                heading: t("农历"),
                lines,
                can_prefill: true,
            }
        }
        Some(CaseSource::Pillars {
            pillars,
            selected_time,
            late_zi_next,
            pillar_day_start_zi,
        }) => {
            let day_rule = if *pillar_day_start_zi {
                t("日柱子初换日")
            } else {
                t("日柱零点换日")
            };
            let zi_rule = if *late_zi_next {
                t("晚子时按次日")
            } else {
                t("晚子时按当日")
            };
            SourceSummary {
                heading: t("干支反推"),
                lines: vec![
                    format!("{}：{pillars}", t("四柱")),
                    format!("{}：{selected_time}", t("选用时间")),
                    format!("{day_rule} · {zi_rule}"),
                ],
                can_prefill: true,
            }
        }
        Some(CaseSource::Divination {
            kind,
            local_date_time,
            late_zi_next,
        }) => {
            let heading = match kind {
                DivinationKind::Random => t("紫占（随机起盘）"),
                DivinationKind::Clock => t("紫占（此刻时间盘）"),
            };
            SourceSummary {
                heading,
                lines: vec![
                    format!("{}：{local_date_time}", t("起盘时间")),
                    t(if *late_zi_next {
                        "晚子时按次日计算"
                    } else {
                        "晚子时按当日计算"
                    }),
                ],
                can_prefill: false,
            }
        }
        Some(CaseSource::Manual) => SourceSummary {
            heading: t("手动排盘"),
            lines: vec![t("未记录原始生辰与地点，当前盘面以排盘参数为准。")],
            can_prefill: false,
        },
        None => SourceSummary {
            heading: t("未记录起盘来源"),
            lines: vec![t("此命例未保存原始生辰、地点或起盘方式。")],
            can_prefill: false,
        },
    }
}

/// 未聚焦时沿用侧栏灰紫底色，聚焦时使用选中底色。
fn editor_field_surface(field: El, focused: bool) -> El {
    field.w_full().radius(7.0).fill(color(if focused {
        ColorToken::AccentSurface
    } else {
        ColorToken::SwitchSurface
    }))
}

/// 标签与输入区域成组排列。
fn editor_field(title: &str, field: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(label(title, 12.0, ColorToken::InkSecondary))
        .child(field)
}

/// 构造单个圆角标签胶囊。
fn tag_chip(text: String) -> El {
    el().px(8.0)
        .py(2.0)
        .radius(10.0)
        .fill(color(ColorToken::AccentSurface))
        .child(regular_label(text, 12.0, ColorToken::Accent))
}

/// 将解析出的标签按可用宽度分行排列，最多展示两行，其余折叠为 `+N`。
fn tag_chips(tags: &[String], max_width: f32) -> El {
    const CHIP_GAP: f32 = 6.0;
    const CHIP_PAD_X: f32 = 16.0;
    const MAX_ROWS: usize = 2;

    let chip_font = font(12.0, 400.0);
    let measure = |text: &str| {
        (rune::text::measure(text, &[], chip_font, None).0 + CHIP_PAD_X)
            .ceil()
            .min(max_width)
    };
    let mut rows: Vec<Vec<(String, f32)>> = vec![Vec::new()];
    let mut row_width = 0.0;
    let mut displayed = 0usize;
    for tag in tags {
        let w = measure(tag);
        let needed = if rows.last().is_some_and(Vec::is_empty) {
            w
        } else {
            CHIP_GAP + w
        };
        if row_width + needed <= max_width {
            if let Some(current) = rows.last_mut() {
                current.push((tag.clone(), w));
            }
            row_width += needed;
            displayed += 1;
        } else if rows.len() < MAX_ROWS {
            rows.push(vec![(tag.clone(), w)]);
            row_width = w;
            displayed += 1;
        } else {
            break;
        }
    }
    let remaining = tags.len().saturating_sub(displayed);
    if remaining > 0
        && let Some(last) = rows.last_mut()
    {
        let overflow_label = format!("+{remaining}");
        let overflow_w = measure(&overflow_label);
        let mut used: f32 = last
            .iter()
            .enumerate()
            .map(|(i, (_, w))| if i == 0 { *w } else { CHIP_GAP + *w })
            .sum();
        let mut shown = displayed;
        while !last.is_empty() && used + CHIP_GAP + overflow_w > max_width {
            if let Some((_, removed_w)) = last.pop() {
                shown = shown.saturating_sub(1);
                used = (used - removed_w - if last.is_empty() { 0.0 } else { CHIP_GAP }).max(0.0);
            }
        }
        let actual_remaining = tags.len().saturating_sub(shown);
        last.push((format!("+{actual_remaining}"), overflow_w));
    }
    let mut container = col()
        .key("case-info-tags-preview")
        .w_full()
        .pt(2.0)
        .gap(5.0);
    for items in rows {
        let mut line = row().w_full().gap(CHIP_GAP).center_y();
        for (text, _) in items {
            line = line.child(tag_chip(text));
        }
        container = container.child(line);
    }
    container
}

/// 呈现只读的起盘来源卡片，支持直接带入日期取数时附带自适应宽度的清晰按钮。
fn source_card<S: WorkspaceHost>(
    source: Option<&CaseSource>,
    revision: CaseInfoRevision,
    can_prefill_now: bool,
    scale: f32,
) -> El {
    let summary = format_source(source);
    let mut header = row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(regular_label(summary.heading, 13.0, ColorToken::InkHeading).grow(1.0));
    if summary.can_prefill {
        let prefill_label = t("带入日期取数");
        let measured = rune::text::measure(&prefill_label, &[], font(13.0, 400.0), None).0;
        let btn_w = (measured + 24.0).ceil().max((96.0 * scale).round());
        let btn_h = (28.0 * scale).round();
        let mut button = Button::new(PREFILL_BUTTON, prefill_label)
            .compact()
            .size(btn_w, btn_h)
            .outlined()
            .disabled(!can_prefill_now)
            .on_press_tx(move |state: &mut S, tx: &mut Tx| {
                if state.workspace_mut().prefill_input_from_case_info(revision) {
                    tx.instant();
                }
            })
            .build();
        if can_prefill_now {
            // 在浅灰/深灰来源卡片上叠加主画布底色，避免描边按钮发暗或融入背景。
            button = button.fill(color(ColorToken::Canvas));
        }
        header = header.child(button);
    }
    let mut card = col()
        .key("case-info-source")
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(4.0)
        .radius(8.0)
        .fill(color(ColorToken::SwitchSurface))
        .child(header);
    for line in summary.lines {
        card = card.child(
            regular_label(line, 12.0, ColorToken::InkSecondary)
                .w_full()
                .wrap(),
        );
    }
    col()
        .w_full()
        .gap(6.0)
        .child(label("起盘来源", 12.0, ColorToken::InkSecondary))
        .child(card)
}

/// 根据当前命例信息对话框状态与视口尺寸渲染自适应模态编辑窗口。
pub(crate) fn dialog<S: WorkspaceHost>(workspace: &Workspace, viewport: [f32; 2]) -> Option<El> {
    let (editor, revision) = workspace.case_info.dialog()?;
    let scale = workspace.ui_scale().factor();
    let panel_width = (viewport[0] - 48.0).clamp(320.0, (440.0 * scale).min(520.0));
    let content_width = (panel_width - 40.0).max(200.0);
    let style = font(14.0, 400.0);
    let paragraph = style.lh(style.size * 1.5);
    let single_height = (style.size * 1.3 + 16.0).max((36.0 * scale).round());
    let note_lines = if viewport[1] <= 640.0 { 3 } else { 4 };
    let note_height = paragraph.line_px() * note_lines as f32 + 16.0;
    let validation = editor.validate();
    let can_save = validation.is_ok();
    let parsed_tags = parse_tags(&editor.tags.text);
    let text_input =
        |value: &TextEdit, text_font, pick: fn(&mut CaseInfoEditor) -> &mut TextEdit| {
            input(value, text_font)
                .w_full()
                .px(11.0)
                .py(8.0)
                .color(color(ColorToken::InkBody))
                .no_focus_ring()
                .on_edit(move |state: &mut S| {
                    state.workspace_mut().case_info.edit_field(revision, pick)
                })
                .on_input_change(|_: &mut S, tx| tx.instant())
        };
    let title_field = editor_field_surface(
        text_input(&editor.title, style.lh(style.size * 1.3), |e| &mut e.title)
            .key(TITLE_FIELD)
            .local_label("名称")
            .h(single_height)
            .single_line(),
        editor.title.focused,
    );
    let tags_field = editor_field_surface(
        text_input(&editor.tags, style.lh(style.size * 1.3), |e| &mut e.tags)
            .key(TAGS_FIELD)
            .local_label("标签")
            .h(single_height)
            .single_line(),
        editor.tags.focused,
    );
    let mut tags_header = row()
        .w_full()
        .center_y()
        .child(label("标签（用顿号或逗号分隔）", 12.0, ColorToken::InkSecondary).grow(1.0));
    if !parsed_tags.is_empty() {
        tags_header = tags_header.child(regular_label(
            format!("{} {}", parsed_tags.len(), t("个")),
            12.0,
            ColorToken::InkMuted,
        ));
    }
    let mut tags_group = col().w_full().gap(6.0).child(tags_header).child(tags_field);
    if !parsed_tags.is_empty() {
        tags_group = tags_group.child(tag_chips(&parsed_tags, content_width));
    }
    let note_input = text_input(&editor.note, paragraph, |e| &mut e.note)
        .key(NOTE_FIELD)
        .local_label("备注")
        .min_h(note_height)
        .wrap_anywhere()
        .on_submit(move |state: &mut S, tx| {
            state
                .workspace_mut()
                .case_info
                .edit_field(revision, |e| &mut e.note)
                .insert("\n");
            tx.instant();
        });
    let note_frame = editor_field_surface(
        rune::auto_grow(note_input, note_lines, note_lines)
            .key("case-info-note-scroll")
            .min_h(note_height)
            .max_h(note_height),
        editor.note.focused,
    );
    let action_w = (72.0 * scale).round();
    let action_h = (32.0 * scale).round();
    let apply = Button::new("case-info-apply", t("完成"))
        .size(action_w, action_h)
        .primary(true)
        .disabled(!can_save)
        .on_press_tx(move |state: &mut S, tx: &mut Tx| {
            if state.workspace_mut().commit_case_info(revision) {
                tx.instant();
            }
        })
        .build()
        .default_button();
    let footer = row()
        .w_full()
        .center_y()
        .justify_end()
        .gap(8.0)
        .child(if let Err(error) = validation {
            regular_label(t(error), 12.0, ColorToken::StatusDanger)
                .key("case-info-error")
                .grow(1.0)
                .role("alert")
        } else {
            el().grow(1.0)
        })
        .child(
            Button::new("case-info-cancel", t("取消"))
                .size(action_w, action_h)
                .outlined()
                .on_press_tx(move |state: &mut S, tx: &mut Tx| {
                    state.workspace_mut().case_info.cancel(revision);
                    tx.instant();
                })
                .build(),
        )
        .child(apply);
    let body = col()
        .w_full()
        .gap(14.0)
        .child(editor_field("名称", title_field))
        .child(tags_group)
        .child(editor_field("备注", note_frame))
        .child(source_card::<S>(
            workspace.session().meta().source.as_ref(),
            revision,
            can_save,
            scale,
        ));
    // 小窗口或 125% 字号下限定正文滚动高度，固定页头与底部按钮避免裁切。
    let max_body_height = (viewport[1] - 168.0).max(200.0);
    let scrollable_body = if viewport[1] <= 640.0 || scale > 1.0 {
        col()
            .key("case-info-body-scroll")
            .w_full()
            .max_h(max_body_height)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(body)
    } else {
        body
    };
    let panel = col()
        .key("case-info-panel")
        .w(panel_width)
        .px(20.0)
        .py(18.0)
        .gap(14.0)
        .radius(12.0)
        .fill(color(ColorToken::Canvas))
        .shadow(4.0, 24.0, rune::Color::BLACK.alpha(0.21))
        .child(label("命例信息", 17.0, ColorToken::InkHeading))
        .child(scrollable_body)
        .child(footer);
    Some(
        el().key("case-info-dialog")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(rune::Color::BLACK.alpha(0.32))
            .role("dialog")
            .local_label("命例信息")
            .child(panel)
            .modal(false, move |state: &mut S| {
                state.workspace_mut().case_info.cancel(revision);
            })
            .focus_return(editor.return_focus.clone()),
    )
}
