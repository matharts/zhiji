//! 应用标题栏的业务组合。
use crate::app::AppState;
use crate::i18n::{label, t};
use crate::updates::{DownloadActivity, UpdateStatus};
use rune::{Anim, ChromeInsets, Color, Curve, Easing, Edge, El, Transition, el, row};
use zhiji_ui::{ColorToken, Icon, IconButton, color, icon, regular_label};

pub(super) const DIVINATION_TRIGGER: &str = "divination-toggle";

const UPDATE_DISMISS_WIDTH: f32 = 14.0;
const UPDATE_DISMISS_GAP: f32 = 1.0;
const UPDATE_ENTRY_TRAILING: f32 = UPDATE_DISMISS_GAP + UPDATE_DISMISS_WIDTH;
const UPDATE_DIVIDER_TRAILING: f32 = 11.0;

/// 无头截图统一按 macOS 标题栏控件占位，避免基准随运行平台改变。
const HEADLESS_LEADING: f32 =
    16.0 + 2.0 * rune::Chrome::TRAFFIC_PITCH + rune::Chrome::TRAFFIC_LIGHT;

/// 按原生标题栏安全区组合应用名称、取数、布局及设置入口。
pub(super) fn render(
    state: &AppState,
    chrome: ChromeInsets,
    columns: super::WorkspaceColumns,
    draft_status: Option<crate::app::files::RestartDraftStatus>,
) -> El {
    let workspace = &state.workspace;
    let leading = if rune::tooling::is_headless() {
        HEADLESS_LEADING
    } else {
        chrome.leading
    };
    let mut actions = row().gap(3.0).center_y();
    if workspace.has_comments() {
        actions = actions.child(
            IconButton::new(
                super::comments::TOGGLE,
                t("草稿批注"),
                icon(Icon::List, 16.0, ColorToken::InkNavigation),
            )
            .size(27.0)
            .on_press_tx(|state: &mut AppState, tx| {
                state.workspace.toggle_comments();
                tx.instant();
            })
            .build()
            .tab_index(1)
            .expanded(workspace.comments_visible()),
        );
    }
    if !workspace.presentation().sidebar_collapsed() {
        actions = actions
            .child(
                IconButton::new(
                    "date-source-toggle",
                    t("日期取数"),
                    icon(Icon::Calendar, 16.0, ColorToken::InkNavigation),
                )
                .size(27.0)
                .on_press_tx(|state: &mut AppState, _tx| {
                    state.workspace.open_input_editor();
                })
                .build()
                .tab_index(2),
            )
            .child(
                IconButton::new(
                    DIVINATION_TRIGGER,
                    t("紫占"),
                    icon(Icon::Sparkles, 16.0, ColorToken::InkNavigation),
                )
                .size(27.0)
                .on_press_tx(|state: &mut AppState, tx| {
                    state.workspace.open_divination_menu();
                    tx.instant();
                })
                .build()
                .tab_index(3)
                .expanded(workspace.divination_menu().is_some()),
            )
            .child(
                IconButton::new(
                    "layout-toggle",
                    t("双列布局"),
                    icon(
                        if workspace.presentation().two_columns() {
                            Icon::Columns
                        } else {
                            Icon::List
                        },
                        16.0,
                        ColorToken::InkNavigation,
                    ),
                )
                .size(27.0)
                .help(t(if workspace.presentation().two_columns() {
                    "切换为单列布局"
                } else {
                    "切换为双列布局"
                }))
                .on_press_tx(|state: &mut AppState, tx| {
                    let two_columns = !state.workspace.presentation().two_columns();
                    state.workspace.set_columns(two_columns);
                    tx.animated();
                })
                .build()
                .role("checkbox")
                .tab_index(4)
                .checked(workspace.presentation().two_columns()),
            );
    }
    let toggle = IconButton::new(
        "toggle-sidebar",
        t(if workspace.presentation().sidebar_collapsed() {
            "展开右侧面板"
        } else {
            "收起右侧面板"
        }),
        icon(Icon::Sidebar, 16.0, ColorToken::InkNavigation),
    )
    .size(27.0)
    .on_press_tx(|state: &mut AppState, tx| {
        state.workspace.toggle_sidebar();
        tx.motion(super::SIDEBAR_MOTION);
    })
    .build()
    .tab_index(5)
    .expanded(!workspace.presentation().sidebar_collapsed());
    actions = actions.child(toggle).child(
        IconButton::new(
            "night-mode",
            t(if workspace.night_mode() {
                "切换到日间模式"
            } else {
                "切换到夜晚模式"
            }),
            icon(
                if workspace.night_mode() {
                    Icon::Sun
                } else {
                    Icon::Moon
                },
                16.0,
                ColorToken::InkNavigation,
            ),
        )
        .size(27.0)
        .on_press_tx(|state: &mut AppState, tx| {
            state.toggle_appearance();
            tx.instant();
        })
        .build()
        .tab_index(6),
    );
    actions = actions.child(
        IconButton::new(
            "open-settings",
            t("设置"),
            icon(Icon::Settings, 16.0, ColorToken::InkNavigation),
        )
        .size(27.0)
        .on_press_tx(|state: &mut AppState, tx| {
            let collapsed = state.workspace.presentation().sidebar_collapsed();
            if collapsed {
                state.workspace.toggle_sidebar();
            }
            state
                .workspace
                .set_settings_open(collapsed || !state.workspace.presentation().settings_open());
            if collapsed {
                tx.motion(super::SIDEBAR_MOTION);
            } else {
                tx.animated();
            }
        })
        .build()
        .tab_index(7),
    );
    let window_width = columns.chart_width / columns.chart_fraction;
    let document_label = state.document_label();
    let collapsed = workspace.presentation().sidebar_collapsed();
    let settings_open = workspace.presentation().settings_open() && !collapsed;
    let tool_count = 3 + if collapsed { 0 } else { 3 } + usize::from(workspace.has_comments());
    let tools_width = (27 * tool_count + 3 * (tool_count - 1)) as f32;
    let update_right = window_width
        - chrome.trailing
        - 24.0
        - tools_width
        - UPDATE_ENTRY_TRAILING
        - 1.0
        - UPDATE_DIVIDER_TRAILING;
    let title_start = leading + 19.0 + 16.0 + 7.0;
    let settings_width = || 27.0 + 6.0 + text_width(&t("设置"), 14.0, 600.0).ceil();
    let available_update_width = || {
        let mut occupied = title_start + text_width(&document_label, 13.0, 400.0).ceil().min(300.0);
        if settings_open {
            occupied = occupied.max(columns.chart_width + 8.0 + settings_width());
        }
        update_right - occupied - 8.0
    };
    let mut settings_spacer = el().w_frac(columns.chart_fraction()).h_full();
    let mut max_title_width = 300.0;
    if let Some((update, button_width)) = update_button(state, available_update_width) {
        let update_left = update_right - button_width;
        let mut title_end = update_left;
        if settings_open {
            // 紧凑图标占满剩余空间时，让返回键与标题一起左移，留出独立的点击区。
            let spacer = (update_left - 8.0 - settings_width() - 8.0).max(0.0);
            settings_spacer = settings_spacer.max_w(spacer);
            title_end = columns.chart_width.min(spacer) + 8.0;
        }
        max_title_width = (title_end - 8.0 - title_start).clamp(0.0, 300.0);
        let entry = if state.restart_feedback_label().is_some()
            || state.updates.waiting()
            || matches!(state.updates.status(), UpdateStatus::Installing)
        {
            // 重启反馈和随后的等待共用节点，避免入口动画裁切文字和点击区。
            el().key("titlebar-restart-entry")
                .transition(Transition::none())
        } else {
            el().key("titlebar-update-entry")
                .transition(Transition::reveal(Edge::Leading).combined(Transition::opacity()))
                .transition_motion(Curve::tween(0.3, Easing::EASE_OUT), Anim::INSTANT)
                .enter_in_instant()
        };
        actions = row()
            .center_y()
            .child(entry.child(update))
            .child(
                el().size(1.0, 14.0)
                    .mr(UPDATE_DIVIDER_TRAILING)
                    .fill(color(ColorToken::Border))
                    .a11y_hidden(),
            )
            .child(actions);
    }
    let mut app_icon = state
        .app_icon
        .as_ref()
        .map_or_else(el, |icon| el().size(16.0, 16.0).pixels(icon.pixels()))
        .a11y_hidden();
    let mut inline_status = None;
    if let Some(status) = draft_status {
        let (indicator, width) = restart_save_status(status, max_title_width);
        if max_title_width >= width + 7.0 {
            max_title_width -= width + 7.0;
            inline_status = Some(indicator);
        } else {
            app_icon = indicator;
        }
    }
    let mut identity = row()
        .key("app-identity")
        .gap(7.0)
        .center_y()
        .h(28.0)
        .child(app_icon)
        .child(
            regular_label(document_label, 13.0, ColorToken::InkBody)
                .key("document-title")
                .max_w(max_title_width)
                .truncate_middle()
                .help(
                    state
                        .document
                        .path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| t("知几")),
                ),
        );
    if let Some(status) = inline_status {
        identity = identity.child(status);
    }
    el().key("app-titlebar")
        .w_full()
        .h(super::TITLEBAR_HEIGHT)
        .absolute(0.0, 0.0)
        .child(
            el().w_frac(columns.chart_fraction())
                .h_full()
                // 侧栏收起时命盘外侧留白可能延伸到窗口拖动区域。
                .fill(color(ColorToken::Window).alpha(
                    if workspace.presentation().sidebar_collapsed() {
                        0.0
                    } else {
                        1.0
                    },
                ))
                .window_drag(),
        )
        .child(identity.window_drag().absolute(leading + 19.0, 8.0))
        .child(if settings_open {
            row()
                .instant_changes()
                .w_full()
                .h(27.0)
                .absolute(0.0, 8.0)
                .child(settings_spacer)
                .child(
                    row()
                        .grow(1.0)
                        .pl(8.0)
                        .gap(6.0)
                        .center_y()
                        .child(crate::preferences::view::close_button::<AppState>())
                        .child(label("设置", 14.0, ColorToken::InkHeading)),
                )
        } else {
            el()
        })
        .child(actions.pin(None, Some(8.0), Some(chrome.trailing + 24.0), None))
}

fn text_width(value: &str, size: f32, weight: f32) -> f32 {
    rune::text::measure(value, &[], zhiji_ui::font(size, weight), None).0
}

/// 文件名和保存回执共用原有宽度。空间紧张时仅保留图标及可访问名称。
fn restart_save_status(status: crate::app::files::RestartDraftStatus, space: f32) -> (El, f32) {
    use crate::app::files::RestartDraftStatus;
    let (symbol, caption, description) = match status {
        RestartDraftStatus::Saving => (Icon::More, "保存中", "正在保存草稿"),
        RestartDraftStatus::Saved => (Icon::Check, "已保存", "草稿已保存"),
    };
    let mark_size = 16.0;
    let mut status = row()
        .key("restart-draft-status")
        .gap(4.0)
        .center_y()
        .role("status")
        .label(t(description))
        .help(t(description))
        .child(
            el().size(mark_size, mark_size)
                .radius(mark_size / 2.0)
                .fill(color(ColorToken::AccentSurface))
                .center()
                .child(icon(symbol, 13.0, ColorToken::Accent))
                .a11y_hidden(),
        );
    let caption = t(caption);
    let full_width = mark_size + 4.0 + text_width(&caption, 12.0, 400.0).ceil();
    if space >= full_width + 48.0 {
        status = status.child(regular_label(caption, 12.0, ColorToken::InkSecondary).a11y_hidden());
        (status, full_width)
    } else {
        (status, mark_size)
    }
}

/// 给文字、图标及圆角留足实际空间后才展开，不足时继续使用同一位置的图标。
fn update_button(state: &AppState, available_width: impl FnOnce() -> f32) -> Option<(El, f32)> {
    let updates = &state.updates;
    let downloading = matches!(updates.status(), UpdateStatus::Downloading { .. });
    let feedback = state.restart_feedback_label();
    let busy = feedback.is_some()
        || downloading
        || updates.refreshing()
        || matches!(updates.status(), UpdateStatus::Installing);
    if feedback.is_none()
        && (downloading && !updates.foreground_download || !busy && updates.quiet())
    {
        return None;
    }
    let (title, help, glyph, accent) = match state.updates.status() {
        _ if let Some(label) = feedback => {
            (t(label), t(label), Icon::UpdateRestart, ColorToken::Accent)
        }
        UpdateStatus::Failed(crate::updates::UpdateError::Unavailable) => return None,
        UpdateStatus::Checking if updates.refreshing() => (
            t(updates.checking_label()),
            t("正在确认更新版本"),
            if updates.download_requested() {
                Icon::UpdateDownloadStart
            } else {
                Icon::UpdateDownload
            },
            ColorToken::Accent,
        ),
        UpdateStatus::Failed(_) if updates.retry_install() => (
            t("更新失败"),
            updates.failure_help(&t("点击重新安装已下载的版本")),
            Icon::UpdateFailed,
            ColorToken::StatusDanger,
        ),
        UpdateStatus::ManualDownload {
            release, reason, ..
        } => (
            t("手动下载更新"),
            format!(
                "{} · {} · {}",
                release.version,
                t(reason.guidance()),
                t("点击打开官方下载页")
            ),
            Icon::Update,
            ColorToken::Accent,
        ),
        UpdateStatus::Available(release) => (
            t("下载并重启"),
            format!(
                "{} {}{} · {}",
                t("下载"),
                release.version,
                updates
                    .package_size()
                    .map(|n| format!(" · {:.1} MB", n as f64 / 1e6))
                    .unwrap_or_default(),
                t("完成后重启")
            ),
            Icon::UpdateAvailable,
            ColorToken::Accent,
        ),
        UpdateStatus::Downloading {
            release,
            percent,
            activity,
        } => {
            let glyph = match activity {
                DownloadActivity::CheckingSize => Icon::UpdateCheckSize,
                DownloadActivity::Unpacking => Icon::UpdateUnpack,
                DownloadActivity::Verifying => Icon::UpdateVerify,
                DownloadActivity::Starting if percent.unwrap_or(0) == 0 => {
                    Icon::UpdateDownloadStart
                }
                DownloadActivity::Starting
                | DownloadActivity::Receiving(_)
                | DownloadActivity::Reconnecting => {
                    percent.map_or(Icon::UpdateDownloadStart, Icon::UpdateProgress)
                }
            };
            let title = t(activity.titlebar_label(*percent));
            (
                title.clone(),
                format!("{} · {title}", release.version),
                glyph,
                ColorToken::Accent,
            )
        }
        UpdateStatus::Ready(release) if updates.waiting() => (
            t("等待重启"),
            format!(
                "{} · {} · {}",
                release.version,
                t(state.restart_blocker().unwrap_or("即将重启")),
                t("点击立即重启")
            ),
            Icon::UpdateWaiting,
            ColorToken::Accent,
        ),
        UpdateStatus::Ready(release) => (
            t("查看更新"),
            format!(
                "{} {} · {}",
                t("已下载"),
                release.version,
                t(if release.notes.is_some() {
                    "查看更新说明"
                } else {
                    "查看重启选项"
                })
            ),
            Icon::UpdateReady,
            ColorToken::Accent,
        ),
        UpdateStatus::Installing if updates.installing_on_quit => return None,
        UpdateStatus::Installing => (
            t("正在重启"),
            t("正在安装更新并重启"),
            Icon::UpdateRestart,
            ColorToken::Accent,
        ),
        UpdateStatus::Failed(_) if updates.retry_download() => (
            t("更新"),
            updates.failure_help(&t("点击重新下载并重启")),
            Icon::Update,
            ColorToken::Accent,
        ),
        UpdateStatus::Failed(_) if updates.status().recovery_path().is_none() => return None,
        UpdateStatus::Failed(_) => (
            t("更新异常"),
            t(state.updates.status().message().unwrap_or_default()),
            Icon::UpdateFailed,
            ColorToken::StatusDanger,
        ),
        _ => return None,
    };
    let tint = color(accent);
    let surface = if accent == ColorToken::StatusDanger {
        tint.alpha(0.12)
    } else {
        color(ColorToken::AccentSurface)
    };
    let detail = match state.updates.status() {
        _ if let Some(label) = feedback => Some(t(label)),
        UpdateStatus::Downloading {
            percent, activity, ..
        } => Some(t(activity.titlebar_label(*percent))),
        UpdateStatus::ManualDownload { .. }
        | UpdateStatus::Available(_)
        | UpdateStatus::Ready(_) => Some(t(if updates.waiting() {
            "等待重启"
        } else {
            "更新"
        })),
        UpdateStatus::Failed(_) if updates.retry_download() => Some(t("更新")),
        UpdateStatus::Checking if updates.refreshing() => Some(t(updates.checking_label())),
        UpdateStatus::Failed(_) if updates.retry_install() => Some(t("更新失败")),
        UpdateStatus::Installing => Some(t("正在重启…")),
        _ => None,
    };
    const ICON_SIZE: f32 = 16.0;
    const ICON_GAP: f32 = 5.0;
    const SIDE_INSET: f32 = 7.0;
    let mut face_width = 22.0;
    let mut slot_width = face_width;
    let detail = detail.filter(|text| {
        let available = available_width() - 5.0;
        let needed = ICON_SIZE + ICON_GAP + text_width(text, 12.0, 400.0) + 2.0 * SIDE_INSET;
        if needed > available {
            return false;
        }
        // 宽裕时保留稳定槽宽，窄时用实际文字宽度，数字变化不推动右侧工具。
        let stable: f32 = if busy {
            132.0
        } else if updates.waiting() || updates.retry_install() {
            90.0
        } else {
            60.0
        };
        face_width = needed;
        slot_width = needed
            .max(stable * state.workspace.ui_scale().factor())
            .min(available);
        true
    });
    let face = |fill, ink| {
        let mut body = row()
            .gap(ICON_GAP)
            .size(face_width, 22.0)
            .radius(11.0)
            .center()
            .fill(fill)
            .child(icon(glyph, ICON_SIZE, ink));
        if let Some(text) = &detail {
            body = body.child(regular_label(text, 12.0, ink));
        }
        body.a11y_hidden()
    };
    let content = face(surface, accent).child(
        face(tint, ColorToken::InkOnPrimary)
            .absolute(0.0, 0.0)
            .group_opacity(0.0, 1.0),
    );
    let button_width = slot_width + 5.0;
    let button = IconButton::new("titlebar-update", title, content)
        .size(27.0)
        .radius(13.5)
        .help(help)
        .disabled(busy)
        .on_press_tx(AppState::open_titlebar_update)
        .build()
        .w(button_width)
        .justify_end()
        .pr(2.5)
        .hover_group()
        .hover(Color::TRANSPARENT)
        .press(Color::TRANSPARENT)
        .focus_ring(2.0, 1.0, color(ColorToken::Accent))
        .tab_index(1);
    if busy {
        return Some((button.opacity(0.78).mr(UPDATE_ENTRY_TRAILING), button_width));
    }
    let dismiss = IconButton::new(
        "titlebar-update-hide",
        t("隐藏三天"),
        icon(Icon::Close, 9.0, ColorToken::InkMuted),
    )
    .size(UPDATE_DISMISS_WIDTH)
    .radius(7.0)
    .help(t("隐藏此版本，三天内暂停普通更新提示"))
    .on_press_tx(AppState::snooze_update)
    .build()
    .tab_index(1)
    .fill(color(ColorToken::Canvas))
    .pin(None, Some(0.0), Some(0.0), None)
    .group_opacity(0.0, 1.0);
    Some((
        el().size(button_width + UPDATE_ENTRY_TRAILING, 27.0)
            .hover_group()
            .child(button)
            .on_secondary_press(|s: &mut AppState, _, tx| s.snooze_update(tx))
            .child(dismiss),
        button_width,
    ))
}
