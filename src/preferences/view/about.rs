//! 关于页：应用身份、支持入口、配置与诊断目录及开场重播。

use rune::{El, Shape, Tx, canvas, col, el, row};
use zhiji_ui::{ColorToken, color};

use super::{option_row, updates};
use crate::i18n::{LocalizedEl, label, regular_label, t};
use crate::preferences::settings::PreferenceChange;
use crate::preferences::{AboutHost, PreferencesHost};

/// 用身份页头、支持入口和本地维护分组呈现关于页。
pub(super) fn render<S: PreferencesHost + AboutHost>(state: &S, reduced_motion: bool) -> El {
    let app_info = col().w_full().child(
        row()
            .key("settings-version")
            .w_full()
            .h(64.0)
            .px(10.0)
            .center_y()
            .gap(10.0)
            .child(
                state
                    .app_icon()
                    .map_or_else(el, |icon| el().pixels(icon.pixels()))
                    .size(36.0, 36.0)
                    .a11y_hidden(),
            )
            .child(
                col()
                    .grow(1.0)
                    .gap(2.0)
                    .child(label("知几", 13.0, ColorToken::InkHeading))
                    .child(
                        row()
                            .gap(4.0)
                            .center_y()
                            .child(regular_label(
                                format!("版本 {}", env!("CARGO_PKG_VERSION")),
                                12.0,
                                ColorToken::InkMuted,
                            ))
                            .child(
                                zhiji_ui::IconButton::new(
                                    "settings-copy-app-info",
                                    t("复制版本与系统信息"),
                                    zhiji_ui::icon(
                                        zhiji_ui::Icon::Copy,
                                        14.0,
                                        ColorToken::InkMuted,
                                    ),
                                )
                                .size(24.0)
                                .on_press_tx(S::copy_app_info)
                                .build(),
                            ),
                    ),
            ),
    );
    let automatic = state.preferences().automatic_updates;
    let app_info = app_info.child(
        option_row(
            "自动更新",
            "settings-automatic-updates",
            &[("off", "关闭", false), ("on", "开启", true)],
            automatic,
            usize::from(automatic),
            |state: &mut S, enabled| {
                state.change_preference(PreferenceChange::AutomaticUpdates(enabled))
            },
        )
        .child(
            zhiji_ui::IconButton::new(
                "update-settings-toggle",
                t("更新偏好"),
                zhiji_ui::icon(
                    if state.update_settings_open() {
                        zhiji_ui::Icon::Up
                    } else {
                        zhiji_ui::Icon::Down
                    },
                    12.0,
                    ColorToken::InkMuted,
                ),
            )
            .size(22.0)
            .on_press_tx(S::toggle_update_settings)
            .build()
            .expanded(state.update_settings_open())
            .pin(Some(78.0), Some(8.0), None, None),
        ),
    );
    let content = col()
        .w_full()
        .gap(12.0)
        .child(app_info)
        .child(updates::status_card::<S>(state));
    let content = if state.update_settings_open() {
        content.child(updates::settings_card::<S>(state, automatic))
    } else {
        content
    };
    content
        .child(
            col()
                .w_full()
                .radius(8.0)
                .fill(color(ColorToken::SurfaceTint))
                .child(about_row_action(
                    "settings-help",
                    "使用帮助",
                    false,
                    zhiji_ui::icon(zhiji_ui::Icon::Right, 16.0, ColorToken::InkMuted),
                    S::show_help,
                ))
                .child(about_row_action(
                    "settings-feedback",
                    "反馈问题",
                    false,
                    zhiji_ui::icon(zhiji_ui::Icon::Arrow, 16.0, ColorToken::InkMuted),
                    S::open_feedback,
                )),
        )
        .child(
            col()
                .w_full()
                .radius(8.0)
                .fill(color(ColorToken::SurfaceTint))
                .child(
                    col()
                        .key("settings-config-location")
                        .w_full()
                        .px(10.0)
                        .py(10.0)
                        .gap(8.0)
                        .child(regular_label("配置目录", 13.0, ColorToken::InkHeading))
                        .child(
                            // 路径按原值显示，不能经过界面用字转换。
                            zhiji_ui::regular_label(
                                crate::preferences::settings::config_location_label(),
                                12.0,
                                ColorToken::InkMuted,
                            )
                            .w_full()
                            .truncate_middle()
                            .help(crate::preferences::settings::config_location_label()),
                        ),
                )
                .child(diagnostic_options(state))
                .child(replay_button::<S>(reduced_motion)),
        )
        .child(
            row()
                .key("settings-license")
                .w_full()
                .px(10.0)
                .justify_between()
                .child(regular_label("许可证", 12.0, ColorToken::InkMuted))
                .child(regular_label("MIT", 12.0, ColorToken::InkMuted)),
        )
}

/// 以整行命中区域呈现导航或低频操作，不叠加按钮表面。
pub(super) fn about_row_surface(key: &'static str, title: &str, disabled: bool) -> El {
    let surface = row()
        .key(key)
        .w_full()
        .h(40.0)
        .px(10.0)
        .center_y()
        .justify_between()
        .radius(5.0)
        .focus_ring(2.0, 1.0, color(ColorToken::Accent))
        .role("button")
        .local_label(title)
        .focusable(!disabled)
        .disabled(disabled);
    if disabled {
        surface
    } else {
        zhiji_ui::hover_feedback(
            surface
                .hover(color(ColorToken::SurfaceHoverStrong))
                .press(color(ColorToken::SurfacePressed)),
        )
    }
}

/// 组装整行入口的标题、尾部图标和动作。
pub(super) fn about_row_action<S: AboutHost>(
    key: &'static str,
    title: &'static str,
    disabled: bool,
    trailing: El,
    action: fn(&mut S, &mut Tx),
) -> El {
    let button = about_row_surface(key, title, disabled)
        .child(
            regular_label(
                title,
                13.0,
                if disabled {
                    ColorToken::InkDisabledFaint
                } else {
                    ColorToken::InkHeading
                },
            )
            .a11y_hidden(),
        )
        .child(trailing.a11y_hidden());
    if disabled {
        button
    } else {
        button.on_press_tx(action)
    }
}

/// 无边框文字操作，与整行入口保持一致的焦点和按压反馈。
fn about_action<S: AboutHost>(
    key: &'static str,
    title: impl Into<String>,
    disabled: bool,
    action: fn(&mut S, &mut Tx),
) -> El {
    let title = title.into();
    let button = el()
        .key(key)
        .size(84.0, 28.0)
        .radius(5.0)
        .focus_ring(2.0, 1.0, color(ColorToken::Accent))
        .role("button")
        .local_label(&title)
        .focusable(!disabled)
        .disabled(disabled)
        .center()
        .child(
            regular_label(
                title.clone(),
                13.0,
                if disabled {
                    ColorToken::InkDisabledFaint
                } else {
                    ColorToken::Accent
                },
            )
            .a11y_hidden(),
        );
    if disabled {
        button
    } else {
        zhiji_ui::hover_feedback(
            button
                .hover(color(ColorToken::SurfaceHoverStrong))
                .press(color(ColorToken::SurfacePressed))
                .on_press_tx(action),
        )
    }
}

/// 将诊断目录操作收拢为一行，失败时才显示可恢复的提示。
fn diagnostic_options<S: AboutHost>(state: &S) -> El {
    let diagnostics = state.diagnostics();
    let available = diagnostics.directory.is_some();
    let mut content = col().w_full().child(
        row()
            .key("settings-diagnostics")
            .w_full()
            .h(40.0)
            .px(10.0)
            .center_y()
            .justify_between()
            .child(regular_label("诊断日志", 13.0, ColorToken::InkHeading))
            .child(
                row()
                    .gap(4.0)
                    .center_y()
                    .child(about_action(
                        "settings-open-diagnostics",
                        if diagnostics.opening {
                            "打开中…"
                        } else {
                            "打开目录"
                        },
                        !available || diagnostics.opening,
                        S::open_diagnostics,
                    ))
                    .child(
                        zhiji_ui::IconButton::new(
                            "settings-copy-diagnostics",
                            t("复制诊断目录"),
                            zhiji_ui::icon(zhiji_ui::Icon::Copy, 14.0, ColorToken::InkMuted),
                        )
                        .size(24.0)
                        .disabled(!available)
                        .on_press_tx(S::copy_diagnostics_path)
                        .build(),
                    ),
            ),
    );
    if let Some(error) = diagnostics.error {
        content = content.child(
            zhiji_ui::regular_label(crate::i18n::message(error), 12.0, ColorToken::StatusDanger)
                .key("settings-diagnostics-error")
                .w_full()
                .px(10.0)
                .pb(8.0)
                .role("alert"),
        );
    }
    content
}

/// 创建开场重播按钮，禁用时不绑定动作。
fn replay_button<S: AboutHost>(disabled: bool) -> El {
    let ink = if disabled {
        ColorToken::InkDisabledFaint
    } else {
        ColorToken::InkBody
    };
    let icon = Shape::default().fill(
        vec![[3.5, 2.5], [10.0, 6.5], [3.5, 10.5]],
        color(if disabled { ink } else { ColorToken::Accent }),
    );
    about_row_action(
        "settings-replay-launch",
        "重播开场动画",
        disabled,
        canvas(icon).size(13.0, 13.0),
        S::replay_launch,
    )
    .local_label(if disabled {
        "重播开场动画（减少动态效果已开启）"
    } else {
        "重播开场动画"
    })
    .local_help(if disabled {
        "减少动态效果已开启"
    } else {
        "重播开场动画"
    })
}
