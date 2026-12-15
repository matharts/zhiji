//! 将草稿切换决策接到文件读写、系统请求及窗口交互。
use crate::i18n::{regular_label, t};
use rune::{El, Tx, col, el, row};
use std::path::PathBuf;
use zhiji_ui::{ColorToken, ConfirmationDialog, dialog_button};

use super::AppState;
use super::file_flow::{
    CloseEvents, ExitIntent, ExternalOpen, FileDecision, Intent, UnsavedDecision,
};
use crate::draft::{FeedbackKind, OpenedDraft, SaveOutcome};

pub(crate) use super::file_flow::UnsavedChoice;

#[derive(Clone, Copy)]
pub(super) enum RestartDraftStatus {
    Saving,
    Saved,
}

/// 文件轮询的可见变化及本轮关闭需要的任务事件。
pub(super) struct FileProgress {
    pub(super) changed: bool,
    pub(super) close: CloseEvents,
}

impl AppState {
    /// 系统打开请求只排队到当前工作区，随后复用文件校验及未保存保护。
    pub(crate) fn open_external_files(&mut self, paths: Result<Vec<PathBuf>, String>, tx: &mut Tx) {
        if matches!(
            self.updates.status(),
            crate::updates::UpdateStatus::Installing
        ) {
            return;
        }
        self.launch.finish();
        self.dismiss_help();
        if let Some(handle) = &self.app_handle {
            handle.open();
            #[cfg(target_os = "macos")]
            crate::platform::documents::reveal();
        }
        self.file_flow.queue_external(paths, self.document.path());
        self.poll_external_files(tx);
        self.wake_draft_feedback(tx);
        tx.instant();
    }

    /// 再次启动应用时恢复已有窗口；新的启动意图取消尚未完成的退出。
    #[cfg(any(target_os = "windows", target_os = "linux", test))]
    pub(crate) fn activate_existing(&mut self, tx: &mut Tx) {
        if matches!(
            self.updates.status(),
            crate::updates::UpdateStatus::Installing
        ) {
            return;
        }
        self.file_flow.cancel_exit();
        if let Some(handle) = &self.app_handle {
            handle.open();
        }
        tx.instant();
    }

    /// 在模态和文件任务空闲后顺序处理外部打开队列，错误反馈期间暂缓下一项。
    fn poll_external_files(&mut self, tx: &mut Tx) -> bool {
        let expired = self.document.expire_feedback();
        let blocked = self.preferences_prompt_active()
            || self.workspace.input_editor_open()
            || self.workspace.comment_dialog_open()
            || self.tasks.export.is_busy()
            || self.document.holds_external_open();
        match self
            .file_flow
            .next_external(self.document.path(), self.document.is_busy(), blocked)
        {
            Some(ExternalOpen::Path(path)) => self.document.open_path(path, self.waker.clone()),
            Some(ExternalOpen::Error(error)) => {
                self.document.report_open_error(&error);
                self.wake_draft_feedback(tx);
                true
            }
            None => expired,
        }
    }

    /// 将当前工作区与最后成功保存基线比较。
    pub(crate) fn document_modified(&self) -> bool {
        self.document.is_modified(&self.workspace)
    }

    /// 组合当前文件名及未保存标记，无路径且干净时显示应用名称。
    pub(crate) fn document_label(&self) -> String {
        let name = self
            .document
            .path()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned());
        match (name, self.document_modified()) {
            (Some(name), dirty) => format!("{name}{}", if dirty { " •" } else { "" }),
            (None, true) => format!("{} •", t("未命名")),
            (None, false) => t("知几"),
        }
    }

    /// 判断文件切换流程是否正在等待未保存内容的处理决定。
    pub(crate) fn unsaved_prompt(&self) -> bool {
        self.file_flow.unsaved_prompt()
    }

    /// 判断是否有文件意图正在独占交互。
    pub(crate) fn file_prompt_active(&self) -> bool {
        self.file_flow.has_pending()
    }

    /// 普通工作区命令等待当前窗口操作或模态结束。
    pub(super) fn workspace_commands_available(&self) -> bool {
        !self.is_closing()
            && self.updates.installed_notes.is_none()
            && !self.updates.confirm_open
            && !self.workspace.input_editor_open()
            && !self.workspace.comment_dialog_open()
            && !self.launch.active()
            && self.help.is_none()
            && !self.preferences_prompt_active()
            && !self.file_prompt_active()
            && self.restart_save_error().is_none()
    }

    /// 普通文件命令同时受窗口交互与草稿读写状态约束。
    pub(super) fn file_commands_available(&self) -> bool {
        self.workspace_commands_available() && self.draft_tasks_idle(false)
    }

    /// 已确认的保存可在文件提示内启动，也可与导出收尾并行。
    pub(super) fn can_start_draft_save(&self) -> bool {
        !self.is_closing() && self.draft_tasks_idle(self.saving_before_action())
    }

    /// 只有等待文件操作的保存允许已有导出继续收尾。
    fn draft_tasks_idle(&self, allow_during_export: bool) -> bool {
        !self.document.is_busy() && (allow_during_export || !self.tasks.export.is_busy())
    }

    /// 结束临时编辑并排队退出意图，由文件流程处理未保存保护。
    pub(crate) fn request_quit(&mut self, tx: &mut Tx) {
        self.request_exit(ExitIntent::Quit, tx);
    }

    /// 更新重启拥有独立意图，取消不能影响下一次普通退出。
    pub(crate) fn request_update_restart(
        &mut self,
        timing: crate::updates::RestartTiming,
        tx: &mut Tx,
    ) {
        if !self
            .updates
            .refresh_ready(crate::updates::ReadyAction::Restart(timing))
        {
            self.request_exit(ExitIntent::Update, tx);
        }
    }

    /// 普通退出和更新重启共用未保存决策，再按意图执行完成动作。
    pub(super) fn request_exit(&mut self, intent: ExitIntent, tx: &mut Tx) {
        if self.preferences_prompt_active() || self.workspace.has_pending_comment_edits() {
            if let Some(handle) = &self.app_handle {
                handle.open();
            }
            return;
        }
        if matches!(
            self.updates.status(),
            crate::updates::UpdateStatus::Installing
        ) {
            return;
        }
        self.launch.finish();
        if !self.file_flow.request_exit(intent) {
            return;
        }
        if intent == ExitIntent::Update
            && !self.document.is_busy()
            && self.document.restart_save_feedback().is_some()
        {
            self.document.clear_feedback();
        }
        self.workspace.finish_transient_edits();
        self.tasks.export.request_close(self.waker.clone());
        self.poll_files(tx);
    }

    /// 结束临时编辑并新建空白草稿；有未保存修改时先进入保存决策。
    pub(crate) fn request_new_draft(&mut self, tx: &mut Tx) {
        if !self.file_commands_available() {
            return;
        }
        self.workspace.finish_transient_edits();
        self.workspace.close_marking_more_menu();
        self.tasks.copy_image.clear_feedback();
        if let Some(decision) = self
            .file_flow
            .request_new(|| self.document.is_modified(&self.workspace))
        {
            self.apply_file_decision(decision, tx);
        }
        tx.instant();
    }

    /// 执行保存、放弃或取消决定；保存成功后仍需重查期间产生的新修改。
    pub(crate) fn resolve_unsaved(&mut self, choice: UnsavedChoice, tx: &mut Tx) {
        let Some(decision) = self.file_flow.choose(choice) else {
            return;
        };
        match decision {
            UnsavedDecision::Cancel => {}
            UnsavedDecision::Discard(decision) => {
                self.workspace.discard_pending_annotation_edits();
                self.apply_file_decision(decision, tx);
            }
            UnsavedDecision::Save => self.save_draft_with_path(false, tx),
        }
        tx.instant();
    }

    /// 判断是否正在为待执行的打开或退出动作保存文档。
    pub(super) fn saving_before_action(&self) -> bool {
        self.file_flow.saving_before_action()
    }

    pub(super) fn restart_draft_status(&self) -> Option<RestartDraftStatus> {
        let feedback = self.document.restart_save_feedback();
        if self.document.is_saving()
            && (self.file_flow.preparing_update_exit() || feedback.is_some())
        {
            Some(RestartDraftStatus::Saving)
        } else if matches!(feedback, Some((crate::draft::FeedbackKind::Success, _)))
            && !self.document_modified()
        {
            Some(RestartDraftStatus::Saved)
        } else {
            None
        }
    }

    /// 写入失败已撤销重启；系统选址、覆盖确认和新文件意图优先于恢复提示。
    pub(super) fn restart_save_error(&self) -> Option<(FeedbackKind, &str)> {
        if self.document.is_busy() || self.file_prompt_active() {
            return None;
        }
        self.document
            .restart_save_feedback()
            .filter(|(kind, _)| *kind != FeedbackKind::Success)
    }

    /// 草稿写入已启动时并行保存设置，最终退出前仍检查最新快照。
    pub(super) fn save_preferences_during_exit_save(&mut self) {
        if self.document.is_saving() && self.file_flow.saving_before_exit() {
            self.save_preferences_on_close();
        }
    }

    /// Escape 优先取消草稿确认，再取消未保存提示。
    pub(crate) fn escape_file_operation(&mut self, tx: &mut Tx) {
        if self.document.confirmation().is_some() {
            self.confirm_draft(false, tx);
            self.cancel_unsaved();
        } else if self.unsaved_prompt() {
            self.cancel_unsaved();
        }
        tx.instant();
    }

    /// 撤回待执行文件意图，不中断已经发起的后台保存。
    pub(super) fn cancel_unsaved(&mut self) {
        self.file_flow.cancel_pending();
    }

    /// 执行文件决策，文件流程保留自己的等待状态。
    fn apply_file_decision(&mut self, decision: FileDecision, tx: &mut Tx) {
        match decision {
            FileDecision::Refresh => {}
            FileDecision::ShowWindow | FileDecision::ShowCopyResult => {
                if let Some(handle) = &self.app_handle {
                    handle.open();
                }
                if matches!(decision, FileDecision::ShowCopyResult) {
                    tx.instant();
                }
            }
            FileDecision::Apply(intent) => self.complete_file_intent(intent, tx),
        }
    }

    /// 执行已获批准的新建、打开或退出动作。
    fn complete_file_intent(&mut self, intent: Intent, tx: &mut Tx) {
        match intent {
            Intent::New => {
                let snapshot = self.workspace.start_new_document();
                self.document.start_new(snapshot);
                self.tasks.export.clear_finished();
                tx.animated();
            }
            Intent::Open(draft) => self.install_opened_draft(*draft, tx),
            Intent::Exit(attempt) => self.approve_exit(attempt, tx),
        }
    }

    /// 确认打开后先安装文档，再提交与实际工作区一致的文件身份和保存基线。
    pub(super) fn install_opened_draft(&mut self, draft: OpenedDraft, tx: &mut Tx) {
        let (content, path, fingerprint) = draft.into_parts();
        self.workspace.restore(content);
        self.document
            .accept_opened(path, fingerprint, self.workspace.draft_snapshot());
        self.tasks.export.clear_finished();
        tx.animated();
    }

    /// 一轮文档与复制轮询将保存结果交给文件决策，并报告关闭需要的事件。
    pub(super) fn poll_file_activity(&mut self, tx: &mut Tx) -> FileProgress {
        let draft_changed = self.document.poll();
        if draft_changed && self.document.feedback().is_some() {
            self.wake_draft_feedback(tx);
        }
        let copy_completed = self.tasks.copy_image.poll(tx);
        self.file_flow.note_copy_completion(copy_completed);
        if draft_changed
            && self.document.confirmation().is_some()
            && self.file_prompt_active()
            && let Some(handle) = &self.app_handle
        {
            handle.open();
        }
        let (changed, outcome) = self.poll_files(tx);
        FileProgress {
            changed: changed | draft_changed | copy_completed,
            close: CloseEvents {
                draft_failed: draft_changed && outcome == Some(SaveOutcome::Failed),
                copy_completed,
            },
        }
    }

    /// 消费已就绪的草稿结果，执行文件决策并同步窗口标题。
    pub(super) fn poll_files(&mut self, tx: &mut Tx) -> (bool, Option<SaveOutcome>) {
        let _locale = crate::i18n::scope(self.workspace.chinese_variant());
        let mut changed = false;
        if let Some(opened) = self.document.take_opened()
            && self.file_flow.accept_opened(opened)
        {
            self.workspace.finish_transient_edits();
            changed = true;
        }
        let outcome = self.document.take_save_outcome();
        // 错误会撤销退出意图，在推进流程前记录这次保存的来源。
        if matches!(outcome, Some(SaveOutcome::Saved | SaveOutcome::Failed))
            && self.file_flow.preparing_update_exit()
        {
            self.document.mark_feedback_before_restart();
        }
        if let Some(decision) =
            self.file_flow
                .advance_file(outcome, self.document.is_busy(), || {
                    self.document.is_modified(&self.workspace)
                })
        {
            self.apply_file_decision(decision, tx);
            changed = true;
        }
        let label = self.document_label();
        let app_name = t("知几");
        let title = if label == app_name {
            app_name.clone()
        } else {
            format!("{label} — {app_name}")
        };
        if self.document_title.as_ref() != Some(&title) {
            tx.set_title(title.clone());
            self.document_title = Some(title);
            changed = true;
        }
        (self.poll_external_files(tx) || changed, outcome)
    }

    /// 强制打开保存面板选择新路径。
    pub(crate) fn request_save_as(&mut self, tx: &mut Tx) {
        if self.file_commands_available() {
            self.save_draft_with_path(true, tx);
        }
    }

    /// 放弃冲突目标的暂存写入，再从当前工作区重新发起另存为。
    pub(crate) fn save_conflict_as(&mut self, tx: &mut Tx) {
        if self.document.confirmation().is_none() {
            return;
        }
        self.document.confirm(false, self.waker.clone());
        self.document.take_save_outcome();
        self.save_draft_with_path(true, tx);
    }
}

fn restart_draft_name(state: &AppState) -> std::borrow::Cow<'_, str> {
    state
        .document
        .path()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy())
        .unwrap_or_else(|| t("未命名草稿").into())
}

fn restart_draft_heading(title: &str) -> El {
    zhiji_ui::dialog_title(title, ColorToken::InkHeading)
        .w_full()
        .truncate_middle()
        .help(title)
}

/// 呈现未保存保护，明确放弃会丢失尚未保存的修改。
pub(crate) fn unsaved_dialog(state: &AppState) -> Option<El> {
    if !state.unsaved_prompt() {
        return restart_save_error_dialog(state);
    }
    let updating = state.file_flow.preparing_update_exit();
    let action = |key: &'static str, title: &str, primary: bool| {
        if updating {
            zhiji_ui::update_dialog_button(key, t(title), primary)
        } else {
            dialog_button(key, t(title), primary)
        }
    };
    let discard = action(
        "document-discard",
        if updating {
            "放弃修改"
        } else {
            "不保存"
        },
        false,
    )
    .on_press(|s: &mut AppState, tx: &mut Tx| s.resolve_unsaved(UnsavedChoice::Discard, tx));
    let cancel = action(
        "document-cancel",
        if updating { "取消重启" } else { "取消" },
        false,
    )
    .on_press(|s: &mut AppState, tx: &mut Tx| s.resolve_unsaved(UnsavedChoice::Cancel, tx));
    let save = action(
        "document-save",
        if updating {
            "保存并重启"
        } else {
            "保存"
        },
        true,
    )
    .on_press(|s: &mut AppState, tx: &mut Tx| s.resolve_unsaved(UnsavedChoice::Save, tx));

    let panel = if updating {
        let name = restart_draft_name(state);
        let title = format!("{}「{name}」？", t("重启前保存"));
        let consequence = regular_label(
            "放弃修改后，知几将丢弃未保存的内容并重启。",
            14.0,
            ColorToken::InkBody,
        )
        .w_full()
        .wrap();
        ConfirmationDialog::new(
            "document-unsaved",
            &title,
            &title,
            consequence,
            cancel,
            save.w(112.0),
        )
        .update_header(restart_draft_heading(&title).key("document-unsaved-heading"))
        .leading_action(discard)
    } else {
        let title = t("保存对当前草稿的修改？");
        ConfirmationDialog::new(
            "document-unsaved",
            &title,
            &title,
            col().child(regular_label(
                "不保存将丢弃尚未保存的修改。",
                14.0,
                ColorToken::InkBody,
            )),
            row().gap(12.0).child(discard).child(cancel),
            save,
        )
    };
    Some(panel.modal("app-identity", AppState::cancel_unsaved))
}

/// 写入失败后回到草稿决策的窗口中央，换位置保存与返回编辑都不会重新提交重启。
fn restart_save_error_dialog(state: &AppState) -> Option<El> {
    use zhiji_ui::update_dialog_button as button;
    let (kind, reason) = state.restart_save_error()?;
    let choose_location = kind == FeedbackKind::LocationFailure;
    let title = format!("{}「{}」", t("未能保存"), restart_draft_name(state));
    let summary = t("重启已取消，修改仍在当前窗口。");
    let reason = crate::i18n::message(reason);
    let paragraph = |text: &str| {
        zhiji_ui::regular_label(text, 14.0, ColorToken::InkBody)
            .w_full()
            .wrap()
    };
    let detail = if choose_location {
        paragraph(&format!("{}{summary}", t("当前位置不可用。"))).help(&reason)
    } else {
        col()
            .w_full()
            .gap(6.0)
            .child(paragraph(&reason))
            .child(paragraph(&summary))
    };
    let back = button("restart-draft-dismiss", t("返回编辑"), !choose_location)
        .on_press(|s: &mut AppState| s.document.clear_feedback());
    let (left, right) = if choose_location {
        let enabled = state.can_start_draft_save();
        (
            back,
            button("restart-draft-save-as", t("另存为…"), true)
                .w(112.0)
                .disabled(!enabled)
                .focusable(enabled)
                .on_press(|s: &mut AppState, tx: &mut Tx| s.save_draft_with_path(true, tx)),
        )
    } else {
        (el(), back)
    };
    let width = state
        .window_size
        .unwrap_or(crate::preferences::settings::DEFAULT_WINDOW_SIZE)
        .0;
    Some(
        ConfirmationDialog::new(
            "restart-draft-error",
            format!("{title}。{summary}"),
            &title,
            detail,
            el(),
            right.autofocus(),
        )
        .update_width((width - 48.0).clamp(240.0, 456.0))
        .update_header(restart_draft_heading(&title).key("restart-draft-error-heading"))
        .leading_action(left)
        .modal("titlebar-update", |s: &mut AppState| {
            s.document.clear_feedback()
        }),
    )
}
