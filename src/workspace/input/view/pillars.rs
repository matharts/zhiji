use crate::i18n::{LocalizedEl, label, regular_label, t};
use rune::{Align, El, Side, col, el, row};
use zhiji_core::{Branch, Stem};
use zhiji_ui::{Button, CalendarGrid, ChoiceOption, ColorToken, DropdownTrigger, color};

use crate::workspace::input::{
    InputEditorHost,
    model::{DatePopup, PillarKey, YearCycle},
};

/// 以四列展示干支选择，按上下柱依赖控制选项可用性。
pub(super) fn render<S: InputEditorHost>(state: &S, width: f32) -> El {
    let pillars = &state.input_editor().draft.pillars;
    let column_width = (width - 60.0) / 4.0;
    let mut columns = el()
        .key("pillar-choices")
        .w_full()
        .equal_columns(4)
        .gap(20.0);
    for key in PillarKey::ALL {
        let (name, title) = (key.id(), key.title());
        let pillar = pillars.pillar(key);
        let heading = col()
            .w_full()
            .h(50.0)
            .gap(6.0)
            .items_center()
            .child(
                el().w_full()
                    .h(20.0)
                    .center()
                    .child(label(title, 14.0, ColorToken::InkBody)),
            )
            .child(
                el().w_full()
                    .h(24.0)
                    .equal_columns(2)
                    .gap(8.0)
                    .child(el().w_full().h(24.0).center().child(label(
                        pillar.stem.map_or("", Stem::name),
                        16.0,
                        ColorToken::Accent,
                    )))
                    .child(el().w_full().h(24.0).center().child(label(
                        pillar.branch.map_or("", Branch::name),
                        16.0,
                        ColorToken::Accent,
                    ))),
            );
        let stem_enabled = pillars.stem_enabled(key);
        let stems = pillar_part_column(
            "天干",
            format!("pillar-{name}-stems"),
            format!("{title}天干"),
            (0..10).map(|index| {
                let stem = Stem::from_index(index).expect("ten stems");
                pillar_option::<S>(
                    format!("pillar-{name}-stem-{index}"),
                    stem.name(),
                    pillar.stem == Some(stem),
                    !stem_enabled,
                    format!("{title}天干 {}", stem.name()),
                    move |source| source.choose_stem(key, stem),
                )
            }),
        );
        let branches = pillar_part_column(
            "地支",
            format!("pillar-{name}-branches"),
            format!("{title}地支"),
            (0..12).map(|index| {
                let branch = Branch::from_index(index).expect("twelve branches");
                pillar_option::<S>(
                    format!("pillar-{name}-branch-{index}"),
                    branch.name(),
                    pillar.branch == Some(branch),
                    !pillars.branch_enabled(key, branch),
                    format!("{title}地支 {}", branch.name()),
                    move |source| source.choose_branch(key, branch),
                )
            }),
        );
        columns = columns.child(
            col().w_full().child(heading).child(el().h(12.0)).child(
                el().w_full()
                    .equal_columns(2)
                    .gap(8.0)
                    .child(stems)
                    .child(branches),
            ),
        );
    }
    let current = pillars.cycle_index();
    let cycle_nav = |key: &'static str, target: Option<YearCycle>, disabled: bool, delta: i16| {
        Button::new(key, target.map_or_else(|| "—".into(), YearCycle::label))
            .size(column_width, 32.0)
            .disabled(disabled)
            .on_press_tx(move |state: &mut S, tx| {
                let source = state.input_editor_mut();
                source.dismiss_popup();
                source.move_cycle(delta);
                source.draft.status.clear();
                tx.instant();
            })
            .build()
            .fill(color(ColorToken::Window))
    };
    let range = row()
        .key("pillar-query-range")
        .w_full()
        .h(38.0)
        .gap(20.0)
        .items_center()
        .child(
            label("查询范围", 14.0, ColorToken::InkBody)
                .w(column_width)
                .center(),
        )
        .child(cycle_nav(
            "pillar-cycle-prev",
            current.checked_sub(1).and_then(YearCycle::at),
            current == YearCycle::FIRST,
            -1,
        ))
        .child(
            DropdownTrigger::new(
                "pillar-cycle-trigger",
                pillars.cycle().label(),
                state.input_editor().draft.popup == DatePopup::PillarCycles,
            )
            .size(column_width, 32.0)
            .label(t("选择其他甲子年份组"))
            .on_toggle_tx(|state: &mut S, _tx| {
                let source = state.input_editor_mut();
                if source.draft.popup == DatePopup::PillarCycles {
                    source.dismiss_popup();
                } else {
                    source.dismiss_popup();
                    source.draft.pillars.open_cycles();
                    source.draft.popup = DatePopup::PillarCycles;
                    source.request_focus("pillar-cycle-grid");
                }
            })
            .build()
            .fill(color(ColorToken::AccentSurface))
            .hover(color(ColorToken::AccentSurfaceHover)),
        )
        .child(cycle_nav(
            "pillar-cycle-next",
            YearCycle::at(current + 1),
            current == YearCycle::LAST,
            1,
        ));
    col()
        .key("date-panel-pillars")
        .transition(rune::Transition::none())
        .w_full()
        .gap(18.0)
        .child(columns)
        .child(range)
}

/// 绘制可分页的六十年组选择弹层。
pub(super) fn popup<S: InputEditorHost>(state: &S, inner_width: f32, below: bool) -> El {
    let pillars = &state.input_editor().draft.pillars;
    let width = 435.0_f32.min(inner_width);
    let start = pillars.cycle_page_start();
    let page_nav =
        |key: &'static str, title: &'static str, next: bool, disabled: bool, delta: i16| {
            super::page_button(key, title, next, disabled)
                .size(28.0)
                .on_press_tx(move |state: &mut S, tx| {
                    state
                        .input_editor_mut()
                        .draft
                        .pillars
                        .move_cycle_page(delta);
                    tx.instant();
                })
                .build()
        };
    let header = row()
        .w_full()
        .h(28.0)
        .items_center()
        .justify_between()
        .child(label("甲子年份组", 14.0, ColorToken::InkBody))
        .child(
            row()
                .gap(4.0)
                .child(page_nav(
                    "pillar-page-prev",
                    "前六组",
                    false,
                    start == YearCycle::FIRST,
                    -1,
                ))
                .child(page_nav(
                    "pillar-page-next",
                    "后六组",
                    true,
                    start + 5 >= YearCycle::LAST,
                    1,
                )),
        );
    let mut grid = CalendarGrid::new("pillar-cycle-grid", t("甲子年份组"))
        .columns(3)
        .gap(8.0);
    for index in start..=(start + 5).min(YearCycle::LAST) {
        let cycle = YearCycle::at(index).expect("bounded cycle page");
        grid = grid.cell(
            ChoiceOption::new(
                format!("pillar-cycle-{index}"),
                cycle.label(),
                pillars.cycle_index() == index,
            )
            .size((width - 54.0) / 3.0, 28.0)
            .borderless()
            .label(t(format!("{} 至 {} 年，共六十年", cycle.from, cycle.to)))
            .on_select_tx(move |state: &mut S, _tx| {
                let source = state.input_editor_mut();
                source.select_cycle(index);
                source.draft.status.clear();
                source.dismiss_popup();
            })
            .build()
            .fill(color(if pillars.cycle_index() == index {
                ColorToken::AccentSurface
            } else {
                ColorToken::Window
            })),
        );
    }
    super::popup_surface::<S>("pillar-year-picker", below, 0.97, 9.0, 0.16)
        .w(width)
        .padding(19.0)
        .gap(12.0)
        .child(header)
        .child(grid.build())
        .child(
            row().w_full().justify_end().child(
                Button::new("pillar-cycle-cancel", t("取消"))
                    .compact()
                    .outlined()
                    .on_press_tx(|state: &mut S, _tx| {
                        state.input_editor_mut().dismiss_popup();
                    })
                    .build(),
            ),
        )
        .anchored("pillar-cycle-trigger", Side::Top, Align::Center, 8.0)
        .focus_return("pillar-cycle-trigger")
}

/// 构建单个天干或地支选项，选中后关闭弹层并清除状态提示。
fn pillar_option<S: InputEditorHost>(
    key: String,
    text: &'static str,
    selected: bool,
    disabled: bool,
    accessible: String,
    choose: impl Fn(&mut crate::workspace::input::InputEditor) -> bool + 'static,
) -> El {
    ChoiceOption::new(key, text, selected)
        .size(1.0, 24.0)
        .fill_width()
        .borderless()
        .disabled(disabled)
        .label(t(accessible))
        .on_select_tx(move |state: &mut S, tx| {
            let source = state.input_editor_mut();
            source.dismiss_popup();
            choose(source);
            source.draft.status.clear();
            tx.instant();
        })
        .build()
}

/// 构建单柱下天干或地支的标题与单选列。
fn pillar_part_column(
    heading: &'static str,
    key: String,
    accessible: String,
    items: impl IntoIterator<Item = El>,
) -> El {
    let mut group = col()
        .key(key)
        .w_full()
        .padding(2.0)
        .gap(1.0)
        .radius(6.0)
        .fill(color(ColorToken::Window))
        .role("radiogroup")
        .local_label(accessible)
        .focus_group();
    for item in items {
        group = group.child(item);
    }
    col()
        .w_full()
        .child(el().w_full().h(20.0).center().child(regular_label(
            heading,
            13.0,
            ColorToken::InkHint,
        )))
        .child(el().h(8.0))
        .child(group)
}
