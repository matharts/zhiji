//! 当前命盘旁的设置分类导航和偏好界面。

use rune::{
    Curve, Easing, El, LineCap, ScrollSpec, Shape, Spring, Transition, Tx, canvas, col, el, row,
};

use super::color_editor::ColorTarget;
use super::color_editor::view::{color_controls, color_reset};
use super::settings::{
    AppearanceMode, ChineseVariant, DateModePreference, ExportScale, MotionMode, PreferenceChange,
    UiScale,
};
use super::{AboutHost, Category, ColorEditorHost, PreferencesHost};
use crate::chart::InwardLabelPosition;
use crate::chart::SealPreset;
use crate::i18n::{LocalizedEl, label, regular_label, t};
use crate::updates::UpdateStatus;
use crate::updates::notes::{NOTES_TITLE, ReleaseNotes};
use zhiji_ui::{Button, ChoiceOption, ColorToken, Segmented, color};

/// 创建返回排盘信息的按钮，关闭设置时由宿主结束临时编辑。
pub(crate) fn close_button<S: PreferencesHost>() -> El {
    let arrow = Shape::default()
        .stroke_with(
            vec![[9.0, 3.5], [4.5, 8.0], [9.0, 12.5]],
            false,
            1.16,
            LineCap::Round,
            color(ColorToken::InkNavigation),
        )
        .stroke_with(
            vec![[4.5, 8.0], [12.5, 8.0]],
            false,
            1.16,
            LineCap::Round,
            color(ColorToken::InkNavigation),
        );
    zhiji_ui::IconButton::new(
        "settings-back",
        t("返回排盘信息"),
        canvas(arrow).size(16.0, 16.0).a11y_hidden(),
    )
    .size(27.0)
    .on_press_tx(|state: &mut S, tx| {
        state.set_settings_open(false);
        tx.animated();
    })
    .build()
    .instant_changes()
}

/// 组合当前设置分类及内容，并遵循减少动态效果选项。
pub(crate) fn render<S: PreferencesHost + AboutHost + ColorEditorHost>(
    state: &S,
    reduced_motion: bool,
) -> El {
    let content = match state.settings_category() {
        Category::General => col()
            .key("settings-general")
            .w_full()
            .transition(Transition::none())
            .child(general_options(state)),
        Category::Appearance => col()
            .key("settings-appearance")
            .w_full()
            .transition(Transition::none())
            .child(appearance_options(state)),
        Category::Chart => col()
            .key("settings-chart")
            .w_full()
            .transition(Transition::none())
            .child(chart_options(state)),
        Category::About => col()
            .key("settings-about")
            .w_full()
            .instant_changes()
            .transition(Transition::none())
            .child(about_options(state, reduced_motion)),
    };
    col()
        .key("settings-panel")
        .transition(Transition::none())
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .fill(color(ColorToken::Canvas))
        .px(18.0)
        .pt(52.0)
        .pb(20.0)
        .child(categories(state))
        .child(
            el().key("settings-content-stage")
                .w_full()
                .min_h(0.0)
                .transition(Transition::none())
                .child(content.mt(14.0)),
        )
}

/// 构建设置分类单选导航和跟随选中的背景。
fn categories<S: PreferencesHost>(state: &S) -> El {
    let selected = state.settings_category().index();
    let mut categories = row()
        .key("settings-categories")
        .size(208.0, 28.0)
        .padding(2.0)
        .gap(4.0)
        .radius(6.0)
        .fill(color(ColorToken::Canvas))
        .role("radiogroup")
        .local_label("设置分类")
        .focus_group()
        .transition(Transition::none())
        .child(
            el().key("settings-category-indicator")
                .absolute(2.0, 2.0)
                .size(48.0, 24.0)
                .radius(5.0)
                .fill(color(ColorToken::SurfaceActive))
                .offset(selected as f32 * 52.0, 0.0)
                .offset_motion(Curve::tween(0.16, Easing::EASE_OUT))
                .transition(Transition::none())
                .a11y_hidden(),
        );
    for (category, key, title) in [
        (Category::General, "settings-category-general", "常规"),
        (Category::Appearance, "settings-category-appearance", "外观"),
        (Category::Chart, "settings-category-chart", "排盘"),
        (Category::About, "settings-category-about", "关于"),
    ] {
        let is_selected = state.settings_category() == category;
        let title = t(title);
        categories = categories.child(
            ChoiceOption::new(key, title.clone(), is_selected)
                .neutral()
                .size(48.0, 24.0)
                .radius(5.0)
                .borderless()
                .group_indicator()
                .content(regular_label(
                    title,
                    13.0,
                    if is_selected {
                        ColorToken::InkHeading
                    } else {
                        ColorToken::InkMuted
                    },
                ))
                .on_select_tx(move |state: &mut S, tx| {
                    state.set_settings_category(category);
                    tx.color_motion(Spring::new(0.12, 0.0));
                })
                .build()
                .transition(Transition::none()),
        );
    }
    categories
}

/// 组合导出倍率、布局恢复和恢复默认等常规偏好。
fn general_options<S: PreferencesHost>(state: &S) -> El {
    let preferences = state.preferences();
    let card = col()
        .transition(Transition::none())
        .w_full()
        .radius(8.0)
        .fill(color(ColorToken::SurfaceTint))
        .child(option_row(
            "图片倍率",
            "setting-export-scale",
            &[
                ("base", "1×", ExportScale::Base),
                ("high", "2×", ExportScale::High),
                ("ultra", "3×", ExportScale::Ultra),
            ],
            preferences.workspace.export_scale,
            preferences.workspace.export_scale.index(),
            |state: &mut S, value| state.change_preference(PreferenceChange::ExportScale(value)),
        ))
        .child(option_row(
            "恢复上次布局",
            "setting-restore-layout",
            &[("off", "关闭", false), ("on", "开启", true)],
            preferences.workspace.restore_layout,
            usize::from(preferences.workspace.restore_layout),
            |state: &mut S, value| state.change_preference(PreferenceChange::RestoreLayout(value)),
        ));
    card.child(
        reset_action::<S>(state)
            .instant_changes()
            .transition(Transition::none()),
    )
}

/// 组合外观、动效、字号、盘面配色和来因印章设置。
fn appearance_options<S: PreferencesHost + ColorEditorHost>(state: &S) -> El {
    let preferences = state.preferences();
    col()
        .transition(Transition::none())
        .w_full()
        .radius(8.0)
        .fill(color(ColorToken::SurfaceTint))
        .child(option_row(
            "界面外观",
            "setting-appearance",
            &[
                ("system", "跟随系统", AppearanceMode::System),
                ("light", "浅色", AppearanceMode::Light),
                ("dark", "深色", AppearanceMode::Dark),
            ],
            preferences.workspace.appearance,
            preferences.workspace.appearance.index(),
            |state: &mut S, value| state.change_preference(PreferenceChange::Appearance(value)),
        ))
        .child(option_row(
            "动态效果",
            "setting-motion",
            &[
                ("system", "跟随系统", MotionMode::System),
                ("on", "开启", MotionMode::On),
                ("off", "关闭", MotionMode::Off),
            ],
            preferences.workspace.motion,
            preferences.workspace.motion.index(),
            |state: &mut S, value| state.change_preference(PreferenceChange::Motion(value)),
        ))
        .child(option_row(
            "界面字号",
            "setting-ui-scale",
            &[
                ("base", "100%", UiScale::Base),
                ("medium", "110%", UiScale::Medium),
                ("large", "125%", UiScale::Large),
            ],
            preferences.workspace.ui_scale,
            preferences.workspace.ui_scale.index(),
            |state: &mut S, value| state.change_preference(PreferenceChange::UiScale(value)),
        ))
        .child(option_row(
            "界面简繁体",
            "setting-chinese-variant",
            &[
                ("simplified", "简体", ChineseVariant::Simplified),
                ("traditional", "繁体", ChineseVariant::Traditional),
            ],
            preferences.workspace.chinese_variant,
            preferences.workspace.chinese_variant.index(),
            |state: &mut S, value| state.change_preference(PreferenceChange::ChineseVariant(value)),
        ))
        .child(option_row(
            "命盘简繁体",
            "setting-chart-chinese-variant",
            &[
                ("simplified", "简体", ChineseVariant::Simplified),
                ("traditional", "繁体", ChineseVariant::Traditional),
            ],
            preferences.workspace.chart_chinese_variant,
            preferences.workspace.chart_chinese_variant.index(),
            |state: &mut S, value| {
                state.change_preference(PreferenceChange::ChartChineseVariant(value))
            },
        ))
        .child(option_row(
            "向心标记位置",
            "setting-inward-label-position",
            &[
                ("beside-tip", "箭尖旁", InwardLabelPosition::BesideTip),
                ("inline", "线身内", InwardLabelPosition::Inline),
            ],
            preferences.workspace.inward_label_position,
            usize::from(preferences.workspace.inward_label_position == InwardLabelPosition::Inline),
            |state: &mut S, value| {
                state.change_preference(PreferenceChange::InwardLabelPosition(value))
            },
        ))
        .child(
            row()
                .instant_changes()
                .transition(Transition::none())
                .w_full()
                .h(40.0)
                .px(10.0)
                .center_y()
                .justify_between()
                .child(regular_label("盘面配色", 13.0, ColorToken::InkHeading))
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(color_controls(state))
                        .child(color_reset::<S>()),
                ),
        )
        .child(seal_options(state))
}

/// 在外观页显示传统色预设，以日夜实际印底标识选项。
fn seal_options<S: PreferencesHost + ColorEditorHost>(state: &S) -> El {
    let night = zhiji_ui::is_night();
    let appearance = state.preferences().workspace.seal_appearance;
    let custom_open = state.color_editor().active_target() == Some(ColorTarget::Seal);
    let mut presets = col()
        .key("seal-presets")
        .w_full()
        .gap(6.0)
        .role("radiogroup")
        .local_label("来因印章配色预设")
        .focus_group();
    for group in SealPreset::OPTIONS.chunks(3) {
        let mut options = row().w_full().equal_columns(3).gap(6.0);
        for &(preset, key, title, meaning) in group {
            let selected = appearance.preset() == Some(preset);
            let tile = ChoiceOption::new(format!("seal-preset-{key}"), t(title), selected)
                .size(1.0, 28.0)
                .fill_width()
                .borderless()
                .content(
                    row()
                        .gap(7.0)
                        .center_y()
                        .child(seal_swatch(preset.colors(night).surface))
                        .child(regular_label(title, 12.0, ColorToken::InkBody))
                        .a11y_hidden(),
                )
                .on_select_tx(move |state: &mut S, tx| {
                    state.edit_colors().close_color();
                    let mut appearance = state.preferences().workspace.seal_appearance;
                    appearance.select_preset(preset);
                    state.change_preference(PreferenceChange::SealAppearance(appearance));
                    tx.instant();
                })
                .build()
                .local_help(meaning);
            options = options.child(if selected {
                tile
            } else {
                tile.fill(color(ColorToken::Canvas))
            });
        }
        presets = presets.child(options);
    }
    let custom_surface = appearance.custom_surface(night);
    let custom = zhiji_ui::hover_feedback(
        row()
            .key(ColorTarget::Seal.trigger())
            .h(26.0)
            .px(8.0)
            .gap(7.0)
            .center_y()
            .radius(5.0)
            .fill(color(if appearance.preset().is_none() {
                ColorToken::AccentSurface
            } else {
                ColorToken::Canvas
            }))
            .hover(color(ColorToken::AccentSurfaceHover))
            .role("button")
            .local_label("自定义来因印章颜色")
            .local_help("自定义印底颜色，浅色与深色外观共用")
            .a11y_value(custom_surface.hex())
            .expanded(custom_open)
            .focusable(true)
            .focus_ring(2.0, 1.0, color(ColorToken::Accent))
            .child(regular_label("自定义", 12.0, ColorToken::InkBody).a11y_hidden())
            .child(seal_swatch(custom_surface).key("seal-custom-anchor"))
            .on_press_tx(move |state: &mut S, tx| {
                state.edit_colors().open_seal(night);
                tx.animated();
            }),
    );
    col()
        .key("settings-seal-colors")
        .w_full()
        .px(10.0)
        .pt(4.0)
        .pb(10.0)
        .gap(7.0)
        .child(
            row()
                .w_full()
                .h(28.0)
                .center_y()
                .justify_between()
                .child(regular_label("来因印章", 13.0, ColorToken::InkHeading))
                .child(custom),
        )
        .child(presets)
}

/// 给浅色和深色印底保留一致的可见边缘。
fn seal_swatch(surface: crate::color::Rgb) -> El {
    el().size(13.0, 13.0)
        .radius(3.0)
        .fill(surface.into())
        .border(1.0, color(ColorToken::BorderSoft))
        .a11y_hidden()
}

/// 组合取数方式、换日规则和显示记忆偏好。
fn chart_options<S: PreferencesHost>(state: &S) -> El {
    let preferences = state.preferences();
    col()
        .transition(Transition::none())
        .w_full()
        .radius(8.0)
        .fill(color(ColorToken::SurfaceTint))
        .child(option_row(
            "默认取数方式",
            "setting-date-mode",
            &[
                ("solar", "公历", DateModePreference::Solar),
                ("lunar", "农历", DateModePreference::Lunar),
                ("pillars", "干支反推", DateModePreference::Pillars),
            ],
            preferences.workspace.date_mode,
            preferences.workspace.date_mode.index(),
            |state: &mut S, value| state.change_preference(PreferenceChange::DateMode(value)),
        ))
        .child(option_row(
            "晚子时生日",
            "setting-late",
            &[("false", "当天", false), ("true", "次日", true)],
            preferences.late_zi_next,
            usize::from(preferences.late_zi_next),
            |state: &mut S, value| state.change_preference(PreferenceChange::LateZiNext(value)),
        ))
        .child(option_row(
            "四柱日柱换日",
            "setting-pillar-day",
            &[("false", "0 点", false), ("true", "23 点", true)],
            preferences.pillar_day_start_zi,
            usize::from(preferences.pillar_day_start_zi),
            |state: &mut S, value| {
                state.change_preference(PreferenceChange::PillarDayStartZi(value))
            },
        ))
        .child(option_row(
            "记住显示设置",
            "setting-remember-display",
            &[("off", "关闭", false), ("on", "开启", true)],
            preferences.workspace.remember_display,
            usize::from(preferences.workspace.remember_display),
            |state: &mut S, value| {
                state.change_preference(PreferenceChange::RememberDisplay(value))
            },
        ))
}

/// 更新状态、进度和说明都留在关于页，不打断当前排盘工作。
fn update_options<S: PreferencesHost + AboutHost>(state: &S) -> El {
    use crate::updates::UpdateError;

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

/// 用身份页头、支持入口和本地维护分组呈现关于页。
fn about_options<S: PreferencesHost + AboutHost>(state: &S, reduced_motion: bool) -> El {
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
        .child(update_options::<S>(state));
    let content = if state.update_settings_open() {
        content.child(
            col()
                .w_full()
                .radius(8.0)
                .fill(color(ColorToken::SurfaceTint))
                .child({
                    let interval = state.preferences().update_interval_minutes;
                    let options = [
                        ("30m", "30 分钟", 30),
                        ("1h", "1 小时", 60),
                        ("6h", "6 小时", 360),
                        ("24h", "24 小时", 1440),
                    ];
                    let index = options
                        .iter()
                        .position(|(_, _, v)| *v == interval)
                        .unwrap_or(2);
                    option_row(
                        "检查间隔",
                        "settings-update-interval",
                        &options,
                        interval,
                        index,
                        |s: &mut S, v| s.change_preference(PreferenceChange::UpdateInterval(v)),
                    )
                    .opacity(if automatic { 1.0 } else { 0.55 })
                })
                .child(option_row(
                    "自动下载更新",
                    "settings-update-download",
                    &[("off", "关闭", false), ("on", "开启", true)],
                    state.preferences().auto_download,
                    usize::from(state.preferences().auto_download),
                    |s: &mut S, v| s.change_preference(PreferenceChange::AutoDownload(v)),
                ))
                .child(option_row(
                    "顶栏更新提示",
                    "settings-update-badge",
                    &[("off", "关闭", false), ("on", "开启", true)],
                    state.preferences().show_update_badge,
                    usize::from(state.preferences().show_update_badge),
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
                    state.preferences().show_update_changes,
                    usize::from(state.preferences().show_update_changes),
                    |s: &mut S, v| s.change_preference(PreferenceChange::ShowUpdateChanges(v)),
                ))
                .child(
                    option_row(
                        "空闲时自动重启",
                        "settings-update-auto-restart",
                        &[("off", "关闭", false), ("on", "开启", true)],
                        state.preferences().auto_restart,
                        usize::from(state.preferences().auto_restart),
                        |s: &mut S, v| s.change_preference(PreferenceChange::AutoRestart(v)),
                    )
                    .opacity(if automatic { 1.0 } else { 0.55 }),
                ),
        )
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
fn about_row_surface(key: &'static str, title: &str, disabled: bool) -> El {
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
fn about_row_action<S: AboutHost>(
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

/// 构建恢复默认入口及必要的确认动作。
fn reset_action<S: PreferencesHost>(state: &S) -> El {
    let mut action = col().w_full().child(
        row()
            .w_full()
            .h(40.0)
            .px(10.0)
            .center_y()
            .justify_between()
            .child(regular_label("恢复默认设置", 13.0, ColorToken::InkHeading))
            .child(
                Button::new("settings-reset", t("恢复"))
                    .size(64.0, 28.0)
                    .on_press_tx(|state: &mut S, tx| {
                        state.set_reset_confirmation(true);
                        tx.instant();
                    })
                    .build(),
            ),
    );
    if state.reset_confirmation() {
        action = action.child(
            col()
                .w_full()
                .px(10.0)
                .pb(10.0)
                .gap(8.0)
                .child(regular_label(
                    "外观、配色、动效、简繁体、字号、显示与导出设置、排盘规则和窗口布局将恢复默认，当前命盘数据不会清除。",
                    12.0,
                    ColorToken::InkMuted,
                )
                .key("settings-reset-consequence")
                .w_full()
                .wrap())
                .child(
                    row()
                        .w_full()
                        .justify_end()
                        .gap(8.0)
                        .child(
                            Button::new("settings-reset-cancel", t("取消"))
                                .compact()
                                .on_press_tx(|state: &mut S, tx| {
                                    state.set_reset_confirmation(false);
                                    tx.instant();
                                })
                                .build(),
                        )
                        .child(
                            Button::new("settings-reset-confirm", t("恢复"))
                                .compact()
                                .primary(true)
                                .on_press_tx(|state: &mut S, tx| {
                                    state.reset_preferences();
                                    tx.resize_window_instant(
                                        crate::preferences::settings::DEFAULT_WINDOW_SIZE,
                                    );
                                    tx.animated();
                                })
                                .build(),
                        ),
                ),
        );
    }
    action
}

/// 将有限枚举选项绑定为等宽分段组，选择后由宿主更新偏好。
fn option_row<S, T>(
    label: &'static str,
    key_prefix: &'static str,
    options: &[(&'static str, &'static str, T)],
    selected: T,
    selected_index: usize,
    set: impl Fn(&mut S, T) + Copy + 'static,
) -> El
where
    S: PreferencesHost + 'static,
    T: Copy + PartialEq + 'static,
{
    let three = options.len() == 3;
    let (width, item_width, indicator_width, pitch) = if three {
        (198.0, 63.0, 63.0, 65.0)
    } else {
        (112.0, 53.0, 53.0, 55.0)
    };
    let label = t(label);
    let mut segmented = Segmented::new(label.clone())
        .neutral()
        .radius(6.0)
        .columns(options.len())
        .sized_selection_indicator(
            format!("{key_prefix}-indicator"),
            Some(selected_index),
            4.0,
            indicator_width,
            20.0,
            pitch,
            true,
        )
        .size(width, 24.0);
    for (key, title, value) in options {
        let value = *value;
        let is_selected = selected == value;
        let title = t(*title);
        segmented = segmented.child(
            ChoiceOption::new(format!("{key_prefix}-{key}"), title.clone(), is_selected)
                .neutral()
                .size(item_width, 20.0)
                .radius(4.0)
                .content(regular_label(
                    title,
                    12.0,
                    if is_selected {
                        ColorToken::InkHeading
                    } else {
                        ColorToken::InkMuted
                    },
                ))
                .fill_width()
                .borderless()
                .group_indicator()
                .on_select_tx(move |state: &mut S, tx: &mut Tx| {
                    set(state, value);
                    tx.animated();
                })
                .build()
                .instant_changes()
                .transition(Transition::none()),
        );
    }
    row()
        .transition(Transition::none())
        .w_full()
        .h(40.0)
        .px(10.0)
        .center_y()
        .justify_between()
        .child(regular_label(label, 13.0, ColorToken::InkHeading).transition(Transition::none()))
        .child(segmented.build().transition(Transition::none()))
}
