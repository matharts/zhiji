//! 面向界面与退出协调器的只读状态查询与文案辅助。

use std::time::{Duration, Instant};

use super::{
    DownloadRequest, Offer, ReadyAction, RestartWaitOrigin, UpdateError, UpdateStatus, Updates,
};

impl Updates {
    /// 只读界面访问不触发请求。
    pub(crate) fn status(&self) -> &UpdateStatus {
        &self.status
    }

    pub(crate) fn recently_used(&self) -> bool {
        !self.requested_wait() && self.using_until.is_some_and(|until| Instant::now() < until)
    }

    pub(crate) fn requested_wait(&self) -> bool {
        self.restart_wait
            .is_some_and(|wait| wait.origin != RestartWaitOrigin::Background)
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

    pub(crate) fn is_installing(&self) -> bool {
        self.status == UpdateStatus::Installing
    }

    pub(super) fn current_offer(&self) -> Option<&Offer> {
        self.offer
            .as_ref()
            .or_else(|| self.prepared.as_ref().map(|p| &p.offer))
    }

    pub(crate) fn failure_help(&self, action: &str) -> String {
        let version = self.current_offer().map(|o| o.update.version.as_str());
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

    pub(crate) fn waiting(&self) -> bool {
        self.restart_wait.is_some()
    }

    /// 只有安装请求返回等待时，才从这个回复起防双击。下载完成本身不是一次点击。
    pub(crate) fn can_click_waiting(&self) -> bool {
        self.restart_wait.is_some_and(|wait| {
            wait.origin != RestartWaitOrigin::InstallResponse
                || wait.since.elapsed() >= Duration::from_millis(1500)
        })
    }

    /// 三端使用同一持久化偏好。
    pub(crate) fn automatic(&self) -> bool {
        self.automatic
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
}
