use crate::i18n::{label, regular_label, t};
use rune::{El, col, el, row};
use zhiji_core::Branch;
use zhiji_ui::{Button, CalendarGrid, ChoiceOption, ColorToken, DropdownTrigger, color};

use crate::workspace::input::{
    InputEditorHost,
    model::{LUNAR_DAYS, LunarPage, lunar_month_label, shichen_range},
};

/// 组合农历年月日分页、闰月开关和地支时辰选择。
pub(super) fn render<S: InputEditorHost>(state: &S, width: f32) -> El {
    let lunar = &state.input_editor().draft.lunar;
    let header = row()
        .w_full()
        .h(28.0)
        .items_center()
        .justify_between()
        .child(label("出生时间", 14.0, ColorToken::InkBody))
        .child(
            ChoiceOption::new("lunar-leap", t("闰月"), lunar.leap())
                .size(56.0, 28.0)
                .borderless()
                .on_select_tx(|state: &mut S, tx| {
                    let source = state.input_editor_mut();
                    source.draft.lunar.toggle_leap();
                    source.draft.status.clear();
                    tx.instant();
                })
                .build()
                .role("checkbox")
                .fill(color(if lunar.leap() {
                    ColorToken::AccentSurface
                } else {
                    ColorToken::Window
                })),
        );
    let page_trigger =
        |key: &'static str, title: String, page: LunarPage, width: f32, hint: &'static str| {
            DropdownTrigger::new(key, title, lunar.page == page)
                .size(width, 34.0)
                .label(t(hint))
                .on_toggle_tx(move |state: &mut S, _tx| {
                    let source = state.input_editor_mut();
                    source.draft.lunar.toggle_page(page);
                    source.draft.status.clear();
                })
                .build()
        };
    let mut period = row()
        .w_full()
        .h(34.0)
        .gap(6.0)
        .items_center()
        .child(page_trigger(
            "lunar-year-trigger",
            t(format!("{} 年", lunar.year())),
            LunarPage::Year,
            106.0,
            "选择农历年份",
        ))
        .child(page_trigger(
            "lunar-month-trigger",
            t(lunar.month_label()),
            LunarPage::Month,
            88.0,
            "选择农历月份",
        ));
    if lunar.page != LunarPage::Day {
        period = period.child(el().grow(1.0)).child(
            Button::new("lunar-back-days", t("返回日期"))
                .size(72.0, 28.0)
                .on_press_tx(|state: &mut S, _tx| {
                    state.input_editor_mut().draft.lunar.page = LunarPage::Day;
                })
                .build(),
        );
    }
    let page_key = match lunar.page {
        LunarPage::Year => "year",
        LunarPage::Month => "month",
        LunarPage::Day => "day",
    };
    let mut dates = col()
        .key(format!("lunar-grid-date-area-{page_key}"))
        .w_full()
        .h(164.0)
        .gap(6.0)
        .instant_changes()
        .transition(super::surface_motion(4.0, 1.0, 0.5));
    match lunar.page {
        LunarPage::Year => {
            let year_nav =
                |key: &'static str, title: &'static str, next: bool, disabled: bool, delta: i16| {
                    super::page_button(key, title, next, disabled)
                        .size(30.0)
                        .on_press_tx(move |state: &mut S, tx| {
                            state.input_editor_mut().draft.lunar.move_year_page(delta);
                            tx.instant();
                        })
                        .build()
                };
            dates = dates.child(
                row()
                    .w_full()
                    .h(30.0)
                    .gap(12.0)
                    .items_center()
                    .center()
                    .child(year_nav(
                        "lunar-year-prev",
                        "前十二年",
                        false,
                        lunar.year_start() == 1,
                        -1,
                    ))
                    .child(regular_label(
                        format!("{}–{}", lunar.year_start(), lunar.year_start() + 11),
                        13.0,
                        ColorToken::InkHint,
                    ))
                    .child(year_nav(
                        "lunar-year-next",
                        "后十二年",
                        true,
                        lunar.year_start() == 9988,
                        1,
                    )),
            );
            let mut grid = CalendarGrid::new("lunar-years", t("选择农历年份"))
                .columns(4)
                .gap(4.0);
            for year in lunar.year_start()..=lunar.year_start() + 11 {
                grid = grid.cell(
                    ChoiceOption::new(
                        format!("lunar-year-{year}"),
                        t(format!("{year} 年")),
                        lunar.year() == year,
                    )
                    .size((width - 12.0) / 4.0, 32.0)
                    .borderless()
                    .on_select_tx(move |state: &mut S, _tx| {
                        let source = state.input_editor_mut();
                        source.draft.lunar.set_year(year);
                        source.draft.status.clear();
                    })
                    .build(),
                );
            }
            dates = dates.child(grid.build());
        }
        LunarPage::Month => {
            let mut grid = CalendarGrid::new("lunar-months", t("选择农历月份"))
                .columns(4)
                .gap(4.0);
            for month in 1..=12 {
                grid = grid.cell(
                    ChoiceOption::new(
                        format!("lunar-month-{month}"),
                        t(lunar_month_label(month, lunar.leap())),
                        lunar.month() == month,
                    )
                    .size((width - 12.0) / 4.0, 46.0)
                    .borderless()
                    .on_select_tx(move |state: &mut S, _tx| {
                        let source = state.input_editor_mut();
                        source.draft.lunar.set_month(month);
                        source.draft.status.clear();
                    })
                    .build(),
                );
            }
            dates = dates.child(grid.build());
        }
        LunarPage::Day => {
            let mut grid = CalendarGrid::new(
                "lunar-days",
                t(format!("选择农历日期，当前{}", lunar.day_label())),
            )
            .columns(6)
            .gap(4.0);
            for day in 1..=30 {
                grid = grid.cell(
                    ChoiceOption::new(
                        format!("lunar-day-{day}"),
                        t(LUNAR_DAYS[usize::from(day - 1)]),
                        lunar.day() == day && day <= lunar.month_days(),
                    )
                    .disabled(day > lunar.month_days())
                    .size((width - 20.0) / 6.0, 29.0)
                    .borderless()
                    .on_select_tx(move |state: &mut S, tx| {
                        let source = state.input_editor_mut();
                        source.draft.lunar.set_day(day);
                        source.draft.status.clear();
                        tx.instant();
                    })
                    .build(),
                );
            }
            dates = dates.child(grid.build());
        }
    }
    let mut hours = CalendarGrid::new("lunar-shichen", t("选择时辰"))
        .columns(6)
        .gap(4.0);
    for index in 0..12 {
        let branch = Branch::from_index(index).expect("twelve branches");
        let range = shichen_range(branch);
        hours = hours.cell(
            ChoiceOption::new(
                format!("lunar-shichen-{index}"),
                t(format!("{}时", branch.name())),
                lunar.shichen() == branch,
            )
            .subtitle(range.clone())
            .size((width - 20.0) / 6.0, 44.0)
            .borderless()
            .label(t(format!("{}时 {range}", branch.name())))
            .on_select_tx(move |state: &mut S, tx| {
                let source = state.input_editor_mut();
                source.draft.lunar.set_shichen(branch);
                source.draft.status.clear();
                tx.instant();
            })
            .build(),
        );
    }
    col()
        .key("date-panel-lunar")
        .transition(rune::Transition::none())
        .w_full()
        .child(
            header
                .transition(rune::Transition::none())
                .instant_changes(),
        )
        .child(el().h(16.0))
        .child(
            period
                .transition(rune::Transition::none())
                .instant_changes(),
        )
        .child(el().h(12.0))
        .child(dates)
        .child(
            regular_label("时辰", 12.0, ColorToken::InkHint)
                .mt(12.0)
                .mb(6.0),
        )
        .child(
            hours
                .build()
                .transition(rune::Transition::none())
                .instant_changes(),
        )
}
