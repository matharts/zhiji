//! 设置保存队列：串行写入，合并为最新快照，失败仅由新操作显式重试。

use std::{io, path::PathBuf, sync::mpsc};

use super::settings::{PreferenceValues, Preferences};
use crate::task::{poll_detached, spawn_detached};

#[derive(Clone, PartialEq)]
struct SaveRequest {
    path: PathBuf,
    preferences: Preferences,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum RecoveryState {
    #[default]
    None,
    BackupPending,
    BackupComplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WriteFailure {
    kind: io::ErrorKind,
    backup_completed: bool,
}

impl WriteFailure {
    const WORKER: Self = Self {
        kind: io::ErrorKind::Other,
        backup_completed: false,
    };
}

struct PendingWrite {
    values: Option<PreferenceValues>,
    revision: u64,
    backup_required: bool,
    receiver: mpsc::Receiver<Result<(), WriteFailure>>,
}

#[derive(Default)]
pub(crate) struct PreferenceWriter {
    revision: u64,
    requested: Option<SaveRequest>,
    pending: Option<PendingWrite>,
    queued: Option<SaveRequest>,
    failure: Option<io::ErrorKind>,
    last_saved: Option<PreferenceValues>,
    wake: Option<rune::Waker>,
    recovery: RecoveryState,
    #[cfg(test)]
    hold_next: Option<std::sync::mpsc::Receiver<()>>,
}

impl PreferenceWriter {
    /// 保存独立快照；相同在途请求合并，先前失败可由本次操作重试。
    pub(crate) fn request(
        &mut self,
        path: PathBuf,
        preferences: Preferences,
        wake: Option<rune::Waker>,
    ) {
        self.enqueue(path, preferences, wake, false);
    }

    /// 批准恢复后只安排一次原始文件备份；替换失败的重试直接走普通保存。
    pub(crate) fn recover(
        &mut self,
        path: PathBuf,
        preferences: Preferences,
        wake: Option<rune::Waker>,
    ) {
        let starts_recovery = self.recovery == RecoveryState::None;
        if starts_recovery {
            self.recovery = RecoveryState::BackupPending;
        }
        self.enqueue(path, preferences, wake, starts_recovery);
    }

    /// 当前恢复请求已成功收尾或外部修复后，结束一次性备份阶段。
    pub(crate) fn complete_recovery(&mut self) {
        self.recovery = RecoveryState::None;
    }

    /// 普通保存与恢复共用串行版本队列，不另起可能竞争的写入通道。
    fn enqueue(
        &mut self,
        path: PathBuf,
        preferences: Preferences,
        wake: Option<rune::Waker>,
        force: bool,
    ) {
        let request = SaveRequest { path, preferences };
        if !force && self.requested.as_ref() == Some(&request) && self.failure.is_none() {
            return;
        }
        self.revision = self.revision.wrapping_add(1);
        self.requested = Some(request.clone());
        self.queued = Some(request);
        self.failure = None;
        self.wake = wake;
        self.start_queued();
    }

    /// 只在执行槽空闲时提交最新快照，文件替换始终按请求顺序完成。
    fn start_queued(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let Some(request) = self.queued.take() else {
            return;
        };
        let backup_required = self.recovery == RecoveryState::BackupPending;
        let values = request.preferences.values;
        #[cfg(test)]
        let hold = self.hold_next.take();
        let work = move || {
            #[cfg(test)]
            if let Some(hold) = hold {
                hold.recv_timeout(std::time::Duration::from_secs(5))
                    .map_err(|_| WriteFailure {
                        kind: io::ErrorKind::TimedOut,
                        backup_completed: false,
                    })?;
            }
            let backup_completed = if backup_required {
                if let Err(error) = super::settings::backup_original(&request.path) {
                    return Err(WriteFailure {
                        kind: error.kind(),
                        backup_completed: false,
                    });
                }
                true
            } else {
                false
            };
            super::settings::write(&request.path, &request.preferences).map_err(|error| {
                WriteFailure {
                    kind: error.kind(),
                    backup_completed,
                }
            })
        };
        match spawn_detached("preferences-save", self.wake.clone(), work, |_| {
            WriteFailure::WORKER
        }) {
            Ok(receiver) => {
                self.pending = Some(PendingWrite {
                    values: Some(values),
                    revision: self.revision,
                    backup_required,
                    receiver,
                });
            }
            Err(error) => self.failure = Some(error.kind()),
        }
    }

    /// 消费已完成写入；旧版本成功或失败均不覆盖最新请求的状态。
    pub(crate) fn poll(&mut self) -> bool {
        let Some(pending) = &self.pending else {
            return false;
        };
        let Some(result) = poll_detached(&pending.receiver, || WriteFailure::WORKER) else {
            return false;
        };
        if result.is_ok()
            && let Some(values) = pending.values
        {
            self.last_saved = Some(values);
        }
        if pending.backup_required {
            let backup_completed = match &result {
                Ok(()) => true,
                Err(failure) => failure.backup_completed,
            };
            if backup_completed && self.recovery == RecoveryState::BackupPending {
                self.recovery = RecoveryState::BackupComplete;
            }
        }
        if pending.revision == self.revision {
            self.failure = result.err().map(|error| error.kind);
        }
        self.pending = None;
        self.start_queued();
        true
    }

    /// 正常关闭必须等到全部已接受快照完成或明确失败。
    pub(crate) fn is_busy(&self) -> bool {
        self.pending.is_some() || self.queued.is_some()
    }

    pub(crate) fn last_saved_values(&self) -> Option<&PreferenceValues> {
        self.last_saved.as_ref()
    }

    /// 仅暴露最新请求的错误类别，不携带用户路径或设置内容。
    pub(crate) fn failure(&self) -> Option<io::ErrorKind> {
        self.failure
    }

    #[cfg(test)]
    /// 用可控在途任务检验关闭交错，不依赖文件系统恰好足够慢。
    pub(crate) fn hold_write_for_test(&mut self) -> std::sync::mpsc::Sender<()> {
        let (release, wait) = std::sync::mpsc::channel();
        self.pending = Some(PendingWrite {
            values: None,
            revision: self.revision,
            backup_required: false,
            receiver: spawn_detached(
                "held-preferences",
                None,
                move || {
                    wait.recv_timeout(std::time::Duration::from_secs(5))
                        .map_err(|_| WriteFailure {
                            kind: io::ErrorKind::TimedOut,
                            backup_completed: false,
                        })
                },
                |_| WriteFailure::WORKER,
            )
            .unwrap(),
        });
        release
    }

    #[cfg(test)]
    /// 在真正开始下一次写入前设闸，供恢复批准和追加修改按序发生。
    pub(crate) fn hold_next_write_for_test(&mut self) -> std::sync::mpsc::Sender<()> {
        let (release, hold) = std::sync::mpsc::channel();
        self.hold_next = Some(hold);
        release
    }
}

#[cfg(test)]
#[path = "../../tests/unit/preferences/persistence.rs"]
mod tests;
