//! 外观分类偏好：昼夜模式、动效、字号、简繁体、盘面配色与来因印章。

use rune::{El, Transition, col, el, row};
use zhiji_ui::{ChoiceOption, ColorToken, color};

use super::option_row;
use crate::chart::{InwardLabelPosition, SealPreset};
use crate::i18n::{LocalizedEl, regular_label, t};
use crate::preferences::color_editor::ColorTarget;
use crate::preferences::color_editor::view::{color_controls, color_reset};
use crate::preferences::settings::{
    AppearanceMode, ChineseVariant, MotionMode, PreferenceChange, UiScale,
};
use crate::preferences::{ColorEditorHost, PreferencesHost};

/// 组合外观、动效、字号、盘面配色和来因印章设置。
pub(super) fn render<S: PreferencesHost + ColorEditorHost>(state: &S) -> El {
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
