//! 命例信息模态弹窗视图：编辑名称、标签、备注并展示只读起盘来源与带入入口。

use rune::{El, TextEdit, Tx, col, el, row};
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

/// 呈现只读的起盘来源卡片，支持直接带入日期取数时附带操作按钮。
fn source_card<S: WorkspaceHost>(
    source: Option<&CaseSource>,
    revision: CaseInfoRevision,
    can_prefill_now: bool,
) -> El {
    let summary = format_source(source);
    let mut header = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(regular_label(summary.heading, 13.0, ColorToken::InkHeading).grow(1.0));
    if summary.can_prefill {
        header = header.child(
            Button::new(PREFILL_BUTTON, t("带入日期取数"))
                .outlined()
                .disabled(!can_prefill_now)
                .on_press_tx(move |state: &mut S, tx: &mut Tx| {
                    if state.workspace_mut().prefill_input_from_case_info(revision) {
                        tx.instant();
                    }
                })
                .build(),
        );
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

/// 根据当前命例信息对话框状态渲染模态编辑窗口。
pub(crate) fn dialog<S: WorkspaceHost>(workspace: &Workspace) -> Option<El> {
    let (editor, revision) = workspace.case_info.dialog()?;
    let style = font(14.0, 400.0);
    let paragraph = style.lh(style.size * 1.5);
    let single_height = (style.size * 1.3 + 16.0).max(36.0);
    let note_height = paragraph.line_px() * 4.0 + 16.0;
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
    let mut tags_group = editor_field("标签（用顿号或逗号分隔）", tags_field);
    if !parsed_tags.is_empty() {
        let preview_text = format!(
            "{}（{}）：{}",
            t("将保存"),
            parsed_tags.len(),
            parsed_tags.join(" · ")
        );
        tags_group = tags_group.child(
            regular_label(preview_text, 12.0, ColorToken::InkMuted)
                .key("case-info-tags-preview")
                .w_full()
                .wrap(),
        );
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
        rune::auto_grow(note_input, 4, 4)
            .key("case-info-note-scroll")
            .min_h(note_height)
            .max_h(note_height),
        editor.note.focused,
    );
    let apply = Button::new("case-info-apply", t("完成"))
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
                .outlined()
                .on_press_tx(move |state: &mut S, tx: &mut Tx| {
                    state.workspace_mut().case_info.cancel(revision);
                    tx.instant();
                })
                .build(),
        )
        .child(apply);
    let panel = col()
        .key("case-info-panel")
        .w(440.0)
        .px(20.0)
        .py(18.0)
        .gap(14.0)
        .radius(12.0)
        .fill(color(ColorToken::Canvas))
        .shadow(4.0, 24.0, rune::Color::BLACK.alpha(0.21))
        .child(label("命例信息", 17.0, ColorToken::InkHeading))
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(editor_field("名称", title_field))
                .child(tags_group)
                .child(editor_field("备注", note_frame))
                .child(source_card::<S>(
                    workspace.session().meta().source.as_ref(),
                    revision,
                    can_save,
                )),
        )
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
