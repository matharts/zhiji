//! 三端共用的更新生命周期；网络与验签在后台执行，安装须先完成文档退出保护。
//!
//! 本文件作为薄的组合与副作用执行层，核心纯状态流转见 `machine`，
//! 后台单槽执行见 `worker`，只读界面查询见 `query`。

use cargo_packager_updater::Update;
use rune::Waker;
#[cfg(test)]
use std::path::Path;
#[cfg(all(test, unix))]
use std::path::PathBuf;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use crate::platform::update_install::ManualReason;
#[cfg(test)]
use crate::task::Cancellation;

mod machine;
pub(crate) mod notes;
mod notice;
mod progress;
mod query;
mod schedule;
mod status;
mod transport;
mod worker;

use machine::Effect;
#[cfg(test)]
use progress::DownloadSample;
use progress::ProgressSlot;
pub(crate) use status::{DownloadActivity, ReleaseDetails, UpdateError, UpdateStatus};
#[cfg(test)]
use worker::PendingPhase;
use worker::{Pending, Work, WorkerPoll};

const PROGRESS_REFRESH: Duration = Duration::from_millis(700);
const RESTART_REPLY_WAIT: Duration = Duration::from_secs(10);
const NOTES_DIALOG_WAIT: Duration = Duration::from_secs(15);
const WAIT_REFRESH: Duration = Duration::from_millis(1500);
const DOWNLOAD_RETRY_INTERVAL: Duration = Duration::from_secs(30 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

enum Outcome {
    Checked(Option<Offer>),
    ManualDownload {
        download_url: Option<String>,
        reason: ManualReason,
        release: ReleaseDetails,
        latest_urgent: Option<[u64; 3]>,
    },
    Downloaded {
        prepared: Prepared,
        restart: bool,
    },
    Installed,
    Unpublished,
}

#[derive(Clone)]
struct Offer {
    latest_urgent: Option<[u64; 3]>,
    update: Update,
    size: Option<u64>,
}

impl Offer {
    fn newer_than(&self, previous: &Self) -> bool {
        semver::Version::parse(&self.update.version).ok()
            > semver::Version::parse(&previous.update.version).ok()
    }

    fn notes(&self) -> Option<&str> {
        self.update
            .body
            .as_deref()
            .map(str::trim)
            .filter(|notes| !notes.is_empty())
    }

    /// 从已验签的更新提取下载和重启阶段共用的说明。
    fn details(&self) -> ReleaseDetails {
        ReleaseDetails {
            version: self.update.version.clone(),
            notes: self.notes().map(str::to_owned),
        }
    }
}

struct Prepared {
    offer: Offer,
    payload: PreparedPayload,
}

enum PreparedPayload {
    #[cfg(not(target_os = "macos"))]
    Bytes(Vec<u8>),
    #[cfg(target_os = "macos")]
    Bundle(crate::platform::update_install::StagedMac),
}

impl Prepared {
    fn install(
        &self,
        mode: crate::platform::update_restart::InstallMode,
    ) -> Result<crate::platform::update_install::Installed, UpdateError> {
        match &self.payload {
            #[cfg(not(target_os = "macos"))]
            PreparedPayload::Bytes(bytes) => crate::platform::update_install::install(
                self.offer.update.clone(),
                bytes.clone(),
                mode,
            ),
            #[cfg(target_os = "macos")]
            PreparedPayload::Bundle(directory) => {
                crate::platform::update_install::install_staged_mac(
                    directory,
                    &self.offer.update.extract_path,
                    &self.offer.update.current_version,
                    mode,
                )
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestartTiming {
    WhenSafe,
    Now,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadyAction {
    Background,
    Confirm,
    NotesShown,
    Restart(RestartTiming),
    WhenIdle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DownloadRequest {
    ManualCheck,
    Automatic,
    Download,
    DownloadAndRestart,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestartWaitOrigin {
    Background,
    DownloadClick,
    InstallResponse,
}

#[derive(Clone, Copy)]
struct RestartWait {
    next_review: Instant,
    since: Instant,
    origin: RestartWaitOrigin,
}

pub(crate) struct Updates {
    feed: transport::ReleaseFeed,
    status: UpdateStatus,
    automatic: bool,
    pub(crate) auto_download: bool,
    pub(crate) schedule: schedule::Schedule,
    pub(crate) show_badge: bool,
    pub(crate) auto_restart: bool,
    pub(crate) show_changes: bool,
    pub(crate) installed_notes: Option<ReleaseDetails>,
    pub(crate) reopened_notes: bool,
    pub(crate) last_install: Option<ReleaseDetails>,
    notes_profile: Option<std::path::PathBuf>,
    quiet_notes_day: String,
    // 第一次可见且无其他弹窗时读取，实际绘制说明后才清除磁盘记录；
    // Rune 的 `on_frame_drawn` 仅提供只读 `&Runtime<AppState>`，故保留 `Cell` 以维持“绘制完成再归档”的语义。
    pending_notes_dir: Option<std::path::PathBuf>,
    drawn_notes_dir: std::cell::Cell<Option<std::path::PathBuf>>,
    pub(crate) hidden_version: [u64; 3],
    pub(crate) known_urgent: Option<[u64; 3]>,
    pub(crate) hidden_until: u64,
    pub(crate) foreground_download: bool,
    pub(crate) confirm_open: bool,
    pub(crate) settings_open: bool,
    pub(crate) full_screen: bool,
    pub(crate) installing_on_quit: bool,
    last_input: Option<Instant>,
    using_until: Option<Instant>,
    restart_wait: Option<RestartWait>,
    wake: Option<Waker>,
    pending: Option<Pending>,
    offer: Option<Offer>,
    prepared: Option<Arc<Prepared>>,
    checked_at: Option<Instant>,
    recheck: Option<ReadyAction>,
    recheck_ui_until: Option<Instant>,
    download_request: Option<DownloadRequest>,
    prepared_for_restart: bool,
    snooze_feedback: Option<Instant>,

    pub(crate) failure_detail: Option<String>,
    retry_download_at: Option<Instant>,
    next_check: Option<Instant>,
    restart_requested: Option<RestartTiming>,
    install_result: Option<bool>,
    notes_open: bool,
}

impl Default for Updates {
    /// 默认开启自动检查，但未连接真实桌面时不启动任何任务。
    fn default() -> Self {
        Self {
            feed: transport::ReleaseFeed::default(),
            status: UpdateStatus::Idle,
            automatic: true,
            auto_download: true,
            schedule: schedule::Schedule::default(),
            show_badge: true,
            auto_restart: false,
            show_changes: true,
            installed_notes: None,
            reopened_notes: false,
            last_install: None,
            notes_profile: None,
            quiet_notes_day: String::new(),
            pending_notes_dir: None,
            drawn_notes_dir: Default::default(),
            hidden_version: [0; 3],
            known_urgent: None,
            hidden_until: 0,
            foreground_download: false,
            confirm_open: false,
            settings_open: false,
            full_screen: false,
            installing_on_quit: false,
            last_input: None,
            using_until: None,
            restart_wait: None,
            wake: None,
            pending: None,
            offer: None,
            prepared: None,
            checked_at: None,
            recheck: None,
            recheck_ui_until: None,
            download_request: None,
            prepared_for_restart: false,
            snooze_feedback: None,

            failure_detail: None,
            retry_download_at: None,
            next_check: None,
            restart_requested: None,
            install_result: None,
            notes_open: false,
        }
    }
}

fn managed_by_deb() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::platform::update_install::managed_by_deb()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

impl Updates {
    #[cfg(any(test, feature = "visual-test"))]
    /// 固定界面状态不接触更新源或安装目录。
    pub(crate) fn with_status(status: UpdateStatus) -> Self {
        let notes_open = status
            .release()
            .and_then(|release| release.notes.as_deref())
            .is_some();
        Self {
            status,
            notes_open,
            foreground_download: true,
            ..Self::default()
        }
    }

    #[cfg(feature = "visual-test")]
    pub(crate) fn preview_download_check() -> Self {
        Self {
            download_request: Some(DownloadRequest::DownloadAndRestart),
            ..Self::with_status(UpdateStatus::Checking)
        }
    }

    /// 桌面启动后延迟检查，安装位置只决定新版本的获取方式。
    pub(crate) fn start(&mut self, wake: Waker) {
        self.wake = Some(wake);
        self.pending_notes_dir = crate::preferences::settings::config_dir();
        self.next_check = Some(Instant::now() + Duration::from_secs(5));
    }

    pub(crate) fn observe_input(&mut self, last: Option<Instant>, dialog_open: bool) {
        if let Some(at) = last
            && Some(at) != self.last_input
        {
            self.last_input = Some(at);
            self.using_until =
                Some(at + Duration::from_secs(if dialog_open { 15 * 60 } else { 2 * 60 }));
        }
    }

    pub(crate) fn refresh_ready(&mut self, action: ReadyAction) -> bool {
        let (started, effect) = self.plan_refresh_ready(action, Instant::now());
        self.apply_effect(effect);
        started
    }

    #[cfg(test)]
    fn finish_recheck(&mut self, action: ReadyAction) {
        self.finish_recheck_at(action, Instant::now());
    }

    fn retire_pending(&mut self) {
        if let Some(pending) = &mut self.pending {
            pending.retire();
        }
        self.recheck = None;
        self.recheck_ui_until = None;
    }

    pub(crate) fn close_confirm(&mut self) {
        self.confirm_open = false;
        if matches!(self.status, UpdateStatus::Ready(_)) {
            self.restore_ready_status();
        }
    }

    pub(crate) fn now_seconds() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }

    pub(crate) fn arm_restart(&mut self, origin: RestartWaitOrigin) {
        self.arm_restart_at(origin, Instant::now());
    }

    pub(crate) fn disarm_restart(&mut self) {
        self.restart_wait = None;
    }

    /// 窗口动画或输入唤醒时也遵循等待轮询节奏；用户点击另行立即处理。
    pub(crate) fn review_restart_wait(&mut self, now: Instant) -> bool {
        let Some(wait) = &mut self.restart_wait else {
            return false;
        };
        if now < wait.next_review {
            return false;
        }
        wait.next_review = now + WAIT_REFRESH;
        true
    }

    /// 切换检查策略不会自动重启，也不会中断用户已确认的安装。
    pub(crate) fn set_automatic(&mut self, enabled: bool) {
        self.automatic = enabled;
        self.sync_auto_restart();
        if enabled && self.wake.is_some() && self.next_check.is_none() {
            self.next_check = Some(Instant::now() + Duration::from_secs(5));
        }
    }

    pub(crate) fn set_auto_restart(&mut self, enabled: bool) {
        self.auto_restart = enabled;
        self.sync_auto_restart();
    }

    fn sync_auto_restart(&mut self) {
        self.sync_auto_restart_at(Instant::now());
    }

    /// 手动检查独立于自动开关，并合并正在进行中的任务。
    pub(crate) fn check(&mut self) {
        let effect = self.plan_check(managed_by_deb());
        self.apply_effect(effect);
    }

    /// 下载与重启共用更新动作入口；安装前仍须退出流程另行批准。
    pub(crate) fn advance(&mut self) {
        let effect = self.plan_advance(managed_by_deb());
        self.apply_effect(effect);
    }

    /// 点击的是最新可用的版本。复查完成后才让签名清单决定下载目标。
    pub(crate) fn download(&mut self, restart: bool) {
        let request = if restart {
            DownloadRequest::DownloadAndRestart
        } else {
            DownloadRequest::Download
        };
        let effect = self.plan_request_download(request);
        self.apply_effect(effect);
    }

    #[cfg(test)]
    fn accept_offer(&mut self, offer: Offer, request: Option<DownloadRequest>) {
        let effect = self.plan_accept_offer(offer, request, Self::now_seconds());
        self.apply_effect(effect);
    }

    /// 仅检查和下载可以取消，安装开始后等待其明确成功或失败。
    pub(crate) fn cancel(&mut self) {
        let effect = self.plan_cancel();
        self.apply_effect(effect);
    }

    /// 统一执行纯状态流转产出的副作用指令。
    fn apply_effect(&mut self, effect: Effect) {
        match effect {
            Effect::None => {}
            Effect::RetirePending => self.retire_pending(),
            Effect::SpawnCheck { destination } => {
                self.note_check_started();
                let feed = self.feed.clone();
                self.spawn_boxed(Some(CHECK_TIMEOUT), worker::check_job(feed, destination));
            }
            Effect::SpawnDownload { offer, restart } => {
                let feed = self.feed.clone();
                self.spawn_boxed(None, worker::download_job(feed, *offer, restart));
            }
            Effect::SpawnInstall { prepared, mode } => {
                // 保存文档时可能已开始后台复查，先回收它，再把安装放进同一个执行槽。
                self.retire_pending();
                self.spawn_boxed(None, worker::install_job(prepared, mode));
            }
        }
    }

    /// 更新共用一个执行槽，取消或超时后的重试等到旧线程退出才开始计时。
    #[cfg(test)]
    fn spawn(
        &mut self,
        timeout: Option<Duration>,
        job: impl FnOnce(Cancellation, ProgressSlot) -> Result<Outcome, UpdateError> + Send + 'static,
    ) {
        self.spawn_boxed(timeout, Box::new(job));
    }

    fn spawn_boxed(&mut self, timeout: Option<Duration>, job: Box<Work>) {
        if let Some(pending) = &mut self.pending {
            pending.queue_retry(timeout, job);
            return;
        }
        let Some(wake) = self.wake.clone() else {
            self.status = UpdateStatus::Failed(UpdateError::Unavailable);
            return;
        };
        match Pending::spawn(timeout, self.package_size().map(|_| 0), wake, job) {
            Ok(pending) => self.pending = Some(pending),
            Err(()) => self.apply_spawn_failed(),
        }
    }

    /// 顺序处理任务结果和自动调度，安装完成由关闭协调器负责退出。
    pub(crate) fn poll(&mut self) -> bool {
        self.poll_at(Instant::now())
    }

    fn poll_at(&mut self, now: Instant) -> bool {
        let now_secs = Self::now_seconds();
        let timer = self.poll_timers_at(now, now_secs, managed_by_deb());
        if timer.changed {
            self.apply_effect(timer.effect);
            return true;
        }
        let downloading = matches!(self.status, UpdateStatus::Downloading { .. });
        match worker::poll_pending(&mut self.pending, now, downloading) {
            WorkerPoll::Idle | WorkerPoll::Retired => false,
            WorkerPoll::SpawnRetry(retry) => {
                self.spawn_boxed(retry.timeout, retry.work);
                true
            }
            WorkerPoll::Progress {
                percent: next_percent,
                activity: next_activity,
            } => {
                if let UpdateStatus::Downloading {
                    percent, activity, ..
                } = &mut self.status
                {
                    let changed = next_percent != *percent || next_activity != *activity;
                    *percent = next_percent;
                    *activity = next_activity;
                    changed
                } else {
                    false
                }
            }
            WorkerPoll::TimedOut => {
                self.apply_timeout(now);
                true
            }
            WorkerPoll::Finished {
                result,
                failure_detail,
            } => {
                self.failure_detail = failure_detail;
                let effect = self.apply_work_result(*result, now, now_secs);
                self.apply_effect(effect);
                true
            }
        }
    }

    #[cfg(test)]
    fn finish_work(&mut self, result: Result<Outcome, UpdateError>) {
        let effect = self.apply_work_result(result, Instant::now(), Self::now_seconds());
        self.apply_effect(effect);
    }

    /// 持有线程时定时跟进进度、截止时间和回收：完成唤醒可能早于线程退出。
    pub(crate) fn next_wake(&self) -> Option<Duration> {
        self.next_wake_at(Instant::now(), Self::now_seconds())
    }

    #[cfg(test)]
    fn next_automatic_check(&self) -> Option<Instant> {
        self.next_automatic_check_at(Instant::now(), Self::now_seconds())
    }

    /// 重启意图只消费一次，用户取消后不会污染普通退出。
    pub(crate) fn take_restart_request(&mut self) -> Option<RestartTiming> {
        self.restart_requested.take()
    }

    /// 文档和偏好完成保存后才开始安装；安装任务不能被普通取消丢弃。
    pub(crate) fn resume_install(
        &mut self,
        mode: crate::platform::update_restart::InstallMode,
    ) -> bool {
        let effect = self.plan_resume_install(mode);
        self.apply_effect(effect);
        self.pending.is_some()
    }

    /// 只有安装明确完成后，关闭协调器才能退出旧进程。
    pub(crate) fn take_install_result(&mut self) -> Option<bool> {
        self.install_result.take()
    }

    /// 保存失败保留已验证的下载包，允许用户修复后再次重启。
    pub(crate) fn save_failed(&mut self) {
        self.status = UpdateStatus::Failed(UpdateError::Save);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/updates.rs"]
mod tests;
