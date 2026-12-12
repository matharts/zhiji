//! 更新状态、下载阶段活动与结构化错误定义。

#[cfg(unix)]
use std::path::PathBuf;
use std::path::Path;

use crate::platform::update_install::ManualReason;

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
