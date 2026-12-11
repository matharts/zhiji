//! 将独立更新器绑定到应用操作、退出保护和窗口提示。

use super::AppState;
use crate::i18n::{label, t};
use crate::updates::UpdateStatus;
use rune::{Cycle, El, Tx, el, row};
use zhiji_ui::{ColorToken, ModalDialog, color};

impl AppState {
    /// 设置和菜单都打开关于页，有进行中的更新时直接回到该步骤。
    pub(crate) fn check_updates(&mut self, tx: &mut Tx) {
        if let Some(handle) = &self.app_handle {
            handle.open();
        }
        let collapsed = self.workspace.presentation().sidebar_collapsed();
        if collapsed {
            self.workspace.toggle_sidebar();
        }
        self.workspace.set_settings_open(true);
        self.workspace
            .set_settings_category(crate::preferences::Category::About);
        if matches!(
            self.updates.status(),
            UpdateStatus::Idle | UpdateStatus::Current | UpdateStatus::Unpublished
        ) {
            self.updates.check();
        }
        tx.instant();
    }

    /// 用户确认下载或重启后，结果继续显示在关于页。
    pub(crate) fn advance_update(&mut self, tx: &mut Tx) {
        self.updates.advance();
        tx.instant();
    }

    /// 停止检查或下载，结果保留在关于页。
    pub(crate) fn cancel_update(&mut self, tx: &mut Tx) {
        self.updates.cancel();
        tx.instant();
    }

    /// 将保留的备份路径原样交给剪贴板。
    pub(crate) fn copy_update_backup_path(&mut self, tx: &mut Tx) {
        if let Some(path) = self.updates.status().recovery_path() {
            tx.copy(path.to_string_lossy());
        }
    }

    /// 重新检查失败的更新，已下载的更新可以恢复到就绪状态。
    pub(crate) fn retry_update(&mut self, tx: &mut Tx) {
        self.updates.check();
        tx.instant();
    }

    /// 展开或收起当前版本的更新说明。
    pub(crate) fn toggle_update_notes(&mut self, tx: &mut Tx) {
        self.updates.toggle_notes();
        tx.instant();
    }
}

/// 只有不可逆的安装阶段阻断工作，其余状态都在关于页内完成。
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
    None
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
