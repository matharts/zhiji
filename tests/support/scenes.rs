//! Rune 脚本场景共用的输入样例。

use zhiji_core::{Gender, Input, Month};

#[cfg(feature = "visual-test")]
use crate::app::AppState;

/// 构造固定男女参考排盘输入。
pub(crate) fn sample_input(female: bool) -> Input {
    if female {
        Input {
            gender: Gender::Female,
            stem: Some("乙".parse().expect("known stem")),
            branch: Some("丑".parse().expect("known branch")),
            ziwei: Some("酉".parse().expect("known branch")),
            main: Some("午".parse().expect("known branch")),
            yearly: Some("辰".parse().expect("known branch")),
            ..Input::default()
        }
    } else {
        Input {
            stem: Some("甲".parse().expect("known stem")),
            branch: Some("子".parse().expect("known branch")),
            ziwei: Some("辰".parse().expect("known branch")),
            month: Month::new(1),
            hour: Some("子".parse().expect("known branch")),
            ..Input::default()
        }
    }
}

#[cfg(feature = "visual-test")]
/// 将固定样例安装到应用测试场景。
pub(crate) fn select_sample(state: &mut AppState, female: bool) {
    state.reset_chart(sample_input(female));
    state.document.mark_clean(state.workspace.draft_snapshot());
}

#[cfg(feature = "visual-test")]
/// 固定更新结果以审阅界面，不访问网络或改变用户配置。
pub(crate) fn update_preview(state: &mut AppState, failed: bool) {
    use crate::updates::{ReleaseDetails, UpdateError, UpdateStatus, Updates};
    select_sample(state, false);
    state.workspace.set_settings_open(true);
    state
        .workspace
        .set_settings_category(crate::preferences::Category::About);
    state.updates = Updates::with_status(if failed {
        UpdateStatus::Failed(UpdateError::Network)
    } else {
        UpdateStatus::Available(ReleaseDetails {
            version: "0.2.1".into(),
            notes: None,
        })
    });
}

#[cfg(feature = "visual-test")]
/// 固定更新流程中的单个状态，供逐状态截图审阅。
pub(crate) fn update_state_preview(state: &mut AppState, kind: &str) {
    use crate::updates::{ReleaseDetails, UpdateError, UpdateStatus, Updates};

    select_sample(state, false);
    state.workspace.set_settings_open(true);
    state
        .workspace
        .set_settings_category(crate::preferences::Category::About);

    let release = |version: &str, with_notes: bool| ReleaseDetails {
        version: std::env::var("ZHIJI_PREVIEW_UPDATE_VERSION").unwrap_or_else(|_| version.into()),
        notes: with_notes.then(|| {
            "## 命盘外观\n\
             - 向心标记可放在箭尖旁或线身内\n\
               复制或导出命盘时会保留当时的选择。\n\
             - 来因宫印章新增六套传统色，也可以自定底色\n\
             \n\
             ## 出生时间与地点\n\
             - 修正部分城市的历史时差和远期夏令时\n\
             - 海外城市可按列表里的中文名搜索"
                .into()
        }),
    };
    let status = match kind {
        "checking" | "checking-download" => UpdateStatus::Checking,
        "complete" => UpdateStatus::Idle,
        "current" => UpdateStatus::Current,
        "unpublished" => UpdateStatus::Unpublished,
        "available" => UpdateStatus::Available(release("0.2.1", true)),
        "size" | "reconnect" | "unpack" | "downloading" | "speed" | "verifying" => {
            UpdateStatus::Downloading {
                activity: match kind {
                    "size" => crate::updates::DownloadActivity::CheckingSize,
                    "reconnect" => crate::updates::DownloadActivity::Reconnecting,
                    "unpack" => crate::updates::DownloadActivity::Unpacking,
                    "speed" => crate::updates::DownloadActivity::Receiving(
                        std::env::var("ZHIJI_PREVIEW_DOWNLOAD_BPS")
                            .ok()
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(2_400_000),
                    ),
                    "verifying" => crate::updates::DownloadActivity::Verifying,
                    _ => crate::updates::DownloadActivity::default(),
                },
                release: release("0.2.1", true),
                // 默认保留固定场景，导出交互预览时可取同一控件的其他进度帧。
                percent: if std::env::var_os("ZHIJI_PREVIEW_UNKNOWN_SIZE").is_some() {
                    None
                } else {
                    Some(if matches!(kind, "size" | "verifying" | "unpack") {
                        100
                    } else {
                        std::env::var("ZHIJI_PREVIEW_DOWNLOAD_PERCENT")
                            .ok()
                            .and_then(|value| value.parse::<u8>().ok())
                            .unwrap_or(63)
                            .min(100)
                    })
                },
            }
        }
        "ready" | "confirm" | "confirm-draft" | "background-wait" | "waiting" | "unsaved" => {
            UpdateStatus::Ready(release("0.2.1", true))
        }
        "installing" => UpdateStatus::Installing,
        "failed-network" => UpdateStatus::Failed(UpdateError::Network),
        "failed-download" => UpdateStatus::Failed(UpdateError::Download),
        "failed-signature" => UpdateStatus::Failed(UpdateError::PackageSignature),
        "failed-save" => UpdateStatus::Failed(UpdateError::Save),
        "manual-download" => UpdateStatus::ManualDownload {
            download_url: Some("https://github.com/matharts/zhiji/releases/download/v0.2.1/zhiji-0.2.1-macos-aarch64.app.tar.gz".into()),
            #[cfg(target_os = "macos")]
            reason: crate::platform::update_install::ManualReason::DiskImage,
            #[cfg(not(target_os = "macos"))]
            reason: crate::platform::update_install::ManualReason::UnrecognizedInstall,
            release: release("0.2.1", true),
            latest_urgent: None,
        },
        "unavailable" => UpdateStatus::Failed(UpdateError::Unavailable),
        #[cfg(unix)]
        "failed-recovery" => UpdateStatus::Failed(UpdateError::InstallRecoveryFailed(
            "/Users/me/Applications/知几 0.2.0 备份.app".into(),
        )),
        other => panic!("unknown update preview state: {other}"),
    };
    state.updates = if kind == "checking-download" {
        Updates::preview_download_check()
    } else {
        Updates::with_status(status)
    };
    if matches!(
        kind,
        "confirm" | "confirm-draft" | "background-wait" | "waiting" | "unsaved" | "installing"
    ) {
        state.workspace.set_settings_open(false);
    }
    if kind == "complete" {
        state.workspace.set_settings_open(false);
        state.updates.installed_notes = Some(release("0.2.1", true));
    }
    if kind == "failed-signature" {
        state.updates.failure_detail = Some(format!(
            "{} · 更新签名校验失败，已拒绝安装",
            release("0.2.1", false).version
        ));
    }
    if kind == "failed-download" {
        state.updates.failure_detail = Some("下载连接中断".into());
    }
    if matches!(kind, "confirm-draft" | "background-wait" | "unsaved") {
        state
            .workspace
            .apply(crate::session::Action::Gender(Gender::Female));
    }
    if kind == "background-wait" {
        state
            .updates
            .arm_restart(crate::updates::RestartWaitOrigin::Background);
    }
    if matches!(kind, "confirm" | "confirm-draft") {
        state.open_titlebar_update(&mut rune::Tx::default());
    }
    if kind == "waiting" {
        state
            .updates
            .arm_restart(crate::updates::RestartWaitOrigin::InstallResponse);
    }
    if kind == "unsaved" {
        state.request_update_restart(
            crate::updates::RestartTiming::WhenSafe,
            &mut rune::Tx::default(),
        );
    }
}
