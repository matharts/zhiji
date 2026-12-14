//! 关于页内的更新状态卡片、进度、更新说明与更新偏好。

use rune::{El, Tx, col, el, row};
use zhiji_ui::{ColorToken, color};

use super::about::{about_row_action, about_row_surface};
use super::option_row;
use crate::i18n::{LocalizedEl, label, regular_label, t};
use crate::preferences::settings::PreferenceChange;
use crate::preferences::{AboutHost, PreferencesHost};
use crate::updates::notes::{NOTES_TITLE, ReleaseNotes};
use crate::updates::{UpdateError, UpdateStatus};

/// 更新状态、进度和说明都留在关于页，不打断当前排盘工作。
pub(super) fn status_card<S: PreferencesHost + AboutHost>(state: &S) -> El {
    let update = state.update_status();
    let message = if state.update_wait_expired() {
        t("已等待一小时，可手动重启或在退出时更新")
    } else {
        t(update.message().unwrap_or_default())
    };
    let failed = matches!(update, UpdateStatus::Failed(_));
    let title = update.release().map_or_else(
        || "更新".into(),
        |release| format!("知几 {}", release.version),
    );
    type UpdateAction<S> = (&'static str, String, fn(&mut S, &mut Tx));
    let action: Option<UpdateAction<S>> = match update {
        UpdateStatus::Checking => Some((
            "settings-releases",
            t("检查"),
            S::check_updates as fn(&mut S, &mut Tx),
        )),
        UpdateStatus::ManualDownload { .. } => None,
        UpdateStatus::Available(_) => Some(("update-download", t("下载更新"), S::advance_update)),
        UpdateStatus::Ready(_) if state.update_waiting() => {
            Some(("update-restart-now", t("立即重启"), S::restart_update_now))
        }
        UpdateStatus::Ready(_) => Some(("update-restart", t("重启并更新"), S::advance_update)),
        UpdateStatus::Downloading { .. } => {
            Some(("update-cancel", t("取消下载"), S::cancel_update))
        }
        UpdateStatus::Failed(_) if update.recovery_path().is_some() => Some((
            "update-copy-backup",
            t("复制备份路径"),
            S::copy_update_backup_path,
        )),
        UpdateStatus::Failed(error) if *error != UpdateError::Unavailable => {
            Some(("settings-releases", t("检查"), S::retry_update))
        }
        UpdateStatus::Idle | UpdateStatus::Current | UpdateStatus::Unpublished => {
            Some(("settings-releases", t("检查"), S::check_updates))
        }
        _ => None,
    };
    let mut header = row()
        .key("settings-update")
        .w_full()
        .min_h(56.0)
        .px(10.0)
        .py(10.0)
        .gap(16.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(5.0)
                .child(
                    label(&title, 13.0, ColorToken::InkHeading)
                        .w_full()
                        .truncate_middle(),
                )
                .child(
                    regular_label(
                        &message,
                        12.0,
                        if failed {
                            ColorToken::StatusDanger
                        } else {
                            ColorToken::InkMuted
                        },
                    )
                    .w_full()
                    .wrap()
                    .role(if failed { "alert" } else { "status" })
                    .local_label(message),
                ),
        );
    if let Some((key, title, action)) = action {
        let disabled = matches!(update, UpdateStatus::Checking);
        let button = zhiji_ui::about_update_button(key, title, disabled);
        header = header.child(if disabled {
            button
        } else {
            button.on_press_tx(action)
        });
    }
    if let UpdateStatus::ManualDownload { download_url, .. } = update {
        let mut links = row().gap(4.0).center_y();
        if let Some(url) = download_url.clone() {
            links = links.child(
                zhiji_ui::about_update_button("update-manual-download", t("下载"), false)
                    .on_press_tx(move |_: &mut S, tx| {
                        let _ = tx.open_url(&url);
                    }),
            );
        }
        header = header.child(
            links.child(
                zhiji_ui::about_update_button("update-open-release", t("打开发行页"), false)
                    .on_press_tx(S::advance_update),
            ),
        );
    }
    let mut content = col().w_full().child(header);
    if state.can_reopen_update_notes() {
        content = content.child(about_row_action(
            "update-read-installed-notes",
            "查看本次更新说明",
            false,
            zhiji_ui::icon(zhiji_ui::Icon::Right, 14.0, ColorToken::InkMuted),
            S::reopen_update_notes,
        ));
    }
    if state.update_waiting() && matches!(update, UpdateStatus::Ready(_)) {
        content = content.child(about_row_action(
            "update-cancel-wait",
            "取消等待重启",
            false,
            zhiji_ui::icon(zhiji_ui::Icon::Close, 13.0, ColorToken::InkMuted),
            S::cancel_restart_wait,
        ));
    }
    if let UpdateStatus::Downloading {
        percent: Some(percent),
        ..
    } = update
    {
        let percent = *percent;
        content = content.child(
            col()
                .key("update-progress")
                .w_full()
                .px(10.0)
                .pb(10.0)
                .gap(6.0)
                .role("progressbar")
                .local_label(format!("{} {percent}%", t("正在下载")))
                .child(
                    el().key("update-progress-track")
                        .w_full()
                        .h(4.0)
                        .radius(2.0)
                        .fill(color(ColorToken::SurfaceHoverStrong))
                        .a11y_hidden()
                        .child(
                            el().w_frac(percent as f32 / 100.0)
                                .h_full()
                                .radius(2.0)
                                .fill(color(ColorToken::Accent)),
                        ),
                ),
        );
    }
    if let Some(path) = update.recovery_path() {
        let path = path.to_string_lossy();
        content = content.child(
            zhiji_ui::regular_label(path.as_ref(), 12.0, ColorToken::InkMuted)
                .key("update-backup-path")
                .w_full()
                .px(10.0)
                .pb(10.0)
                .truncate_middle()
                .label(path.as_ref())
                .help(path.as_ref()),
        );
    }
    let notes = update
        .release()
        .and_then(|release| release.notes.as_deref())
        .and_then(ReleaseNotes::parse);
    if let Some(notes) = notes {
        let open = state.update_notes_open();
        content = content.child(
            about_row_surface(
                "update-notes-toggle",
                if open {
                    "收起更新说明"
                } else {
                    "展开更新说明"
                },
                false,
            )
            .expanded(open)
            .on_press_tx(S::toggle_update_notes)
            .child(
                regular_label(NOTES_TITLE, 12.0, ColorToken::InkBody)
                    .font(zhiji_ui::font(12.0, 600.0))
                    .role("heading")
                    .a11y_hidden(),
            )
            .child(
                zhiji_ui::icon(
                    if open {
                        zhiji_ui::Icon::Up
                    } else {
                        zhiji_ui::Icon::Down
                    },
                    14.0,
                    ColorToken::InkMuted,
                )
                .a11y_hidden(),
            ),
        );
        if open {
            content = content.child(
                col()
                    .key("update-notes")
                    .w_full()
                    .pt(8.0)
                    .px(10.0)
                    .pb(10.0)
                    .child(notes.full::<S>(13.0, 15.0)),
            );
        }
    }
    col()
        .key("settings-update-card")
        .w_full()
        .radius(8.0)
        .fill(color(ColorToken::SurfaceTint))
        .child(content)
}

/// 展开后的更新细节偏好卡片：检查间隔、下载策略、提示与自动重启。
pub(super) fn settings_card<S: PreferencesHost + AboutHost>(state: &S, automatic: bool) -> El {
    let preferences = state.preferences();
    let interval = preferences.update_interval_minutes;
    let interval_options = [
        ("30m", "30 分钟", 30),
        ("1h", "1 小时", 60),
        ("6h", "6 小时", 360),
        ("24h", "24 小时", 1440),
    ];
    let interval_index = interval_options
        .iter()
        .position(|(_, _, v)| *v == interval)
        .unwrap_or(2);
    col()
        .w_full()
        .radius(8.0)
        .fill(color(ColorToken::SurfaceTint))
        .child(
            option_row(
                "检查间隔",
                "settings-update-interval",
                &interval_options,
                interval,
                interval_index,
                |s: &mut S, v| s.change_preference(PreferenceChange::UpdateInterval(v)),
            )
            .opacity(if automatic { 1.0 } else { 0.55 }),
        )
        .child(option_row(
            "自动下载更新",
            "settings-update-download",
            &[("off", "关闭", false), ("on", "开启", true)],
            preferences.auto_download,
            usize::from(preferences.auto_download),
            |s: &mut S, v| s.change_preference(PreferenceChange::AutoDownload(v)),
        ))
        .child(option_row(
            "顶栏更新提示",
            "settings-update-badge",
            &[("off", "关闭", false), ("on", "开启", true)],
            preferences.show_update_badge,
            usize::from(preferences.show_update_badge),
            |s: &mut S, v| s.change_preference(PreferenceChange::ShowUpdateBadge(v)),
        ))
        .child(if state.update_notice_dismissed() {
            let status = if state.confirming_update_snooze() {
                "已隐藏，三天内暂停普通更新提醒"
            } else {
                "更新提示已隐藏"
            };
            row()
                .w_full()
                .min_h(36.0)
                .px(10.0)
                .py(4.0)
                .center_y()
                .gap(10.0)
                .child(
                    regular_label(status, 12.0, ColorToken::InkSecondary)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap()
                        .role("status")
                        .local_label(status),
                )
                .child(
                    zhiji_ui::about_update_button(
                        "settings-update-show-again",
                        t("重新显示"),
                        false,
                    )
                    .label(t("重新显示更新提示"))
                    .on_press_tx(S::restore_update_notice),
                )
        } else {
            el().key("settings-update-restore-placeholder")
        })
        .child(option_row(
            "更新后显示版本说明",
            "settings-update-show-changes",
            &[("off", "关闭", false), ("on", "开启", true)],
            preferences.show_update_changes,
            usize::from(preferences.show_update_changes),
            |s: &mut S, v| s.change_preference(PreferenceChange::ShowUpdateChanges(v)),
        ))
        .child(
            option_row(
                "空闲时自动重启",
                "settings-update-auto-restart",
                &[("off", "关闭", false), ("on", "开启", true)],
                preferences.auto_restart,
                usize::from(preferences.auto_restart),
                |s: &mut S, v| s.change_preference(PreferenceChange::AutoRestart(v)),
            )
            .opacity(if automatic { 1.0 } else { 0.55 }),
        )
}
