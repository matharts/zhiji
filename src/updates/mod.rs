//! 三端共用的更新生命周期；网络与验签在后台执行，安装须先完成文档退出保护。

use cargo_packager_updater::Update;
use rune::Waker;
#[cfg(unix)]
use std::path::PathBuf;
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use crate::platform::update_install::ManualReason;
use crate::task::{Cancellation, JoinTask};

pub(crate) mod notes;
mod transport;

mod schedule;
const PROGRESS_REFRESH: Duration = Duration::from_millis(700);
const RESTART_REPLY_WAIT: Duration = Duration::from_secs(10);
const NOTES_DIALOG_WAIT: Duration = Duration::from_secs(15);
const WAIT_REFRESH: Duration = Duration::from_millis(1500);
const DOWNLOAD_RETRY_INTERVAL: Duration = Duration::from_secs(30 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    ManualDownload {
        download_url: Option<String>,
        reason: ManualReason,
        release: ReleaseDetails,
        latest_urgent: Option<[u64; 3]>,
    },
    Downloading {
        release: ReleaseDetails,
        percent: Option<u8>,
        activity: DownloadActivity,
    },
    Ready(ReleaseDetails),
    Installing,
    Failed(UpdateError),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DownloadActivity {
    #[default]
    Starting,
    Receiving(u64),
    Reconnecting,
    CheckingSize,
    Unpacking,
    Verifying,
}

impl DownloadActivity {
    pub(crate) fn titlebar_label(self, percent: Option<u8>) -> String {
        let detail = self.label(percent);
        if percent.is_some() && matches!(self, Self::Starting | Self::Receiving(_)) {
            format!("正在下载… {detail}")
        } else {
            detail
        }
    }

    pub(crate) fn label(self, percent: Option<u8>) -> String {
        let quantity = || percent.map_or_else(|| "正在下载…".into(), |p| format!("{p}%"));
        match self {
            Self::Starting | Self::Receiving(0) => quantity(),
            Self::Receiving(speed) if speed >= 1_000_000 => {
                format!("{} · {:.1} MB/s", quantity(), speed as f64 / 1_000_000.)
            }
            Self::Receiving(speed) => {
                format!("{} · {} KB/s", quantity(), ((speed + 500) / 1000).max(1))
            }
            Self::CheckingSize => "正在校验下载…".into(),
            Self::Reconnecting => "正在重新连接…".into(),
            Self::Unpacking => "正在解压…".into(),
            Self::Verifying => "正在校验签名…".into(),
        }
    }
}

#[derive(Default)]
struct DownloadSample {
    percent: Option<u8>,
    activity: DownloadActivity,
    failure_detail: Option<String>,
    marks: std::collections::VecDeque<(Instant, u64)>,
    received: u64,
}

impl DownloadSample {
    fn record(&mut self, now: Instant, received: u64, total: Option<u64>) {
        if received < self.received {
            self.marks.clear();
        }
        self.received = received;
        let percent = total.map(|total| (received * 100 / total) as u8);
        self.percent = percent;
        self.activity = DownloadActivity::Starting;
        if self
            .marks
            .back()
            .is_some_and(|(t, _)| now.duration_since(*t) < Duration::from_millis(250))
        {
            return;
        }
        while self
            .marks
            .get(1)
            .is_some_and(|(t, _)| now.duration_since(*t) >= Duration::from_secs(5))
        {
            self.marks.pop_front();
        }
        self.marks.push_back((now, received));
    }
    fn activity_at(&self, now: Instant) -> DownloadActivity {
        if self.activity != DownloadActivity::Starting {
            return self.activity;
        }
        let Some((at, bytes)) = self
            .marks
            .iter()
            .find(|(at, _)| now.duration_since(*at) <= Duration::from_secs(6))
        else {
            return DownloadActivity::Starting;
        };
        let elapsed = now.duration_since(*at);
        if elapsed < Duration::from_secs(1) {
            return DownloadActivity::Starting;
        }
        DownloadActivity::Receiving(((self.received - bytes) as f64 / elapsed.as_secs_f64()) as u64)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum UpdateError {
    Unavailable,
    Network,
    Signature,
    PackageSignature,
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
            Self::ManualDownload { reason, .. } => Some(reason.guidance()),
            Self::Available(_) => Some(format!("当前版本 {}", env!("CARGO_PKG_VERSION"))),
            Self::Downloading {
                activity: DownloadActivity::Verifying,
                ..
            } => Some("正在校验签名…".into()),
            Self::Downloading {
                activity, percent, ..
            } if matches!(
                activity,
                DownloadActivity::Unpacking
                    | DownloadActivity::CheckingSize
                    | DownloadActivity::Reconnecting
            ) =>
            {
                Some(activity.label(*percent))
            }
            Self::Downloading {
                percent, activity, ..
            } => Some(if percent.is_some() {
                format!("正在下载 · {}", activity.label(*percent))
            } else {
                activity.label(None)
            }),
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
                    UpdateError::Signature | UpdateError::PackageSignature => {
                        "更新签名校验失败，已拒绝安装"
                    }
                    UpdateError::InvalidRelease => "更新信息不完整，请稍后重试",
                    UpdateError::Download => "下载失败，请重试",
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
            Self::ManualDownload { release, .. }
            | Self::Available(release)
            | Self::Downloading { release, .. }
            | Self::Ready(release) => Some(release),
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

type Work =
    dyn FnOnce(Cancellation, Arc<Mutex<DownloadSample>>) -> Result<Outcome, UpdateError> + Send;

struct Retry {
    timeout: Option<Duration>,
    work: Box<Work>,
}

enum PendingPhase {
    Running {
        progress: Arc<Mutex<DownloadSample>>,
        next_progress: Instant,
        deadline: Option<Instant>,
    },
    // 同步网络调用可能尚未返回。只保留最近一次重试，旧结果和进度已失效。
    Retiring(Option<Retry>),
}

struct Pending {
    completion_woke: Arc<AtomicBool>,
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
    // 第一次可见且无其他弹窗时读取，实际绘制说明后才清除磁盘记录。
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

    pub(crate) fn present_installed_notes(&mut self) -> bool {
        let Some(dir) = self.pending_notes_dir.take() else {
            return false;
        };
        self.quiet_notes_day =
            std::fs::read_to_string(dir.join("update-notes-quiet-day")).unwrap_or_default();
        self.notes_profile = Some(dir.clone());
        let version = env!("CARGO_PKG_VERSION");
        let Some(release) = notes::read_installed(&dir, version) else {
            self.last_install = notes::read_version(dir.join("last-update-notes.json"), version);
            return self.last_install.is_some();
        };
        self.last_install = Some(release.clone());
        self.drawn_notes_dir.set(Some(dir));
        if !self.show_changes
            || self.notes_quiet_today()
            || release
                .notes
                .as_deref()
                .and_then(notes::ReleaseNotes::parse)
                .is_none()
        {
            self.acknowledge_installed_notes(&release);
            return true;
        }
        self.reopened_notes = false;
        self.installed_notes = Some(release);
        true
    }

    fn notes_today() -> String {
        let date = crate::workspace::input::clock::today();
        format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
    }

    pub(crate) fn notes_quiet_today(&self) -> bool {
        self.quiet_notes_day == Self::notes_today()
    }

    pub(crate) fn toggle_quiet_notes_today(&mut self) {
        let new_day = if self.notes_quiet_today() {
            String::new()
        } else {
            Self::notes_today()
        };
        if let Some(dir) = &self.notes_profile {
            let saved = (|| -> std::io::Result<()> {
                use std::io::Write;
                let mut file = tempfile::NamedTempFile::new_in(dir)?;
                file.write_all(new_day.as_bytes())?;
                file.persist(dir.join("update-notes-quiet-day"))?;
                Ok(())
            })();
            if let Err(error) = saved {
                eprintln!("无法保存更新说明提醒偏好：{error}");
                return;
            }
        }
        self.quiet_notes_day = new_day;
    }

    pub(crate) fn acknowledge_installed_notes(&self, shown: &ReleaseDetails) {
        let Some(dir) = self.drawn_notes_dir.take() else {
            return;
        };
        // 归档已展示的版本，供关于页再次打开；后来准备的另一版本仍留待展示。
        if notes::read_installed(&dir, &shown.version).as_ref() == Some(shown)
            && let Err(error) = std::fs::rename(
                dir.join("update-notes.json"),
                dir.join("last-update-notes.json"),
            )
        {
            eprintln!("无法标记更新说明已读：{error}");
        }
    }

    /// 只读界面访问不触发请求。
    pub(crate) fn status(&self) -> &UpdateStatus {
        &self.status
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
    pub(crate) fn recently_used(&self) -> bool {
        !self.requested_wait() && self.using_until.is_some_and(|until| Instant::now() < until)
    }
    pub(crate) fn requested_wait(&self) -> bool {
        self.restart_wait
            .is_some_and(|wait| wait.origin != RestartWaitOrigin::Background)
    }
    pub(crate) fn snooze(&mut self) {
        self.hidden_version = self.version_key();
        self.hidden_until = Self::now_seconds() + 3 * 86400;
        self.snooze_feedback = None;
    }

    pub(crate) fn confirm_snooze(&mut self) {
        self.snooze_feedback = Some(Instant::now() + Duration::from_secs(3));
    }
    pub(crate) fn snooze_confirmation(&self) -> bool {
        self.snooze_feedback.is_some()
    }
    fn version_key(&self) -> [u64; 3] {
        if let Some(version) = self
            .status
            .release()
            .map(|r| r.version.as_str())
            .or_else(|| {
                self.offer
                    .as_ref()
                    .or_else(|| self.prepared.as_ref().map(|p| &p.offer))
                    .map(|o| o.update.version.as_str())
            })
        {
            return semver::Version::parse(version).map_or([0; 3], |v| [v.major, v.minor, v.patch]);
        }
        [0; 3]
    }

    pub(crate) fn restore_notice(&mut self) {
        self.hidden_version = [0; 3];
        self.hidden_until = 0;
        self.snooze_feedback = None;
    }

    pub(crate) fn notice_dismissed(&self) -> bool {
        if self.hidden_version != [0; 3] && self.hidden_version == self.version_key() {
            return true;
        }
        if self.known_urgent.is_some()
            || self.hidden_until == 0
            || self.hidden_until <= Self::now_seconds()
        {
            return false;
        }
        match &self.status {
            UpdateStatus::ManualDownload { latest_urgent, .. } => latest_urgent.is_none(),
            UpdateStatus::Available(_) | UpdateStatus::Ready(_) => self
                .offer
                .as_ref()
                .or_else(|| self.prepared.as_ref().map(|p| &p.offer))
                .is_none_or(|o| o.latest_urgent.is_none()),
            _ => false,
        }
    }

    pub(crate) fn quiet(&self) -> bool {
        !self.show_badge || self.notice_dismissed()
    }
    pub(crate) fn checking_restart(&self) -> bool {
        self.status == UpdateStatus::Checking
            && matches!(self.recheck, Some(ReadyAction::Restart(_)))
            && self.recheck_ui_until.is_some()
    }

    pub(crate) fn refreshing(&self) -> bool {
        matches!(self.status, UpdateStatus::Checking)
            && (self.recheck.is_some() || self.download_requested())
    }

    pub(crate) fn download_requested(&self) -> bool {
        matches!(
            self.download_request,
            Some(DownloadRequest::Download | DownloadRequest::DownloadAndRestart)
        )
    }

    /// 状态栏立即回显用户发起的下载，同时后台继续验证最新清单。
    pub(crate) fn checking_label(&self) -> &'static str {
        if self.download_requested() {
            "正在下载…"
        } else {
            "正在检查更新…"
        }
    }
    pub(crate) fn retry_install(&self) -> bool {
        if self.prepared.is_none() {
            return false;
        }
        match self.status {
            UpdateStatus::Failed(UpdateError::Install) => true,
            #[cfg(unix)]
            UpdateStatus::Failed(
                UpdateError::InstallBeforeReplace | UpdateError::InstallRolledBack,
            ) => true,
            _ => false,
        }
    }
    pub(crate) fn refresh_ready(&mut self, action: ReadyAction) -> bool {
        let restarting = matches!(action, ReadyAction::Restart(_) | ReadyAction::WhenIdle);
        let checking_in_background = matches!(
            self.recheck,
            Some(ReadyAction::Background | ReadyAction::NotesShown)
        );
        let ui_deadline = match action {
            ReadyAction::Confirm => Some(Instant::now() + NOTES_DIALOG_WAIT),
            ReadyAction::Restart(_) => Some(Instant::now() + RESTART_REPLY_WAIT),
            _ => None,
        };
        if restarting && (self.prepared_for_restart || !self.auto_download) {
            if checking_in_background && let Some(pending) = &mut self.pending {
                // 重启已选定的包时，迟到的时钟检查不能在文档保存期间换掉它。
                pending.retire();
                self.recheck = None;
                self.recheck_ui_until = None;
            }
            return false;
        }
        if checking_in_background && self.pending.is_some() {
            if self.recheck == Some(ReadyAction::NotesShown) && action == ReadyAction::Confirm {
                self.confirm_open = true;
                return true;
            }
            self.recheck = Some(action);
            self.recheck_ui_until = ui_deadline;
            if action != ReadyAction::Background {
                self.status = UpdateStatus::Checking;
            }
            return true;
        }
        let Some(prepared) = self.prepared.as_ref() else {
            return false;
        };
        if (!restarting
            && self
                .checked_at
                .is_some_and(|at| at.elapsed() < Duration::from_secs(300)))
            || self.pending.is_some()
        {
            return false;
        }
        let destination = prepared.offer.update.extract_path.clone();
        self.recheck = Some(action);
        self.recheck_ui_until = ui_deadline;
        self.disarm_restart();
        if action != ReadyAction::Background {
            self.status = UpdateStatus::Checking;
        }
        self.note_check_started();
        let feed = self.feed.clone();
        self.spawn(Some(CHECK_TIMEOUT), move |cancel, _| {
            transport::check(&feed, Ok(&destination), &cancel)
        });
        true
    }

    fn finish_recheck(&mut self, action: ReadyAction) {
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
            ReadyAction::WhenIdle => self.arm_restart(RestartWaitOrigin::Background),
        }
    }

    pub(crate) fn close_confirm(&mut self) {
        self.confirm_open = false;
        if matches!(self.status, UpdateStatus::Ready(_))
            && let Some(prepared) = &self.prepared
        {
            self.status = UpdateStatus::Ready(prepared.offer.details());
        }
    }

    /// 包的准备失败仅保留已验证的版本信息；从标题栏重试始终先重新验证发布清单。
    pub(crate) fn retry_download(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Failed(UpdateError::Download | UpdateError::PackageSignature)
        ) || self.offer.is_some()
            && matches!(
                self.status,
                UpdateStatus::Failed(UpdateError::InvalidRelease | UpdateError::Install)
            )
    }

    pub(crate) fn failure_help(&self, action: &str) -> String {
        let version = self
            .offer
            .as_ref()
            .or_else(|| self.prepared.as_ref().map(|p| &p.offer))
            .map(|o| o.update.version.as_str());
        let reason = self
            .failure_detail
            .clone()
            .or_else(|| self.status.message());
        version
            .into_iter()
            .chain(reason.as_deref().map(crate::i18n::t).as_deref())
            .chain(Some(action))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub(crate) fn has_download_offer(&self) -> bool {
        self.offer.is_some()
    }

    pub(crate) fn package_size(&self) -> Option<u64> {
        self.offer.as_ref().and_then(|offer| offer.size)
    }

    pub(crate) fn now_seconds() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }

    pub(crate) fn waiting(&self) -> bool {
        self.restart_wait.is_some()
    }

    pub(crate) fn arm_restart(&mut self, origin: RestartWaitOrigin) {
        if self.retry_install()
            && let Some(prepared) = &self.prepared
        {
            self.status = UpdateStatus::Ready(prepared.offer.details());
        }
        let now = Instant::now();
        self.restart_wait = Some(RestartWait {
            next_review: now + WAIT_REFRESH,
            since: now,
            origin,
        });
    }

    pub(crate) fn disarm_restart(&mut self) {
        self.restart_wait = None;
    }

    /// 只有安装请求返回等待时，才从这个回复起防双击。下载完成本身不是一次点击。
    pub(crate) fn can_click_waiting(&self) -> bool {
        self.restart_wait.is_some_and(|wait| {
            wait.origin != RestartWaitOrigin::InstallResponse
                || wait.since.elapsed() >= Duration::from_millis(1500)
        })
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

    /// 更新说明只在关于页内展开，不创建阻断工作的弹窗。
    pub(crate) fn notes_open(&self) -> bool {
        self.notes_open
    }

    pub(crate) fn toggle_notes(&mut self) {
        self.notes_open = !self.notes_open;
    }

    /// 三端使用同一持久化偏好。
    pub(crate) fn automatic(&self) -> bool {
        self.automatic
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
        if self.requested_wait() {
            return;
        }
        if self.automatic
            && self.auto_restart
            && matches!(&self.status, UpdateStatus::Ready(r) if Some(&r.version) != self.schedule.skipped_restart.as_ref())
        {
            if !self.waiting() {
                self.arm_restart(RestartWaitOrigin::Background);
            }
        } else {
            self.disarm_restart();
        }
    }

    /// 手动检查独立于自动开关，并合并正在进行中的任务。
    pub(crate) fn check(&mut self) {
        if self.status.busy() || self.status.recovery_path().is_some() {
            return;
        }
        self.retry_download_at = None;
        if self.retry_install() {
            self.recheck = Some(ReadyAction::Background);
            self.check_feed(Some(DownloadRequest::ManualCheck));
            return;
        }
        if let Some(prepared) = &self.prepared {
            self.status = UpdateStatus::Ready(prepared.offer.details());
            return;
        }
        self.check_feed(Some(DownloadRequest::ManualCheck));
    }

    fn check_feed(&mut self, request: Option<DownloadRequest>) {
        #[cfg(target_os = "linux")]
        if crate::platform::update_install::managed_by_deb() {
            self.next_check = None;
            if request.is_some() {
                self.status = UpdateStatus::Failed(UpdateError::Unavailable);
            }
            return;
        }
        self.download_request = request;
        self.status = UpdateStatus::Checking;
        self.note_check_started();
        let feed = self.feed.clone();
        self.spawn(Some(CHECK_TIMEOUT), move |cancel, _| {
            let destination = crate::platform::update_install::destination();
            transport::check(&feed, destination.as_deref(), &cancel)
        });
    }

    /// 下载与重启共用更新动作入口；安装前仍须退出流程另行批准。
    pub(crate) fn advance(&mut self) {
        if self.status.busy() || self.status.recovery_path().is_some() {
            return;
        }
        if self.prepared.is_some() && self.offer.is_none() {
            self.restart_requested = Some(RestartTiming::WhenSafe);
        } else if self.offer.is_some() {
            self.download(false);
        } else {
            self.check();
        }
    }

    /// 点击的是最新可用的版本。复查完成后才让签名清单决定下载目标。
    pub(crate) fn download(&mut self, restart: bool) {
        self.request_download(if restart {
            DownloadRequest::DownloadAndRestart
        } else {
            DownloadRequest::Download
        });
    }

    fn request_download(&mut self, request: DownloadRequest) {
        if self.status.busy() {
            return;
        }
        let Some(offer) = &self.offer else { return };
        let destination = offer.update.extract_path.clone();
        self.download_request = Some(request);
        self.foreground_download = request != DownloadRequest::Automatic;
        self.failure_detail = None;
        self.retry_download_at = None;
        self.status = UpdateStatus::Checking;
        self.note_check_started();
        let feed = self.feed.clone();
        self.spawn(Some(CHECK_TIMEOUT), move |cancel, _| {
            transport::check(&feed, Ok(&destination), &cancel)
        });
    }

    fn accept_offer(&mut self, mut offer: Offer, request: Option<DownloadRequest>) {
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
                self.background_download_allowed(&offer)
            };
        self.offer = Some(offer.clone());
        if !download {
            self.status = UpdateStatus::Available(offer.details());
            return;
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
        let feed = self.feed.clone();
        // 慢连接只要持续收到字节就继续，由传输层处理单次停滞与有限次重试。
        self.spawn(None, move |cancel, progress| {
            let payload = transport::download(&feed, &offer, &cancel, &progress)?;
            Ok(Outcome::Downloaded {
                prepared: Prepared { offer, payload },
                restart,
            })
        });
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
            self.offer = None;
            self.recheck = None;
            self.recheck_ui_until = None;
            self.download_request = None;
            self.status = self.prepared.as_ref().map_or(UpdateStatus::Idle, |p| {
                UpdateStatus::Ready(p.offer.details())
            });
        }
    }

    /// 更新共用一个执行槽，取消或超时后的重试等到旧线程退出才开始计时。
    fn spawn(
        &mut self,
        timeout: Option<Duration>,
        job: impl FnOnce(Cancellation, Arc<Mutex<DownloadSample>>) -> Result<Outcome, UpdateError>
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
        let progress = Arc::new(Mutex::new(DownloadSample {
            percent: self.package_size().map(|_| 0),
            ..Default::default()
        }));
        let worker_progress = progress.clone();
        // 完成通知可能比线程实际退出早一帧，此时单独安排回收，不等下一次进度刷新。
        let completion_woke = Arc::new(AtomicBool::new(false));
        let notified = completion_woke.clone();
        let wake_on_completion: Waker = Arc::new(move || {
            notified.store(true, Ordering::Release);
            wake();
        });
        match JoinTask::spawn("zhiji-updater", Some(wake_on_completion), move |cancel| {
            job(cancel, worker_progress)
        }) {
            Ok(task) => {
                self.pending = Some(Pending {
                    completion_woke,
                    task,
                    phase: PendingPhase::Running {
                        next_progress: Instant::now() + PROGRESS_REFRESH,
                        progress,
                        deadline: timeout.map(|duration| Instant::now() + duration),
                    },
                });
            }
            Err(_) => {
                if self.status == UpdateStatus::Installing {
                    self.install_result = Some(false);
                }
                self.status = UpdateStatus::Failed(UpdateError::Worker);
                self.recheck = None;
                self.recheck_ui_until = None;
                self.download_request = None;
            }
        }
    }

    /// 顺序处理任务结果和自动调度，安装完成由关闭协调器负责退出。
    pub(crate) fn poll(&mut self) -> bool {
        self.poll_at(Instant::now())
    }

    fn poll_at(&mut self, now: Instant) -> bool {
        if self.recheck_ui_until.is_some_and(|until| now >= until) {
            self.recheck_ui_until = None;
            // 慢清单继续请求。说明先用已验签的版本；迟到的结果只补内容，不再打开弹窗。
            if self.recheck == Some(ReadyAction::Confirm)
                && let Some(prepared) = &self.prepared
            {
                self.recheck = Some(ReadyAction::NotesShown);
                self.status = UpdateStatus::Ready(prepared.offer.details());
                self.confirm_open = true;
            }
            return true;
        }
        if self.poll_restart_clock(now) {
            return true;
        }
        if self.hidden_until != 0 && self.hidden_until <= Self::now_seconds() {
            self.hidden_until = 0;
            self.snooze_feedback = None;
            return true;
        }
        if self.snooze_feedback.is_some_and(|at| at <= now) {
            self.snooze_feedback = None;
            return true;
        }
        if self.pending.is_none() && self.automatic_retry().is_some_and(|at| at <= now) {
            self.request_download(DownloadRequest::Automatic);
            return true;
        }
        if self.pending.is_none() && self.next_automatic_check().is_some_and(|time| now >= time) {
            if self.prepared.is_some() {
                if !self.refresh_ready(ReadyAction::Background) {
                    self.next_check = Some(now + self.schedule.interval());
                }
            } else {
                self.check_feed(None);
            }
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
            PendingPhase::Running {
                progress,
                deadline,
                next_progress,
            } => {
                if let Some(result) = pending.task.try_join() {
                    self.failure_detail = progress.lock().unwrap().failure_detail.clone();
                    result.unwrap_or(Err(UpdateError::Worker))
                } else if deadline.is_some_and(|time| now >= time) {
                    pending.retire();
                    if let Some(action) = self.recheck.take()
                        && matches!(self.status, UpdateStatus::Checking | UpdateStatus::Ready(_))
                    {
                        self.checked_at = Some(now);
                        self.finish_recheck(action);
                        return true;
                    }
                    let checking_download = matches!(self.download_request.take(), Some(request) if request != DownloadRequest::ManualCheck);
                    self.status = UpdateStatus::Failed(
                        if checking_download
                            || matches!(self.status, UpdateStatus::Downloading { .. })
                        {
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
                    return true;
                } else if let UpdateStatus::Downloading {
                    percent, activity, ..
                } = &mut self.status
                {
                    if now < *next_progress {
                        return false;
                    }
                    *next_progress = now + PROGRESS_REFRESH;
                    let sample = progress.lock().unwrap();
                    let next = sample.activity_at(now);
                    let changed = sample.percent != *percent || next != *activity;
                    *percent = sample.percent;
                    *activity = next;
                    return changed;
                } else {
                    return false;
                }
            }
        };
        self.pending = None;
        self.finish_work(result);
        true
    }

    fn finish_work(&mut self, result: Result<Outcome, UpdateError>) {
        let urgent = match &result {
            Ok(Outcome::Checked(Some(offer))) => offer.latest_urgent,
            Ok(Outcome::ManualDownload { latest_urgent, .. }) => *latest_urgent,
            _ => None,
        };
        self.known_urgent = self.known_urgent.max(urgent);
        self.recheck_ui_until = None;
        let installing = self.status == UpdateStatus::Installing;
        let request = self.download_request.take();
        if self.recheck.is_some()
            && matches!(self.status, UpdateStatus::Checking | UpdateStatus::Ready(_))
        {
            self.checked_at = Some(Instant::now());
            let action = self.recheck.take().unwrap();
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
                            !self.waiting() && self.background_download_allowed(offer)
                        }
                        ReadyAction::Restart(_) | ReadyAction::WhenIdle => self.auto_download,
                    };
                }
            }
            if !replace {
                // 已用本地说明打开的确认框维持当时的内容，避免阅读中途跳动。
                if action != ReadyAction::NotesShown || !self.confirm_open {
                    self.finish_recheck(action);
                }
                return;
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
                self.checked_at = Some(Instant::now());
                self.offer = None;
                self.status = UpdateStatus::ManualDownload {
                    download_url,
                    reason,
                    release,
                    latest_urgent,
                };
            }
            Ok(Outcome::Checked(Some(offer))) => {
                self.checked_at = Some(Instant::now());
                self.accept_offer(offer, request);
            }
            Ok(Outcome::Checked(None)) => {
                if let Some(known) = self.offer.take() {
                    self.accept_offer(known, request);
                } else {
                    self.status = UpdateStatus::Current;
                }
            }
            Ok(Outcome::Unpublished) => {
                self.offer = None;
                self.status = UpdateStatus::Unpublished;
            }
            Ok(Outcome::Downloaded { prepared, restart }) => {
                self.offer = None;
                self.record_download();
                self.prepared_for_restart = restart;
                self.notes_open = false;
                self.status = UpdateStatus::Ready(prepared.offer.details());
                self.prepared = Some(Arc::new(prepared));
                if let Some(action) = self.recheck.take() {
                    self.disarm_restart();
                    self.finish_recheck(action);
                } else if restart {
                    self.arm_restart(RestartWaitOrigin::DownloadClick);
                } else {
                    self.sync_auto_restart();
                }
            }
            Ok(Outcome::Installed) => self.install_result = Some(true),
            Err(UpdateError::Cancelled) if installing && self.prepared.is_some() => {
                // 用户撤销系统授权时保留已验签的包，允许在同一会话再次手动重启。
                self.finish_recheck(ReadyAction::Background);
                self.skip_ready_restart();
                self.install_result = Some(false);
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
                    self.retry_download_at = Some(Instant::now() + DOWNLOAD_RETRY_INTERVAL);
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
            }
        }
    }

    /// 持有线程时定时跟进进度、截止时间和回收：完成唤醒可能早于线程退出。
    pub(crate) fn next_wake(&self) -> Option<Duration> {
        let now = Instant::now();
        if self
            .pending
            .as_ref()
            .is_some_and(|task| task.completion_woke.load(Ordering::Acquire))
        {
            return Some(Duration::from_millis(1));
        }
        if let Some(wait) = &self.restart_wait {
            Some(wait.next_review.saturating_duration_since(now))
        } else if let Some(pending) = &self.pending {
            match &pending.phase {
                PendingPhase::Running { next_progress, .. }
                    if matches!(self.status, UpdateStatus::Downloading { .. }) =>
                {
                    Some(next_progress.saturating_duration_since(now))
                }
                _ => Some(self.recheck_ui_until.map_or(PROGRESS_REFRESH, |until| {
                    until.saturating_duration_since(now).min(PROGRESS_REFRESH)
                })),
            }
        } else {
            let check = self
                .next_automatic_check()
                .map(|time| time.saturating_duration_since(Instant::now()));
            let snooze = (self.hidden_until != 0).then(|| {
                Duration::from_secs(self.hidden_until.saturating_sub(Self::now_seconds()))
            });
            check
                .into_iter()
                .chain(
                    self.schedule
                        .restart_recheck
                        .map(|at| at.saturating_duration_since(Instant::now())),
                )
                .chain(snooze)
                .chain(
                    self.snooze_feedback
                        .map(|t| t.saturating_duration_since(now)),
                )
                .chain(
                    self.automatic_retry()
                        .map(|at| at.saturating_duration_since(Instant::now())),
                )
                .min()
        }
    }

    fn automatic_retry(&self) -> Option<Instant> {
        (self.automatic && self.auto_download && self.offer.is_some() && self.retry_download())
            .then_some(self.retry_download_at)
            .flatten()
    }

    /// 人工恢复前保留失败提示，避免后续检查覆盖备份位置。
    fn next_automatic_check(&self) -> Option<Instant> {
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
                    Instant::now()
                        + self
                            .schedule
                            .download_delay(Self::now_seconds(), offer.latest_urgent.is_some())
                });
            self.next_check
                .map(|due| fetch.map_or(due, |at| at.min(due)))
        } else {
            None
        }
    }

    /// 重启意图只消费一次，用户取消后不会污染普通退出。
    pub(crate) fn take_restart_request(&mut self) -> Option<RestartTiming> {
        self.restart_requested.take()
    }

    pub(crate) fn can_install_on_quit(&self) -> bool {
        self.prepared.is_some()
            && self.offer.is_none()
            && match self.status {
                UpdateStatus::Ready(_) | UpdateStatus::Failed(UpdateError::Install) => true,
                #[cfg(unix)]
                UpdateStatus::Failed(UpdateError::InstallBeforeReplace) => true,
                _ => self.refreshing(),
            }
    }

    /// 文档和偏好完成保存后才开始安装；安装任务不能被普通取消丢弃。
    pub(crate) fn resume_install(
        &mut self,
        mode: crate::platform::update_restart::InstallMode,
    ) -> bool {
        let Some(prepared) = self.prepared.clone() else {
            self.status = UpdateStatus::Failed(UpdateError::Install);
            return false;
        };
        // 保存文档时可能已开始后台复查，先回收它，再把安装放进同一个执行槽。
        if let Some(pending) = &mut self.pending {
            pending.retire();
        }
        self.recheck = None;
        self.recheck_ui_until = None;
        self.disarm_restart();
        self.installing_on_quit = !mode.relaunch();
        self.status = UpdateStatus::Installing;
        self.spawn(None, move |_, _| {
            let installed = prepared.install(mode)?;
            // 另一进程替换的版本可能不同，不能写入本次暂存包的说明。
            if installed == crate::platform::update_install::Installed::Staged
                && let Some(dir) = crate::preferences::settings::config_dir()
                && let Err(error) = notes::remember_install(&dir, &prepared.offer.details(), mode)
            {
                eprintln!("无法保存本次更新说明：{error}");
            }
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
}

#[cfg(test)]
#[path = "../../tests/unit/updates.rs"]
mod tests;
