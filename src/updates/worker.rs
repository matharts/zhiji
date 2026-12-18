//! 更新后台单槽执行器、超时/取消回收与后台任务构造。

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use rune::Waker;

use super::{
    Offer, Outcome, PROGRESS_REFRESH, Prepared, ProgressSlot, UpdateError, notes, transport,
};
use crate::platform::update_restart::InstallMode;
use crate::task::{Cancellation, JoinTask};

pub(super) type Work =
    dyn FnOnce(Cancellation, ProgressSlot) -> Result<Outcome, UpdateError> + Send;

pub(super) struct Retry {
    pub(super) timeout: Option<Duration>,
    pub(super) work: Box<Work>,
}

pub(super) enum PendingPhase {
    Running {
        progress: ProgressSlot,
        next_progress: Instant,
        deadline: Option<Instant>,
    },
    // 同步网络调用可能尚未返回。只保留最近一次重试，旧结果和进度已失效。
    Retiring(Option<Retry>),
}

pub(super) struct Pending {
    pub(super) completion_woke: Arc<AtomicBool>,
    pub(super) task: JoinTask<Result<Outcome, UpdateError>>,
    pub(super) phase: PendingPhase,
}

pub(super) enum WorkerPoll {
    Idle,
    Retired,
    SpawnRetry(Retry),
    Progress {
        percent: Option<u8>,
        activity: super::DownloadActivity,
    },
    TimedOut,
    Finished {
        result: Box<Result<Outcome, UpdateError>>,
        failure_detail: Option<String>,
    },
}

impl Pending {
    pub(super) fn spawn(
        timeout: Option<Duration>,
        initial_percent: Option<u8>,
        wake: Waker,
        job: Box<Work>,
    ) -> Result<Self, ()> {
        let progress = ProgressSlot::new(initial_percent);
        let worker_progress = progress.clone();
        // 完成通知可能比线程实际退出早一帧，此时单独安排回收，不等下一次进度刷新。
        let completion_woke = Arc::new(AtomicBool::new(false));
        let notified = completion_woke.clone();
        let wake_on_completion: Waker = Arc::new(move || {
            notified.store(true, Ordering::Release);
            wake();
        });
        let task = JoinTask::spawn("zhiji-updater", Some(wake_on_completion), move |cancel| {
            job(cancel, worker_progress)
        })
        .map_err(|_| ())?;
        let now = Instant::now();
        Ok(Self {
            completion_woke,
            task,
            phase: PendingPhase::Running {
                next_progress: now + PROGRESS_REFRESH,
                progress,
                deadline: timeout.map(|duration| now + duration),
            },
        })
    }

    /// 通知工作取消，保留执行槽直到线程退出；已排队的重试也可以取消。
    pub(super) fn retire(&mut self) {
        self.task.cancel();
        self.phase = PendingPhase::Retiring(None);
    }

    /// 旧线程尚未退出时仅保留最新一次重试，等待回收完成后再开始计时。
    pub(super) fn queue_retry(&mut self, timeout: Option<Duration>, work: Box<Work>) {
        if let PendingPhase::Retiring(retry) = &mut self.phase {
            *retry = Some(Retry { timeout, work });
        }
    }

    /// 计算后台槽位下一次需要唤醒轮询的间隔。
    pub(super) fn next_wake(
        &self,
        now: Instant,
        downloading: bool,
        recheck_ui_until: Option<Instant>,
    ) -> Duration {
        if self.completion_woke.load(Ordering::Acquire) {
            return Duration::from_millis(1);
        }
        match &self.phase {
            PendingPhase::Running { next_progress, .. } if downloading => {
                next_progress.saturating_duration_since(now)
            }
            _ => recheck_ui_until.map_or(PROGRESS_REFRESH, |until| {
                until.saturating_duration_since(now).min(PROGRESS_REFRESH)
            }),
        }
    }
}

/// 轮询单槽后台任务，并在线程已回收或完成时同步清理槽位。
pub(super) fn poll_pending(
    slot: &mut Option<Pending>,
    now: Instant,
    downloading: bool,
) -> WorkerPoll {
    let Some(pending) = slot.as_mut() else {
        return WorkerPoll::Idle;
    };
    match &mut pending.phase {
        PendingPhase::Retiring(retry) => {
            if pending.task.try_join().is_none() {
                return WorkerPoll::Idle;
            }
            let queued = retry.take();
            *slot = None;
            match queued {
                Some(retry) => WorkerPoll::SpawnRetry(retry),
                None => WorkerPoll::Retired,
            }
        }
        PendingPhase::Running {
            progress,
            deadline,
            next_progress,
        } => {
            if let Some(result) = pending.task.try_join() {
                let failure_detail = progress.failure_detail();
                *slot = None;
                WorkerPoll::Finished {
                    result: Box::new(result.unwrap_or(Err(UpdateError::Worker))),
                    failure_detail,
                }
            } else if deadline.is_some_and(|time| now >= time) {
                // 超时后转为回收态，保持槽位占用直到旧线程退出。
                pending.retire();
                WorkerPoll::TimedOut
            } else if downloading {
                if now < *next_progress {
                    return WorkerPoll::Idle;
                }
                *next_progress = now + PROGRESS_REFRESH;
                let (percent, activity) = progress.snapshot_at(now);
                WorkerPoll::Progress { percent, activity }
            } else {
                WorkerPoll::Idle
            }
        }
    }
}

pub(super) fn check_job(feed: transport::ReleaseFeed, destination: Option<PathBuf>) -> Box<Work> {
    Box::new(move |cancel, _| {
        let resolved = destination
            .map(Ok)
            .unwrap_or_else(crate::platform::update_install::destination);
        transport::check(&feed, resolved.as_deref(), &cancel)
    })
}

pub(super) fn download_job(feed: transport::ReleaseFeed, offer: Offer, restart: bool) -> Box<Work> {
    // 慢连接只要持续收到字节就继续，由传输层处理单次停滞与有限次重试。
    Box::new(move |cancel, progress| {
        let payload = transport::download(&feed, &offer, &cancel, &progress)?;
        Ok(Outcome::Downloaded {
            prepared: Prepared { offer, payload },
            restart,
        })
    })
}

pub(super) fn install_job(prepared: Arc<Prepared>, mode: InstallMode) -> Box<Work> {
    Box::new(move |_, _| {
        let installed = prepared.install(mode)?;
        // 另一进程替换的版本可能不同，不能写入本次暂存包的说明。
        if installed == crate::platform::update_install::Installed::Staged
            && let Some(dir) = crate::preferences::settings::config_dir()
            && let Err(error) = notes::remember_install(&dir, &prepared.offer.details(), mode)
        {
            crate::diagnostics::write_default(
                crate::diagnostics::DiagnosticEvent::UpdateNotesFailed {
                    operation: crate::diagnostics::UpdateNotesOperation::RememberInstall,
                    kind: error.kind(),
                },
            );
        }
        Ok(Outcome::Installed)
    })
}
