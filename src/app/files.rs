//! 文档切换决策独立于文件读写，后台成功不能丢弃之后产生的新编辑。
use crate::i18n::{regular_label, t};
use rune::{El, Tx, col, row};
use std::{collections::VecDeque, path::PathBuf};
use zhiji_ui::{ColorToken, ConfirmationDialog, dialog_button};

use super::AppState;
use super::lifecycle::{Closing, ExitAttempt, ExitIntent};
use crate::draft::{OpenedDraft, SaveOutcome};

enum Intent {
    New,
    Open(Box<OpenedDraft>),
    Exit(ExitAttempt),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Decide,
    Saving,
    Waiting,
}

#[derive(Default)]
pub(super) struct FileFlow {
    pending: Option<(Intent, Stage)>,
    title: Option<String>,
    pub(super) closing: Option<Closing>,
    external: VecDeque<PathBuf>,
    external_active: Option<PathBuf>,
    external_error: Option<String>,
}

impl FileFlow {
    /// 系统打开或激活可取代尚未完成的退出，保留当前文档和在途保存。
    fn cancel_exit(&mut self) {
        self.closing = None;
        if matches!(self.pending, Some((Intent::Exit(_), _))) {
            self.pending = None;
        }
    }
}

pub(crate) enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

/// 文件轮询的可见变化及本次消费的保存结果，供关闭收尾直接使用。
pub(super) struct FileProgress {
    pub(super) changed: bool,
    pub(super) save_outcome: Option<SaveOutcome>,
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
        // 新的明确打开操作取代退出意图，在途保存仍由草稿任务完成。
        self.file_flow.cancel_exit();
        match paths {
            Ok(mut paths) if paths.len() == 1 => {
                let path = paths.remove(0);
                if self.document.path() != Some(path.as_path())
                    && !self.file_flow.external.contains(&path)
                    && self.file_flow.external_active.as_ref() != Some(&path)
                {
                    if self.file_flow.external.len() < 16 {
                        self.file_flow.external.push_back(path);
                    } else {
                        self.file_flow
                            .external_error
                            .get_or_insert_with(|| "打开请求过多，请处理当前文件后重试。".into());
                    }
                }
            }
            Ok(_) => {
                self.file_flow
                    .external_error
                    .get_or_insert_with(|| "一次只能打开一份草稿，请选择一个文件。".into());
            }
            Err(error) => {
                self.file_flow.external_error.get_or_insert(error);
            }
        }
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
        if !self.document.is_busy() && self.file_flow.pending.is_none() {
            self.file_flow.external_active = None;
        }
        if self.is_closing()
            || self.preferences_prompt_active()
            || self.file_prompt_active()
            || self.workspace.input_editor_open()
            || self.workspace.comment_dialog_open()
            || !self.draft_tasks_idle(false)
            || self.document.feedback().is_some_and(|(ok, _)| !ok)
        {
            return expired;
        }
        if let Some(error) = self.file_flow.external_error.take() {
            self.document.report_open_error(&error);
            self.wake_draft_feedback(tx);
            return true;
        }
        while let Some(path) = self.file_flow.external.pop_front() {
            if self.document.path() != Some(path.as_path()) {
                self.file_flow.external_active = Some(path.clone());
                return self.document.open_path(path, self.waker.clone());
            }
        }
        expired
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
        matches!(self.file_flow.pending, Some((_, Stage::Decide)))
    }

    /// 判断是否有文件意图正在独占交互。
    pub(crate) fn file_prompt_active(&self) -> bool {
        self.file_flow.pending.is_some()
    }

    /// 普通工作区命令等待当前窗口操作或模态结束。
    pub(super) fn workspace_commands_available(&self) -> bool {
        !self.is_closing()
            && !self.workspace.input_editor_open()
            && !self.workspace.comment_dialog_open()
            && !self.launch.active()
            && self.help.is_none()
            && !self.preferences_prompt_active()
            && !self.file_prompt_active()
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
    pub(crate) fn request_update_restart(&mut self, tx: &mut Tx) {
        self.request_exit(ExitIntent::Update, tx);
    }

    /// 普通退出和更新重启共用未保存决策，再按意图执行完成动作。
    pub(super) fn request_exit(&mut self, intent: ExitIntent, tx: &mut Tx) {
        if self.preferences_prompt_active() {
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
        if self.file_flow.pending.is_some() {
            return;
        }
        self.workspace.commit_document_edits();
        self.tasks.export.request_close(self.waker.clone());
        self.file_flow.pending = Some((Intent::Exit(ExitAttempt::new(intent)), Stage::Waiting));
        self.poll_files(tx);
    }

    /// 结束临时编辑并新建空白草稿；有未保存修改时先进入保存决策。
    pub(crate) fn request_new_draft(&mut self, tx: &mut Tx) {
        if !self.file_commands_available() {
            return;
        }
        self.workspace.commit_document_edits();
        self.workspace.close_marking_more_menu();
        self.tasks.copy_image.clear_feedback();
        if self.document_modified() {
            self.file_flow.pending = Some((Intent::New, Stage::Decide));
            if let Some(handle) = &self.app_handle {
                handle.open();
            }
            tx.instant();
            return;
        }
        self.complete_file_intent(Intent::New, tx);
        tx.instant();
    }

    /// 执行保存、放弃或取消决定；保存成功后仍需重查期间产生的新修改。
    pub(crate) fn resolve_unsaved(&mut self, choice: UnsavedChoice, tx: &mut Tx) {
        if !self.unsaved_prompt() {
            return;
        }
        match choice {
            UnsavedChoice::Cancel => self.file_flow.pending = None,
            UnsavedChoice::Discard => {
                let Some((intent, _)) = self.file_flow.pending.take() else {
                    return;
                };
                self.workspace.discard_pending_annotation_edits();
                self.complete_file_intent(intent, tx);
            }
            UnsavedChoice::Save => {
                if let Some((_, stage)) = &mut self.file_flow.pending {
                    *stage = Stage::Saving;
                }
                self.save_draft_with_path(false, tx);
            }
        }
        tx.instant();
    }

    /// 判断是否正在为待执行的打开或退出动作保存文档。
    pub(super) fn saving_before_action(&self) -> bool {
        matches!(self.file_flow.pending, Some((_, Stage::Saving)))
    }

    /// 草稿写入已启动时并行保存设置，最终退出前仍检查最新快照。
    pub(super) fn save_preferences_during_exit_save(&mut self) {
        if self.document.is_saving()
            && matches!(
                self.file_flow.pending,
                Some((Intent::Exit(_), Stage::Saving))
            )
        {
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
        self.file_flow.pending = None;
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

    /// 退出等待期间记住复制完成事件，避免反馈尚未展示就结束进程。
    pub(super) fn note_copy_completion(&mut self, completed: bool) {
        if let Some((Intent::Exit(attempt), _)) = &mut self.file_flow.pending {
            attempt.note_copy_completion(completed);
        }
    }

    /// 接收保存和打开结果、重查修改状态、执行文件意图并同步窗口标题。
    pub(super) fn poll_files(&mut self, tx: &mut Tx) -> FileProgress {
        let _locale = crate::i18n::scope(self.workspace.chinese_variant());
        let mut changed = false;
        // 退出等待期间取走迟到的读取结果，由退出意图继续占用文件流程。
        if let Some(opened) = self.document.take_opened()
            && !matches!(self.file_flow.pending, Some((Intent::Exit(_), _)))
        {
            self.workspace.commit_document_edits();
            self.file_flow.pending = Some((Intent::Open(Box::new(opened)), Stage::Waiting));
            changed = true;
        }
        let save_outcome = self.document.take_save_outcome();
        if let Some(outcome) = save_outcome
            && matches!(
                self.file_flow.pending,
                Some((_, Stage::Saving | Stage::Waiting))
            )
        {
            if outcome == SaveOutcome::Saved {
                if let Some((_, stage)) = &mut self.file_flow.pending {
                    *stage = Stage::Waiting;
                }
            } else {
                self.file_flow.pending = None;
                if let Some(handle) = &self.app_handle {
                    handle.open();
                }
            }
            changed = true;
        }
        if matches!(self.file_flow.pending, Some((_, Stage::Waiting))) && !self.document.is_busy() {
            if self.document_modified() {
                if let Some((_, stage)) = &mut self.file_flow.pending {
                    *stage = Stage::Decide;
                }
                if let Some(handle) = &self.app_handle {
                    handle.open();
                }
            } else if let Some((intent, _)) = self.file_flow.pending.take() {
                self.complete_file_intent(intent, tx);
            }
            changed = true;
        }
        let label = self.document_label();
        let app_name = t("知几");
        let title = if label == app_name {
            app_name.clone()
        } else {
            format!("{label} — {app_name}")
        };
        if self.file_flow.title.as_ref() != Some(&title) {
            tx.set_title(title.clone());
            self.file_flow.title = Some(title);
            changed = true;
        }
        FileProgress {
            changed: self.poll_external_files(tx) || changed,
            save_outcome,
        }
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

/// 呈现未保存保护，明确放弃会丢失尚未保存的修改。
pub(crate) fn unsaved_dialog(state: &AppState) -> Option<El> {
    if !state.unsaved_prompt() {
        return None;
    }
    let cancel = row()
        .gap(12.0)
        .child(
            dialog_button("document-discard", t("不保存"), false)
                .on_press_tx(|s: &mut AppState, tx| s.resolve_unsaved(UnsavedChoice::Discard, tx)),
        )
        .child(
            dialog_button("document-cancel", t("取消"), false)
                .on_press_tx(|s: &mut AppState, tx| s.resolve_unsaved(UnsavedChoice::Cancel, tx)),
        );
    Some(
        ConfirmationDialog::new(
            "document-unsaved",
            t("保存对当前草稿的修改？"),
            t("保存对当前草稿的修改？"),
            col().child(regular_label(
                "不保存将丢弃尚未保存的修改。",
                14.0,
                ColorToken::InkBody,
            )),
            cancel,
            dialog_button("document-save", t("保存"), true)
                .on_press_tx(|s: &mut AppState, tx| s.resolve_unsaved(UnsavedChoice::Save, tx)),
        )
        .modal("app-identity", AppState::cancel_unsaved),
    )
}
