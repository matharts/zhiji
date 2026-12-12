//! 跨功能菜单和操作反馈组合。

use rune::{Align, Color, El, Side, Spring, SpringPair, Transition, el, row};

use crate::app::AppState;
use crate::i18n::{LocalizedEl, t};
use crate::workspace::input::divination::Divination;
use zhiji_ui::{Button, ColorToken, menu_item as entry, menu_panel as panel, regular_label};

/// 紫占菜单锚定标题栏入口，方向键切换选项，关闭后返回入口。
pub(super) fn divination(state: &AppState) -> Option<El> {
    let failed = state.workspace.divination_menu()?;
    let mut menu = panel()
        .key("divination-menu")
        .w(144.0)
        .local_label("紫占")
        .focus_return(super::titlebar::DIVINATION_TRIGGER)
        .modal_tx(true, |state: &mut AppState, tx| {
            state.workspace.dismiss_menus();
            tx.instant();
        })
        .child(
            entry(
                "divination-random",
                t("随机起盘"),
                true,
                |state: &mut AppState, tx| {
                    state.workspace.cast_divination(Divination::Random);
                    tx.animated();
                },
            )
            .autofocus(),
        )
        .child(entry(
            "divination-now",
            t("此刻时间盘"),
            true,
            |state: &mut AppState, tx| {
                state.workspace.cast_divination(Divination::Now);
                tx.animated();
            },
        ));
    if failed {
        menu = menu.child(
            el().px(12.0)
                .py(6.0)
                .role("alert")
                .local_label("起盘失败，请重试")
                .child(regular_label(
                    t("起盘失败，请重试"),
                    12.0,
                    ColorToken::StatusDanger,
                )),
        );
    }
    Some(menu.anchored(
        super::titlebar::DIVINATION_TRIGGER,
        Side::Bottom,
        Align::End,
        6.0,
    ))
}

/// 更多菜单开启时组合草稿、复制和标注可见性操作。
pub(crate) fn more(state: &AppState) -> Option<El> {
    if !state.workspace.marking_menu_open() {
        return None;
    }
    let files_enabled = state.file_commands_available();
    let save_title = if state.document.path().is_some() {
        t("保存草稿")
    } else {
        t("保存草稿…")
    };
    let visibility = if state.workspace.marking().visible() {
        t("隐藏标注")
    } else {
        t("显示标注")
    };
    Some(
        panel()
            .key("marking-more-menu")
            .w(112.0)
            .instant_changes()
            .transition(zhiji_ui::popover_transition(false))
            .local_label("更多操作")
            .focus_return("mark-more")
            .modal_tx(true, |state: &mut AppState, tx| {
                state.workspace.dismiss_menus();
                tx.instant();
            })
            .child(entry(
                "draft-new",
                t("新建草稿"),
                files_enabled,
                AppState::request_new_draft,
            ))
            .child(entry(
                "draft-open",
                t("打开草稿"),
                files_enabled,
                AppState::request_open_draft,
            ))
            .child(entry(
                "draft-save",
                save_title,
                files_enabled,
                AppState::request_save_draft,
            ))
            .child(entry(
                "draft-save-as",
                t("另存为…"),
                files_enabled,
                AppState::request_save_as,
            ))
            .child(
                el().key("mark-separator")
                    .w_full()
                    .h(1.0)
                    .my(4.0)
                    .fill(zhiji_ui::color(zhiji_ui::ColorToken::Divider)),
            )
            .child(entry(
                "mark-copy-image",
                t("复制图片"),
                !state.tasks.copy_image.is_busy(),
                AppState::request_copy_image,
            ))
            .child(entry(
                "mark-toggle-visible",
                visibility,
                !state.workspace.marking().marks().is_empty(),
                |state: &mut AppState, tx| {
                    state.workspace.toggle_marking_visibility();
                    tx.instant();
                },
            ))
            .anchored("mark-more", Side::Top, Align::Center, 8.0),
    )
}

/// 更多菜单关闭时显示标注编辑、复制或历史反馈。
pub(crate) fn marking_feedback(state: &AppState) -> Option<El> {
    if state.workspace.menu_open() {
        return None;
    }
    let marking = state.workspace.marking();
    let pending = marking.edit_error().is_none() && state.tasks.copy_image.is_busy();
    let (success, message) = if let Some(error) = marking.edit_error() {
        (false, error.edit_message())
    } else if state.tasks.copy_image.is_busy() {
        (true, "正在复制图片")
    } else {
        state
            .tasks
            .copy_image
            .feedback()
            .or_else(|| marking.history_error().map(|error| (false, error)))?
    };
    let feedback = el()
        .key("marking-feedback")
        .transition(
            Transition::offset(0.0, 6.0)
                .combined(Transition::opacity())
                .springs(SpringPair::new(
                    Spring::new(0.16, 0.0),
                    Spring::new(0.14, 0.0),
                )),
        )
        .padding(8.0)
        .radius(6.0)
        .fill(zhiji_ui::color(zhiji_ui::ColorToken::Canvas))
        .shadow(2.0, 8.0, Color::BLACK.alpha(0.12))
        .child(
            regular_label(
                crate::i18n::message(message),
                13.0,
                if pending {
                    ColorToken::InkMuted
                } else if success {
                    zhiji_ui::ColorToken::StatusSuccess
                } else {
                    zhiji_ui::ColorToken::StatusDanger
                },
            )
            .role(if success { "status" } else { "alert" }),
        )
        .anchored("mark-more", Side::Top, Align::End, 8.0);
    if !marking.has_rejected_draw() || marking.text().is_some() {
        return Some(feedback);
    }
    let mut actions = row().gap(6.0).child(
        Button::new("retry-annotation-draw", t("重试这笔"))
            .on_press_tx(|state: &mut AppState, tx| {
                state.workspace.retry_annotation_draw();
                tx.instant();
            })
            .build(),
    );
    if marking.can_shorten_draw() && state.workspace.has_annotation_point_room() {
        actions = actions.child(
            Button::new("shorten-annotation-draw", t("保留前段"))
                .on_press_tx(|state: &mut AppState, tx| {
                    state.workspace.shorten_annotation_draw();
                    tx.instant();
                })
                .build()
                .local_help("按剩余笔画点数保留前段"),
        );
    }
    Some(
        feedback.child(
            actions.child(
                Button::new("discard-annotation-draw", t("放弃这笔"))
                    .on_press_tx(|state: &mut AppState, tx| {
                        state.workspace.discard_annotation_draw();
                        tx.instant();
                    })
                    .build(),
            ),
        ),
    )
}

/// 在文件名下方显示草稿保存或打开进度及结果，失败提示保留更久。
pub(super) fn document_feedback(state: &AppState, inline_status: bool) -> Option<El> {
    if inline_status || state.document.restart_save_feedback().is_some() {
        return None;
    }
    let pending = state.document.is_saving() || state.document.is_opening();
    let (success, message) = if state.document.is_saving() {
        (true, "正在保存草稿")
    } else if state.document.is_opening() {
        (true, "正在打开草稿")
    } else {
        state.document.feedback()?
    };
    Some(
        el().key("document-feedback")
            .transition(
                Transition::offset(0.0, 6.0)
                    .combined(Transition::opacity())
                    .springs(SpringPair::new(
                        Spring::new(0.16, 0.0),
                        Spring::new(0.14, 0.0),
                    )),
            )
            .padding(8.0)
            .radius(6.0)
            .fill(zhiji_ui::color(zhiji_ui::ColorToken::Canvas))
            .shadow(2.0, 8.0, Color::BLACK.alpha(0.12))
            .role(if success { "status" } else { "alert" })
            .child(regular_label(
                crate::i18n::message(message),
                13.0,
                if pending {
                    ColorToken::InkMuted
                } else if success {
                    zhiji_ui::ColorToken::StatusSuccess
                } else {
                    zhiji_ui::ColorToken::StatusDanger
                },
            ))
            .anchored("document-title", Side::Bottom, Align::Start, 6.0),
    )
}
