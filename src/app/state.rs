//! Rune 窗口根状态、后台任务组合和跨功能协调。

use rune::{Image, Tx, Waker};
use std::time::{Duration, Instant};
use zhiji_core::Input;

use super::preferences::Recovery;
use crate::chart::{SealAppearance, SealImages, seal_images};
use crate::diagnostics::{DiagnosticEvent, PreferenceReadFailure};
use crate::preferences::PreferencesHost;
use crate::preferences::color_editor::ColorEdit;
use crate::preferences::settings::{
    AppearanceMode, PreferenceChange, PreferenceValues, Preferences, ReadError, WindowLayout,
};
use crate::session::Session;
use crate::workspace::Workspace;

pub(crate) struct AppState {
    pub(super) file_flow: super::file_flow::FileFlow,
    pub(super) document_title: Option<String>,
    pub(crate) launch: super::launch::Launch,
    pub(crate) workspace: Workspace,
    pub(crate) document: crate::draft::DraftState,
    pub(crate) tasks: Tasks,
    pub(crate) seal_images: Option<&'static SealImages>,
    pub(crate) app_icon: Option<Image>,
    pub(crate) window_size: Option<(f32, f32)>,
    pub(crate) window_position: Option<(f32, f32)>,
    pub(super) preferences_path: Option<std::path::PathBuf>,
    pending_window_size: Option<(f32, f32)>,
    submitted_colors: Option<(crate::color::Palette, SealAppearance)>,
    pub(super) preference_writer: crate::preferences::persistence::PreferenceWriter,
    pub(crate) preferences_error: bool,
    notice_before_save: Option<([u64; 3], u64)>,
    pub(super) preferences_recovery: Recovery,
    pub(crate) preferences_dialog: bool,
    pub(crate) diagnostics: crate::diagnostics::Diagnostics,
    pub(crate) help: Option<super::help::HelpPage>,
    pub(crate) updates: crate::updates::Updates,
    pub(super) restart_feedback: Option<super::updates::RestartFeedback>,
    pub(crate) text_copy: super::text_copy::TextCopyFeedback,
    pub(super) waker: Option<Waker>,
    pub(super) app_handle: Option<rune::AppHandle<AppState>>,
    pub(super) menu_state: Option<super::menu::MenuState>,
}

#[derive(Default)]
/// 只组织图片输出任务；文档身份、保存基线和文件操作由 document 单独持有。
pub(crate) struct Tasks {
    pub(crate) export: crate::export::Export,
    pub(crate) copy_image: crate::export::copy::CopyImage,
}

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
        self.app_icon.as_ref()
    }

    /// 借用日志目录及后台打开状态。
    fn diagnostics(&self) -> crate::diagnostics::DiagnosticStatus<'_> {
        self.diagnostics.status()
    }

    /// 发起系统目录打开任务，并在完成后统一轮询反馈。
    fn open_diagnostics(&mut self, tx: &mut Tx) {
        if let Some(wake) = self.waker.clone() {
            self.diagnostics.open(wake);
            tx.instant();
        }
    }

    /// 仅在未播放开场且未关闭时启动重播，保留当前会话。
    fn replay_launch(&mut self, tx: &mut Tx) {
        if self.launch.active() || self.is_closing() {
            return;
        }
        if let Some(wake) = self.waker.clone() {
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
        self.window_size = Some(crate::preferences::settings::DEFAULT_WINDOW_SIZE);
        self.pending_window_size = Some(crate::preferences::settings::DEFAULT_WINDOW_SIZE);
        self.persist_preferences();
    }
}

impl Default for AppState {
    /// 用默认排盘输入构造不依赖原生句柄的根状态。
    fn default() -> Self {
        Self::with_input(Input::default())
    }
}

impl AppState {
    /// 加载、恢复默认和用户操作共用同一字段处理路径。
    fn apply_preference(&mut self, change: PreferenceChange) {
        match change {
            PreferenceChange::AutomaticUpdates(value) => self.updates.set_automatic(value),
            PreferenceChange::AutoDownload(value) => self.updates.set_auto_download(value),
            PreferenceChange::UpdateInterval(minutes) => self.updates.set_check_interval(minutes),
            PreferenceChange::LastUpdateDownload(time) => {
                self.updates.schedule.last_download = time
            }
            PreferenceChange::ShowUpdateBadge(value) => self.updates.show_badge = value,
            PreferenceChange::UpdateHiddenUntil(value) => self.updates.hidden_until = value,
            PreferenceChange::ShowUpdateChanges(v) => self.updates.show_changes = v,
            PreferenceChange::UpdateHiddenVersion(v) => self.updates.hidden_version = v,
            PreferenceChange::UpdateKnownUrgent(v) => self.updates.known_urgent = v,
            PreferenceChange::AutoRestart(value) => self.updates.set_auto_restart(value),
            PreferenceChange::Appearance(value) => self.workspace.set_appearance(value),
            PreferenceChange::Motion(value) => self.workspace.set_motion(value),
            PreferenceChange::DateMode(value) => self.workspace.set_default_date_mode(value),
            PreferenceChange::UiScale(value) => self.workspace.set_ui_scale(value),
            PreferenceChange::ChineseVariant(value) => {
                crate::fonts::select_language(value.tag());
                self.workspace.set_chinese_variant(value);
            }
            PreferenceChange::ChartChineseVariant(value) => {
                self.workspace.set_chart_chinese_variant(value);
            }
            PreferenceChange::InwardLabelPosition(value) => {
                self.workspace.set_inward_label_position(value);
            }
            PreferenceChange::SealAppearance(value) => self.workspace.set_seal_appearance(value),
            PreferenceChange::RestoreLayout(value) => self.workspace.set_restore_layout(value),
            PreferenceChange::RememberDisplay(value) => self.workspace.set_remember_display(value),
            PreferenceChange::ExportScale(value) => self.workspace.set_export_scale(value),
            PreferenceChange::LateZiNext(value) => self.workspace.set_late_zi_next(value),
            PreferenceChange::PillarDayStartZi(value) => {
                self.workspace.set_pillar_day_start_zi(value)
            }
        }
    }
    /// 发出文本复制请求，等 Rune 回报写入结果后再把待确认状态改为结果。
    fn copy_text(
        &mut self,
        target: super::text_copy::TextCopyTarget,
        text: impl Into<String>,
        tx: &mut Tx,
    ) {
        let request = self.text_copy.begin(target);
        tx.copy_then(text, move |state: &mut AppState, result, tx| {
            state.finish_text_copy(request, result.is_ok(), tx);
        });
        tx.instant();
    }

    /// 应用当前文本复制结果；被后续复制请求取代的回调保持静默。
    fn finish_text_copy(&mut self, request: u64, succeeded: bool, tx: &mut Tx) {
        if self.text_copy.complete(request, succeeded) {
            tx.wake_after(Duration::from_secs(3));
            tx.instant();
        }
    }

    /// 安装应用句柄、读取偏好，并按运行模式准备首次启动流程。
    pub(crate) fn with_handle(handle: rune::AppHandle<Self>, headless: bool) -> Self {
        let mut state = Self {
            app_handle: Some(handle),
            ..Self::default()
        };
        state.preferences_path = crate::preferences::settings::path();
        state.load_preferences();
        state.document.mark_clean(state.workspace.draft_snapshot());
        if !headless {
            crate::diagnostics::enable();
            if let Recovery::Blocked(error) = state.preferences_recovery {
                crate::diagnostics::record(DiagnosticEvent::PreferencesReadFailed(match error {
                    ReadError::Missing => PreferenceReadFailure::Missing,
                    ReadError::Io(kind) => PreferenceReadFailure::Io(kind),
                    ReadError::TooLarge => PreferenceReadFailure::TooLarge,
                    ReadError::Invalid => PreferenceReadFailure::Invalid,
                }));
            }
            crate::diagnostics::record(DiagnosticEvent::Startup);
            state.launch =
                super::launch::Launch::first_run(crate::preferences::settings::config_dir());
        }
        state
    }

    /// 按当前实际昼夜状态切换显式外观模式并保存。
    pub(crate) fn toggle_appearance(&mut self) {
        self.workspace
            .set_appearance(if self.workspace.night_mode() {
                AppearanceMode::Light
            } else {
                AppearanceMode::Dark
            });
        self.persist_preferences();
    }

    /// 仅文件缺失时迁移旧配置；读取故障使用临时默认值并锁住自动覆盖。
    fn load_preferences(&mut self) {
        let loaded = self
            .preferences_path
            .as_deref()
            .map(crate::preferences::settings::read)
            .unwrap_or(Err(ReadError::Missing));
        let (preferences, recovery) = match loaded {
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
        };
        self.apply_preferences(preferences);
        self.preferences_recovery = recovery;
        self.preferences_error = !matches!(recovery, Recovery::Healthy);
    }

    /// 安装偏好并校验窗口恢复值，不直接移动尚未创建的原生窗口。
    pub(super) fn apply_preferences(&mut self, mut preferences: Preferences) {
        let base = crate::preferences::settings::update_notice_base();
        if preferences
            .values
            .update_notice_base
            .is_some_and(|v| v != base)
        {
            preferences.values.update_hidden_until = 0;
            preferences.values.update_known_urgent = None;
        }
        for change in preferences.values.changes() {
            self.apply_preference(change);
        }
        self.workspace.set_palette(preferences.palette);
        self.workspace
            .set_display(if preferences.values.workspace.remember_display {
                preferences.display
            } else {
                crate::session::Display::default()
            });
        if preferences.values.workspace.restore_layout {
            self.workspace.apply_layout(preferences.window);
            self.pending_window_size = preferences.window.size.and_then(|[width, height]| {
                (width.is_finite() && height.is_finite() && width >= 600.0 && height >= 400.0)
                    .then_some((width, height))
            });
            self.window_position = preferences
                .window
                .position
                .and_then(|[x, y]| (x.is_finite() && y.is_finite()).then_some((x, y)));
        } else {
            self.workspace.apply_layout(WindowLayout::default());
            self.pending_window_size = None;
            self.window_position = None;
        }
        self.submitted_colors = Some((
            self.workspace.session().palette().clone(),
            self.workspace.preferences().seal_appearance,
        ));
        self.preferences_error = false;
    }

    /// 从工作区和窗口观测值汇总持久化偏好，不包含排盘文档。
    fn current_preferences(&self) -> Preferences {
        let layout = self.workspace.layout();
        Preferences {
            values: self.preferences(),
            palette: self.workspace.session().palette().clone(),
            display: self.workspace.session().display().clone(),
            window: WindowLayout {
                size: self.window_size.map(|(width, height)| [width, height]),
                position: self.window_position.map(|(x, y)| [x, y]),
                ..layout
            },
        }
    }

    pub(super) fn change_update_notice(&mut self, hide: bool, tx: &mut Tx) {
        self.notice_before_save
            .get_or_insert((self.updates.hidden_version, self.updates.hidden_until));
        if hide {
            self.updates.snooze();
        } else {
            self.updates.restore_notice();
        }
        self.persist_preferences();
        if let Some(delay) = self.updates.next_wake() {
            tx.wake_after(delay);
        }
        tx.instant();
    }

    /// 隐藏确认只在落盘后出现。若连续切换期间有一次写入成功，失败时回到实际落盘的选择。
    fn finish_notice_save(&mut self) {
        if self.preference_writer.is_busy() {
            return;
        }
        let Some(previous) = self.notice_before_save.take() else {
            return;
        };
        if self.preferences_error {
            let saved = self
                .preference_writer
                .last_saved_values()
                .map(|v| (v.update_hidden_version, v.update_hidden_until))
                .unwrap_or(previous);
            self.updates.restore_notice();
            (self.updates.hidden_version, self.updates.hidden_until) = saved;
        } else if self.updates.hidden_until != 0 {
            self.updates.confirm_snooze();
        }
    }

    /// 冻结当前偏好并提交串行写入；已提交配色阻止失败后的逐帧重试。
    pub(super) fn persist_preferences(&mut self) {
        let preferences = self.current_preferences();
        self.submitted_colors = Some((
            preferences.palette.clone(),
            preferences.values.workspace.seal_appearance,
        ));
        if matches!(self.preferences_recovery, Recovery::Blocked(_)) {
            self.preferences_error = true;
            self.finish_notice_save();
            return;
        }
        let Some(path) = self.preferences_path.clone() else {
            self.preferences_error = self.app_handle.is_some();
            self.finish_notice_save();
            return;
        };
        if matches!(self.preferences_recovery, Recovery::Approved) {
            self.preference_writer
                .recover(path, preferences, self.waker.clone());
        } else {
            self.preference_writer
                .request(path, preferences, self.waker.clone());
        }
        self.report_preferences_result();
    }

    /// 在提交失败或任务完成时更新一次反馈，不输出路径和设置内容。
    fn report_preferences_result(&mut self) {
        if !self.preference_writer.is_busy()
            && self.preference_writer.failure().is_none()
            && matches!(self.preferences_recovery, Recovery::Approved)
        {
            self.preference_writer.complete_recovery();
            self.preferences_recovery = Recovery::Healthy;
        }
        self.preferences_error = self.preference_writer.failure().is_some()
            || !matches!(self.preferences_recovery, Recovery::Healthy);
        self.finish_notice_save();
        if let Some(kind) = self.preference_writer.failure() {
            crate::diagnostics::record(DiagnosticEvent::PreferencesWriteFailed(kind));
        }
    }

    /// 返回当前草稿文件名，未命名时为空。
    pub(super) fn document_file_name(&self) -> Option<std::borrow::Cow<'_, str>> {
        self.document
            .path()?
            .file_name()
            .map(|name| name.to_string_lossy())
    }

    /// 判断是否存在正在进行的草稿、导出或图片复制任务。
    pub(super) fn has_busy_work(&self) -> bool {
        self.document.is_busy() || self.tasks.export.is_busy() || self.tasks.copy_image.is_busy()
    }

    /// 判断设置面板的关于页当前是否可见。
    pub(super) fn about_page_visible(&self) -> bool {
        let presentation = self.workspace.presentation();
        presentation.settings_open()
            && !presentation.sidebar_collapsed()
            && self.workspace.settings_category() == crate::preferences::Category::About
    }

    /// 打开或激活主窗口（如已有平台句柄）。
    pub(super) fn open_window(&self) {
        if let Some(handle) = &self.app_handle {
            handle.open();
        }
    }

    /// 取走尚未应用的窗口尺寸，确保同一恢复请求只消费一次。
    pub(crate) fn take_pending_window_size(&mut self) -> Option<(f32, f32)> {
        self.pending_window_size.take()
    }

    #[cfg(test)]
    /// 为后台任务测试注入可控唤醒器。
    pub(crate) fn set_test_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    /// 借用当前工作区的生效会话。
    pub(crate) fn session(&self) -> &Session {
        self.workspace.session()
    }

    /// 创建未加载平台资源的应用状态，并将初始工作区标记为未修改。
    pub(crate) fn with_input(input: Input) -> Self {
        let workspace = Workspace::with_input(input);
        let mut document = crate::draft::DraftState::default();
        document.mark_clean(workspace.draft_snapshot());
        Self {
            file_flow: super::file_flow::FileFlow::default(),
            document_title: None,
            workspace,
            launch: super::launch::Launch::default(),
            document,
            tasks: Tasks::default(),
            seal_images: None,
            app_icon: None,
            window_size: None,
            window_position: None,
            preferences_path: None,
            pending_window_size: None,
            submitted_colors: None,
            preference_writer: crate::preferences::persistence::PreferenceWriter::default(),
            preferences_error: false,
            notice_before_save: None,
            preferences_recovery: Recovery::Healthy,
            preferences_dialog: false,
            diagnostics: crate::diagnostics::Diagnostics::default(),
            help: None,
            updates: crate::updates::Updates::default(),
            restart_feedback: None,
            text_copy: super::text_copy::TextCopyFeedback::default(),
            waker: None,
            app_handle: None,
            menu_state: None,
        }
    }

    #[cfg(any(test, feature = "visual-test"))]
    /// 替换测试命盘并清除旧导出反馈。
    pub(crate) fn reset_chart(&mut self, input: Input) {
        self.workspace.reset_chart(input);
        self.tasks.export.clear_finished();
    }

    /// 空闲时冻结图片及倍率并打开保存面板，回调只处理匹配请求。
    pub(crate) fn request_export(&mut self, tx: &mut Tx) {
        if self.is_closing() || self.tasks.export.is_busy() || self.document.is_busy() {
            return;
        }
        let _locale = crate::i18n::scope(self.workspace.chinese_variant());
        let snapshot = self.workspace.capture_export_image();
        if self.workspace.marking().text().is_some() {
            tx.focus("annotation-text", tx.focus_visible());
            tx.instant();
            return;
        }
        let Some(id) = self
            .tasks
            .export
            .begin_with_scale(snapshot, self.workspace.export_scale().factor())
        else {
            tx.instant();
            return;
        };
        let options = crate::export::dialog_options(self.workspace.session().input());
        tx.save_file(options, move |state: &mut Self, answer, tx| {
            if state.tasks.export.selected(id, answer, state.waker.clone()) {
                tx.instant();
            }
        });
        tx.instant();
    }

    /// 发起冻结图片的后台复制，关闭相关菜单并协调反馈显示。
    pub(crate) fn request_copy_image(&mut self, tx: &mut Tx) {
        if self.is_closing() || self.tasks.copy_image.is_busy() {
            return;
        }
        self.workspace.close_marking_more_menu();
        self.document.clear_feedback();
        let snapshot = self.workspace.capture_copy_image();
        if self.workspace.marking().text().is_some() {
            tx.focus("annotation-text", tx.focus_visible());
            tx.instant();
            return;
        }
        self.tasks.copy_image.start(snapshot, self.waker.clone());
        if self.tasks.copy_image.feedback().is_some() {
            tx.wake_after(Duration::from_secs(3));
        }
        tx.instant();
    }

    /// 应用图片写入结果并安排反馈到期重绘。
    pub(crate) fn finish_image_copy(&mut self, result: Result<(), rune::CopyError>, tx: &mut Tx) {
        if self.tasks.copy_image.finish(result) {
            tx.wake_after(Duration::from_secs(3));
            tx.instant();
        }
    }

    /// 请求普通保存，已有文档路径时直接进入指纹检查流程。
    pub(crate) fn request_save_draft(&mut self, tx: &mut Tx) {
        if self.file_commands_available() {
            self.save_draft_with_path(false, tx);
        }
    }

    /// 按当前草稿提示的剩余时间安排重绘；失败提示保留更久。
    pub(crate) fn wake_draft_feedback(&self, tx: &mut Tx) {
        if let Some(remaining) = self.document.feedback_remaining() {
            tx.wake_after(remaining);
        }
    }

    /// 冻结草稿后选择直接保存或另存为，并协调保存后的待执行动作。
    pub(super) fn save_draft_with_path(&mut self, save_as: bool, tx: &mut Tx) {
        if !self.can_start_draft_save() {
            return;
        }
        let _locale = crate::i18n::scope(self.workspace.chinese_variant());
        self.workspace.close_marking_more_menu();
        self.tasks.copy_image.clear_feedback();
        if !self.workspace.finish_transient_edits() {
            self.cancel_unsaved();
            tx.focus("annotation-text", tx.focus_visible());
            tx.instant();
            return;
        }
        if self.saving_before_action() && self.workspace.reveal_rejected_annotation_draw() {
            self.cancel_unsaved();
            self.workspace.dismiss_menus();
            tx.focus("retry-annotation-draw", tx.focus_visible());
            tx.instant();
            return;
        }
        let snapshot = self.workspace.draft_snapshot();
        if !save_as && self.document.path().is_some() {
            self.document.save_current(snapshot, self.waker.clone());
            self.save_preferences_during_exit_save();
            tx.instant();
            return;
        }
        if !self.document.begin_save(snapshot) {
            tx.wake_after(Duration::from_secs(3));
            tx.instant();
            return;
        }
        let options = rune::FileDialogOptions {
            title: crate::i18n::t("保存命盘草稿"),
            file_name: Some(
                self.document_file_name()
                    .map(std::borrow::Cow::into_owned)
                    .unwrap_or_else(|| format!("{}.ziwei", crate::i18n::t("命盘草稿"))),
            ),
            ..Default::default()
        }
        .filter(crate::i18n::t("命盘草稿"), &["ziwei"]);
        tx.save_file(options, |state: &mut Self, answer, tx| {
            state.document.save_answer(answer, state.waker.clone());
            state.save_preferences_during_exit_save();
            state.poll_files(tx);
            state.wake_draft_feedback(tx);
            tx.instant();
        });
        tx.instant();
    }

    /// 空闲时打开系统文件面板，选定后由草稿模块后台读取和校验。
    pub(crate) fn request_open_draft(&mut self, tx: &mut Tx) {
        if !self.file_commands_available() {
            return;
        }
        let _locale = crate::i18n::scope(self.workspace.chinese_variant());
        self.workspace.close_marking_more_menu();
        self.tasks.copy_image.clear_feedback();
        if !self.document.begin_open() {
            return;
        }
        let options = rune::FileDialogOptions {
            title: crate::i18n::t("打开命盘草稿"),
            ..Default::default()
        }
        .filter(crate::i18n::t("命盘草稿"), &["ziwei"]);
        tx.open_file(options, |state: &mut Self, answer, tx| {
            state.document.open_answer(answer, state.waker.clone());
            state.wake_draft_feedback(tx);
            tx.instant();
        });
        tx.instant();
    }

    /// 接受或取消草稿确认，仅在返回已校验恢复数据时替换工作区。
    pub(crate) fn confirm_draft(&mut self, accept: bool, tx: &mut Tx) {
        if let Some(draft) = self.document.confirm(accept, self.waker.clone()) {
            self.install_opened_draft(draft, tx);
        } else {
            tx.instant();
        }
        self.wake_draft_feedback(tx);
    }

    /// 取消当前草稿确认，不安装恢复结果。
    pub(crate) fn cancel_draft_confirmation(&mut self) {
        self.document.confirm(false, self.waker.clone());
    }

    /// 将替换决定提交给对应导出请求并触发界面刷新。
    pub(crate) fn confirm_export(
        &mut self,
        id: crate::export::RequestId,
        replace: bool,
        tx: &mut Tx,
    ) {
        if self
            .tasks
            .export
            .confirm_replace(id, replace, self.waker.clone())
        {
            tx.instant();
        }
    }

    /// 取消指定导出请求的覆盖确认，后台清理暂存图片。
    pub(crate) fn cancel_export_confirmation(&mut self, id: crate::export::RequestId) {
        self.tasks
            .export
            .confirm_replace(id, false, self.waker.clone());
    }

    /// 推进更新状态机、协调自动重启时机，并持久化变更的更新调度字段。
    fn poll_updates(&mut self, tx: &mut Tx) -> bool {
        let editing = self.workspace.input_editor_open()
            || self.workspace.comment_dialog_open()
            || self.file_prompt_active()
            || self.preferences_prompt_active()
            || self.updates.confirm_open
            || self.updates.installed_notes.is_some()
            || self.help.is_some();
        self.updates.observe_input(rune::last_input(), editing);
        self.updates.observe_work(self.has_busy_work());
        let previous_download = self.updates.schedule.last_download;
        let previous_urgent = self.updates.known_urgent;
        let other_dialog_open = !self.updates.confirm_open
            && (editing
                || self.is_closing()
                || self.tasks.export.conflict().is_some()
                || self.document.confirmation().is_some()
                || self.launch.active());
        let updates_changed = self.updates.poll();
        // 等待说明期间用户已转到别的对话框，迟到的确认不应盖上去或随后抢焦点。
        if other_dialog_open && self.updates.confirm_open {
            self.updates.close_confirm();
        }
        if previous_download != self.updates.schedule.last_download
            || previous_urgent != self.updates.known_urgent
        {
            self.persist_preferences();
        }
        let review_wait = self.updates.review_restart_wait(Instant::now());
        if let Some(delay) = self.updates.next_wake() {
            tx.wake_after(delay);
        }
        let idle_restart = review_wait && self.restart_blocker().is_none();
        let requested = self.updates.requested_wait();
        if let Some(timing) = self.updates.take_restart_request() {
            self.updates.disarm_restart();
            match timing {
                crate::updates::RestartTiming::WhenSafe => self.restart_when_safe(tx),
                crate::updates::RestartTiming::Now => {
                    self.request_exit(super::file_flow::ExitIntent::Update, tx)
                }
            }
        } else if idle_restart {
            self.updates.disarm_restart();
            if requested {
                self.request_update_restart(crate::updates::RestartTiming::WhenSafe, tx);
            } else if !self
                .updates
                .refresh_ready(crate::updates::ReadyAction::WhenIdle)
            {
                self.request_exit(super::file_flow::ExitIntent::AutomaticUpdate, tx);
            }
        }
        updates_changed | review_wait
    }

    /// 颜色或印章外观编辑结束后，仅在相对已提交快照发生变化时触发持久化。
    fn sync_color_preferences(&mut self) -> bool {
        if self.preferences_path.is_some()
            && self.workspace.color_editor().active_target().is_none()
            && self
                .submitted_colors
                .as_ref()
                .is_none_or(|(palette, seal)| {
                    palette != self.workspace.session().palette()
                        || *seal != self.workspace.preferences().seal_appearance
                })
        {
            self.persist_preferences();
            true
        } else {
            false
        }
    }

    /// 轮询所有任务和反馈到期状态，再处理偏好保存与关闭收尾。
    /// 使用非短路组合，确保某项已变化时也不会跳过其余任务。
    pub(crate) fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let preferences_changed = self.preference_writer.poll();
        if preferences_changed {
            self.report_preferences_result();
        }
        let diagnostics_changed = self.diagnostics.poll();
        let updates_changed = self.poll_updates(tx);
        let text_copy_changed = self.text_copy.expire();
        let launch_changed = self.launch.poll(clock, tx);
        self.sync_menu();
        let files = self.poll_file_activity(tx);
        let notes_changed = tx.window_visible()
            && self.workspace_commands_available()
            && self.tasks.export.conflict().is_none()
            && self.document.confirmation().is_none()
            && self.updates.present_installed_notes();
        let changed = preferences_changed
            | self.finish_restart_feedback()
            | notes_changed
            | files.changed
            | updates_changed
            | text_copy_changed
            | diagnostics_changed
            | launch_changed
            | self.workspace.poll_history()
            | self.workspace.poll_input()
            | self.tasks.export.poll()
            | self.tasks.copy_image.expire_feedback()
            | self.document.expire_feedback()
            | self.sync_color_preferences();
        // 反推必须等工作线程退出才能启动下一项，完成唤醒可能早于线程退出。
        if self.workspace.input_working() {
            tx.wake_after(Duration::from_millis(20));
        }
        if self.is_closing() {
            return self.poll_closing(tx, files.close) || changed;
        }
        if changed {
            tx.instant();
        }
        changed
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

/// 安装平台退出回调、后台唤醒和图像资源，不改变文档内容。
pub(crate) fn setup(state: &mut AppState, wake: Waker) {
    #[cfg(target_os = "macos")]
    if let Some(handle) = state.app_handle.clone()
        && crate::platform::macos::install_quit_handler(move || {
            handle.update(AppState::request_quit);
        })
        .is_err()
    {
        crate::diagnostics::record(DiagnosticEvent::PlatformFailed(
            crate::diagnostics::PlatformFailure::QuitHandlerInstall,
        ));
    }
    state.workspace.set_waker(wake.clone());
    state.seal_images = Some(seal_images(wake.clone()));
    state.app_icon = Some(crate::assets::app_icon(wake.clone()));
    state.launch.prepare(wake.clone());
    if !rune::tooling::is_headless() {
        state.updates.start(wake.clone());
    }
    state.waker = Some(wake);
}

#[cfg(test)]
#[path = "../../tests/unit/app/state.rs"]
mod tests;
