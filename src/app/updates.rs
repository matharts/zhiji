//! 将独立更新器绑定到应用操作、退出保护和窗口提示。

use super::AppState;
use crate::i18n::{label, t};
use crate::updates::{ReadyAction, RestartTiming, RestartWaitOrigin, UpdateStatus};
use rune::{Align, El, Side, Tx, el};
use zhiji_ui::{ColorToken, color};

#[derive(Clone, Copy)]
pub(super) enum RestartClick {
    Confirm,
    Now,
}

pub(super) struct RestartFeedback {
    click: RestartClick,
    drawn: std::cell::Cell<bool>,
}

impl AppState {
    fn begin_restart_feedback(&mut self, click: RestartClick, tx: &mut Tx) {
        self.restart_feedback = Some(RestartFeedback {
            click,
            drawn: Default::default(),
        });
        tx.instant();
        tx.request_urgent_frame();
    }

    /// 第一次提交的窗口帧一定回显点击，随后由下载、等待、草稿和安装流程接管。
    pub(super) fn restart_feedback_label(&self) -> Option<&'static str> {
        let feedback = self.restart_feedback.as_ref()?;
        if feedback.drawn.get()
            && !self.updates.checking_restart()
            && !self.file_flow.preparing_update_exit()
        {
            return None;
        }
        Some(match feedback.click {
            RestartClick::Confirm => "正在更新…",
            RestartClick::Now => "正在重启…",
        })
    }

    pub(crate) fn restart_feedback_drawn(&self) {
        if let Some(feedback) = &self.restart_feedback
            && !feedback.drawn.replace(true)
            && let Some(wake) = &self.waker
        {
            wake();
        }
    }

    pub(super) fn finish_restart_feedback(&mut self) -> bool {
        if self.restart_feedback.is_some() && self.restart_feedback_label().is_none() {
            self.restart_feedback = None;
            return true;
        }
        false
    }

    /// 顶栏主动下载会在完成后请求重启；已下载的版本先展示说明。
    pub(crate) fn open_titlebar_update(&mut self, tx: &mut Tx) {
        if self.restart_feedback_label().is_some() {
            return;
        }
        if self.open_manual_download(tx) {
            return;
        }
        if self.updates.retry_install() {
            self.begin_restart_feedback(RestartClick::Confirm, tx);
            self.restart_when_safe(tx);
            return;
        }
        if self.updates.has_download_offer()
            && (self.updates.retry_download()
                || matches!(self.updates.status(), UpdateStatus::Available(_)))
        {
            self.updates.download(true);
            tx.instant();
            return;
        }
        match self.updates.status() {
            UpdateStatus::Downloading { .. } => return,
            UpdateStatus::Ready(_) if self.updates.waiting() => {
                if self.updates.can_click_waiting() {
                    self.begin_restart_feedback(RestartClick::Now, tx);
                    self.updates.disarm_restart();
                    self.request_update_restart(RestartTiming::Now, tx);
                }
            }
            UpdateStatus::Ready(_) => {
                if !self.updates.refresh_ready(ReadyAction::Confirm) {
                    self.updates.confirm_open = true;
                }
            }
            _ => self.check_updates(tx),
        }
        tx.instant();
    }

    pub(crate) fn restart_when_safe(&mut self, tx: &mut Tx) {
        if self.updates.work_settling()
            || self.tasks.export.is_busy()
            || self.tasks.copy_image.is_busy()
            || self.document.is_busy()
            || self.workspace.has_pending_comment_edits()
            || self.file_prompt_active()
        {
            self.updates.arm_restart(RestartWaitOrigin::InstallResponse);
            if let Some(delay) = self.updates.next_wake() {
                tx.wake_after(delay);
            }
            tx.instant();
        } else {
            self.request_update_restart(RestartTiming::WhenSafe, tx);
        }
    }

    pub(crate) fn restart_blocker(&self) -> Option<&'static str> {
        if self.tasks.export.is_busy() || self.tasks.copy_image.is_busy() || self.document.is_busy()
        {
            Some("正在处理文件或图片")
        } else if self.updates.work_settling() {
            Some("后台任务刚结束")
        } else if (!self.updates.requested_wait() && self.document_modified())
            || self.workspace.has_pending_comment_edits()
        {
            Some("草稿有未保存的修改")
        } else if self.updates.full_screen && !self.updates.requested_wait() {
            Some("窗口正在全屏显示")
        } else if self.updates.recently_used() {
            Some("窗口正在使用")
        } else if self.updates.confirm_open || !self.file_commands_available() {
            Some("正在等待当前操作结束")
        } else {
            None
        }
    }

    pub(crate) fn snooze_update(&mut self, tx: &mut Tx) {
        self.change_update_notice(true, tx);
    }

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
        if !self.open_manual_download(tx) {
            self.updates.advance();
            tx.instant();
        }
    }

    fn open_manual_download(&self, tx: &mut Tx) -> bool {
        let UpdateStatus::ManualDownload { release, .. } = self.updates.status() else {
            return false;
        };
        tx.open_url(&format!(
            "https://github.com/matharts/zhiji/releases/tag/v{}",
            release.version
        ))
        .expect("signed release has a semantic version");
        true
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

/// 在当前窗口确认新版说明，隐藏提醒的反馈独立于标题栏布局。
pub(crate) fn overlay(state: &AppState, [width, height]: [f32; 2]) -> Option<El> {
    let update = state.updates.status();
    let installed = state.updates.installed_notes.is_some();
    if let Some(release) = state.updates.installed_notes.as_ref().or_else(|| {
        if state.updates.confirm_open {
            update.release()
        } else {
            None
        }
    }) {
        use zhiji_ui::{ConfirmationDialog, dialog_title, update_dialog_button as dialog_button};
        let title = format!(
            "{} {}",
            t(if installed {
                "已更新至知几"
            } else {
                "更新至知几"
            }),
            release.version
        );
        let body = if let Some(notes) = release
            .notes
            .as_deref()
            .and_then(crate::updates::notes::ReleaseNotes::parse)
        {
            rune::col()
                .key("restart-release-notes")
                .w_full()
                .max_h((height - 196.0).clamp(60.0, 360.0))
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(notes.restart_summary::<AppState>())
        } else {
            let url = format!(
                "https://github.com/matharts/zhiji/releases/tag/v{}",
                release.version
            );
            rune::col()
                .gap(8.0)
                .child(label("此版本未提供更新说明。", 14.0, ColorToken::InkBody))
                .child(
                    dialog_button("update-release-page", t("查看发行页"), false)
                        .w(108.0)
                        .on_press_tx(move |_: &mut AppState, tx| {
                            let _ = tx.open_url(&url);
                        }),
                )
        };
        let panel_width = (width - 48.0).clamp(240.0, 528.0);
        let body = rune::col()
            .w_full()
            .px(14.0)
            .py(12.0)
            .radius(8.0)
            .fill(color(ColorToken::SurfaceTint).alpha(0.72))
            .child(body);
        let subtitle = if installed {
            t("本次更新内容")
        } else {
            format!("自 {} 以来的更新", env!("CARGO_PKG_VERSION"))
        };
        let header = rune::col()
            .gap(5.0)
            .child(dialog_title(&title, ColorToken::InkHeading).wrap())
            .child(crate::i18n::regular_label(
                subtitle,
                13.0,
                ColorToken::InkMuted,
            ));
        if installed {
            return Some(
                ConfirmationDialog::new(
                    "update-complete",
                    &title,
                    &title,
                    body,
                    el(),
                    dialog_button("update-done", t("完成"), false)
                        .autofocus()
                        .on_press(|s: &mut AppState| s.updates.installed_notes = None),
                )
                .update_width(panel_width)
                .update_header(header)
                .leading_action(if state.updates.reopened_notes {
                    el()
                } else {
                    zhiji_ui::Switch::new(
                        "update-notes-quiet-today",
                        t("今天不再提醒"),
                        state.updates.notes_quiet_today(),
                    )
                    .compact()
                    .on_toggle_tx(|s: &mut AppState, tx| {
                        s.updates.toggle_quiet_notes_today();
                        tx.instant();
                    })
                    .build()
                    .w(132.0)
                })
                .dismiss_on_backdrop()
                .modal(
                    if state.updates.reopened_notes {
                        "update-read-installed-notes"
                    } else {
                        "app-identity"
                    },
                    |s: &mut AppState| s.updates.installed_notes = None,
                ),
            );
        }
        return Some(
            ConfirmationDialog::new(
                "update-confirm",
                &title,
                &title,
                body,
                el(),
                dialog_button("update-confirm-restart", t("重启并更新"), true)
                    .autofocus()
                    .w(108.0)
                    .on_press_tx(|s: &mut AppState, tx| {
                        s.updates.close_confirm();
                        s.begin_restart_feedback(RestartClick::Confirm, tx);
                        s.restart_when_safe(tx);
                    }),
            )
            .update_width(panel_width)
            .leading_action(
                dialog_button("update-later", t("稍后"), false)
                    .on_press(|s: &mut AppState| s.updates.close_confirm()),
            )
            .update_header(header)
            .dismiss_on_backdrop()
            .modal("titlebar-update", |s: &mut AppState| {
                s.updates.close_confirm()
            }),
        );
    }
    let inline_notice = state.workspace.presentation().settings_open()
        && !state.workspace.presentation().sidebar_collapsed()
        && state.workspace.settings_category() == crate::preferences::Category::About
        && state.updates.settings_open
        && state.updates.show_badge
        && state.updates.notice_dismissed();
    (state.updates.snooze_confirmation() && !inline_notice).then(|| {
        let message = "已隐藏，三天内暂停普通更新提醒。设置中仍可查看。";
        el().key("update-snoozed")
            .px(10.0)
            .py(7.0)
            .radius(6.0)
            .fill(color(ColorToken::Canvas))
            .role("status")
            .label(t(message))
            .child(label(message, 13.0, ColorToken::InkBody).a11y_hidden())
            .anchored("open-settings", Side::Bottom, Align::End, 6.0)
    })
}
