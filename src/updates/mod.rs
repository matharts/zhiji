//! 三端共用的更新生命周期；网络与验签在后台执行，安装须先完成文档退出保护。

use cargo_packager_updater::Update;
use rune::Waker;
#[cfg(unix)]
use std::path::PathBuf;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use crate::task::{Cancellation, JoinTask};

pub(crate) mod notes;
mod transport;

const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
// 为镜像和 GitHub 各保留完整下载时段，避免首次连接失败后仓促取消备用源。
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(500);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReleaseDetails {
    pub(crate) version: String,
    pub(crate) notes: Option<String>,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    Current,
    Unpublished,
    Available(ReleaseDetails),
    Downloading {
        release: ReleaseDetails,
        percent: u8,
    },
    Ready(ReleaseDetails),
    Installing,
    Failed(UpdateError),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum UpdateError {
    Unavailable,
    Network,
    Signature,
    InvalidRelease,
    Download,
    Install,
    #[cfg(unix)]
    InstallBeforeReplace,
    #[cfg(unix)]
    InstallRolledBack,
    #[cfg(unix)]
    InstallRecoveryFailed(PathBuf),
    Save,
    Worker,
    Cancelled,
}

impl UpdateStatus {
    /// 弹窗页头显示当前步骤，待更新版本单独放在标题中。
    pub(crate) fn message(&self) -> Option<String> {
        match self {
            Self::Idle => None,
            Self::Checking => Some("正在检查更新…".into()),
            Self::Current => Some("当前已是最新版本".into()),
            Self::Unpublished => Some("暂无公开更新".into()),
            Self::Available(_) => Some(format!("当前版本 {}", env!("CARGO_PKG_VERSION"))),
            Self::Downloading { percent, .. } => Some(format!("正在下载 · {percent}%")),
            Self::Ready(_) => Some(format!("已下载 · 当前版本 {}", env!("CARGO_PKG_VERSION"))),
            Self::Installing => Some("正在安装更新…".into()),
            Self::Failed(error) => Some(
                match error {
                    UpdateError::Unavailable if cfg!(target_os = "linux") => {
                        "请使用 AppImage 或通过系统包管理器更新"
                    }
                    UpdateError::Unavailable if cfg!(target_os = "windows") => {
                        "请使用安装版检查更新"
                    }
                    UpdateError::Unavailable => "请使用完整应用包检查更新",
                    UpdateError::Network => "检查失败，请检查网络后重试",
                    UpdateError::Signature => "更新签名校验失败，已拒绝安装",
                    UpdateError::InvalidRelease => "更新信息不完整，请稍后重试",
                    UpdateError::Download => "下载失败，请重新检查更新",
                    UpdateError::Install => "更新安装失败，请检查安装目录权限后重试",
                    #[cfg(unix)]
                    UpdateError::InstallBeforeReplace => {
                        "更新安装失败，未替换应用。请检查安装目录权限后重试"
                    }
                    #[cfg(unix)]
                    UpdateError::InstallRolledBack => "更新后无法启动，已恢复旧版",
                    #[cfg(unix)]
                    UpdateError::InstallRecoveryFailed(_) => {
                        "更新失败，未能恢复旧版。请退出知几，再用备份恢复应用"
                    }
                    UpdateError::Save => "设置保存失败，已取消重启",
                    UpdateError::Worker => "更新未完成，请重试",
                    UpdateError::Cancelled => "下载已取消",
                }
                .into(),
            ),
        }
    }

    /// 返回需要人工恢复时保留的旧应用位置。
    pub(crate) fn recovery_path(&self) -> Option<&Path> {
        #[cfg(unix)]
        if let Self::Failed(UpdateError::InstallRecoveryFailed(path)) = self {
            return Some(path);
        }
        None
    }

    /// 下载、等待安装期间共用检查时取得的版本与说明。
    pub(crate) fn release(&self) -> Option<&ReleaseDetails> {
        match self {
            Self::Available(release) | Self::Downloading { release, .. } | Self::Ready(release) => {
                Some(release)
            }
            _ => None,
        }
    }

    /// 检查、下载和安装过程中禁止再次发起同类操作。
    pub(crate) fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading { .. } | Self::Installing
        )
    }
}

enum Outcome {
    Checked(Option<Offer>),
    Downloaded(Prepared),
    Installed,
    Unpublished,
}

struct Offer {
    update: Update,
    size: u64,
}

impl Offer {
    /// 从已验签的更新提取下载和重启阶段共用的说明。
    fn details(&self) -> ReleaseDetails {
        ReleaseDetails {
            version: self.update.version.clone(),
            notes: self
                .update
                .body
                .as_deref()
                .map(str::trim)
                .filter(|notes| !notes.is_empty())
                .map(str::to_owned),
        }
    }
}

struct Prepared {
    offer: Offer,
    bytes: Vec<u8>,
}

type Work = dyn FnOnce(Cancellation, Arc<AtomicU64>, Waker) -> Result<Outcome, UpdateError> + Send;

struct Retry {
    timeout: Option<Duration>,
    work: Box<Work>,
}

enum PendingPhase {
    Running {
        progress: Arc<AtomicU64>,
        deadline: Option<Instant>,
    },
    // 同步网络调用可能尚未返回。只保留最近一次重试，旧结果和进度已失效。
    Retiring(Option<Retry>),
}

struct Pending {
    task: JoinTask<Result<Outcome, UpdateError>>,
    phase: PendingPhase,
}

impl Pending {
    /// 通知工作取消，保留执行槽直到线程退出；已排队的重试也可以取消。
    fn retire(&mut self) {
        self.task.cancel();
        self.phase = PendingPhase::Retiring(None);
    }
}

pub(crate) struct Updates {
    status: UpdateStatus,
    automatic: bool,
    wake: Option<Waker>,
    pending: Option<Pending>,
    offer: Option<Offer>,
    prepared: Option<Prepared>,
    next_check: Option<Instant>,
    restart_requested: bool,
    install_result: Option<bool>,
    dialog_open: bool,
    notification_dismissed: bool,
}

impl Default for Updates {
    /// 默认开启自动检查，但未连接真实桌面时不启动任何任务。
    fn default() -> Self {
        Self {
            status: UpdateStatus::Idle,
            automatic: true,
            wake: None,
            pending: None,
            offer: None,
            prepared: None,
            next_check: None,
            restart_requested: false,
            install_result: None,
            dialog_open: false,
            notification_dismissed: false,
        }
    }
}

impl Updates {
    #[cfg(any(test, feature = "visual-test"))]
    /// 固定界面状态不接触更新源或安装目录。
    pub(crate) fn with_status(status: UpdateStatus) -> Self {
        Self {
            status,
            ..Self::default()
        }
    }

    /// 打包应用启动后延迟检查，裸二进制和 DEB 交由其安装渠道处理。
    pub(crate) fn start(&mut self, wake: Waker) {
        self.wake = Some(wake);
        if crate::platform::update_install::destination().is_ok() {
            self.next_check = Some(Instant::now() + Duration::from_secs(15));
        }
    }

    /// 只读界面访问不触发请求。
    pub(crate) fn status(&self) -> &UpdateStatus {
        &self.status
    }

    /// 主动打开时跟随当前更新状态，后台完成下载时显示就绪提示。
    pub(crate) fn dialog_visible(&self) -> bool {
        self.dialog_open
            || (!self.notification_dismissed && matches!(self.status, UpdateStatus::Ready(_)))
    }

    /// 设置和菜单可随时回到同一份更新状态。
    pub(crate) fn show_dialog(&mut self) {
        self.dialog_open = true;
    }

    /// 三端使用同一持久化偏好。
    pub(crate) fn automatic(&self) -> bool {
        self.automatic
    }

    /// 切换检查策略不会自动重启，也不会中断用户已确认的安装。
    pub(crate) fn set_automatic(&mut self, enabled: bool) {
        self.automatic = enabled;
        if enabled && self.wake.is_some() {
            self.next_check = Some(Instant::now() + Duration::from_secs(15));
        }
    }

    /// 手动检查独立于自动开关，并合并正在进行中的任务。
    pub(crate) fn check(&mut self) {
        if self.status.busy() || self.status.recovery_path().is_some() {
            return;
        }
        if let Some(prepared) = &self.prepared {
            self.status = UpdateStatus::Ready(prepared.offer.details());
            return;
        }
        let destination = match crate::platform::update_install::destination() {
            Ok(path) => path,
            Err(_) => {
                self.status = UpdateStatus::Failed(UpdateError::Unavailable);
                self.next_check = None;
                return;
            }
        };
        self.offer = None;
        self.status = UpdateStatus::Checking;
        self.next_check = Some(Instant::now() + CHECK_INTERVAL);
        self.spawn(Some(CHECK_TIMEOUT), move |cancel, _, _| {
            transport::check(&destination, &cancel)
        });
    }

    /// 下载与重启共用更新动作入口；安装前仍须退出流程另行批准。
    pub(crate) fn advance(&mut self) {
        if self.prepared.is_some() {
            self.restart_requested = true;
        } else if let Some(offer) = self.offer.take() {
            self.status = UpdateStatus::Downloading {
                release: offer.details(),
                percent: 0,
            };
            self.spawn(Some(DOWNLOAD_TIMEOUT), move |cancel, progress, wake| {
                let bytes = transport::download(&offer, &cancel, &progress, &wake)?;
                Ok(Outcome::Downloaded(Prepared { offer, bytes }))
            });
        } else {
            self.check();
        }
    }

    /// 仅检查和下载可以取消，安装开始后等待其明确成功或失败。
    pub(crate) fn cancel(&mut self) {
        if matches!(
            self.status,
            UpdateStatus::Checking | UpdateStatus::Downloading { .. }
        ) {
            if let Some(pending) = &mut self.pending {
                pending.retire();
            }
            self.status = UpdateStatus::Idle;
        }
    }

    /// 更新共用一个执行槽，取消或超时后的重试等到旧线程退出才开始计时。
    fn spawn(
        &mut self,
        timeout: Option<Duration>,
        job: impl FnOnce(Cancellation, Arc<AtomicU64>, Waker) -> Result<Outcome, UpdateError>
        + Send
        + 'static,
    ) {
        if let Some(pending) = &mut self.pending {
            if let PendingPhase::Retiring(retry) = &mut pending.phase {
                *retry = Some(Retry {
                    timeout,
                    work: Box::new(job),
                });
            }
            return;
        }
        let Some(wake) = self.wake.clone() else {
            self.status = UpdateStatus::Failed(UpdateError::Unavailable);
            return;
        };
        let progress = Arc::new(AtomicU64::new(0));
        let worker_progress = progress.clone();
        let worker_wake = wake.clone();
        match JoinTask::spawn("zhiji-updater", Some(wake), move |cancel| {
            job(cancel, worker_progress, worker_wake)
        }) {
            Ok(task) => {
                self.pending = Some(Pending {
                    task,
                    phase: PendingPhase::Running {
                        progress,
                        deadline: timeout.map(|duration| Instant::now() + duration),
                    },
                });
            }
            Err(_) => self.status = UpdateStatus::Failed(UpdateError::Worker),
        }
    }

    /// 顺序处理任务结果和自动调度，安装完成由关闭协调器负责退出。
    pub(crate) fn poll(&mut self) -> bool {
        if self.pending.is_none()
            && self
                .next_automatic_check()
                .is_some_and(|time| Instant::now() >= time)
        {
            self.check();
            return true;
        }
        let Some(pending) = self.pending.as_mut() else {
            return false;
        };
        let result = match &mut pending.phase {
            PendingPhase::Retiring(retry) => {
                if pending.task.try_join().is_none() {
                    return false;
                }
                let retry = retry.take();
                self.pending = None;
                if let Some(Retry { timeout, work }) = retry {
                    self.spawn(timeout, work);
                    return true;
                }
                return false;
            }
            PendingPhase::Running { progress, deadline } => {
                if let Some(result) = pending.task.try_join() {
                    result.unwrap_or(Err(UpdateError::Worker))
                } else if deadline.is_some_and(|time| Instant::now() >= time) {
                    pending.retire();
                    self.status = UpdateStatus::Failed(
                        if matches!(self.status, UpdateStatus::Downloading { .. }) {
                            UpdateError::Download
                        } else {
                            UpdateError::Network
                        },
                    );
                    return true;
                } else if let UpdateStatus::Downloading { percent, .. } = &mut self.status {
                    let next = progress.load(Ordering::Relaxed).min(100) as u8;
                    let changed = next != *percent;
                    *percent = next;
                    return changed;
                } else {
                    return false;
                }
            }
        };
        self.pending = None;
        let installing = self.status == UpdateStatus::Installing;
        match result {
            Ok(Outcome::Checked(Some(offer))) => {
                self.status = UpdateStatus::Available(offer.details());
                self.offer = Some(offer);
                if self.automatic {
                    self.advance();
                }
            }
            Ok(Outcome::Checked(None)) => self.status = UpdateStatus::Current,
            Ok(Outcome::Unpublished) => self.status = UpdateStatus::Unpublished,
            Ok(Outcome::Downloaded(prepared)) => {
                self.status = UpdateStatus::Ready(prepared.offer.details());
                self.prepared = Some(prepared);
                self.notification_dismissed = false;
            }
            Ok(Outcome::Installed) => self.install_result = Some(true),
            Err(error) => {
                self.status = UpdateStatus::Failed(error);
                if installing {
                    self.install_result = Some(false);
                }
            }
        }
        true
    }

    /// 持有线程时定时跟进进度、截止时间和回收：完成唤醒可能早于线程退出。
    pub(crate) fn next_wake(&self) -> Option<Duration> {
        if self.pending.is_some() {
            Some(Duration::from_millis(200))
        } else {
            self.next_automatic_check()
                .map(|time| time.saturating_duration_since(Instant::now()))
        }
    }

    /// 人工恢复前保留失败提示，避免后续检查覆盖备份位置。
    fn next_automatic_check(&self) -> Option<Instant> {
        if self.automatic && self.prepared.is_none() && self.status.recovery_path().is_none() {
            self.next_check
        } else {
            None
        }
    }

    /// 重启意图只消费一次，用户取消后不会污染普通退出。
    pub(crate) fn take_restart_request(&mut self) -> bool {
        std::mem::take(&mut self.restart_requested)
    }

    /// 文档和偏好完成保存后才开始安装；安装任务不能被普通取消丢弃。
    pub(crate) fn resume_install(&mut self) -> bool {
        let Some(prepared) = self.prepared.take() else {
            self.status = UpdateStatus::Failed(UpdateError::Install);
            return false;
        };
        self.status = UpdateStatus::Installing;
        self.spawn(None, move |_, _, _| {
            crate::platform::update_install::install(prepared.offer.update, prepared.bytes)?;
            Ok(Outcome::Installed)
        });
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

    /// 关闭弹窗；已下载的版本可由设置入口重新打开。
    pub(crate) fn dismiss_dialog(&mut self) {
        self.dialog_open = false;
        if matches!(self.status, UpdateStatus::Ready(_)) {
            self.notification_dismissed = true;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/updates.rs"]
mod tests;
