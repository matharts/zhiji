//! 窗口级快捷键优先级，先处理模态和文件流程再交给工作区。

use rune::{Key, KeyEvent, Tx};

use super::AppState;

/// 模态层激活时按 Escape 执行取消，其余仅拦截命令快捷键。
fn modal_key(event: &KeyEvent, dismiss: impl FnOnce()) -> bool {
    if event.key == Key::Escape {
        dismiss();
        true
    } else {
        matches!(event.key, Key::Command(_))
    }
}

/// 路由退出、开场、文件提示和常用命令；返回真表示按键已被消费。
pub(crate) fn on_key(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if state.updates.confirm_open || state.updates.installed_notes.is_some() {
        return modal_key(event, || {
            state.updates.confirm_open = false;
            state.updates.installed_notes = None;
            tx.instant();
        });
    }
    if state.preferences_prompt_active() {
        return modal_key(event, || {
            state.dismiss_preferences_prompt();
            tx.instant();
        });
    }
    if state.updates.is_installing() {
        return true;
    }
    if event.key == Key::Command('q') && !event.mods.shift && !event.mods.alt {
        state.request_quit(tx);
        return true;
    }
    if state.launch.active() {
        // Tab 和 Return 留给模态跳过按钮，不得触发命盘命令。
        return modal_key(event, || state.finish_launch(tx));
    }
    if state.help.is_some() {
        return modal_key(event, || {
            state.dismiss_help();
            tx.instant();
        });
    }
    if state.file_prompt_active() {
        if event.key == Key::Escape {
            state.escape_file_operation(tx);
        }
        return true;
    }
    if state.restart_save_error().is_some() {
        return modal_key(event, || {
            state.document.clear_feedback();
            tx.instant();
        });
    }
    if state.workspace.input_editor_open() {
        return state.workspace.on_key(event, tx);
    }
    if state.workspace.comment_dialog_open() || state.workspace.case_info_dialog_open() {
        // 文本、输入法和 Escape 由当前模态层处理。
        return false;
    }
    if !event.mods.alt {
        let action: Option<fn(&mut AppState, &mut Tx)> = match (&event.key, event.mods.shift) {
            (Key::Command('n'), false) => {
                Some(|s, tx| s.run_file_menu_command(AppState::request_new_draft, tx))
            }
            (Key::Command('o'), false) => {
                Some(|s, tx| s.run_file_menu_command(AppState::request_open_draft, tx))
            }
            (Key::Command('s'), true) => {
                Some(|s, tx| s.run_file_menu_command(AppState::request_save_as, tx))
            }
            (Key::Command('s'), false) => {
                Some(|s, tx| s.run_file_menu_command(AppState::request_save_draft, tx))
            }
            (Key::Command('i'), false) => Some(AppState::show_case_info),
            (Key::Command(','), false) => Some(AppState::show_settings),
            (Key::Command('e'), true) => {
                Some(|s, tx| s.run_file_menu_command(AppState::request_export, tx))
            }
            _ => None,
        };
        if let Some(action) = action {
            action(state, tx);
            return true;
        }
    }
    if event.key == Key::Escape {
        if state.workspace.dismiss_menus() {
            tx.instant();
            return true;
        }
        if state.document.confirmation().is_some() {
            state.confirm_draft(false, tx);
            return true;
        }
    }
    state.workspace.on_key(event, tx)
}
