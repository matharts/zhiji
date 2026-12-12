//! 当前命盘旁的设置分类导航和偏好界面。

mod about;
mod appearance;
mod updates;

use rune::{
    Curve, Easing, El, LineCap, ScrollSpec, Shape, Spring, Transition, Tx, canvas, col, el, row,
};

use super::settings::{DateModePreference, ExportScale, PreferenceChange};
use super::{AboutHost, Category, ColorEditorHost, PreferencesHost};
use crate::i18n::{LocalizedEl, regular_label, t};
use zhiji_ui::{Button, ChoiceOption, ColorToken, Segmented, SelectionIndicator, color};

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
            .child(appearance::render(state)),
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
            .child(about::render(state, reduced_motion)),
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
pub(super) fn option_row<S, T>(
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
            SelectionIndicator {
                radius: 4.0,
                width: indicator_width,
                height: 20.0,
                pitch,
                borderless: true,
            },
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
