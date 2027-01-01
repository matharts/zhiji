//! 草稿切换与关闭的状态决策。调用方根据决策处理窗口、文件和后台任务。

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::draft::{Confirmation, OpenedDraft, SaveOutcome};
use crate::workspace::DraftSnapshot;

// 持久化保存必须完成，可取消的图片任务只获得有限收尾时间。
const CLOSE_GRACE: Duration = Duration::from_secs(2);
const CLOSE_POLL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExitIntent {
    Quit,
    Update,
    AutomaticUpdate,
}

/// 退出等待草稿时记住自己的复制反馈，避免完成结果被退出吞掉。
pub(super) struct ExitAttempt {
    intent: ExitIntent,
    copy_completed: bool,
}

pub(super) enum Intent {
    New,
    Open(Box<OpenedDraft>),
    Exit(ExitAttempt),
}

enum Stage {
    Decide,
    Saving,
    Waiting,
}

#[derive(Clone, Copy)]
pub(crate) enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

pub(super) enum FileDecision {
    Refresh,
    ShowWindow,
    ShowCopyResult,
    Apply(Intent),
}

pub(super) enum UnsavedDecision {
    Save,
    Discard(FileDecision),
    Cancel,
}

pub(super) enum ExternalOpen {
    Path(PathBuf),
    Error(String),
}

enum ClosePurpose {
    Hide,
    Exit {
        intent: ExitIntent,
        approved: DraftSnapshot,
    },
}

impl ClosePurpose {
    /// 只有完整退出才有退出意图，隐藏窗口仍保留当前会话。
    fn exit_intent(&self) -> Option<ExitIntent> {
        match self {
            Self::Hide => None,
            Self::Exit { intent, .. } => Some(*intent),
        }
    }
}

enum CloseStage {
    Draining,
    WaitingPreferences,
    DiscardingPreferences,
    Installing,
}

struct Closing {
    deadline: Instant,
    purpose: ClosePurpose,
    stage: CloseStage,
    copy_completed: bool,
}

impl Closing {
    /// 创建新的关闭宽限期，随后各任务仍由其所有者收尾。
    fn new(purpose: ClosePurpose, now: Instant) -> Self {
        Self {
            deadline: now + CLOSE_GRACE,
            purpose,
            stage: CloseStage::Draining,
            copy_completed: false,
        }
    }

    /// 等待设置失败决定期间保留原有退出上下文。
    fn waiting_preferences(&self) -> bool {
        matches!(self.stage, CloseStage::WaitingPreferences)
    }

    /// 收尾结束后复核用户已批准的草稿快照，再决定退出或恢复交互。
    fn after_drain(
        &mut self,
        preferences_error: bool,
        matches_draft: impl FnOnce(&DraftSnapshot) -> bool,
    ) -> CloseDecision {
        if self.copy_completed {
            return CloseDecision::Reopen;
        }
        if preferences_error && !matches!(self.stage, CloseStage::DiscardingPreferences) {
            if matches!(
                self.purpose.exit_intent(),
                Some(ExitIntent::Update | ExitIntent::AutomaticUpdate)
            ) {
                return CloseDecision::RejectUpdate;
            }
            self.stage = CloseStage::WaitingPreferences;
            return CloseDecision::RecoverPreferences;
        }
        match &self.purpose {
            ClosePurpose::Hide => CloseDecision::Hide,
            ClosePurpose::Exit { intent, approved } if !matches_draft(approved) => {
                CloseDecision::RetryExit(*intent)
            }
            ClosePurpose::Exit { intent, .. } => match intent {
                ExitIntent::Quit => CloseDecision::Quit,
                ExitIntent::Update => CloseDecision::Install { automatic: false },
                ExitIntent::AutomaticUpdate => CloseDecision::Install { automatic: true },
            },
        }
    }
}

pub(super) struct CloseEvents {
    pub(super) draft_failed: bool,
    pub(super) copy_completed: bool,
}

pub(super) enum CloseStep {
    Idle,
    CheckInstallation,
    Drain(DraftDuringClose),
}

pub(super) enum DraftDuringClose {
    Continue,
    CancelOpen,
    Reopen,
}

pub(super) enum CloseDecision {
    Wait(Duration),
    Reopen,
    CopyStillBusy,
    RecoverPreferences,
    RejectUpdate,
    RetryExit(ExitIntent),
    Install { automatic: bool },
    Quit,
    Hide,
}

pub(super) struct CloseWork {
    pub(super) saving: bool,
    pub(super) export_or_read_busy: bool,
    pub(super) copy_busy: bool,
    pub(super) preferences_error: bool,
}

pub(super) struct CloseProgress {
    pub(super) abandon_export: bool,
    pub(super) decision: CloseDecision,
}

/// 持有文档意图、外部打开队列，以及窗口隐藏或应用退出的状态。
#[derive(Default)]
pub(super) struct FileFlow {
    pending: Option<(Intent, Stage)>,
    // macOS 的隐藏收尾可以与在途文件请求并存。
    closing: Option<Closing>,
    external: VecDeque<PathBuf>,
    external_active: Option<PathBuf>,
    external_error: Option<String>,
}

impl FileFlow {
    /// 表明未保存提示可以接受用户决定。
    pub(super) fn unsaved_prompt(&self) -> bool {
        matches!(self.pending, Some((_, Stage::Decide)))
    }

    /// 文件意图处理期间由同一个请求独占文件交互。
    pub(super) fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// 等待文档保存后才继续处理新建、打开或退出。
    pub(super) fn saving_before_action(&self) -> bool {
        matches!(self.pending, Some((_, Stage::Saving)))
    }

    /// 退出前的保存可以同时启动设置写入。
    pub(super) fn saving_before_exit(&self) -> bool {
        matches!(self.pending, Some((Intent::Exit(_), Stage::Saving)))
    }

    /// 撤回待处理的文件意图，在途保存仍归草稿模块。
    pub(super) fn cancel_pending(&mut self) {
        self.pending = None;
    }

    /// 系统打开或激活可取代旧退出，保留其他待处理文件操作。
    pub(super) fn cancel_exit(&mut self) {
        self.closing = None;
        if matches!(self.pending, Some((Intent::Exit(_), _))) {
            self.cancel_pending();
        }
    }

    /// 排队合法外部请求，并合并当前会话或同一次打开的重复请求。
    pub(super) fn queue_external(
        &mut self,
        paths: Result<Vec<PathBuf>, String>,
        current: Option<&Path>,
    ) {
        self.cancel_exit();
        match paths {
            Ok(mut paths) if paths.len() == 1 => {
                let path = paths.remove(0);
                if current != Some(path.as_path())
                    && !self.external.contains(&path)
                    && self.external_active.as_ref() != Some(&path)
                {
                    if self.external.len() < 16 {
                        self.external.push_back(path);
                    } else {
                        self.external_error
                            .get_or_insert_with(|| "打开请求过多，请处理当前文件后重试。".into());
                    }
                }
            }
            Ok(_) => {
                self.external_error
                    .get_or_insert_with(|| "一次只能打开一份命例，请选择一个文件。".into());
            }
            Err(error) => {
                self.external_error.get_or_insert(error);
            }
        }
    }

    /// 文件与窗口空闲后优先报告先前的外部错误，再顺序读取后续请求。
    pub(super) fn next_external(
        &mut self,
        current: Option<&Path>,
        document_busy: bool,
        blocked: bool,
    ) -> Option<ExternalOpen> {
        if !document_busy && !self.has_pending() {
            self.external_active = None;
        }
        if document_busy || blocked || self.is_closing() || self.has_pending() {
            return None;
        }
        if let Some(error) = self.external_error.take() {
            return Some(ExternalOpen::Error(error));
        }
        while let Some(path) = self.external.pop_front() {
            if current != Some(path.as_path()) {
                self.external_active = Some(path.clone());
                return Some(ExternalOpen::Path(path));
            }
        }
        None
    }

    /// 新建和读取完成后使用同一套未保存决策。
    pub(super) fn request_new(&mut self, modified: impl FnOnce() -> bool) -> Option<FileDecision> {
        self.pending = Some((Intent::New, Stage::Waiting));
        self.advance_file(None, false, modified)
    }

    /// 已排队的退出优先于迟到的后台读取结果。
    pub(super) fn accept_opened(&mut self, opened: OpenedDraft) -> bool {
        if matches!(self.pending, Some((Intent::Exit(_), _))) {
            return false;
        }
        self.pending = Some((Intent::Open(Box::new(opened)), Stage::Waiting));
        true
    }

    /// 在文件请求空闲时安排退出，等待在途保存及未保存决定。
    pub(super) fn request_exit(&mut self, intent: ExitIntent) -> bool {
        if self.has_pending() {
            return false;
        }
        self.pending = Some((
            Intent::Exit(ExitAttempt {
                intent,
                copy_completed: false,
            }),
            Stage::Waiting,
        ));
        true
    }

    /// 退出等待草稿时，把复制完成事件绑定到本次退出。
    pub(super) fn note_copy_completion(&mut self, completed: bool) {
        if let Some((Intent::Exit(attempt), _)) = &mut self.pending {
            attempt.copy_completed |= completed;
        }
    }

    /// 将用户决定应用到待确认的请求，并返回需要执行的动作。
    pub(super) fn choose(&mut self, choice: UnsavedChoice) -> Option<UnsavedDecision> {
        if !self.unsaved_prompt() {
            return None;
        }
        let (intent, _) = self.pending.take()?;
        Some(match choice {
            UnsavedChoice::Save => {
                self.pending = Some((intent, Stage::Saving));
                UnsavedDecision::Save
            }
            UnsavedChoice::Discard => UnsavedDecision::Discard(Self::approved(intent)),
            UnsavedChoice::Cancel => UnsavedDecision::Cancel,
        })
    }

    /// 一次保存完成只准许继续核对，期间出现的新编辑仍须获得用户决定。
    pub(super) fn advance_file(
        &mut self,
        outcome: Option<SaveOutcome>,
        document_busy: bool,
        modified: impl FnOnce() -> bool,
    ) -> Option<FileDecision> {
        let (_, stage) = self.pending.as_mut()?;
        let mut refresh = None;
        if let Some(outcome) = outcome
            && matches!(stage, Stage::Saving | Stage::Waiting)
        {
            if outcome != SaveOutcome::Saved {
                self.cancel_pending();
                return Some(FileDecision::ShowWindow);
            }
            *stage = Stage::Waiting;
            refresh = Some(FileDecision::Refresh);
        }
        if !matches!(stage, Stage::Waiting) || document_busy {
            return refresh;
        }
        if modified() {
            *stage = Stage::Decide;
            return Some(FileDecision::ShowWindow);
        }
        self.pending
            .take()
            .map(|(intent, _)| Self::approved(intent))
    }

    /// 退出等待期间复制已完成时，先保留窗口供用户查看结果。
    fn approved(intent: Intent) -> FileDecision {
        if matches!(&intent, Intent::Exit(attempt) if attempt.copy_completed) {
            FileDecision::ShowCopyResult
        } else {
            FileDecision::Apply(intent)
        }
    }

    /// 更新确认或等待中的手动重启，可因放弃草稿保存或安装失败撤销。
    pub(super) fn preparing_update_exit(&self) -> bool {
        matches!(&self.pending, Some((Intent::Exit(attempt), _)) if attempt.intent == ExitIntent::Update)
            || self.closing.as_ref().is_some_and(|closing| {
                closing.purpose.exit_intent() == Some(ExitIntent::Update)
                    && !matches!(closing.stage, CloseStage::Installing)
            })
    }

    /// 判断窗口或应用是否已经进入关闭收尾。
    pub(super) fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    /// macOS 隐藏窗口时沿用现有关闭请求的宽限期。
    pub(super) fn start_hide(&mut self, now: Instant) {
        let closing = self
            .closing
            .get_or_insert_with(|| Closing::new(ClosePurpose::Hide, now));
        closing.copy_completed = false;
    }

    /// 批准的退出接续既有关闭时，保留原宽限期和设置处理决定。
    pub(super) fn start_close(
        &mut self,
        attempt: ExitAttempt,
        approved: DraftSnapshot,
        now: Instant,
    ) {
        let purpose = ClosePurpose::Exit {
            intent: attempt.intent,
            approved,
        };
        match &mut self.closing {
            Some(closing) => {
                closing.purpose = purpose;
                closing.copy_completed = false;
            }
            None => self.closing = Some(Closing::new(purpose, now)),
        }
    }

    /// 确认设置失败属于当前关闭请求。
    pub(super) fn preferences_close_waiting(&self) -> bool {
        self.closing
            .as_ref()
            .is_some_and(Closing::waiting_preferences)
    }

    /// 只有普通退出能够明确放弃本次设置写入。
    pub(super) fn preferences_close_can_discard(&self) -> bool {
        self.closing.as_ref().is_some_and(|closing| {
            closing.waiting_preferences() && closing.purpose.exit_intent() == Some(ExitIntent::Quit)
        })
    }

    /// 在本次关闭内重试或放弃设置写入，仍保留已批准的草稿快照。
    pub(super) fn resume_preferences_close(&mut self, discard: bool) {
        if let Some(closing) = &mut self.closing
            && !matches!(closing.stage, CloseStage::Installing)
        {
            closing.stage = if discard {
                CloseStage::DiscardingPreferences
            } else {
                CloseStage::Draining
            };
        }
    }

    /// 继续使用会话时，只撤回正在等待设置决定的关闭。
    pub(super) fn dismiss_preferences_wait(&mut self) {
        if self.preferences_close_waiting() {
            self.closing = None;
        }
    }

    /// 先处理关闭阶段与待确认草稿结果，再让调用方清理可取消任务。
    pub(super) fn prepare_close(
        &mut self,
        events: CloseEvents,
        confirmation: Option<Confirmation<'_>>,
    ) -> CloseStep {
        let Some(closing) = &mut self.closing else {
            return CloseStep::Idle;
        };
        match closing.stage {
            CloseStage::WaitingPreferences => return CloseStep::Idle,
            CloseStage::Installing => return CloseStep::CheckInstallation,
            CloseStage::Draining | CloseStage::DiscardingPreferences => {}
        }
        closing.copy_completed |= events.copy_completed;
        let draft = match (events.draft_failed, confirmation) {
            (true, _)
            | (
                _,
                Some(
                    Confirmation::ReplaceFile(_)
                    | Confirmation::ExternalChange(_)
                    | Confirmation::UpgradeFormat(_),
                ),
            ) => {
                self.closing = None;
                DraftDuringClose::Reopen
            }
            (_, Some(Confirmation::ReplaceSession)) => DraftDuringClose::CancelOpen,
            _ => DraftDuringClose::Continue,
        };
        CloseStep::Drain(draft)
    }

    /// 按可取消任务期限和最终可观察结果推进关闭。
    pub(super) fn advance_close(
        &mut self,
        now: Instant,
        work: CloseWork,
        matches_draft: impl FnOnce(&DraftSnapshot) -> bool,
    ) -> Option<CloseProgress> {
        let saving = work.saving || self.saving_before_action();
        let closing = self.closing.as_mut()?;
        let remaining = closing.deadline.saturating_duration_since(now);
        let expired = remaining.is_zero();
        let decision = if work.copy_busy && expired {
            CloseDecision::CopyStillBusy
        } else if saving || ((work.copy_busy || work.export_or_read_busy) && !expired) {
            CloseDecision::Wait(if expired {
                CLOSE_POLL
            } else {
                remaining.min(CLOSE_POLL)
            })
        } else {
            closing.after_drain(work.preferences_error, matches_draft)
        };
        if matches!(
            decision,
            CloseDecision::Reopen
                | CloseDecision::CopyStillBusy
                | CloseDecision::RejectUpdate
                | CloseDecision::RetryExit(_)
                | CloseDecision::Hide
        ) {
            self.closing = None;
        }
        Some(CloseProgress {
            abandon_export: expired,
            decision,
        })
    }

    /// 启动安装后留在本次关闭中，启动失败则恢复窗口。
    pub(super) fn installation_started(&mut self, started: bool) -> Option<CloseDecision> {
        if started {
            self.closing.as_mut()?.stage = CloseStage::Installing;
            None
        } else {
            self.closing = None;
            Some(CloseDecision::Reopen)
        }
    }

    /// 安装成功后退出，失败保留当前工作区，未完成时继续等待。
    pub(super) fn installation_result(&mut self, result: Option<bool>) -> CloseDecision {
        match result {
            Some(true) => CloseDecision::Quit,
            Some(false) => {
                self.closing = None;
                CloseDecision::Reopen
            }
            None => CloseDecision::Wait(CLOSE_POLL),
        }
    }

    #[cfg(test)]
    /// 在测试中推进任务宽限期，避免真实等待。
    pub(super) fn expire_close_grace(&mut self, approved: impl FnOnce() -> DraftSnapshot) {
        let now = Instant::now();
        let closing = self.closing.get_or_insert_with(|| {
            Closing::new(
                ClosePurpose::Exit {
                    intent: ExitIntent::Quit,
                    approved: approved(),
                },
                now,
            )
        });
        closing.deadline = now;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app/file_flow.rs"]
mod tests;
