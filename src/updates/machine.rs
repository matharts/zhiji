//! 更新核心纯状态流转、决策策略与定时唤醒计算。
//!
//! 所有状态迁移均接收显式时间点并返回 `Effect`，不直接启动线程或读取系统时钟，
//! 便于独立推理与确定性单元测试。

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use super::{
    DOWNLOAD_RETRY_INTERVAL, DownloadActivity, DownloadRequest, NOTES_DIALOG_WAIT, Offer, Outcome,
    Prepared, RESTART_REPLY_WAIT, ReadyAction, RestartTiming, RestartWait, RestartWaitOrigin,
    UpdateError, UpdateStatus, Updates, WAIT_REFRESH,
};
use crate::platform::update_restart::InstallMode;

/// 纯状态流转产出的显式副作用指令，由 `Updates` 外壳统一执行。
pub(super) enum Effect {
    None,
    RetirePending,
    SpawnCheck {
        destination: Option<PathBuf>,
    },
    SpawnDownload {
        offer: Box<Offer>,
        restart: bool,
    },
    SpawnInstall {
        prepared: Arc<Prepared>,
        mode: InstallMode,
    },
}

/// 定时轮询结果：标记状态是否变化及需要执行的副作用。
pub(super) struct TimerPoll {
    pub(super) changed: bool,
    pub(super) effect: Effect,
}

impl Updates {
    /// 就绪状态下的复查决策：决定是否沿用已有包、升级后台复查或发起新的清单复查。
    pub(super) fn plan_refresh_ready(
        &mut self,
        action: ReadyAction,
        now: Instant,
    ) -> (bool, Effect) {
        let restarting = matches!(action, ReadyAction::Restart(_) | ReadyAction::WhenIdle);
        let checking_in_background = matches!(
            self.recheck,
            Some(ReadyAction::Background | ReadyAction::NotesShown)
        );
        let ui_deadline = match action {
            ReadyAction::Confirm => Some(now + NOTES_DIALOG_WAIT),
            ReadyAction::Restart(_) => Some(now + RESTART_REPLY_WAIT),
            _ => None,
        };
        if restarting && (self.prepared_for_restart || !self.auto_download) {
            if checking_in_background && self.pending.is_some() {
                // 重启已选定的包时，迟到的时钟检查不能在文档保存期间换掉它。
                self.recheck = None;
                self.recheck_ui_until = None;
                return (false, Effect::RetirePending);
            }
            return (false, Effect::None);
        }
        if checking_in_background && self.pending.is_some() {
            if self.recheck == Some(ReadyAction::NotesShown) && action == ReadyAction::Confirm {
                self.confirm_open = true;
                return (true, Effect::None);
            }
            self.recheck = Some(action);
            self.recheck_ui_until = ui_deadline;
            if action != ReadyAction::Background {
                self.status = UpdateStatus::Checking;
            }
            return (true, Effect::None);
        }
        let Some(prepared) = self.prepared.as_ref() else {
            return (false, Effect::None);
        };
        if (!restarting
            && self
                .checked_at
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(300)))
            || self.pending.is_some()
        {
            return (false, Effect::None);
        }
        let destination = prepared.offer.update.extract_path.clone();
        self.recheck = Some(action);
        self.recheck_ui_until = ui_deadline;
        self.disarm_restart();
        if action != ReadyAction::Background {
            self.status = UpdateStatus::Checking;
        }
        (
            true,
            Effect::SpawnCheck {
                destination: Some(destination),
            },
        )
    }

    pub(super) fn finish_recheck_at(&mut self, action: ReadyAction, now: Instant) {
        self.recheck_ui_until = None;
        let Some(prepared) = &self.prepared else {
            return;
        };
        // 重启自己选择的包在等待文件收尾之后仍然有效，避免反复复查。
        if matches!(action, ReadyAction::Restart(_) | ReadyAction::WhenIdle) {
            self.prepared_for_restart = true;
        }
        self.status = UpdateStatus::Ready(prepared.offer.details());
        match action {
            ReadyAction::Background | ReadyAction::NotesShown => (),
            ReadyAction::Confirm => self.confirm_open = true,
            ReadyAction::Restart(timing) => self.restart_requested = Some(timing),
            ReadyAction::WhenIdle => self.arm_restart_at(RestartWaitOrigin::Background, now),
        }
    }

    pub(super) fn restore_ready_status(&mut self) -> bool {
        let Some(prepared) = &self.prepared else {
            return false;
        };
        self.status = UpdateStatus::Ready(prepared.offer.details());
        true
    }

    pub(super) fn arm_restart_at(&mut self, origin: RestartWaitOrigin, now: Instant) {
        if self.retry_install() {
            self.restore_ready_status();
        }
        self.restart_wait = Some(RestartWait {
            next_review: now + WAIT_REFRESH,
            since: now,
            origin,
        });
    }

    pub(super) fn sync_auto_restart_at(&mut self, now: Instant) {
        if self.requested_wait() {
            return;
        }
        if self.automatic
            && self.auto_restart
            && matches!(&self.status, UpdateStatus::Ready(r) if Some(&r.version) != self.schedule.skipped_restart.as_ref())
        {
            if !self.waiting() {
                self.arm_restart_at(RestartWaitOrigin::Background, now);
            }
        } else {
            self.disarm_restart();
        }
    }

    /// 手动检查独立于自动开关，并合并正在进行中的任务。
    pub(super) fn plan_check(&mut self, managed_by_deb: bool) -> Effect {
        if self.status.busy() || self.status.recovery_path().is_some() {
            return Effect::None;
        }
        self.retry_download_at = None;
        if self.retry_install() {
            self.recheck = Some(ReadyAction::Background);
            return self.plan_check_feed(Some(DownloadRequest::ManualCheck), managed_by_deb);
        }
        if self.restore_ready_status() {
            return Effect::None;
        }
        self.plan_check_feed(Some(DownloadRequest::ManualCheck), managed_by_deb)
    }

    pub(super) fn plan_check_feed(
        &mut self,
        request: Option<DownloadRequest>,
        managed_by_deb: bool,
    ) -> Effect {
        if managed_by_deb {
            self.next_check = None;
            if request.is_some() {
                self.status = UpdateStatus::Failed(UpdateError::Unavailable);
            }
            return Effect::None;
        }
        self.download_request = request;
        self.status = UpdateStatus::Checking;
        Effect::SpawnCheck { destination: None }
    }

    /// 下载与重启共用更新动作入口；安装前仍须退出流程另行批准。
    pub(super) fn plan_advance(&mut self, managed_by_deb: bool) -> Effect {
        if self.status.busy() || self.status.recovery_path().is_some() {
            return Effect::None;
        }
        if self.prepared.is_some() && self.offer.is_none() {
            self.restart_requested = Some(RestartTiming::WhenSafe);
            Effect::None
        } else if self.offer.is_some() {
            self.plan_request_download(DownloadRequest::Download)
        } else {
            self.plan_check(managed_by_deb)
        }
    }

    pub(super) fn plan_request_download(&mut self, request: DownloadRequest) -> Effect {
        if self.status.busy() {
            return Effect::None;
        }
        let Some(offer) = &self.offer else {
            return Effect::None;
        };
        let destination = offer.update.extract_path.clone();
        self.download_request = Some(request);
        self.foreground_download = request != DownloadRequest::Automatic;
        self.failure_detail = None;
        self.retry_download_at = None;
        self.status = UpdateStatus::Checking;
        Effect::SpawnCheck {
            destination: Some(destination),
        }
    }

    pub(super) fn plan_accept_offer(
        &mut self,
        mut offer: Offer,
        request: Option<DownloadRequest>,
        now_secs: u64,
    ) -> Effect {
        // 镜像暂时落后时保留同一发布渠道中此前已验签的较高版本。
        if let Some(known) = self.offer.take()
            && known.newer_than(&offer)
        {
            offer = known;
        }
        self.notes_open = false;
        let foreground = matches!(
            request,
            Some(DownloadRequest::Download | DownloadRequest::DownloadAndRestart)
        ) || self.recheck.is_some();
        let download = foreground
            || if request == Some(DownloadRequest::ManualCheck) {
                self.auto_download
            } else {
                self.background_download_allowed_at(&offer, now_secs)
            };
        self.offer = Some(offer.clone());
        if !download {
            self.status = UpdateStatus::Available(offer.details());
            return Effect::None;
        }
        let restart = request == Some(DownloadRequest::DownloadAndRestart);
        self.foreground_download = foreground;
        self.prepared = None;
        self.prepared_for_restart = false;
        self.failure_detail = None;
        self.retry_download_at = None;
        self.status = UpdateStatus::Downloading {
            release: offer.details(),
            percent: offer.size.map(|_| 0),
            activity: DownloadActivity::default(),
        };
        Effect::SpawnDownload {
            offer: Box::new(offer),
            restart,
        }
    }

    /// 仅检查和下载可以取消，安装开始后等待其明确成功或失败。
    pub(super) fn plan_cancel(&mut self) -> Effect {
        if matches!(
            self.status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            self.recheck = None;
            self.recheck_ui_until = None;
            self.offer = None;
            self.download_request = None;
            if !self.restore_ready_status() {
                self.status = UpdateStatus::Idle;
            }
            Effect::RetirePending
        } else {
            Effect::None
        }
    }

    /// 文档和偏好完成保存后才开始安装；安装任务不能被普通取消丢弃。
    pub(super) fn plan_resume_install(&mut self, mode: InstallMode) -> Effect {
        let Some(prepared) = self.prepared.clone() else {
            self.status = UpdateStatus::Failed(UpdateError::Install);
            return Effect::None;
        };
        // 保存文档时可能已开始后台复查，先清空复查状态并通知外层回收旧槽位。
        self.recheck = None;
        self.recheck_ui_until = None;
        self.disarm_restart();
        self.installing_on_quit = !mode.relaunch();
        self.status = UpdateStatus::Installing;
        Effect::SpawnInstall { prepared, mode }
    }

    /// 后台线程创建失败时的统一回退状态。
    pub(super) fn apply_spawn_failed(&mut self) {
        if self.status == UpdateStatus::Installing {
            self.install_result = Some(false);
        }
        self.status = UpdateStatus::Failed(UpdateError::Worker);
        self.recheck = None;
        self.recheck_ui_until = None;
        self.download_request = None;
    }

    /// 顺序处理各类定时器和自动调度，不含后台线程轮询。
    pub(super) fn poll_timers_at(
        &mut self,
        now: Instant,
        now_secs: u64,
        managed_by_deb: bool,
    ) -> TimerPoll {
        if self.recheck_ui_until.is_some_and(|until| now >= until) {
            self.recheck_ui_until = None;
            // 慢清单继续请求。说明先用已验签的版本；迟到的结果只补内容，不再打开弹窗。
            if self.recheck == Some(ReadyAction::Confirm) && self.restore_ready_status() {
                self.recheck = Some(ReadyAction::NotesShown);
                self.confirm_open = true;
            }
            return TimerPoll {
                changed: true,
                effect: Effect::None,
            };
        }
        if self.poll_restart_clock(now) {
            return TimerPoll {
                changed: true,
                effect: Effect::None,
            };
        }
        if self.hidden_until != 0 && self.hidden_until <= now_secs {
            self.hidden_until = 0;
            self.snooze_feedback = None;
            return TimerPoll {
                changed: true,
                effect: Effect::None,
            };
        }
        if self.snooze_feedback.is_some_and(|at| at <= now) {
            self.snooze_feedback = None;
            return TimerPoll {
                changed: true,
                effect: Effect::None,
            };
        }
        if self.pending.is_none() && self.automatic_retry().is_some_and(|at| at <= now) {
            let effect = self.plan_request_download(DownloadRequest::Automatic);
            return TimerPoll {
                changed: true,
                effect,
            };
        }
        if self.pending.is_none()
            && self
                .next_automatic_check_at(now, now_secs)
                .is_some_and(|time| now >= time)
        {
            let effect = if self.prepared.is_some() {
                let (started, effect) = self.plan_refresh_ready(ReadyAction::Background, now);
                if !started {
                    self.next_check = Some(now + self.schedule.interval());
                }
                effect
            } else {
                self.plan_check_feed(None, managed_by_deb)
            };
            return TimerPoll {
                changed: true,
                effect,
            };
        }
        TimerPoll {
            changed: false,
            effect: Effect::None,
        }
    }

    /// 后台任务超时后的状态迁移（槽位本身由调用方置为回收态）。
    pub(super) fn apply_timeout(&mut self, now: Instant) {
        if let Some(action) = self.recheck.take()
            && matches!(self.status, UpdateStatus::Checking | UpdateStatus::Ready(_))
        {
            self.checked_at = Some(now);
            self.finish_recheck_at(action, now);
            return;
        }
        let checking_download = matches!(
            self.download_request.take(),
            Some(request) if request != DownloadRequest::ManualCheck
        );
        self.status = UpdateStatus::Failed(
            if checking_download || matches!(self.status, UpdateStatus::Downloading { .. }) {
                self.retry_download_at = Some(now + DOWNLOAD_RETRY_INTERVAL);
                self.failure_detail = Some(
                    if checking_download {
                        "检查下载版本超时"
                    } else {
                        "下载超时"
                    }
                    .into(),
                );
                UpdateError::Download
            } else {
                UpdateError::Network
            },
        );
    }

    /// 归并后台工作结果并决定是否需要继续触发下载副作用。
    pub(super) fn apply_work_result(
        &mut self,
        result: Result<Outcome, UpdateError>,
        now: Instant,
        now_secs: u64,
    ) -> Effect {
        let urgent = match &result {
            Ok(Outcome::Checked(Some(offer))) => offer.latest_urgent,
            Ok(Outcome::ManualDownload { latest_urgent, .. }) => *latest_urgent,
            _ => None,
        };
        self.known_urgent = self.known_urgent.max(urgent);
        self.recheck_ui_until = None;
        let installing = self.status == UpdateStatus::Installing;
        let request = self.download_request.take();
        if matches!(self.status, UpdateStatus::Checking | UpdateStatus::Ready(_))
            && let Some(action) = self.recheck.take()
        {
            self.checked_at = Some(now);
            let mut replace = false;
            if let Ok(Outcome::Checked(Some(offer))) = &result
                && let Some(staged) = &mut self.prepared
            {
                if staged.offer.update.version == offer.update.version {
                    // 只补同一已验签版本的缺失说明，替换时仍使用原下载包的元数据。
                    if staged.offer.notes().is_none()
                        && offer.notes().is_some()
                        && let Some(staged) = Arc::get_mut(staged)
                    {
                        staged.offer.update.body.clone_from(&offer.update.body);
                    }
                } else if offer.newer_than(&staged.offer) {
                    replace = match action {
                        ReadyAction::Confirm | ReadyAction::NotesShown => false,
                        ReadyAction::Background => {
                            !self.waiting() && self.background_download_allowed_at(offer, now_secs)
                        }
                        ReadyAction::Restart(_) | ReadyAction::WhenIdle => self.auto_download,
                    };
                }
            }
            if !replace {
                // 已用本地说明打开的确认框维持当时的内容，避免阅读中途跳动。
                if action != ReadyAction::NotesShown || !self.confirm_open {
                    self.finish_recheck_at(action, now);
                }
                return Effect::None;
            }
            self.recheck = (action != ReadyAction::Background).then_some(action);
        }
        match result {
            Ok(Outcome::ManualDownload {
                download_url,
                reason,
                release,
                latest_urgent,
            }) => {
                self.checked_at = Some(now);
                self.offer = None;
                self.status = UpdateStatus::ManualDownload {
                    download_url,
                    reason,
                    release,
                    latest_urgent,
                };
                Effect::None
            }
            Ok(Outcome::Checked(Some(offer))) => {
                self.checked_at = Some(now);
                self.plan_accept_offer(offer, request, now_secs)
            }
            Ok(Outcome::Checked(None)) => {
                if let Some(known) = self.offer.take() {
                    self.plan_accept_offer(known, request, now_secs)
                } else {
                    self.status = UpdateStatus::Current;
                    Effect::None
                }
            }
            Ok(Outcome::Unpublished) => {
                self.offer = None;
                self.status = UpdateStatus::Unpublished;
                Effect::None
            }
            Ok(Outcome::Downloaded { prepared, restart }) => {
                self.offer = None;
                self.record_download_at(now_secs);
                self.prepared_for_restart = restart;
                self.notes_open = false;
                self.status = UpdateStatus::Ready(prepared.offer.details());
                self.prepared = Some(Arc::new(prepared));
                if let Some(action) = self.recheck.take() {
                    self.disarm_restart();
                    self.finish_recheck_at(action, now);
                } else if restart {
                    self.arm_restart_at(RestartWaitOrigin::DownloadClick, now);
                } else {
                    self.sync_auto_restart_at(now);
                }
                Effect::None
            }
            Ok(Outcome::Installed) => {
                self.install_result = Some(true);
                Effect::None
            }
            Err(UpdateError::Cancelled) if installing && self.prepared.is_some() => {
                // 用户撤销系统授权时保留已验签的包，允许在同一会话再次手动重启。
                self.finish_recheck_at(ReadyAction::Background, now);
                self.skip_ready_restart();
                self.install_result = Some(false);
                Effect::None
            }
            Err(error) => {
                let error = if request.is_some_and(|r| r != DownloadRequest::ManualCheck)
                    && error == UpdateError::Network
                {
                    self.failure_detail = Some("无法连接更新服务器".into());
                    UpdateError::Download
                } else {
                    error
                };
                self.recheck = None;
                let rejected_package = matches!(self.status, UpdateStatus::Downloading { .. })
                    && matches!(
                        error,
                        UpdateError::Signature | UpdateError::InvalidRelease | UpdateError::Install
                    );
                if rejected_package {
                    // 不把之前一次断线的旧原因当成这次校验失败原因。
                    self.failure_detail = Some(
                        match error {
                            UpdateError::Signature => "更新签名校验失败，已拒绝安装",
                            UpdateError::InvalidRelease => "更新包解压或内容校验失败",
                            _ => "无法准备已下载的更新包",
                        }
                        .into(),
                    );
                }
                if error == UpdateError::Download || rejected_package {
                    self.retry_download_at = Some(now + DOWNLOAD_RETRY_INTERVAL);
                }
                self.status =
                    UpdateStatus::Failed(if rejected_package && error == UpdateError::Signature {
                        UpdateError::PackageSignature
                    } else {
                        error
                    });
                if !rejected_package
                    && !matches!(self.status, UpdateStatus::Failed(UpdateError::Download))
                {
                    self.offer = None;
                }
                if installing {
                    self.install_result = Some(false);
                }
                Effect::None
            }
        }
    }

    pub(super) fn automatic_retry(&self) -> Option<Instant> {
        (self.automatic && self.auto_download && self.offer.is_some() && self.retry_download())
            .then_some(self.retry_download_at)
            .flatten()
    }

    /// 人工恢复前保留失败提示，避免后续检查覆盖备份位置。
    pub(super) fn next_automatic_check_at(&self, now: Instant, now_secs: u64) -> Option<Instant> {
        let can_check = self.prepared.is_none()
            || (matches!(self.status, UpdateStatus::Ready(_))
                && !self.waiting()
                && !self.confirm_open);
        if self.automatic
            && can_check
            && self.automatic_retry().is_none()
            && self.status.recovery_path().is_none()
        {
            let fetch = self
                .offer
                .as_ref()
                .filter(|_| matches!(self.status, UpdateStatus::Available(_)) && self.auto_download)
                .map(|offer| {
                    now + self
                        .schedule
                        .download_delay(now_secs, offer.latest_urgent.is_some())
                });
            self.next_check
                .map(|due| fetch.map_or(due, |at| at.min(due)))
        } else {
            None
        }
    }

    /// 计算下一次需要唤醒事件循环的等待时长。
    pub(super) fn next_wake_at(&self, now: Instant, now_secs: u64) -> Option<Duration> {
        if self.pending.as_ref().is_some_and(|task| {
            task.completion_woke
                .load(std::sync::atomic::Ordering::Acquire)
        }) {
            return Some(Duration::from_millis(1));
        }
        if let Some(wait) = &self.restart_wait {
            Some(wait.next_review.saturating_duration_since(now))
        } else if let Some(pending) = &self.pending {
            Some(pending.next_wake(
                now,
                matches!(self.status, UpdateStatus::Downloading { .. }),
                self.recheck_ui_until,
            ))
        } else {
            let snooze = (self.hidden_until != 0)
                .then(|| Duration::from_secs(self.hidden_until.saturating_sub(now_secs)));
            [
                self.next_automatic_check_at(now, now_secs),
                self.schedule.restart_recheck,
                self.snooze_feedback,
                self.automatic_retry(),
            ]
            .into_iter()
            .flatten()
            .map(|at| at.saturating_duration_since(now))
            .chain(snooze)
            .min()
        }
    }
}
