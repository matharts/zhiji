//! 将独立更新器绑定到应用操作、退出保护和窗口提示。

use super::AppState;
use crate::i18n::{LocalizedEl, label, regular_label, t};
use crate::updates::{
    UpdateError, UpdateStatus,
    notes::{NOTES_TITLE, ReleaseNotes, heading as notes_heading},
};
use rune::{Cycle, El, ScrollSpec, Tx, col, el, row};
use zhiji_ui::{Button, ColorToken, ModalDialog, color};

const NOTICE_WIDTH: f32 = 608.0;
const NOTICE_MARGIN: f32 = 24.0;
const NOTICE_VERTICAL_INSET: f32 = super::view::TITLEBAR_HEIGHT;
const NOTES_TITLE_SIZE: f32 = 19.0;
const NOTES_GROUP_SIZE: f32 = 17.0;
const NOTES_BODY_SIZE: f32 = 15.0;

impl AppState {
    /// 设置和菜单都打开更新弹窗，有进行中的更新时直接回到该步骤。
    pub(crate) fn check_updates(&mut self, tx: &mut Tx) {
        if let Some(handle) = &self.app_handle {
            handle.open();
        }
        self.updates.show_dialog();
        if matches!(
            self.updates.status(),
            UpdateStatus::Idle | UpdateStatus::Current | UpdateStatus::Unpublished
        ) {
            self.updates.check();
        }
        tx.instant();
    }

    /// 用户确认下载或重启后，让完成或失败的结果显示在弹窗内。
    fn advance_update(&mut self, tx: &mut Tx) {
        self.updates.show_dialog();
        self.updates.advance();
        tx.instant();
    }

    /// 关闭弹窗，已就绪的更新可稍后从设置重新打开。
    pub(super) fn dismiss_update_dialog(&mut self, tx: &mut Tx) {
        self.updates.dismiss_dialog();
        tx.instant();
    }

    /// 停止检查或下载，结束后收起弹窗。
    fn cancel_update(&mut self, tx: &mut Tx) {
        self.updates.cancel();
        self.dismiss_update_dialog(tx);
    }

    /// 将保留的备份路径原样交给剪贴板。
    fn copy_update_backup_path(&mut self, tx: &mut Tx) {
        if let Some(path) = self.updates.status().recovery_path() {
            tx.copy(path.to_string_lossy());
        }
    }

    /// 重新检查失败的更新，已下载的更新可以恢复到就绪状态。
    fn retry_update(&mut self, tx: &mut Tx) {
        self.updates.check();
        tx.instant();
    }
}

/// 在主窗口中央显示更新，安装开始后切换到交互遮罩。
pub(crate) fn overlay(state: &AppState, [width, height]: [f32; 2]) -> Option<El> {
    let update = state.updates.status();
    if *update == UpdateStatus::Installing {
        return Some(
            ModalDialog::custom(
                "update-installing",
                t("正在安装更新"),
                row()
                    .w_full()
                    .h_full()
                    .center()
                    .gap(12.0)
                    .child(install_activity())
                    .child(label("正在安装更新…", 16.0, ColorToken::InkHeading)),
            )
            .size(280.0, 100.0)
            .viewport(width, height)
            .modal("app-identity", |_: &mut AppState| {}),
        );
    }
    if !state.updates.dialog_visible() || !state.workspace_commands_available() {
        return None;
    }

    let message = update.message()?;
    let release = update.release();
    let version = release.map_or(env!("CARGO_PKG_VERSION"), |release| &release.version);
    let notes = release
        .and_then(|release| release.notes.as_deref())
        .and_then(ReleaseNotes::parse);
    let preferred_width: f32 = if notes.is_some() { NOTICE_WIDTH } else { 400.0 };
    let width = preferred_width.min((width - 2.0 * NOTICE_MARGIN).max(0.0));
    let shadow_opacity = if zhiji_ui::is_night() { 0.32 } else { 0.18 };
    let mut notice = col()
        .key("update-dialog")
        .w(width)
        .padding(24.0)
        .gap(18.0)
        .radius(10.0)
        .fill(color(ColorToken::Canvas))
        .shadow(6.0, 24.0, rune::Color::BLACK.alpha(shadow_opacity))
        .role("dialog")
        .local_label("应用更新")
        // 接住浮层内留白处的点击，保持浮层外的工作区可操作。
        .on_background_press_tx(|_: &mut AppState, tx| tx.live_only())
        .child(update_header(state, version, message, update));
    if let Some(path) = update.recovery_path() {
        // 路径由系统提供，不能随简繁界面转换文件名。
        let path = path.to_string_lossy();
        notice = notice.child(
            zhiji_ui::regular_label(path.as_ref(), 13.0, ColorToken::InkBody)
                .key("update-backup-path")
                .w_full()
                .truncate_middle()
                .label(path.as_ref())
                .help(path.as_ref()),
        );
    }
    if let Some(notes) = notes {
        // 居中时上下留出标题栏的空间，小窗口通过缩短滚动区保留页头和按钮。
        let max_notes_height = (height - 2.0 * NOTICE_VERTICAL_INSET - 240.0).clamp(48.0, 272.0);
        let notes_body = col()
            .key("update-notes")
            .w_full()
            .max_h(max_notes_height)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(12.0)
            .role("region")
            .local_label(NOTES_TITLE)
            .focusable(true)
            .focus_ring(2.0, 2.0, color(ColorToken::Accent))
            .child(notes.full(NOTES_BODY_SIZE, NOTES_GROUP_SIZE));
        notice = notice.child(
            col()
                .w_full()
                .py(4.0)
                .gap(12.0)
                .child(notes_heading(NOTES_TITLE, NOTES_TITLE_SIZE))
                .child(
                    col()
                        .key("update-notes-surface")
                        .w_full()
                        .padding(12.0)
                        .radius(8.0)
                        .fill(color(ColorToken::SurfaceTint))
                        .child(notes_body),
                ),
        );
    }
    Some(
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .child(notice.child(update_actions(update))),
    )
}

/// 安装器只返回结果，使用循环高亮提示等待。
fn install_activity() -> El {
    let mut indicator = el()
        .key("update-installing-indicator")
        .size(20.0, 20.0)
        .a11y_hidden();
    let ink = color(ColorToken::Accent);
    for index in 0..8 {
        let phase = index as f32 / 8.0;
        let angle = (phase - 0.25) * std::f32::consts::TAU;
        let (sin, cos) = angle.sin_cos();
        indicator = indicator.child(
            el().absolute(8.5 + 7.0 * cos, 8.5 + 7.0 * sin)
                .size(3.0, 3.0)
                .radius(1.5)
                .fill(ink)
                .cycle(Cycle {
                    period: 1.0,
                    phase,
                    stops: &[(0.0, 1.0), (0.35, 0.24), (0.87, 0.24), (1.0, 1.0)],
                    still: 0.6,
                    fps: Cycle::DISPLAY_RATE,
                }),
        );
    }
    indicator
}

/// 页头统一显示应用图标、当前步骤对应的版本和状态。
fn update_header(state: &AppState, version: &str, message: String, update: &UpdateStatus) -> El {
    let title = format!("知几 {version}");
    let status_color = match update {
        UpdateStatus::Failed(_) => ColorToken::StatusDanger,
        _ => ColorToken::InkMuted,
    };
    let icon = state
        .app_icon
        .as_ref()
        .map_or_else(el, |icon| el().pixels(icon.pixels()));
    row()
        .w_full()
        .min_h(48.0)
        .gap(16.0)
        .center_y()
        .child(icon.size(46.0, 46.0).a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    label(&title, 22.0, ColorToken::InkPrimary)
                        .w_full()
                        .truncate_middle()
                        .role("heading")
                        .local_label(title),
                )
                .child(
                    regular_label(&message, 14.0, status_color)
                        .w_full()
                        .wrap()
                        .role("status")
                        .local_label(message),
                ),
        )
}

/// 各步骤在同一操作栏提供当前可执行的动作。
fn update_actions(update: &UpdateStatus) -> El {
    let actions = row().w_full().justify_end().gap(8.0);
    let dismiss = AppState::dismiss_update_dialog;
    let close = || update_button("update-close", "关闭", 64.0, dismiss);
    match update {
        UpdateStatus::Checking => actions.child(update_button(
            "update-cancel",
            "取消",
            64.0,
            AppState::cancel_update,
        )),
        UpdateStatus::Available(_) | UpdateStatus::Ready(_) => {
            let (key, title) = match update {
                UpdateStatus::Ready(_) => ("update-restart", "重启并更新"),
                _ => ("update-download", "下载更新"),
            };
            actions
                .child(update_button("update-later", "稍后", 64.0, dismiss))
                .child(update_primary_button(key, title, AppState::advance_update))
        }
        UpdateStatus::Downloading { .. } => actions
            .child(update_button(
                "update-cancel",
                "取消下载",
                96.0,
                AppState::cancel_update,
            ))
            .child(update_primary_button(
                "update-background",
                "后台下载",
                dismiss,
            )),
        UpdateStatus::Failed(_) if update.recovery_path().is_some() => {
            actions.child(close()).child(update_primary_button(
                "update-copy-backup",
                "复制备份路径",
                AppState::copy_update_backup_path,
            ))
        }
        UpdateStatus::Failed(error) if *error != UpdateError::Unavailable => {
            actions.child(close()).child(update_primary_button(
                "update-retry",
                "重试",
                AppState::retry_update,
            ))
        }
        _ => actions.child(close()),
    }
}

/// 统一更新操作的按钮高度、圆角和悬停反馈。
fn update_button(key: &str, title: &str, width: f32, act: fn(&mut AppState, &mut Tx)) -> El {
    Button::new(key, t(title))
        .size(width, 36.0)
        .on_press_tx(act)
        .build()
        .radius(6.0)
        .hover(color(ColorToken::SurfaceHoverSoft))
}

/// 使用主题强调色标出当前步骤的主操作。
fn update_primary_button(key: &str, title: &str, act: fn(&mut AppState, &mut Tx)) -> El {
    update_button(key, title, 116.0, act)
        .fill(color(ColorToken::AccentSurface))
        .hover(color(ColorToken::AccentSurfaceHover))
}
