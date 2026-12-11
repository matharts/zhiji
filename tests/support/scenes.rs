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
        version: version.into(),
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
        "checking" => UpdateStatus::Checking,
        "current" => UpdateStatus::Current,
        "unpublished" => UpdateStatus::Unpublished,
        "available" => UpdateStatus::Available(release("0.2.1", true)),
        "downloading" => UpdateStatus::Downloading {
            release: release("0.2.1", true),
            percent: 63,
        },
        "ready" => UpdateStatus::Ready(release("0.2.1", true)),
        "installing" => UpdateStatus::Installing,
        "failed-network" => UpdateStatus::Failed(UpdateError::Network),
        "failed-save" => UpdateStatus::Failed(UpdateError::Save),
        "unavailable" => UpdateStatus::Failed(UpdateError::Unavailable),
        #[cfg(unix)]
        "failed-recovery" => UpdateStatus::Failed(UpdateError::InstallRecoveryFailed(
            "/Users/me/Applications/知几 0.2.0 备份.app".into(),
        )),
        other => panic!("unknown update preview state: {other}"),
    };
    state.updates = Updates::with_status(status);
}
