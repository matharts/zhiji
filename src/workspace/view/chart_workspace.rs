//! 屏幕命盘的宫位操作、标注交互及文字编辑层。

use rune::{Curve, Cx, El, LoopSpec, Tx, el};
use zhiji_ui::{ColorToken, color, input, menu_item, menu_panel};

use super::WorkspaceHost;
use crate::annotation::{Marking, Tool, selection::SelectionAction};
use crate::chart::{
    ChartMenuAnchor, ChartPoint, Layout, SIZE, SealImages, palace_rect, render_with_motion,
};
use crate::i18n::{LocalizedEl, t};
use crate::session::Action;
use crate::workspace::Workspace;

const SET_DECADE: &str = "palace-set-decade";
const ADD_COMMENT: &str = "chart-add-comment";

/// 将 Rune 标注交互绑定到宿主当前工作区。
fn marking_mut<S: WorkspaceHost>(state: &mut S) -> &mut Marking {
    state.workspace_mut().marking_mut()
}

/// 将无障碍和键盘选择操作分发给同一工作区。
fn selection_action<S: WorkspaceHost>(state: &mut S, action: SelectionAction) -> bool {
    state.workspace_mut().selection_action(action)
}

/// 使用盘面局部坐标命中宫位，中央和外边距不属于任何一宫。
fn palace_at(position: ChartPoint) -> Option<usize> {
    let [x, y] = position.xy();
    (0..12).find(|&index| {
        let [left, top, width, height] = palace_rect(index);
        x >= left && x < left + width && y >= top && y < top + height
    })
}

/// 打开盘面菜单，并将键盘焦点交给可用操作。
fn open_chart_menu<S: WorkspaceHost>(
    state: &mut S,
    index: Option<usize>,
    anchor: ChartMenuAnchor,
    tx: &mut Tx,
) {
    let workspace = state.workspace_mut();
    workspace.open_chart_context_menu(index, anchor);
    if index.is_some() && workspace.session().chart().main.is_some() {
        tx.focus(SET_DECADE, tx.focus_visible());
    } else if workspace.comments.can_add() {
        tx.focus(ADD_COMMENT, tx.focus_visible());
    }
    tx.instant();
}

/// 在窗口内定位盘面菜单，宫位附带与侧栏相同的大限选择动作。
pub(crate) fn chart_context<S: WorkspaceHost>(
    workspace: &Workspace,
    window_size: Option<(f32, f32)>,
) -> Option<El> {
    let (index, anchor) = workspace.chart_context_menu()?;
    let chart = workspace.session().chart();
    let (width, height) = window_size.unwrap_or(crate::preferences::settings::DEFAULT_WINDOW_SIZE);
    let x = anchor.window.x.clamp(0.0, (width - 164.0).max(0.0));
    let (menu_height, trigger, menu_key, menu_label) = match index {
        Some(i) => (
            74.0,
            format!("palace-{i}"),
            "palace-context-menu",
            "宫位操作",
        ),
        None => (
            42.0,
            "mark-more".to_owned(),
            "chart-context-menu",
            "盘面操作",
        ),
    };
    let y = anchor.window.y.clamp(0.0, (height - menu_height).max(0.0));
    let mut menu = menu_panel()
        .key(menu_key)
        .local_label(menu_label)
        .absolute(x, y)
        .focus_group()
        .focus_return(trigger.clone());
    if let Some(index) = index {
        let branch = chart.palaces[index].branch;
        menu = menu.child(
            menu_item(
                SET_DECADE,
                t("设为大命"),
                chart.main.is_some(),
                move |state: &mut S, tx| {
                    let workspace = state.workspace_mut();
                    workspace.dismiss_menus();
                    let already_selected = workspace.session().chart().decade == Some(branch);
                    workspace.select_chart_option(Action::Decade(branch), already_selected);
                    tx.animated();
                },
            )
            .role("menuitem"),
        );
    }
    Some(menu.child(comment_entry::<S>(workspace, anchor.chart, trigger)))
}

/// 让宫位、盘面空白和既有标注共用同一个批注入口。
pub(crate) fn comment_entry<S: WorkspaceHost>(
    workspace: &Workspace,
    position: ChartPoint,
    trigger: String,
) -> El {
    menu_item(
        ADD_COMMENT,
        t("添加批注…"),
        workspace.comments.can_add(),
        move |state: &mut S, tx| super::comments::start(state, position.xy(), trigger.clone(), tx),
    )
    .role("menuitem")
}

/// 在命盘绘制上叠加宫位点击、标注手势、文字输入和选择层。
pub(crate) fn render_interactive<S: WorkspaceHost>(
    host: &S,
    seal_images: Option<&SealImages>,
    scale: f32,
    layout: Layout,
    animate_scale: bool,
    cx: &mut Cx<S>,
) -> El {
    let workspace = host.workspace();
    let view = workspace.session().view();
    let marking = workspace.marking();
    let appearance =
        workspace.chart_appearance_for(workspace.appearance().resolve(cx.system_dark()));
    let mut board = render_with_motion(
        view,
        seal_images,
        scale,
        appearance,
        !cx.is_reduced_motion(),
    );
    board = board.child(
        el().key("chart-comment-surface")
            .size(SIZE, SIZE)
            .absolute(0.0, 0.0)
            .a11y_hidden()
            .on_secondary_press_local(|state: &mut S, pointer, tx| {
                let anchor = ChartMenuAnchor::from_element(pointer, [0.0, 0.0]);
                open_chart_menu(state, None, anchor, tx);
            }),
    );
    for (i, palace) in view.chart.palaces.iter().enumerate() {
        let [x, y, width, height] = palace_rect(i);
        let mut area = el()
            .key(format!("palace-{i}"))
            .transition(rune::Transition::none())
            .size(width, height)
            .absolute(x, y)
            .on_secondary_press_local(move |state: &mut S, pointer, tx| {
                let anchor = ChartMenuAnchor::from_element(pointer, [x, y]);
                open_chart_menu(state, Some(i), anchor, tx);
            });
        if palace.stem.is_some() {
            let branch = palace.branch;
            area = area
                .role("button")
                .local_label(format!("{}宫飞化", branch.name()))
                .checked(view.flying.is_some_and(|flying| flying.branch == branch))
                .focusable(true)
                .focus_ring(2.0, -2.0, zhiji_ui::color(zhiji_ui::ColorToken::Accent))
                .on_press(move |state: &mut S, tx: &mut Tx| {
                    state.workspace_mut().toggle_flying(branch);
                    tx.instant();
                });
        } else {
            area = area.a11y_hidden();
        }
        board = board.child(area);
    }
    board = crate::annotation::annotate_cached(board, marking, appearance.night);
    for (index, mark) in marking.visible_marks().iter().enumerate() {
        let bounds = crate::annotation::cached_bounds(marking, index, mark);
        board = board.child(crate::annotation::selection::accessible_object::<S>(
            index,
            mark,
            bounds,
            marking.selected_index() == Some(index),
            selection_action::<S>,
        ));
    }
    if marking.text().is_none()
        && marking.visible()
        && let Some((index, mark)) = marking.selected_index().zip(marking.selected())
    {
        let bounds = crate::annotation::cached_bounds(marking, index, mark);
        board = board.child(crate::annotation::selection::render(mark, bounds));
    }
    if marking.tool() != Tool::Select || !marking.visible_marks().is_empty() {
        board = board.child(
            el().key("annotation-surface")
                .transition(rune::Transition::none())
                .size(SIZE, SIZE)
                .absolute(0.0, 0.0)
                .cursor(marking.cursor())
                .role("group")
                .local_label("命盘标注")
                .focusable(true)
                .tab_index(-1)
                .on_pointer_move_local(|state: &mut S, pointer, tx| {
                    let position = ChartPoint::from_element(pointer, [0.0, 0.0]);
                    if marking_mut(state).update_cursor(position.xy()) {
                        tx.instant();
                    } else {
                        tx.live_only();
                    }
                })
                .on_secondary_press_local(|state: &mut S, pointer, tx| {
                    let anchor = ChartMenuAnchor::from_element(pointer, [0.0, 0.0]);
                    if state
                        .workspace_mut()
                        .marking_edit()
                        .select_at(anchor.chart.xy())
                    {
                        state.workspace_mut().open_marking_context_menu(anchor);
                        tx.instant();
                    } else {
                        open_chart_menu(state, palace_at(anchor.chart), anchor, tx);
                    }
                })
                .on_drag(|state: &mut S, drag, tx| {
                    let workspace = state.workspace_mut();
                    let marking = match drag.phase {
                        rune::Phase::Up => workspace.marking_edit(),
                        rune::Phase::Down if workspace.marking().text().is_some() => {
                            workspace.marking_edit()
                        }
                        _ => workspace.marking_mut(),
                    };
                    // 拖动绑定在命盘原点的覆盖层，Rune 回传的局部点就是未缩放的命盘点。
                    if let Some(position) = marking.interact(
                        drag.phase,
                        drag.cancelled(),
                        [drag.x, drag.y],
                        drag.clicks,
                        tx.mods().shift,
                    ) && let Some(index) = palace_at(ChartPoint::new(position))
                    {
                        let palace = &state.workspace().session().chart().palaces[index];
                        if palace.stem.is_some() {
                            let branch = palace.branch;
                            state.workspace_mut().toggle_flying(branch);
                        }
                    }
                    tx.instant();
                }),
        );
    }
    if let Some((origin, edit)) = marking.text() {
        // 在边框内为光标留空间，同时保持文字在开始和结束编辑时位置不变。
        let inset = 2.0;
        let style = crate::annotation::annotation_text_style(marking.text_size());
        let longest = edit
            .text
            .split('\n')
            .map(|line| rune::text::advance(line, style))
            .fold(0.0, f32::max);
        let available = (SIZE - origin[0] + inset).max(1.0);
        let width = (longest + 18.0 + 2.0 * inset).clamp(80.0_f32.min(available), available);
        let inner_width = (width - 2.0 * inset).max(1.0);
        let (_, text_height) = rune::text::measure(&edit.text, &[], style, Some(inner_width));
        let top_inset = 3.0_f32.min(origin[1]);
        let editor_y = origin[1] - top_inset;
        let height = (text_height.max(marking.text_size() + 4.0) + 6.0).min(SIZE - editor_y);
        let ink = rune::Color::from(marking.ink().rgb());
        let mut editor = input(edit, style)
            .key("annotation-text")
            .local_label("文字标注")
            .local_help("回车完成，Shift+回车换行")
            .focus_return(marking.editing_index().map_or_else(
                || "annotation-surface".to_owned(),
                |index| format!("annotation-object-{index}"),
            ))
            .size(width, height)
            .absolute(origin[0] - inset, editor_y)
            .px(inset)
            .pt(top_inset)
            .fill(rune::Color::WHITE)
            .border(1.0, color(ColorToken::TextInputBorder))
            .color(ink)
            .on_edit(|state: &mut S| marking_mut(state).text_edit())
            .on_input_change(|_: &mut S, tx| tx.instant())
            .on_input_key(|state: &mut S, event, tx| {
                if event.key == rune::Key::Escape
                    && marking_mut(state).text_edit().preedit().is_none()
                {
                    marking_mut(state).cancel_text();
                    tx.blur();
                    tx.instant();
                    true
                } else {
                    false
                }
            })
            .on_submit(|state: &mut S, tx| {
                if state.workspace_mut().commit_annotation_text() {
                    tx.blur();
                } else {
                    tx.focus("annotation-text", tx.focus_visible());
                }
                tx.instant();
            });
        // 保留 Rune 的光标和输入法几何，仅用白色遮罩实现光标脉冲；
        // 选择文本或组合输入期间不覆盖光标。
        if edit.focused
            && edit.preedit().is_none()
            && edit.range().0 == edit.range().1
            && let (Some(caret), Some(field)) = (
                cx.caret("annotation-text"),
                cx.window_layout("annotation-text"),
            )
        {
            let factor = (field[2] / width).max(0.001);
            let x = ((caret[0] - field[0]) / factor).max(inset);
            let y = (caret[1] - field[1] + caret[3] * 0.1) / factor;
            editor = editor.child(
                el().key("annotation-caret-blink")
                    .absolute(x, y)
                    .size((caret[2] / factor).max(1.5), caret[3] * 0.8 / factor)
                    .fill(rune::Color::WHITE)
                    .looping(LoopSpec::opacity(1.0, 0.2, 0.0, 1.0))
                    .a11y_hidden(),
            );
        }
        board = board.child(editor);
    }
    let side = layout.side();
    let offset = (side - SIZE) / 2.0;
    let board = board.absolute(offset, offset).scale(side / SIZE);
    let board = if animate_scale {
        board.scale_motion(super::SIDEBAR_MOTION)
    } else {
        board.scale_motion(Curve::Instant)
    };
    el().size(side, side).child(board)
}
