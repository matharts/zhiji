//! 设置读取故障、持久化串行写入及退出失败的明确恢复选择，不在提示消失时隐式覆盖文件。

use std::path::PathBuf;

use crate::chart::SealAppearance;
use crate::diagnostics::DiagnosticEvent;
use crate::i18n::{regular_label, t};
use rune::{El, Tx, Waker, col, row};
use zhiji_ui::{ColorToken, ConfirmationDialog, dialog_button};

use super::AppState;
use crate::preferences::persistence::PreferenceWriter;
use crate::preferences::settings::{self, AppearanceMode, Preferences, ReadError};

#[derive(Clone, Copy, Default)]
pub(super) enum Recovery {
    #[default]
    Healthy,
    Blocked(ReadError),
    Approved,
}

/// 更新提醒隐藏/恢复写入结束后的结算结果。
pub(super) enum NoticeSaveOutcome {
    /// 写入成功，调用方可确认隐藏状态。
    Saved,
    /// 写入失败或被故障保护阻断，须回滚到实际落盘值或修改前快照。
    Rollback(([u64; 3], u64)),
}

/// 外部修复设置文件后的重载尝试结果。
pub(super) enum ReloadResult {
    /// 后台正在写入或未配置文件路径，本次忽略。
    Skipped,
    /// 已读取并校验出新的完整偏好。
    Loaded(Box<Preferences>),
    /// 读取仍失败，已继续保持故障保护。
    Failed,
}

/// 收口偏好持久化、读取故障保护、配色去重与更新提醒写入回滚点。
///
/// 核心不变量：
/// - `Recovery::Blocked` 期间绝不覆盖原配置文件，`persist` 仅置位错误并结算待回滚的提醒状态。
/// - `Recovery::Approved` 经用户确认后走备份恢复路径，写入成功且无故障时自动回到 `Healthy`。
/// - `submitted_colors` 记住最近一次应用或提交的配色快照，防止保存失败时逐帧重试。
#[derive(Default)]
pub(super) struct PreferenceState {
    path: Option<PathBuf>,
    writer: PreferenceWriter,
    error: bool,
    dialog_open: bool,
    recovery: Recovery,
    submitted_colors: Option<(crate::color::Palette, SealAppearance)>,
    notice_before_save: Option<([u64; 3], u64)>,
}

impl PreferenceState {
    /// 配置偏好文件路径（无头或单测可保持为空）。
    pub(super) fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    /// 仅文件缺失时迁移旧外观配置；读取故障返回临时默认值并锁住自动覆盖。
    pub(super) fn load(&self) -> (Preferences, Recovery) {
        let loaded = self
            .path
            .as_deref()
            .map(settings::read)
            .unwrap_or(Err(ReadError::Missing));
        match loaded {
            Ok(preferences) => (preferences, Recovery::Healthy),
            Err(ReadError::Missing) => {
                let mut preferences = Preferences::default();
                if let Some(path) = crate::preferences::appearance::path()
                    && path.exists()
                {
                    preferences.values.workspace.appearance =
                        if crate::preferences::appearance::read(&path) {
                            AppearanceMode::Dark
                        } else {
                            AppearanceMode::Light
                        };
                }
                (preferences, Recovery::Healthy)
            }
            Err(error) => {
                let mut temporary = Preferences::default();
                temporary.values.automatic_updates = false;
                (temporary, Recovery::Blocked(error))
            }
        }
    }

    /// 在应用完加载出的偏好后落定恢复阶段与错误标记。
    pub(super) fn finish_load(&mut self, recovery: Recovery) {
        self.recovery = recovery;
        self.error = !matches!(recovery, Recovery::Healthy);
    }

    /// 返回当前阻塞自动覆盖的读取故障，供启动诊断记录。
    pub(super) fn blocked_error(&self) -> Option<ReadError> {
        match self.recovery {
            Recovery::Blocked(error) => Some(error),
            Recovery::Healthy | Recovery::Approved => None,
        }
    }

    /// 判断当前是否处于读取故障恢复流程（尚未回到健康状态）。
    pub(super) fn read_failed(&self) -> bool {
        !matches!(self.recovery, Recovery::Healthy)
    }

    /// 判断当前是否存在未消除的设置读取或写入错误。
    pub(super) fn has_error(&self) -> bool {
        self.error
    }

    /// 判断设置故障恢复弹窗当前是否处于打开状态。
    pub(super) fn dialog_open(&self) -> bool {
        self.dialog_open
    }

    /// 打开设置故障恢复弹窗。
    pub(super) fn open_dialog(&mut self) {
        self.dialog_open = true;
    }

    /// 关闭设置故障恢复弹窗。
    pub(super) fn close_dialog(&mut self) {
        self.dialog_open = false;
    }

    /// 判断后台设置写入线程是否忙碌。
    pub(super) fn is_busy(&self) -> bool {
        self.writer.is_busy()
    }

    /// 应用偏好后同步已提交配色快照并清除临时错误标记。
    pub(super) fn mark_applied(&mut self, palette: crate::color::Palette, seal: SealAppearance) {
        self.submitted_colors = Some((palette, seal));
        self.error = false;
    }

    /// 仅在已配置文件路径且配色或印章外观相对已提交快照变化时要求持久化。
    pub(super) fn colors_need_persist(
        &self,
        palette: &crate::color::Palette,
        seal: SealAppearance,
    ) -> bool {
        self.path.is_some()
            && self
                .submitted_colors
                .as_ref()
                .is_none_or(|(submitted_palette, submitted_seal)| {
                    submitted_palette != palette || *submitted_seal != seal
                })
    }

    /// 在修改更新提醒隐藏状态前记录首个回滚点，连续切换只保留最初值。
    pub(super) fn begin_notice_change(&mut self, current: ([u64; 3], u64)) {
        self.notice_before_save.get_or_insert(current);
    }

    /// 冻结当前偏好并提交串行写入；已提交配色阻止失败后的逐帧重试。
    pub(super) fn persist(
        &mut self,
        preferences: Preferences,
        has_app_handle: bool,
        waker: Option<Waker>,
    ) -> Option<NoticeSaveOutcome> {
        self.submitted_colors = Some((
            preferences.palette.clone(),
            preferences.values.workspace.seal_appearance,
        ));
        if matches!(self.recovery, Recovery::Blocked(_)) {
            self.error = true;
            return self.finish_notice_save();
        }
        let Some(path) = self.path.clone() else {
            self.error = has_app_handle;
            return self.finish_notice_save();
        };
        if matches!(self.recovery, Recovery::Approved) {
            self.writer.recover(path, preferences, waker);
        } else {
            self.writer.request(path, preferences, waker);
        }
        self.report_result()
    }

    /// 轮询后台写入线程并在完成时更新错误状态与提醒回滚结果。
    pub(super) fn poll(&mut self) -> (bool, Option<NoticeSaveOutcome>) {
        if self.writer.poll() {
            (true, self.report_result())
        } else {
            (false, None)
        }
    }

    /// 授权重试或备份恢复；后台写入忙碌时拒绝重入。
    pub(super) fn approve_retry(&mut self) -> bool {
        if self.writer.is_busy() {
            return false;
        }
        if matches!(self.recovery, Recovery::Blocked(_)) {
            self.recovery = Recovery::Approved;
        }
        true
    }

    /// 尝试重新读取配置文件；失败时保留现有内存设置并继续阻塞自动覆盖。
    pub(super) fn try_reload(&mut self) -> ReloadResult {
        if self.writer.is_busy() {
            return ReloadResult::Skipped;
        }
        let Some(path) = &self.path else {
            return ReloadResult::Skipped;
        };
        match settings::read(path) {
            Ok(preferences) => ReloadResult::Loaded(Box::new(preferences)),
            Err(error) => {
                self.recovery = Recovery::Blocked(error);
                self.error = true;
                ReloadResult::Failed
            }
        }
    }

    /// 重载成功并应用到工作区后，结束写入器恢复状态并复位为健康。
    pub(super) fn complete_reload(&mut self) {
        self.writer.complete_recovery();
        self.recovery = Recovery::Healthy;
    }

    /// 在提交失败或任务完成时更新一次反馈，不输出路径和设置内容。
    fn report_result(&mut self) -> Option<NoticeSaveOutcome> {
        if !self.writer.is_busy()
            && self.writer.failure().is_none()
            && matches!(self.recovery, Recovery::Approved)
        {
            self.writer.complete_recovery();
            self.recovery = Recovery::Healthy;
        }
        self.error = self.writer.failure().is_some() || !matches!(self.recovery, Recovery::Healthy);
        let notice = self.finish_notice_save();
        if let Some(kind) = self.writer.failure() {
            crate::diagnostics::record(DiagnosticEvent::PreferencesWriteFailed(kind));
        }
        notice
    }

    /// 隐藏确认只在落盘后出现。若连续切换期间有一次写入成功，失败时回到实际落盘的选择。
    fn finish_notice_save(&mut self) -> Option<NoticeSaveOutcome> {
        if self.writer.is_busy() {
            return None;
        }
        let previous = self.notice_before_save.take()?;
        if self.error {
            let saved = self
                .writer
                .last_saved_values()
                .map(|v| (v.update_hidden_version, v.update_hidden_until))
                .unwrap_or(previous);
            Some(NoticeSaveOutcome::Rollback(saved))
        } else {
            Some(NoticeSaveOutcome::Saved)
        }
    }

    #[cfg(test)]
    pub(super) fn set_path_for_test(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    #[cfg(test)]
    pub(super) fn writer_mut_for_test(&mut self) -> &mut PreferenceWriter {
        &mut self.writer
    }

    #[cfg(test)]
    pub(super) fn is_healthy(&self) -> bool {
        matches!(self.recovery, Recovery::Healthy)
    }
}

impl AppState {
    /// 打开设置故障恢复弹窗。
    pub(crate) fn open_preferences_dialog(&mut self) {
        self.preferences.open_dialog();
    }

    /// 关闭设置故障恢复弹窗。
    pub(crate) fn close_preferences_dialog(&mut self) {
        self.preferences.close_dialog();
    }

    #[cfg(test)]
    /// 判断设置故障恢复弹窗是否打开。
    pub(crate) fn preferences_dialog_open(&self) -> bool {
        self.preferences.dialog_open()
    }

    /// 读取故障与写入失败使用同一个恢复入口，退出确认不能被菜单绕过。
    pub(crate) fn preferences_prompt_active(&self) -> bool {
        self.preferences.dialog_open() || self.preferences_close_waiting()
    }

    /// 继续使用当前会话，保留未保存设置和原始配置文件。
    pub(crate) fn dismiss_preferences_prompt(&mut self) {
        self.preferences.close_dialog();
        self.file_flow.dismiss_preferences_wait();
    }

    /// 普通失败重试写入；读取故障须明确授权备份后保存当前临时设置。
    pub(crate) fn retry_preferences(&mut self, tx: &mut Tx) {
        if !self.preferences.approve_retry() {
            return;
        }
        self.preferences.close_dialog();
        self.resume_preferences_close(false);
        self.persist_preferences();
        self.poll(0.0, tx);
        tx.instant();
    }

    /// 外部修复后重新读取设置；失败保留当前内存设置和故障保护。
    fn reload_preferences(&mut self, tx: &mut Tx) {
        match self.preferences.try_reload() {
            ReloadResult::Skipped => return,
            ReloadResult::Loaded(preferences) => {
                self.apply_preferences(*preferences);
                self.preferences.complete_reload();
                self.preferences.close_dialog();
                self.resume_preferences_close(false);
                self.persist_preferences();
            }
            ReloadResult::Failed => {}
        }
        self.poll(0.0, tx);
        tx.instant();
    }
}

/// 只在存在故障时提供恢复入口，正常界面不新增常显说明。
pub(crate) fn dialog(state: &AppState) -> Option<El> {
    if !state.preferences_prompt_active() {
        return None;
    }
    let read_failed = state.preferences.read_failed();
    let (title, detail, action) = if read_failed {
        (
            "无法读取设置",
            "原设置文件尚未改动。可修复后重新读取，或备份原文件再保存当前设置。不保存设置退出会丢失本次设置修改。",
            "备份并保存",
        )
    } else {
        (
            "设置未保存",
            "重试保存，或继续使用当前会话。不保存设置退出后，本次设置修改将丢失。",
            "重试保存",
        )
    };
    let mut alternatives = row().gap(12.0).child(
        dialog_button("preferences-continue", t("继续使用"), false)
            .on_press(|state: &mut AppState, tx: &mut Tx| {
                state.dismiss_preferences_prompt();
                tx.instant();
            })
            .w(92.0),
    );
    let mut detail = col()
        .key("preferences-recovery-body")
        .w(392.0)
        .gap(12.0)
        .child(
            regular_label(detail, 14.0, ColorToken::InkBody)
                .w_full()
                .wrap(),
        );
    if read_failed {
        detail = detail.child(
            row().w_full().justify_end().child(
                dialog_button("preferences-reload", t("重新读取"), false)
                    .w(92.0)
                    .on_press(AppState::reload_preferences),
            ),
        );
    }
    if state.preferences_close_can_discard() {
        alternatives = alternatives.child(
            dialog_button("preferences-discard", t("放弃设置并退出"), false)
                .w(144.0)
                .on_press(AppState::discard_preferences_on_exit),
        );
    }
    Some(
        ConfirmationDialog::new(
            "preferences-recovery",
            t(title),
            t(title),
            detail,
            alternatives,
            dialog_button("preferences-retry", t(action), true)
                .w(if read_failed { 110.0 } else { 92.0 })
                .on_press(AppState::retry_preferences),
        )
        .modal("night-mode", AppState::dismiss_preferences_prompt),
    )
}
