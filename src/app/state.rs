//! Rune 窗口根状态、后台任务组合和跨功能协调。

use rune::{Tx, Waker};
use std::time::{Duration, Instant};
use zhiji_core::Input;

use super::host::{RuntimeHost, WindowGeometry};
use super::preferences::{NoticeSaveOutcome, PreferenceState};
use crate::chart::{SealImages, seal_images};
use crate::diagnostics::{DiagnosticEvent, PreferenceReadFailure};
use crate::preferences::PreferencesHost;
use crate::preferences::settings::{
    AppearanceMode, PreferenceChange, Preferences, ReadError, WindowLayout,
};
use crate::session::Session;
use crate::workspace::Workspace;

pub(crate) struct AppState {
    pub(super) file_flow: super::file_flow::FileFlow,
    pub(super) window: WindowGeometry,
    pub(super) host: RuntimeHost,
    pub(super) preferences: PreferenceState,
    pub(crate) launch: super::launch::Launch,
    pub(crate) workspace: Workspace,
    pub(crate) document: crate::draft::DraftState,
    pub(crate) tasks: Tasks,
    pub(crate) seal_images: Option<&'static SealImages>,
    pub(crate) diagnostics: crate::diagnostics::Diagnostics,
    pub(super) help: Option<super::help::HelpPage>,
    pub(crate) updates: crate::updates::Updates,
    pub(super) restart_feedback: super::updates::RestartFeedback,
    pub(crate) text_copy: super::text_copy::TextCopyFeedback,
}

#[derive(Default)]
/// 只组织图片输出任务；文档身份、保存基线和文件操作由 document 单独持有。
pub(crate) struct Tasks {
    pub(crate) export: crate::export::Export,
    pub(crate) copy_image: crate::export::copy::CopyImage,
}

impl Default for AppState {
    /// 用默认排盘输入构造不依赖原生句柄的根状态。
    fn default() -> Self {
        Self::with_input(Input::default())
    }
}

impl AppState {
    /// 加载、恢复默认和用户操作共用同一字段处理路径。
    pub(super) fn apply_preference(&mut self, change: PreferenceChange) {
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
            PreferenceChange::TwoColumns(value) => self.workspace.set_columns(value),
            PreferenceChange::LateZiNext(value) => self.workspace.set_late_zi_next(value),
            PreferenceChange::PillarDayStartZi(value) => {
                self.workspace.set_pillar_day_start_zi(value)
            }
        }
    }
    /// 发出文本复制请求，等 Rune 回报写入结果后再把待确认状态改为结果。
    pub(super) fn copy_text(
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
            host: RuntimeHost::with_handle(handle),
            ..Self::default()
        };
        state
            .preferences
            .set_path(crate::preferences::settings::path());
        state.load_preferences();
        state.document.mark_clean(state.workspace.draft_snapshot());
        if !headless {
            crate::diagnostics::enable();
            if let Some(error) = state.preferences.blocked_error() {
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
        let (preferences, recovery) = self.preferences.load();
        self.apply_preferences(preferences);
        self.preferences.finish_load(recovery);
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
        let restore_layout = preferences.values.workspace.restore_layout;
        self.workspace.apply_layout(if restore_layout {
            preferences.window
        } else {
            WindowLayout::default()
        });
        self.window.restore(preferences.window, restore_layout);
        self.preferences.mark_applied(
            self.workspace.session().palette().clone(),
            self.workspace.preferences().seal_appearance,
        );
    }

    /// 从工作区全局配色、全局默认显示开关和窗口观测值汇总持久化偏好，不包含打开命例的显示覆盖。
    fn current_preferences(&self) -> Preferences {
        let layout = self.workspace.layout();
        Preferences {
            values: self.preferences(),
            palette: self.workspace.session().palette().clone(),
            display: self.workspace.default_display().clone(),
            window: WindowLayout {
                size: self.window.size().map(|(width, height)| [width, height]),
                position: self.window.position().map(|(x, y)| [x, y]),
                ..layout
            },
        }
    }

    pub(super) fn change_update_notice(&mut self, hide: bool, tx: &mut Tx) {
        self.preferences
            .begin_notice_change((self.updates.hidden_version, self.updates.hidden_until));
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

    /// 按设置写入结果确认隐藏提醒或回滚到已落盘值。
    fn apply_notice_save_outcome(&mut self, outcome: Option<NoticeSaveOutcome>) {
        match outcome {
            Some(NoticeSaveOutcome::Rollback(saved)) => {
                self.updates.restore_notice();
                (self.updates.hidden_version, self.updates.hidden_until) = saved;
            }
            Some(NoticeSaveOutcome::Saved) if self.updates.hidden_until != 0 => {
                self.updates.confirm_snooze();
            }
            Some(NoticeSaveOutcome::Saved) | None => {}
        }
    }

    /// 冻结当前偏好并提交串行写入；已提交配色阻止失败后的逐帧重试。
    pub(super) fn persist_preferences(&mut self) {
        let preferences = self.current_preferences();
        let outcome =
            self.preferences
                .persist(preferences, self.host.has_handle(), self.host.waker());
        self.apply_notice_save_outcome(outcome);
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
        self.host.open_window();
    }

    /// 取走尚未应用的窗口尺寸，确保同一恢复请求只消费一次。
    pub(crate) fn take_pending_window_size(&mut self) -> Option<(f32, f32)> {
        self.window.take_pending_size()
    }

    #[cfg(test)]
    /// 为后台任务测试注入可控唤醒器。
    pub(crate) fn set_test_waker(&mut self, waker: Waker) {
        self.host.set_waker(waker);
    }

    #[cfg(test)]
    /// 为测试直接设定当前窗口逻辑尺寸。
    pub(crate) fn set_window_size(&mut self, size: (f32, f32)) {
        self.window.set_size(size);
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
            window: WindowGeometry::default(),
            host: RuntimeHost::default(),
            preferences: PreferenceState::default(),
            workspace,
            launch: super::launch::Launch::default(),
            document,
            tasks: Tasks::default(),
            seal_images: None,
            diagnostics: crate::diagnostics::Diagnostics::default(),
            help: None,
            updates: crate::updates::Updates::default(),
            restart_feedback: super::updates::RestartFeedback::default(),
            text_copy: super::text_copy::TextCopyFeedback::default(),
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
            if state.tasks.export.selected(id, answer, state.host.waker()) {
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
        self.tasks.copy_image.start(snapshot, self.host.waker());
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
            self.document.save_current(snapshot, self.host.waker());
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
            title: crate::i18n::t("保存命例"),
            file_name: Some(
                self.document_file_name()
                    .map(std::borrow::Cow::into_owned)
                    .unwrap_or_else(|| format!("{}.ziwei", crate::i18n::t("临时命例"))),
            ),
            ..Default::default()
        }
        .filter(crate::i18n::t("知几命例"), &["ziwei"]);
        tx.save_file(options, |state: &mut Self, answer, tx| {
            state.document.save_answer(answer, state.host.waker());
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
            title: crate::i18n::t("打开命例"),
            ..Default::default()
        }
        .filter(crate::i18n::t("知几命例"), &["ziwei"]);
        tx.open_file(options, |state: &mut Self, answer, tx| {
            state.document.open_answer(answer, state.host.waker());
            state.wake_draft_feedback(tx);
            tx.instant();
        });
        tx.instant();
    }

    /// 接受或取消草稿确认，仅在返回已校验恢复数据时替换工作区。
    pub(crate) fn confirm_draft(&mut self, accept: bool, tx: &mut Tx) {
        if let Some(draft) = self.document.confirm(accept, self.host.waker()) {
            self.install_opened_draft(draft, tx);
        } else {
            tx.instant();
        }
        self.wake_draft_feedback(tx);
    }

    /// 取消当前草稿确认，不安装恢复结果。
    pub(crate) fn cancel_draft_confirmation(&mut self) {
        self.document.confirm(false, self.host.waker());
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
            .confirm_replace(id, replace, self.host.waker())
        {
            tx.instant();
        }
    }

    /// 取消指定导出请求的覆盖确认，后台清理暂存图片。
    pub(crate) fn cancel_export_confirmation(&mut self, id: crate::export::RequestId) {
        self.tasks
            .export
            .confirm_replace(id, false, self.host.waker());
    }

    /// 推进更新状态机、协调自动重启时机，并持久化变更的更新调度字段。
    fn poll_updates(&mut self, tx: &mut Tx) -> bool {
        let editing = self.workspace.input_editor_open()
            || self.workspace.comment_dialog_open()
            || self.workspace.case_info_dialog_open()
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
        if self.workspace.color_editor().active_target().is_none()
            && self.preferences.colors_need_persist(
                self.workspace.session().palette(),
                self.workspace.preferences().seal_appearance,
            )
        {
            self.persist_preferences();
            true
        } else {
            false
        }
    }

    /// 在命令可用时打开命例信息弹窗，并在关闭时把焦点还给指定控件。
    pub(crate) fn open_case_info(&mut self, return_focus: &str, tx: &mut Tx) {
        if !self.workspace_commands_available() {
            return;
        }
        self.open_window();
        if self.workspace.open_case_info(return_focus) {
            tx.focus(
                crate::workspace::view::case_info::TITLE_FIELD,
                tx.focus_visible(),
            );
            tx.instant();
        }
    }

    /// 从快捷键、原生菜单或更多菜单打开命例信息弹窗。
    pub(crate) fn show_case_info(&mut self, tx: &mut Tx) {
        self.open_case_info("document-title", tx);
    }

    /// 轮询所有任务和反馈到期状态，再处理偏好保存与关闭收尾。
    /// 使用非短路组合，确保某项已变化时也不会跳过其余任务。
    pub(crate) fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let (preferences_changed, notice_outcome) = self.preferences.poll();
        self.apply_notice_save_outcome(notice_outcome);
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

/// 安装平台退出回调、后台唤醒和图像资源，不改变文档内容。
pub(crate) fn setup(state: &mut AppState, wake: Waker) {
    state.host.install_platform(wake.clone());
    state.workspace.set_waker(wake.clone());
    state.seal_images = Some(seal_images(wake.clone()));
    state.launch.prepare(wake.clone());
    if !rune::tooling::is_headless() {
        state.updates.start(wake);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app/state.rs"]
mod tests;
