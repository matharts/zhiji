//! 可编辑草稿的任务状态及显式文件、会话替换确认。

pub(crate) mod confirm;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rune::{FileDialogError, Waker};

use crate::task::{poll_detached, spawn_detached};
use crate::workspace::DraftSnapshot;

mod document;
mod error;
mod file;
mod format;

use document::Draft;
use error::DraftError;
pub(crate) use file::OpenedDraft;
use file::SaveResult;
#[cfg(test)]
use file::save_checked;
use file::{open_file, save_checked_with_options};

const SUCCESS_FEEDBACK: Duration = Duration::from_secs(3);
const FAILURE_FEEDBACK: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkKind {
    Save,
    Open,
}

type WorkReceiver<T> = mpsc::Receiver<Result<T, DraftError>>;

enum Pending {
    SaveDialog(DraftSnapshot),
    OpenDialog,
    Saving {
        snapshot: DraftSnapshot,
        receiver: WorkReceiver<SaveResult>,
    },
    Opening(WorkReceiver<Box<OpenedDraft>>),
    ReplaceFile {
        snapshot: DraftSnapshot,
        overwrite: Box<file::Overwrite>,
    },
    UpgradeV4 {
        snapshot: DraftSnapshot,
        path: PathBuf,
        expected: blake3::Hash,
    },
    OpenDraft(Box<OpenedDraft>),
}

/// 启动后台草稿操作，将启动错误转换为草稿诊断。
fn spawn_work<T: Send + 'static>(
    wake: Option<Waker>,
    work: impl FnOnce() -> Result<T, DraftError> + Send + 'static,
) -> Result<WorkReceiver<T>, DraftError> {
    spawn_detached("chart-draft", wake, work, |_| DraftError::Panicked)
        .map_err(|error| DraftError::Start(error.kind()))
}

#[derive(Clone, Copy)]
pub(crate) enum Confirmation<'a> {
    ReplaceFile(&'a Path),
    ReplaceSession,
    ExternalChange(&'a Path),
    UpgradeFormat(&'a Path),
}

/// 一次草稿保存的最终结果；等待覆盖确认时仍未完成。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SaveOutcome {
    Saved,
    Cancelled,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FeedbackKind {
    Success,
    Failure,
    LocationFailure,
}

struct Feedback {
    kind: FeedbackKind,
    text: String,
    until: Instant,
    before_restart: bool,
}

impl Feedback {
    fn is_restart_error(&self) -> bool {
        self.before_restart && self.kind != FeedbackKind::Success
    }
}

#[derive(Default)]
pub(crate) struct DraftState {
    pending: Option<Pending>,
    path: Option<PathBuf>,
    fingerprint: Option<blake3::Hash>,
    file_version: Option<u32>,
    baseline: Option<DraftSnapshot>,
    saved_meta: Option<crate::session::CaseMeta>,
    save_outcome: Option<SaveOutcome>,
    feedback: Option<Feedback>,
}

impl DraftState {
    /// 返回最后成功打开或保存的文档路径。
    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 将给定快照设为未修改比较基线。
    pub(crate) fn mark_clean(&mut self, snapshot: DraftSnapshot) {
        self.baseline = Some(snapshot);
    }

    /// 清除当前文件身份，并把新建后的空白文档设为未修改基线。
    pub(crate) fn start_new(&mut self, snapshot: DraftSnapshot) {
        *self = Self {
            baseline: Some(snapshot),
            ..Self::default()
        };
    }

    /// 比较工作区与保存基线，未提交文字也由工作区纳入判断。
    pub(crate) fn is_modified(&self, workspace: &crate::workspace::Workspace) -> bool {
        self.baseline
            .as_ref()
            .is_some_and(|saved| !workspace.matches_draft(saved))
    }

    /// 单次消费保存结果，供等待保存的打开或退出意图推进。
    pub(crate) fn take_save_outcome(&mut self) -> Option<SaveOutcome> {
        self.save_outcome.take()
    }

    /// 单次消费保存时补齐的元信息，供应用层同步至当前工作区会话。
    pub(crate) fn take_saved_meta(&mut self) -> Option<crate::session::CaseMeta> {
        self.saved_meta.take()
    }

    /// 返回当前已打开文件的格式版本（临时命例为空）。
    #[cfg(test)]
    pub(crate) fn file_version(&self) -> Option<u32> {
        self.file_version
    }

    /// 有路径和指纹且空闲时直接保存冻结快照；v4 文件先请求升级确认。
    pub(crate) fn save_current(&mut self, snapshot: DraftSnapshot, wake: Option<Waker>) -> bool {
        if self.is_busy() {
            return false;
        }
        let (Some(path), Some(expected)) = (self.path.clone(), self.fingerprint) else {
            return false;
        };
        self.prepare_save_feedback();
        if self.file_version == Some(document::V4_VERSION) {
            self.pending = Some(Pending::UpgradeV4 {
                snapshot,
                path,
                expected,
            });
            return true;
        }
        self.save_to(snapshot, path, Some(expected), false, false, wake);
        true
    }

    /// 取走已读取且校验完成的文档，交给应用层处理未保存保护。
    pub(crate) fn take_opened(&mut self) -> Option<OpenedDraft> {
        match self.pending.take() {
            Some(Pending::OpenDraft(draft)) => Some(*draft),
            other => {
                self.pending = other;
                None
            }
        }
    }

    /// 工作区应用成功后提交文件身份和格式版本，并以实际安装的内容作为干净基线。
    pub(crate) fn accept_opened(
        &mut self,
        path: PathBuf,
        fingerprint: blake3::Hash,
        version: u32,
        baseline: DraftSnapshot,
    ) {
        self.baseline = Some(baseline);
        self.path = Some(path);
        self.fingerprint = Some(fingerprint);
        self.file_version = Some(version);
        self.saved_meta = None;
        self.set_feedback(FeedbackKind::Success, "命例已打开".into(), false);
    }

    /// 空闲时直接启动指定路径的后台读取，不立即替换当前工作区。
    pub(crate) fn open_path(&mut self, path: PathBuf, wake: Option<Waker>) -> bool {
        if self.is_busy() {
            return false;
        }
        self.feedback = None;
        self.start_open(path, wake);
        true
    }

    /// 借用最近操作反馈和成功标记。
    pub(crate) fn feedback(&self) -> Option<(bool, &str)> {
        self.feedback
            .as_ref()
            .map(|f| (f.kind == FeedbackKind::Success, f.text.as_str()))
    }

    pub(crate) fn mark_feedback_before_restart(&mut self) {
        if let Some(feedback) = &mut self.feedback {
            feedback.before_restart = true;
        }
    }

    pub(crate) fn restart_save_feedback(&self) -> Option<(FeedbackKind, &str)> {
        self.feedback
            .as_ref()
            .filter(|f| f.before_restart)
            .map(|f| (f.kind, f.text.as_str()))
    }

    /// 判断当前反馈是否为重启前的未恢复错误。
    fn has_restart_error(&self) -> bool {
        self.feedback
            .as_ref()
            .is_some_and(Feedback::is_restart_error)
    }

    /// 另存或重试期间保留错误，取消文件选择后还能继续处理同一份草稿。
    fn prepare_save_feedback(&mut self) {
        if !self.has_restart_error() {
            self.clear_feedback();
        }
        self.save_outcome = None;
    }

    /// 失败提示留出阅读时间；即使提示常驻，也不会无限期拦住后续打开请求。
    pub(crate) fn holds_external_open(&self) -> bool {
        self.feedback
            .as_ref()
            .is_some_and(|f| f.kind != FeedbackKind::Success && Instant::now() < f.until)
    }
    /// 清除草稿操作提示。
    pub(crate) fn clear_feedback(&mut self) {
        self.feedback = None;
    }
    /// 系统入口的参数错误沿用草稿反馈，不改变正在进行的读写任务。
    pub(crate) fn report_open_error(&mut self, message: &str) {
        self.set_feedback(FeedbackKind::Failure, message.into(), false);
    }
    /// 清除到期提示，返回是否发生界面可见变化。
    pub(crate) fn expire_feedback(&mut self) -> bool {
        if self
            .feedback
            .as_ref()
            .is_some_and(|f| Instant::now() >= f.until && !f.is_restart_error())
        {
            self.feedback = None;
            true
        } else {
            false
        }
    }
    /// 返回当前反馈剩余时间；保存失败保留更久，便于读取原因。
    pub(crate) fn feedback_remaining(&self) -> Option<Duration> {
        self.feedback.as_ref().map(|f| {
            f.until
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(16))
        })
    }
    /// 设置带结果区分的反馈，不改变文件任务阶段。
    fn set_feedback(&mut self, kind: FeedbackKind, text: String, before_restart: bool) {
        let duration = if kind == FeedbackKind::Success {
            SUCCESS_FEEDBACK
        } else {
            FAILURE_FEEDBACK
        };
        self.feedback = Some(Feedback {
            kind,
            text,
            until: Instant::now() + duration,
            before_restart,
        });
    }
    /// 对话框、后台任务及确认阶段均占用草稿流程。
    pub(crate) fn is_busy(&self) -> bool {
        self.pending.is_some()
    }
    /// 判断草稿是否仍有后台读写任务。
    pub(crate) fn is_working(&self) -> bool {
        matches!(
            self.pending,
            Some(Pending::Saving { .. } | Pending::Opening(_))
        )
    }
    /// 仅在草稿写入线程运行时为真，不包含等待覆盖确认。
    pub(crate) fn is_saving(&self) -> bool {
        matches!(self.pending, Some(Pending::Saving { .. }))
    }
    /// 仅在草稿读取线程运行时为真。
    pub(crate) fn is_opening(&self) -> bool {
        matches!(self.pending, Some(Pending::Opening(_)))
    }

    /// 后台用冻结快照编码并补齐编号与时间戳，保存阶段持有同一快照以便提交基线。
    fn save_to(
        &mut self,
        snapshot: DraftSnapshot,
        path: PathBuf,
        expected: Option<blake3::Hash>,
        backup_v4: bool,
        fork_identity: bool,
        wake: Option<Waker>,
    ) {
        let for_disk = snapshot.clone();
        self.start_save(snapshot, wake, move || {
            let (draft, meta) = Draft::from_snapshot_stamped(
                for_disk,
                crate::session::meta_unix_now(),
                fork_identity,
            );
            save_checked_with_options(draft, path, expected, Some(meta), backup_v4)
        });
    }

    /// 启动写入并将快照和此次后台结果绑定到同一个阶段。
    fn start_save(
        &mut self,
        snapshot: DraftSnapshot,
        wake: Option<Waker>,
        work: impl FnOnce() -> Result<SaveResult, DraftError> + Send + 'static,
    ) {
        match spawn_work(wake, work) {
            Ok(receiver) => self.pending = Some(Pending::Saving { snapshot, receiver }),
            Err(error) => self.fail(WorkKind::Save, error),
        }
    }

    /// 启动读取，后台只交付校验后的待打开草稿。
    fn start_open(&mut self, path: PathBuf, wake: Option<Waker>) {
        match spawn_work(wake, move || open_file(path)) {
            Ok(receiver) => self.pending = Some(Pending::Opening(receiver)),
            Err(error) => self.fail(WorkKind::Open, error),
        }
    }

    /// 轮询后台结果；仅成功保存对应的冻结快照成为新基线，不清除之后的新编辑。
    pub(crate) fn poll(&mut self) -> bool {
        match self.pending.take() {
            Some(Pending::Opening(receiver)) => {
                let Some(result) = poll_detached(&receiver, || DraftError::Disconnected) else {
                    self.pending = Some(Pending::Opening(receiver));
                    return false;
                };
                match result {
                    Ok(draft) => self.pending = Some(Pending::OpenDraft(draft)),
                    Err(error) => self.fail(WorkKind::Open, error),
                }
            }
            Some(Pending::Saving { snapshot, receiver }) => {
                let Some(result) = poll_detached(&receiver, || DraftError::Disconnected) else {
                    self.pending = Some(Pending::Saving { snapshot, receiver });
                    return false;
                };
                self.finish_save(snapshot, result);
            }
            other => {
                self.pending = other;
                return false;
            }
        }
        true
    }

    /// 成功时更新文件基线、格式版本及同步元信息，遇到冲突则交给覆盖确认。
    fn finish_save(&mut self, snapshot: DraftSnapshot, result: Result<SaveResult, DraftError>) {
        match result {
            Ok(SaveResult::Saved {
                path,
                fingerprint,
                version,
                meta,
            }) => {
                self.path = Some(path);
                self.fingerprint = Some(fingerprint);
                self.file_version = Some(version);
                self.baseline = Some(match &meta {
                    Some(stamped) => snapshot.with_meta(stamped.clone()),
                    None => snapshot,
                });
                self.saved_meta = meta;
                self.save_outcome = Some(SaveOutcome::Saved);
                self.set_feedback(
                    FeedbackKind::Success,
                    "命例已保存".into(),
                    self.has_restart_error(),
                );
            }
            Ok(SaveResult::Conflict(overwrite)) => {
                self.pending = Some(Pending::ReplaceFile {
                    snapshot,
                    overwrite: Box::new(overwrite),
                });
            }
            Err(error) => self.fail(WorkKind::Save, error),
        }
    }

    /// 将内部待确认状态映射为文件覆盖、外部修改、格式升级或会话替换类型。
    pub(crate) fn confirmation(&self) -> Option<Confirmation<'_>> {
        match &self.pending {
            Some(Pending::ReplaceFile { overwrite, .. }) if overwrite.external => {
                Some(Confirmation::ExternalChange(overwrite.path()))
            }
            Some(Pending::ReplaceFile { overwrite, .. }) => {
                Some(Confirmation::ReplaceFile(overwrite.path()))
            }
            Some(Pending::UpgradeV4 { path, .. }) => Some(Confirmation::UpgradeFormat(path)),
            Some(Pending::OpenDraft(_)) => Some(Confirmation::ReplaceSession),
            _ => None,
        }
    }
    /// 持有发起时的共享快照，用户选定路径后才启动后台编码。
    pub(crate) fn begin_save(&mut self, snapshot: DraftSnapshot) -> bool {
        if self.is_busy() {
            return false;
        }
        self.prepare_save_feedback();
        self.pending = Some(Pending::SaveDialog(snapshot));
        true
    }

    /// 空闲时进入系统打开面板阶段。
    pub(crate) fn begin_open(&mut self) -> bool {
        if self.is_busy() {
            return false;
        }
        self.feedback = None;
        self.pending = Some(Pending::OpenDialog);
        true
    }
    /// 处理当前保存面板结果，取消不报错，选定路径后后台写入。
    pub(crate) fn save_answer(
        &mut self,
        answer: Result<Option<PathBuf>, FileDialogError>,
        wake: Option<Waker>,
    ) {
        let Some(Pending::SaveDialog(snapshot)) = self
            .pending
            .take_if(|pending| matches!(pending, Pending::SaveDialog(_)))
        else {
            return;
        };
        let path = match answer {
            Ok(Some(mut path)) => {
                if path.extension().is_none() {
                    path.set_extension("ziwei");
                }
                path
            }
            Ok(None) => {
                self.save_outcome = Some(SaveOutcome::Cancelled);
                return;
            }
            Err(error) => {
                self.fail(WorkKind::Save, DraftError::Dialog(error));
                return;
            }
        };
        let normalized = std::path::absolute(&path).unwrap_or_else(|_| path.clone());
        let fork_identity = self
            .path
            .as_ref()
            .is_some_and(|current| current != &normalized);
        self.save_to(snapshot, path, None, false, fork_identity, wake);
    }
    /// 处理当前打开面板结果，读取和校验成功前保留原会话。
    pub(crate) fn open_answer(
        &mut self,
        answer: Result<Option<PathBuf>, FileDialogError>,
        wake: Option<Waker>,
    ) {
        if self
            .pending
            .take_if(|pending| matches!(pending, Pending::OpenDialog))
            .is_none()
        {
            return;
        }
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => {
                self.fail(WorkKind::Open, DraftError::Dialog(error));
                return;
            }
        };
        self.start_open(path, wake);
    }
    /// 执行当前确认：覆盖或升级交给后台，接受已校验文档时移交打开结果。
    pub(crate) fn confirm(&mut self, accept: bool, wake: Option<Waker>) -> Option<OpenedDraft> {
        match self.pending.take_if(|pending| {
            matches!(
                pending,
                Pending::ReplaceFile { .. } | Pending::UpgradeV4 { .. } | Pending::OpenDraft(_)
            )
        })? {
            Pending::ReplaceFile {
                snapshot,
                overwrite,
            } => {
                if accept {
                    self.start_save(snapshot, wake, move || overwrite.confirm());
                } else {
                    self.save_outcome = Some(SaveOutcome::Cancelled);
                }
                None
            }
            Pending::UpgradeV4 {
                snapshot,
                path,
                expected,
            } => {
                if accept {
                    self.save_to(snapshot, path, Some(expected), true, false, wake);
                } else {
                    self.save_outcome = Some(SaveOutcome::Cancelled);
                }
                None
            }
            Pending::OpenDraft(draft) if accept => Some(*draft),
            _ => None,
        }
    }

    /// 确认升级 v4 格式并显式选择是否先写入 `.v4.bak` 备份。
    pub(crate) fn confirm_upgrade(&mut self, backup: bool, wake: Option<Waker>) {
        let Some(Pending::UpgradeV4 {
            snapshot,
            path,
            expected,
        }) = self
            .pending
            .take_if(|pending| matches!(pending, Pending::UpgradeV4 { .. }))
        else {
            return;
        };
        self.save_to(snapshot, path, Some(expected), backup, false, wake);
    }
    /// 保留最终失败类别，分别生成操作反馈和脱敏诊断。
    fn fail(&mut self, kind: WorkKind, error: DraftError) {
        let operation = match kind {
            WorkKind::Save => {
                self.save_outcome = Some(SaveOutcome::Failed);
                crate::diagnostics::DraftOperation::Save
            }
            WorkKind::Open => crate::diagnostics::DraftOperation::Open,
        };
        crate::diagnostics::record(crate::diagnostics::DiagnosticEvent::DraftFailed {
            operation,
            failure: error.diagnostic(),
        });
        let feedback_kind = if kind == WorkKind::Save && error.can_choose_another_location() {
            FeedbackKind::LocationFailure
        } else {
            FeedbackKind::Failure
        };
        let recovering = kind == WorkKind::Save && self.has_restart_error();
        self.set_feedback(feedback_kind, error.message(kind), recovering);
    }

    #[cfg(test)]
    /// 创建由通道信号控制结束时机的保存任务，供生命周期交错测试使用。
    pub(crate) fn saving_until(snapshot: DraftSnapshot, signal: mpsc::Receiver<()>) -> Self {
        let mut state = Self::default();
        state.start_save(snapshot, None, move || {
            signal.recv().map_err(|_| DraftError::Disconnected)?;
            Ok(SaveResult::Saved {
                path: PathBuf::from("test.ziwei"),
                fingerprint: blake3::hash(b"test"),
                version: document::VERSION,
                meta: None,
            })
        });
        state
    }
}

#[cfg(test)]
#[path = "../../tests/unit/draft/tests.rs"]
mod tests;
