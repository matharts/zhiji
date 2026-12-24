//! 将应用根状态适配为设置面板、关于页、颜色编辑器和工作区的宿主接口。

use rune::{Image, Tx};

use super::state::AppState;
use crate::preferences::PreferencesHost;
use crate::preferences::color_editor::ColorEdit;
use crate::preferences::settings::{PreferenceChange, PreferenceValues, Preferences};
use crate::workspace::Workspace;

impl crate::preferences::AboutHost for AppState {
    /// 请求复制应用信息，写入确认后显示短暂反馈。
    fn copy_app_info(&mut self, tx: &mut Tx) {
        self.copy_text(
            super::text_copy::TextCopyTarget::AppInfo,
            super::links::app_info(),
            tx,
        );
    }

    /// 请求复制诊断路径，写入确认后显示短暂反馈。
    fn copy_diagnostics_path(&mut self, tx: &mut Tx) {
        let path = self
            .diagnostics
            .directory()
            .map(std::path::Path::to_path_buf);
        let Some(path) = path else {
            return;
        };
        self.copy_text(
            super::text_copy::TextCopyTarget::DiagnosticsPath,
            path.to_string_lossy(),
            tx,
        );
    }

    /// 借用版本检查结果，不隐式发起请求。
    fn update_status(&self) -> &crate::updates::UpdateStatus {
        self.updates.status()
    }

    /// 关于页和菜单打开同一更新弹窗。
    fn check_updates(&mut self, tx: &mut Tx) {
        AppState::check_updates(self, tx);
    }

    fn toggle_update_notes(&mut self, tx: &mut Tx) {
        self.updates.toggle_notes();
        tx.instant();
    }

    fn update_notice_dismissed(&self) -> bool {
        self.updates.show_badge && self.updates.notice_dismissed()
    }
    fn confirming_update_snooze(&self) -> bool {
        self.updates.snooze_confirmation()
    }
    fn restore_update_notice(&mut self, tx: &mut Tx) {
        self.change_update_notice(false, tx);
    }
    fn update_settings_open(&self) -> bool {
        self.updates.settings_open
    }
    fn toggle_update_settings(&mut self, tx: &mut Tx) {
        self.updates.settings_open = !self.updates.settings_open;
        tx.instant();
    }
    fn update_notes_open(&self) -> bool {
        self.updates.notes_open()
    }

    fn can_reopen_update_notes(&self) -> bool {
        self.updates.last_install.is_some()
    }

    fn reopen_update_notes(&mut self, tx: &mut Tx) {
        self.updates.reopened_notes = true;
        self.updates.installed_notes = self.updates.last_install.clone();
        tx.instant();
    }

    fn update_waiting(&self) -> bool {
        self.updates.waiting()
    }

    fn update_wait_expired(&self) -> bool {
        self.updates.restart_wait_expired()
    }

    fn restart_update_now(&mut self, tx: &mut Tx) {
        self.updates.disarm_restart();
        self.request_update_restart(crate::updates::RestartTiming::Now, tx);
    }

    fn cancel_restart_wait(&mut self, tx: &mut Tx) {
        self.updates.cancel_restart_wait();
        tx.instant();
    }

    fn advance_update(&mut self, tx: &mut Tx) {
        if !self.open_manual_download(tx) {
            self.updates.advance();
            tx.instant();
        }
    }

    fn cancel_update(&mut self, tx: &mut Tx) {
        self.updates.cancel();
        tx.instant();
    }

    fn retry_update(&mut self, tx: &mut Tx) {
        self.updates.check();
        tx.instant();
    }

    fn copy_update_backup_path(&mut self, tx: &mut Tx) {
        if let Some(path) = self.updates.status().recovery_path() {
            tx.copy(path.to_string_lossy());
        }
    }

    /// 关于页和系统菜单共用离线帮助。
    fn show_help(&mut self, tx: &mut Tx) {
        AppState::show_help(self, tx);
    }

    /// 设置页只发出反馈意图，平台打开行为仍由应用绑定。
    fn open_feedback(&mut self, tx: &mut Tx) {
        super::links::open_feedback(tx);
    }

    /// 复用窗口身份所用的内嵌应用图标。
    fn app_icon(&self) -> Option<&Image> {
        self.host.app_icon()
    }

    /// 借用日志目录及后台打开状态。
    fn diagnostics(&self) -> crate::diagnostics::DiagnosticStatus<'_> {
        self.diagnostics.status()
    }

    /// 发起系统目录打开任务，并在完成后统一轮询反馈。
    fn open_diagnostics(&mut self, tx: &mut Tx) {
        if let Some(wake) = self.host.waker() {
            self.diagnostics.open(wake);
            tx.instant();
        }
    }

    /// 仅在未播放开场且未关闭时启动重播，保留当前会话。
    fn replay_launch(&mut self, tx: &mut Tx) {
        if self.launch.active() || self.is_closing() {
            return;
        }
        if let Some(wake) = self.host.waker() {
            self.launch = super::launch::Launch::replay(wake);
            tx.instant();
        }
    }
}

impl crate::preferences::ColorEditorHost for AppState {
    /// 借用当前会话配色供设置视图展示。
    fn palette(&self) -> &crate::color::Palette {
        self.session().palette()
    }

    /// 借用颜色编辑器的界面状态。
    fn color_editor(&self) -> &crate::preferences::color_editor::ColorEditor {
        self.workspace.color_editor()
    }

    /// 取得绑定当前会话配色的编辑事务。
    fn edit_colors(&mut self) -> ColorEdit<'_> {
        self.workspace.edit_colors()
    }

    /// 将颜色字段的悬停变化传递给工作区。
    fn set_color_field_hover(
        &mut self,
        field: crate::preferences::color_editor::ColorField,
        inside: bool,
    ) {
        self.workspace.set_color_field_hover(field, inside);
    }
}

impl PreferencesHost for AppState {
    /// 从各自权威状态生成只读设置值，视图和持久化共用此投影。
    fn preferences(&self) -> PreferenceValues {
        PreferenceValues {
            automatic_updates: self.updates.automatic(),
            auto_download: self.updates.auto_download,
            update_interval_minutes: self.updates.schedule.interval_minutes(),
            last_update_download: self.updates.schedule.last_download,
            show_update_badge: self.updates.show_badge,
            auto_restart: self.updates.auto_restart,
            show_update_changes: self.updates.show_changes,
            update_hidden_version: self.updates.hidden_version,
            update_notice_base: (self.updates.hidden_until != 0
                || self.updates.known_urgent.is_some())
            .then(crate::preferences::settings::update_notice_base),
            update_known_urgent: self.updates.known_urgent,
            update_hidden_until: self.updates.hidden_until,
            workspace: self.workspace.preferences(),
            late_zi_next: self.workspace.late_zi_next(),
            pillar_day_start_zi: self.workspace.pillar_day_start_zi(),
        }
    }

    /// 设置动作共用一个保存出口，字段处理不再逐项接线持久化。
    fn change_preference(&mut self, change: PreferenceChange) {
        self.apply_preference(change);
        self.persist_preferences();
    }

    /// 读取当前设置分类。
    fn settings_category(&self) -> crate::preferences::Category {
        self.workspace.settings_category()
    }

    /// 切换设置分类并收尾旧分类编辑。
    fn set_settings_category(&mut self, category: crate::preferences::Category) {
        self.workspace.set_settings_category(category);
    }
    /// 打开或关闭设置，临时编辑的收尾由工作区处理。
    fn set_settings_open(&mut self, open: bool) {
        self.workspace.set_settings_open(open);
    }
    /// 判断恢复默认确认是否展开。
    fn reset_confirmation(&self) -> bool {
        self.workspace.reset_confirmation()
    }
    /// 控制恢复默认确认的临时显示状态。
    fn set_reset_confirmation(&mut self, open: bool) {
        self.workspace.set_reset_confirmation(open);
    }
    /// 恢复默认偏好和窗口尺寸并持久化，不清除文档内容。
    fn reset_preferences(&mut self) {
        let mut defaults = Preferences::default();
        defaults.values.automatic_updates = self.updates.automatic();
        defaults.values.last_update_download = self.updates.schedule.last_download;
        defaults.window.size = Some(crate::preferences::settings::DEFAULT_WINDOW_SIZE.into());
        self.workspace.finish_preferences_reset();
        self.apply_preferences(defaults);
        self.window
            .queue_reset_size(crate::preferences::settings::DEFAULT_WINDOW_SIZE);
        self.persist_preferences();
    }
}

impl crate::workspace::view::WorkspaceHost for AppState {
    /// 将业务视图绑定到当前唯一工作区。
    fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    /// 为交互动作提供与只读视图相同的工作区。
    fn workspace_mut(&mut self) -> &mut Workspace {
        &mut self.workspace
    }
}
