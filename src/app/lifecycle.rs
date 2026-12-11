//! 将关闭决策接到窗口、设置与更新安装。

use std::time::{Duration, Instant};

use rune::Tx;

use super::AppState;
use super::file_flow::{
    CloseDecision, CloseEvents, CloseStep, CloseWork, DraftDuringClose, ExitAttempt,
};

impl AppState {
    /// 返回窗口或应用是否正在收尾，供菜单和交互入口统一选择可用状态。
    pub(super) fn is_closing(&self) -> bool {
        self.file_flow.is_closing()
    }

    /// 设置故障确认属于当前退出尝试，重复退出命令不能跳过它。
    pub(crate) fn preferences_close_waiting(&self) -> bool {
        self.file_flow.preferences_close_waiting()
    }

    /// 只有普通退出允许用户明确放弃本次设置写入。
    pub(crate) fn preferences_close_can_discard(&self) -> bool {
        self.file_flow.preferences_close_can_discard()
    }

    /// 恢复当前收尾阶段并保留文档批准快照，供最终关闭前复核。
    pub(super) fn resume_preferences_close(&mut self, discard: bool) {
        self.file_flow.resume_preferences_close(discard);
    }

    /// 明确放弃的是本次设置写入，之后仍复核草稿批准快照。
    pub(crate) fn discard_preferences_on_exit(&mut self, tx: &mut Tx) {
        if !self.preferences_close_can_discard() {
            return;
        }
        self.preferences_dialog = false;
        self.resume_preferences_close(true);
        self.poll(0.0, tx);
    }

    /// 打开窗口供用户处理关闭过程中出现的提示。
    fn show_close_feedback(&self, tx: &mut Tx) {
        if let Some(handle) = &self.app_handle {
            handle.open();
        }
        tx.instant();
    }

    /// 采集关闭所需的任务状态，将流程决定交给各任务执行。
    pub(super) fn poll_closing(&mut self, tx: &mut Tx, events: CloseEvents) -> bool {
        #[cfg(feature = "visual-test")]
        crate::typesetting_probe::record_close();
        let draft = match self
            .file_flow
            .prepare_close(events, self.document.confirmation())
        {
            CloseStep::Idle => return false,
            CloseStep::CheckInstallation => {
                let result = self.updates.take_install_result();
                // 普通退出只静默尝试一次；失败时继续退出，人工恢复则留下备份位置。
                if result.is_some()
                    && self.updates.installing_on_quit
                    && self.updates.status().recovery_path().is_none()
                {
                    tx.quit();
                    return true;
                }
                let decision = self.file_flow.installation_result(result);
                return self.apply_close_decision(decision, tx) || result.is_some();
            }
            CloseStep::Drain(draft) => draft,
        };

        if self.tasks.export.conflict().is_some() {
            self.tasks.export.request_close(self.waker.clone());
        }
        match draft {
            DraftDuringClose::Continue => {}
            DraftDuringClose::CancelOpen => {
                self.document.confirm(false, self.waker.clone());
            }
            DraftDuringClose::Reopen => {
                return self.apply_close_decision(CloseDecision::Reopen, tx);
            }
        }
        let work = CloseWork {
            saving: self.document.is_saving() || self.preference_writer.is_busy(),
            export_or_read_busy: self.tasks.export.is_busy() || self.document.is_working(),
            copy_busy: self.tasks.copy_image.is_busy(),
            preferences_error: self.preferences_error,
        };
        let Some(progress) = self
            .file_flow
            .advance_close(Instant::now(), work, |approved| {
                self.workspace.matches_draft(approved)
            })
        else {
            return false;
        };
        if progress.abandon_export {
            self.tasks.export.abandon();
        }
        self.apply_close_decision(progress.decision, tx)
    }

    /// 窗口和后台任务执行关闭决策，文件流程持有阶段及其后续转换。
    fn apply_close_decision(&mut self, decision: CloseDecision, tx: &mut Tx) -> bool {
        match decision {
            CloseDecision::Wait(delay) => {
                tx.wake_after(delay);
                return false;
            }
            CloseDecision::Reopen | CloseDecision::RecoverPreferences => {
                self.show_close_feedback(tx)
            }
            CloseDecision::CopyStillBusy => {
                self.tasks.copy_image.report_pending_on_close();
                self.show_close_feedback(tx);
                tx.wake_after(Duration::from_secs(3));
            }
            CloseDecision::RejectUpdate => {
                self.updates.save_failed();
                self.show_close_feedback(tx);
                self.preferences_dialog = true;
            }
            CloseDecision::RetryExit(intent) => {
                self.show_close_feedback(tx);
                self.request_exit(intent, tx);
            }
            CloseDecision::Install { automatic } => {
                use crate::platform::update_restart::{InstallMode, WindowState};
                let mode = if automatic {
                    InstallMode::Automatic(WindowState::capture())
                } else {
                    InstallMode::User
                };
                let started = self.updates.resume_install(mode);
                return self
                    .file_flow
                    .installation_started(started)
                    .is_some_and(|decision| self.apply_close_decision(decision, tx));
            }
            CloseDecision::Quit => {
                if self.updates.can_install_on_quit()
                    && self
                        .updates
                        .resume_install(crate::platform::update_restart::InstallMode::Quit)
                {
                    self.file_flow.installation_started(true);
                    return true;
                }
                tx.quit();
                return false;
            }
            CloseDecision::Hide => {
                if let Some(handle) = &self.app_handle {
                    handle.hide();
                }
                return false;
            }
        }
        true
    }

    /// 响应窗口关闭；macOS 保留会话，其余平台进入完整退出流程。
    pub(crate) fn on_close(&mut self, tx: &mut Tx) {
        if self.preferences_prompt_active() {
            self.show_close_feedback(tx);
            return;
        }
        if matches!(
            self.updates.status(),
            crate::updates::UpdateStatus::Installing
        ) {
            self.show_close_feedback(tx);
            return;
        }
        self.launch.finish();
        if cfg!(target_os = "macos") {
            self.save_preferences_on_close();
            self.file_flow.start_hide(Instant::now());
            self.tasks.export.request_close(self.waker.clone());
            self.poll(0.0, tx);
        } else {
            self.request_quit(tx);
        }
    }

    /// 将用户批准的最新草稿快照和退出意图送入关闭收尾。
    pub(super) fn approve_exit(&mut self, attempt: ExitAttempt, tx: &mut Tx) {
        self.launch.finish();
        let approved = self.workspace.capture_draft();
        self.save_preferences_on_close();
        self.file_flow
            .start_close(attempt, approved, Instant::now());
        self.tasks.export.request_close(self.waker.clone());
        self.poll(0.0, tx);
    }

    /// 关闭收尾期间阻止普通重开行为，避免绕过任务协调。
    pub(crate) fn on_reopen(&mut self, _: bool, _: &mut Tx) -> bool {
        self.is_closing() && !self.preferences_close_waiting()
    }

    #[cfg(test)]
    /// 直接推进图片任务宽限期，用现有阶段验证关闭而无需实际等待。
    pub(super) fn expire_close_grace(&mut self) {
        self.file_flow
            .expire_close_grace(|| self.workspace.draft_snapshot());
    }
}
