//! 标注对象操作的右键菜单。

use rune::{El, PointerPress};

use super::Marking;
use crate::i18n::{LocalizedEl, t};
use zhiji_ui::{menu_item as entry, menu_panel as panel};

#[derive(Clone, Copy)]
pub(crate) enum ContextAction {
    Duplicate,
    Forward,
    Backward,
    Delete,
}

/// 在指针处显示标注菜单及宿主附带的操作，并保留窗口内的显示空间。
pub(crate) fn context<S: 'static>(
    point: PointerPress,
    window_size: Option<(f32, f32)>,
    marking: &Marking,
    dispatch: fn(&mut S, ContextAction),
    extra: El,
) -> El {
    let (width, height) = window_size.unwrap_or((1300.0, 800.0));
    let x = point.x.clamp(0.0, (width - 164.0).max(0.0));
    let y = point.y.clamp(0.0, (height - 170.0).max(0.0));
    let mut menu = panel()
        .key("marking-context-menu")
        .local_label("标注操作")
        .absolute(x, y);
    if let Some(index) = marking.selected_index() {
        menu = menu.focus_return(format!("annotation-object-{index}"));
    }
    menu.child(entry(
        "mark-duplicate",
        t("复制标注"),
        true,
        move |state: &mut S, tx| {
            dispatch(state, ContextAction::Duplicate);
            tx.instant();
        },
    ))
    .child(entry(
        "mark-layer-forward",
        t("上移一层"),
        marking.can_move_layer(true),
        move |state: &mut S, tx| {
            dispatch(state, ContextAction::Forward);
            tx.instant();
        },
    ))
    .child(entry(
        "mark-layer-backward",
        t("下移一层"),
        marking.can_move_layer(false),
        move |state: &mut S, tx| {
            dispatch(state, ContextAction::Backward);
            tx.instant();
        },
    ))
    .child(entry(
        "mark-delete",
        t("删除标注"),
        true,
        move |state: &mut S, tx| {
            dispatch(state, ContextAction::Delete);
            tx.instant();
        },
    ))
    .child(extra)
}
