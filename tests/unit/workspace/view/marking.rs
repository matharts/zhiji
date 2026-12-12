use super::*;
use crate::annotation::{Ink, Mark, MarkKind, Tool, ValidationError, Weight};
use crate::workspace::comments::Comment;

/// 创建可驱动标注交互的应用运行时。
fn runtime() -> Runtime<AppState> {
    let mut runtime = Runtime::new(
        AppState::with_input(sample_input(false)),
        view,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.on_key = Some(on_key);
    runtime.frame(0.0);
    runtime
}

#[test]
/// 验证调色板采用中性悬停反馈并有动画。
fn palette_controls_have_animated_neutral_hover() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    runtime.frame(1.0);
    for key in ["mark-weight-0", "mark-color-0"] {
        runtime.pointer_move(0.0, 0.0);
        runtime.frame(0.3);
        let (x, y) = runtime.find(key).unwrap();
        runtime.pointer_move(x, y);
        runtime.frame(0.04);
        let item = runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap();
        assert!(
            item.hover > 0.0 && item.hover < 1.0,
            "{key}: {}",
            item.hover
        );
    }
}

#[test]
fn cancelled_custom_color_drag_restores_the_color_before_applying() {
    for control in ["mark-custom-hue", "mark-custom-plane"] {
        let mut ui = runtime();
        tap(&mut ui, "mark-tool-rectangle");
        tap(&mut ui, "mark-custom-color");
        let original = ui.state.workspace.marking.custom_color.rgb();
        let ([x, y, w, h], _) = ui.presented(control).unwrap();
        ui.pointer_down(x + w * 0.45, y + h / 2.0);
        ui.pointer_move(x + w * 0.1, y + h / 2.0);
        ui.frame(0.0);
        assert_ne!(ui.state.workspace.marking.custom_color.rgb(), original);
        ui.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        ui.pointer_up(x + w * 0.1, y + h / 2.0);
        ui.frame(0.0);
        tap(&mut ui, "mark-custom-apply");
        assert_eq!(ui.state.workspace.marking.ink().rgb(), original);
    }
}

#[test]
/// 验证自定义墨色可输入、应用并撤销。
fn custom_color_can_be_entered_applied_and_undone() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    tap(&mut runtime, "mark-tool-rectangle");
    tap(&mut runtime, "mark-custom-color");
    tap(&mut runtime, "mark-custom-hex");
    runtime.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::default(),
    });
    runtime.ime(rune::Ime::Commit("bad".into()));
    runtime.frame(0.0);
    tap(&mut runtime, "mark-custom-apply");
    assert_eq!(runtime.state.workspace.marking.marks()[0].ink, Ink::Indigo);
    tap(&mut runtime, "mark-custom-hex");
    runtime.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::default(),
    });
    runtime.ime(rune::Ime::Commit("#123456".into()));
    runtime.frame(0.0);
    tap(&mut runtime, "mark-custom-apply");
    assert_eq!(
        runtime.state.workspace.marking.marks()[0].ink,
        Ink::Custom(18, 52, 86)
    );
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks()[0].ink, Ink::Indigo);
}

#[test]
/// 验证工具配色面板可重定向移动且不延迟选择。
fn tool_palette_moves_between_tools_and_retargets_without_delaying_selection() {
    for reduced in [false, true] {
        let mut runtime = runtime();
        runtime.set_system_reduced_motion(reduced);
        tap(&mut runtime, "mark-tool-rectangle");
        runtime.frame(1.0);
        let start = runtime.presented("mark-palette").unwrap().0[0];
        tap(&mut runtime, "mark-tool-pen");
        assert_eq!(runtime.state.workspace.marking.tool(), Tool::Pen);
        runtime.frame(0.04);
        let middle = runtime.presented("mark-palette").unwrap().0[0];
        runtime.frame(1.0);
        let end = runtime.presented("mark-palette").unwrap().0[0];
        assert!(
            end > start + 10.0,
            "palette did not follow the tool: {start} -> {end}"
        );
        if reduced {
            assert!((middle - end).abs() < 0.1);
        } else {
            assert!(
                middle > start && middle < end,
                "palette did not move smoothly: {start}, {middle}, {end}"
            );
        }
        tap(&mut runtime, "mark-tool-ellipse");
        tap(&mut runtime, "mark-tool-arrow");
        assert_eq!(runtime.state.workspace.marking.tool(), Tool::Arrow);
        runtime.frame(1.0);
        assert!(runtime.presented("mark-palette").unwrap().0[0] < end);
    }
}

/// 将命盘局部坐标映射到当前缩放后的窗口坐标。
pub(super) fn chart_point(runtime: &Runtime<AppState>, x: f32, y: f32) -> (f32, f32) {
    let ([left, top, width, height], _) = runtime.presented("chart").unwrap();
    (left + x / 660.0 * width, top + y / 660.0 * height)
}

/// 模拟从起点到终点的完整绘制手势。
pub(super) fn draw(runtime: &mut Runtime<AppState>, start: (f32, f32), end: (f32, f32)) {
    let (x1, y1) = chart_point(runtime, start.0, start.1);
    let (x2, y2) = chart_point(runtime, end.0, end.1);
    runtime.pointer_down(x1, y1);
    runtime.frame(0.0);
    runtime.pointer_move(x2, y2);
    runtime.frame(0.0);
    runtime.pointer_up(x2, y2);
    runtime.frame(0.0);
}

/// 点击命盘指定局部位置。
pub(super) fn click_chart(runtime: &mut Runtime<AppState>, position: (f32, f32)) {
    let (x, y) = chart_point(runtime, position.0, position.1);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
}

#[test]
fn scaled_palace_menu_preserves_the_window_anchor_and_chart_position() {
    for (size, pixels_per_point) in [((1300.0, 800.0), 1.0), ((900.0, 600.0), 2.0)] {
        let mut runtime = Runtime::new(
            AppState::with_input(sample_input(true)),
            view,
            size,
            Env::new(false, pixels_per_point),
        );
        runtime.frame(0.0);

        let [left, top, _, _] = crate::chart::palace_rect(5);
        let position = (left + 41.0, top + 63.0);
        let (x, y) = chart_point(&runtime, position.0, position.1);
        runtime.secondary_down(x, y);
        runtime.secondary_up(x, y);
        runtime.frame(0.0);

        let (palace, anchor) = runtime.state.workspace.chart_context_menu().unwrap();
        assert_eq!(palace, Some(5));
        assert_eq!((anchor.window.x, anchor.window.y), (x, y));
        let [chart_x, chart_y] = anchor.chart.xy();
        // 窗口上子元素的独立布局取整会带来不足 0.05 命盘点的差异。
        assert!(
            (chart_x - position.0).abs() < 0.05 && (chart_y - position.1).abs() < 0.05,
            "viewport {size:?} at DPR {pixels_per_point}: expected {position:?}, got [{chart_x}, {chart_y}]"
        );
    }
}

#[test]
fn dragging_a_mark_at_different_scales_keeps_its_reopened_draft_position() {
    let dir = tempfile::tempdir().unwrap();
    let sizes = [(1300.0, 800.0), (900.0, 600.0)];
    let build_runtime = |state, size, pixels_per_point| {
        let mut runtime = Runtime::new(state, view, size, Env::new(false, pixels_per_point));
        runtime.poll = Some(AppState::poll);
        runtime.frame(0.0);
        runtime
    };
    for (viewport, size) in sizes.into_iter().enumerate() {
        for pixels_per_point in [1.0, 2.0] {
            let mut state = AppState::with_input(sample_input(false));
            state.workspace.marking.restore(
                vec![Mark {
                    ink: Ink::Custom(18, 52, 86),
                    weight: Weight::Medium,
                    stroke_width: 5.0,
                    kind: MarkKind::Line([235.0, 240.0], [395.0, 240.0]),
                }],
                true,
            );
            let mut runtime = build_runtime(state, size, pixels_per_point);

            click_chart(&mut runtime, (315.0, 240.0));
            assert_eq!(runtime.state.workspace.marking().selected_index(), Some(0));
            draw(&mut runtime, (315.0, 240.0), (350.0, 290.0));
            let moved = runtime.state.workspace.marking().marks()[0].clone();
            let MarkKind::Line(start, end) = moved.kind else {
                panic!("保存前应仍为直线标注");
            };
            for (actual, expected) in [start, end]
                .into_iter()
                .flatten()
                .zip([270.0, 290.0, 430.0, 290.0])
            {
                assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
            }

            let path = dir
                .path()
                .join(format!("scale-{viewport}-{pixels_per_point}.ziwei"));
            runtime.update(AppState::request_save_draft);
            runtime.resolve_file_dialog(Some(path.clone())).unwrap();
            super::draft::wait_draft(&mut runtime);

            let mut reopened = build_runtime(
                AppState::default(),
                sizes[1 - viewport],
                3.0 - pixels_per_point,
            );
            reopened.update(AppState::request_open_draft);
            reopened.resolve_file_dialog(Some(path)).unwrap();
            super::draft::wait_draft(&mut reopened);
            assert_eq!(reopened.state.workspace.marking().marks(), &[moved]);
            click_chart(&mut reopened, (350.0, 290.0));
            assert_eq!(reopened.state.workspace.marking().selected_index(), Some(0));
        }
    }
}

#[test]
/// 超长的多字节粘贴保留在输入框，缩短到草稿上限仍可保存、重开和编辑。
fn oversized_text_paste_can_be_shortened_saved_and_reopened() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("limit.ziwei");
    let mut runtime = runtime();
    runtime.poll = Some(AppState::poll);
    let allowed = format!("{}a", "中".repeat(33_333));
    let oversized = format!("{allowed}中");
    tap(&mut runtime, "mark-tool-text");
    click_chart(&mut runtime, (205.0, 205.0));
    runtime.paste(oversized.clone());
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    runtime.key(enter.clone());
    runtime.frame(0.0);

    let marking = runtime.state.workspace.marking();
    assert!(marking.marks().is_empty());
    assert_eq!(marking.edit_error(), Some(ValidationError::TextTooLong));
    assert_eq!(marking.text().unwrap().1.text, oversized);
    assert!(runtime.presented("marking-feedback").is_some());

    runtime.update(AppState::request_save_draft);
    assert!(runtime.file_dialog().is_none());
    runtime.update(AppState::request_new_draft);
    assert!(runtime.state.unsaved_prompt());
    runtime.frame(0.0);
    tap(&mut runtime, "document-save");
    assert!(runtime.file_dialog().is_none());
    assert!(runtime.presented("document-unsaved").is_none());
    assert_eq!(
        runtime.state.workspace.marking().text().unwrap().1.text,
        oversized
    );

    runtime.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    runtime.paste(allowed.clone());
    runtime.key(enter.clone());
    runtime.frame(0.0);
    assert!(runtime.state.workspace.marking().text().is_none());
    assert!(runtime.state.workspace.marking().edit_error().is_none());
    runtime.update(AppState::request_save_draft);
    assert_eq!(runtime.file_dialog().unwrap().0, FileDialogKind::Save);
    runtime.resolve_file_dialog(Some(path.clone())).unwrap();
    super::draft::wait_draft(&mut runtime);
    assert!(path.is_file());

    runtime.update(AppState::request_new_draft);
    assert!(runtime.state.workspace.marking().marks().is_empty());
    runtime.update(AppState::request_open_draft);
    runtime.resolve_file_dialog(Some(path)).unwrap();
    super::draft::wait_draft(&mut runtime);
    assert!(matches!(
        &runtime.state.workspace.marking().marks()[0].kind,
        MarkKind::Text { value, .. } if *value == allowed
    ));

    runtime.update(|state, tx| {
        assert!(state.workspace.marking_mut_for_test().begin_edit_text(0));
        tx.instant();
    });
    runtime.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    runtime.paste("继续编辑");
    runtime.key(enter);
    runtime.frame(0.0);
    assert!(matches!(
        &runtime.state.workspace.marking().marks()[0].kind,
        MarkKind::Text { value, .. } if value == "继续编辑"
    ));
}

#[test]
/// 因整份草稿超出标注总数被拒的图形，可以腾出额度后原样提交。
fn rejected_shape_can_be_retried_after_freeing_capacity_in_another_layer() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("limit.ziwei");
    let mut state = AppState::with_input(sample_input(false));
    let mark = Mark {
        ink: Ink::Indigo,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Rectangle([5.0, 5.0], [10.0, 10.0]),
    };
    state.workspace.marking.restore(vec![mark; 9_999], false);
    state.workspace.comments.restore(vec![Comment {
        position: [20.0, 40.0],
        title: "批注一".into(),
        body: String::new(),
        marks: Vec::new(),
        visible: true,
    }]);
    assert!(state.workspace.select_comment(Some(0)));
    let mut runtime = Runtime::new(state, view, (1300.0, 800.0), Env::new(false, 1.0));
    runtime.poll = Some(AppState::poll);
    runtime.frame(0.0);
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    draw(&mut runtime, (220.0, 300.0), (320.0, 360.0));
    assert_eq!(runtime.state.workspace.marking().marks().len(), 1);
    assert_eq!(
        runtime.state.workspace.marking().edit_error(),
        Some(ValidationError::TooManyMarks)
    );
    assert!(runtime.find("retry-annotation-draw").is_some());
    runtime.update(AppState::request_save_draft);
    runtime.resolve_file_dialog(Some(path.clone())).unwrap();
    super::draft::wait_draft(&mut runtime);
    assert!(path.is_file());
    assert!(runtime.state.workspace.marking().has_rejected_draw());
    assert!(runtime.state.document_modified());

    runtime.update(|state, tx| {
        assert!(state.workspace.marking.select_index(0));
        assert!(state.workspace.marking.delete_selected());
        tx.instant();
    });
    tap(&mut runtime, "retry-annotation-draw");
    assert!(!runtime.state.workspace.marking().has_rejected_draw());
    assert!(matches!(
        runtime.state.workspace.marking().marks()[1].kind,
        MarkKind::Rectangle([220.0, 300.0], [320.0, 360.0])
    ));
}

#[test]
/// 隐藏批注里的笔画仍需明确处理，保存回到该批注，明确放弃后退出。
fn rejected_draw_in_hidden_comment_cannot_be_silently_discarded() {
    let mut state = AppState::with_input(sample_input(false));
    let mark = Mark {
        ink: Ink::Indigo,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Pen(vec![[10.0, 10.0]; 1_000_000]),
    };
    state.workspace.marking.restore(vec![mark], false);
    state.workspace.comments.restore(vec![Comment {
        position: [20.0, 40.0],
        title: "未提交的批注".into(),
        body: String::new(),
        marks: Vec::new(),
        visible: true,
    }]);
    assert!(state.workspace.select_comment(Some(0)));
    state.document.mark_clean(state.workspace.draft_snapshot());
    let mut runtime = Runtime::new(state, view, (1300.0, 800.0), Env::new(false, 1.0));
    runtime.poll = Some(AppState::poll);
    runtime.frame(0.0);
    tap(&mut runtime, "mark-tool-pen");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    assert!(runtime.find("retry-annotation-draw").is_some());
    assert!(runtime.find("shorten-annotation-draw").is_none());

    runtime.update(|state, tx| {
        state.workspace.toggle_comments();
        tx.instant();
    });
    assert!(!runtime.state.workspace.marking().has_rejected_draw());
    assert!(runtime.state.document_modified());

    runtime.update(AppState::request_new_draft);
    assert!(runtime.state.unsaved_prompt());
    runtime.frame(0.0);
    tap(&mut runtime, "document-save");
    assert!(runtime.file_dialog().is_none());
    assert!(!runtime.state.unsaved_prompt());
    assert!(runtime.state.workspace.marking().has_rejected_draw());
    assert!(runtime.find("retry-annotation-draw").is_some());
    assert!(runtime.find("discard-annotation-draw").is_some());

    runtime.update(|state, tx| {
        state.workspace.toggle_comments();
        tx.instant();
    });
    runtime.update(AppState::request_quit);
    assert!(runtime.state.unsaved_prompt());
    assert!(runtime.shell_request.is_none());
    runtime.frame(0.0);
    tap(&mut runtime, "document-discard");
    assert!(matches!(runtime.shell_request, Some(rune::Shell::Quit)));
    assert!(
        runtime
            .state
            .workspace
            .comments
            .rejected_draw_index()
            .is_none()
    );
    assert!(!runtime.state.document_modified());
}

/// 定位缩放柄并按指定窗口位移拖动。
pub(super) fn drag_handle(runtime: &mut Runtime<AppState>, key: &str, dx: f32, dy: f32) {
    let ([x, y, width, height], _) = runtime.presented(key).expect("selection handle");
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    runtime.pointer_move(x + dx, y + dy);
    runtime.frame(0.0);
    runtime.pointer_up(x + dx, y + dy);
    runtime.frame(0.0);
}

#[test]
/// 验证排盘控件变化先提交文字，导出捕获完整内容。
fn changing_chart_controls_commits_pending_annotation_text_before_export_capture() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-text");
    click_chart(&mut runtime, (220.0, 200.0));
    runtime.ime(rune::Ime::Commit("待提交".into()));
    runtime.frame(0.0);
    assert!(runtime.state.workspace.marking.text().is_some());

    tap(&mut runtime, "stem-1");
    assert!(runtime.state.workspace.marking.text().is_none());
    assert_eq!(runtime.state.session().input().stem.unwrap().name(), "乙");
    let snapshot = runtime.state.workspace.capture_export_image();
    assert!(matches!(
        &snapshot.annotations()[0].kind,
        MarkKind::Text { value, .. } if value == "待提交"
    ));
    assert_eq!(snapshot.view().chart, runtime.state.session().chart());
}

#[test]
/// 验证矩形选择、平移、缩放及撤销链路。
fn rectangle_can_be_selected_moved_resized_and_undone() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    assert_eq!(runtime.state.workspace.marking.selected_index(), Some(0));
    assert!(runtime.presented("annotation-handle-se").is_some());
    tap(&mut runtime, "mark-tool-select");
    click_chart(&mut runtime, (450.0, 400.0));
    assert!(runtime.state.workspace.marking.selected().is_none());

    draw(&mut runtime, (200.0, 230.0), (240.0, 260.0));
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Rectangle([240.0, 230.0], [340.0, 290.0])
    ));
    tap(&mut runtime, "mark-undo");
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Rectangle([200.0, 200.0], [300.0, 260.0])
    ));

    drag_handle(&mut runtime, "annotation-handle-se", 50.0, 30.0);
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Rectangle([200.0, 200.0], [350.0, 290.0])
    ));
    tap(&mut runtime, "mark-undo");
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Rectangle([200.0, 200.0], [300.0, 260.0])
    ));
}

#[test]
/// 验证工具按钮保持完整命中区域。
fn tool_button_retains_its_full_click_area() {
    let mut runtime = runtime();
    let ([x, y, width, height], _) = runtime.presented("mark-tool-rectangle").unwrap();
    runtime.pointer_down(x + 1.0, y + height / 2.0);
    runtime.pointer_up(x + 1.0, y + height / 2.0);
    runtime.frame(0.0);
    assert_eq!(runtime.state.workspace.marking.tool(), Tool::Rectangle);
    tap(&mut runtime, "mark-tool-select");
    runtime.pointer_down(x + width - 1.0, y + height / 2.0);
    runtime.pointer_up(x + width - 1.0, y + height / 2.0);
    runtime.frame(0.0);
    assert_eq!(runtime.state.workspace.marking.tool(), Tool::Rectangle);
}

#[test]
fn thin_ellipse_is_selectable_on_its_visible_stroke() {
    let mut ui = runtime();
    tap(&mut ui, "mark-tool-ellipse");
    draw(&mut ui, (150.0, 200.0), (450.0, 202.0));
    tap(&mut ui, "mark-tool-select");
    click_chart(&mut ui, (500.0, 400.0));
    assert_eq!(ui.state.workspace.marking.selected_index(), None);
    click_chart(&mut ui, (305.0, 201.0));
    assert_eq!(ui.state.workspace.marking.selected_index(), Some(0));
}

#[test]
/// 验证线、箭头、椭圆和画笔的缩放柄可用。
fn line_arrow_ellipse_and_pen_expose_working_resize_handles() {
    for (key, handle) in [
        ("mark-tool-line", "annotation-handle-end"),
        ("mark-tool-arrow", "annotation-handle-end"),
        ("mark-tool-ellipse", "annotation-handle-se"),
        ("mark-tool-pen", "annotation-handle-se"),
    ] {
        let mut runtime = runtime();
        tap(&mut runtime, key);
        draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
        let before = runtime.state.workspace.marking.marks()[0].clone();
        drag_handle(&mut runtime, handle, 40.0, 25.0);
        assert_ne!(
            runtime.state.workspace.marking.marks()[0],
            before,
            "{key} did not resize"
        );
        tap(&mut runtime, "mark-undo");
        assert_eq!(
            runtime.state.workspace.marking.marks()[0],
            before,
            "{key} undo"
        );
    }
}

#[test]
/// 验证双击重编辑文字且撤销恢复原内容。
fn double_click_reedits_text_and_undo_restores_its_previous_content() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-text");
    click_chart(&mut runtime, (220.0, 200.0));
    runtime.ime(rune::Ime::Commit("原文字".into()));
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    tap(&mut runtime, "mark-tool-select");
    runtime.frame(0.8);
    click_chart(&mut runtime, (225.0, 210.0));
    runtime.frame(0.1);
    click_chart(&mut runtime, (225.0, 210.0));
    assert!(
        runtime.state.workspace.marking.text().is_some(),
        "double click must reopen the editor"
    );
    assert!(runtime.state.workspace.marking.text().unwrap().1.focused);
    runtime.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    runtime.ime(rune::Ime::Commit("修改后".into()));
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert_eq!(runtime.state.workspace.marking.marks().len(), 1);
    assert!(matches!(&runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Text { value, .. } if value == "修改后"));
    tap(&mut runtime, "mark-undo");
    assert!(matches!(&runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Text { value, .. } if value == "原文字"));
}

#[test]
/// 验证文字缩放后的字号在重开编辑时保留。
fn text_resizes_and_keeps_its_size_when_reopened() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-text");
    click_chart(&mut runtime, (220.0, 200.0));
    runtime.ime(rune::Ime::Commit("命宫".into()));
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    drag_handle(&mut runtime, "annotation-handle-se", 35.0, 20.0);
    let MarkKind::Text { size, .. } = &runtime.state.workspace.marking.marks()[0].kind else {
        panic!("text")
    };
    let size = *size;
    assert!(size > 18.0);
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(runtime.state.workspace.marking.text().is_some());
    assert!((runtime.state.workspace.marking.text_size() - size).abs() < 0.01);
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    tap(&mut runtime, "mark-undo");
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Text { size: 18.0, .. }
    ));
}

#[test]
/// 验证盘面边缘文字仍可移动及再次编辑。
fn text_can_move_and_be_reedited_at_the_chart_edge() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-text");
    click_chart(&mut runtime, (650.0, 200.0));
    runtime.ime(rune::Ime::Commit("一".into()));
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    let mark = &runtime.state.workspace.marking.marks()[0];
    let rect = crate::annotation::measure_bounds(mark);
    let center = (
        (rect.min[0] + rect.max[0]) / 2.0,
        (rect.min[1] + rect.max[1]) / 2.0,
    );
    draw(&mut runtime, center, (center.0 + 55.0, center.1));
    let MarkKind::Text { origin, .. } = &runtime.state.workspace.marking.marks()[0].kind else {
        panic!("text")
    };
    assert!(
        origin[0] > 620.0,
        "text did not move toward the edge: {origin:?}"
    );
    let rect = crate::annotation::measure_bounds(&runtime.state.workspace.marking.marks()[0]);
    let center = (
        (rect.min[0] + rect.max[0]) / 2.0,
        (rect.min[1] + rect.max[1]) / 2.0,
    );
    runtime.frame(0.8);
    click_chart(&mut runtime, center);
    runtime.frame(0.1);
    click_chart(&mut runtime, center);
    assert!(runtime.state.workspace.marking.text().is_some());
    assert!(runtime.presented("annotation-text").is_some());
}

#[test]
/// 验证键盘微移、删除和恢复选中标注。
fn keyboard_can_nudge_delete_and_restore_the_selected_mark() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-line");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    let original = runtime.state.workspace.marking.marks()[0].clone();
    runtime.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Line([201.0, 200.0], [301.0, 260.0])
    ));
    runtime.key(KeyEvent {
        key: Key::Delete,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(runtime.state.workspace.marking.marks().is_empty());
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks().len(), 1);
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks()[0], original);
}

#[test]
fn selected_palette_tracks_undo_and_redo() {
    let mut ui = runtime();
    tap(&mut ui, "mark-tool-rectangle");
    draw(&mut ui, (200.0, 200.0), (300.0, 260.0));
    tap(&mut ui, "mark-tool-rectangle");
    tap(&mut ui, "mark-color-1");
    for (button, expected) in [("mark-undo", Ink::Indigo), ("mark-redo", Ink::Teal)] {
        tap(&mut ui, button);
        let marking = &ui.state.workspace.marking;
        assert_eq!(marking.selected_index(), Some(0));
        assert_eq!(marking.marks()[0].ink, expected);
        assert_eq!(marking.ink(), expected);
    }
}

#[test]
/// 验证重叠对象优先选择顶层，颜色变化可撤销。
fn topmost_overlapping_mark_is_selected_and_color_change_can_be_undone() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    tap(&mut runtime, "mark-tool-ellipse");
    draw(&mut runtime, (120.0, 230.0), (220.0, 290.0));
    tap(&mut runtime, "mark-tool-select");
    click_chart(&mut runtime, (450.0, 400.0));
    click_chart(&mut runtime, (200.0, 236.0));
    assert_eq!(runtime.state.workspace.marking.selected_index(), Some(1));
    tap(&mut runtime, "mark-tool-ellipse");
    tap(&mut runtime, "mark-color-1");
    assert_eq!(runtime.state.workspace.marking.marks()[1].ink, Ink::Teal);
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks()[1].ink, Ink::Indigo);
}

#[test]
fn pen_dot_shrinks_when_side_handle_moves_inward() {
    let mut ui = runtime();
    tap(&mut ui, "mark-tool-pen");
    click_chart(&mut ui, (250.0, 250.0));
    drag_handle(&mut ui, "annotation-handle-se", 90.0, 90.0);
    let width = ui.state.workspace.marking.marks()[0].stroke_width;
    drag_handle(&mut ui, "annotation-handle-e", -10.0, 0.0);
    assert!(ui.state.workspace.marking.marks()[0].stroke_width < width);
}

#[test]
/// 验证单点画笔可缩放并撤销。
fn pen_dot_can_be_resized_and_undone() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-pen");
    click_chart(&mut runtime, (250.0, 250.0));
    let before = runtime.state.workspace.marking.marks()[0].clone();
    drag_handle(&mut runtime, "annotation-handle-se", 25.0, 25.0);
    assert!(runtime.state.workspace.marking.marks()[0].stroke_width > before.stroke_width);
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks()[0], before);
}

#[test]
/// 验证指针样式区分移动和缩放操作。
fn pointer_indicates_moving_and_resizing() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    let (x, y) = chart_point(&runtime, 300.0, 230.0);
    runtime.pointer_move(x, y);
    runtime.frame(0.0);
    assert_eq!(runtime.cursor(), rune::Cursor::ResizeColumn);
    let (x, y) = chart_point(&runtime, 250.0, 230.0);
    runtime.pointer_move(x, y);
    runtime.frame(0.0);
    assert_eq!(runtime.cursor(), rune::Cursor::Grab);
}

#[test]
/// 验证标注具有无障碍对象且可键盘移动。
fn annotation_is_accessible_and_can_be_moved_from_the_keyboard() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    let object = runtime
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("annotation-object-0"))
        .expect("accessible annotation");
    assert_eq!(object.role, "button");
    assert_eq!(object.label.as_deref(), Some("第1个矩形标注"));
    assert!(runtime.accessibility_action(
        "annotation-object-0",
        rune::accesskit::Action::Focus,
        None
    ));
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Rectangle([201.0, 200.0], [301.0, 260.0])
    ));
    runtime.key(KeyEvent {
        key: Key::Right,
        mods: Mods {
            alt: true,
            ..Mods::default()
        },
    });
    runtime.frame(0.0);
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Rectangle([201.0, 200.0], [302.0, 260.0])
    ));
}

#[test]
/// 验证文字对象获焦后可按回车重开编辑。
fn accessible_text_can_be_reopened_with_enter() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-text");
    click_chart(&mut runtime, (220.0, 200.0));
    runtime.ime(rune::Ime::Commit("命宫".into()));
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(runtime.accessibility_action(
        "annotation-object-0",
        rune::accesskit::Action::Focus,
        None
    ));
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert_eq!(
        runtime.state.workspace.marking.text().unwrap().1.text,
        "命宫"
    );
    assert!(runtime.state.workspace.marking.text().unwrap().1.focused);
}

#[test]
fn wrapped_text_bounds_match_hit_handles_and_accessibility_in_both_languages() {
    use crate::i18n::ChineseVariant;

    let text = "命宮流年參照這一行需要換行\n第二行";
    for variant in [ChineseVariant::Simplified, ChineseVariant::Traditional] {
        let _language = crate::fonts::language_scope(variant.tag());
        let mut state = AppState::with_input(sample_input(false));
        state.workspace.set_chinese_variant(variant);
        let mut runtime = Runtime::with_text(
            state,
            view,
            (1300.0, 800.0),
            Env::new(false, 1.0),
            crate::fonts::text_system(variant.tag()),
        );
        runtime.frame(0.0);
        tap(&mut runtime, "mark-tool-text");
        click_chart(&mut runtime, (550.0, 400.0));
        runtime.ime(rune::Ime::Commit(text.into()));
        runtime.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        runtime.frame(0.0);

        let mark = &runtime.state.workspace.marking().marks()[0];
        let bounds = crate::annotation::measure_bounds(mark);
        assert!(bounds.height() > 48.0);
        let (left, top) = chart_point(&runtime, bounds.min[0], bounds.min[1]);
        let (right, bottom) = chart_point(&runtime, bounds.max[0], bounds.max[1]);
        let ([x, y, w, h], _) = runtime.presented("annotation-object-0").unwrap();
        for (actual, expected) in [x, y, x + w, y + h]
            .into_iter()
            .zip([left, top, right, bottom])
        {
            assert!(
                (actual - expected).abs() < 0.1,
                "{variant:?}: {actual} != {expected}"
            );
        }
        let object = runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("annotation-object-0"))
            .unwrap();
        assert_eq!(object.role, "button");
        assert!(
            object
                .label
                .as_deref()
                .is_some_and(|label| label.contains(text))
        );

        tap(&mut runtime, "mark-tool-select");
        click_chart(&mut runtime, (340.0, 350.0));
        assert!(runtime.state.workspace.marking().selected_index().is_none());
        // 在远离起点的换行区域点击，检验后续行也参与命中。
        click_chart(&mut runtime, (bounds.min[0] + 8.0, bounds.max[1] - 8.0));
        assert_eq!(runtime.state.workspace.marking().selected_index(), Some(0));
        let ([x, y, w, h], _) = runtime.presented("annotation-handle-se").unwrap();
        assert!((x + w / 2.0 - right).abs() < 0.1);
        assert!((y + h / 2.0 - bottom).abs() < 0.1);
    }
}

#[test]
/// 验证取消平移恢复对象且不增加撤销记录。
fn cancelling_a_move_restores_the_object_and_does_not_add_an_undo_step() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    let before = runtime.state.workspace.marking.marks()[0].clone();
    let (x, y) = chart_point(&runtime, 200.0, 230.0);
    runtime.pointer_down(x, y);
    runtime.pointer_move(x + 40.0, y + 30.0);
    runtime.frame(0.0);
    assert_ne!(runtime.state.workspace.marking.marks()[0], before);
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert_eq!(runtime.state.workspace.marking.marks()[0], before);
    tap(&mut runtime, "mark-undo");
    assert!(runtime.state.workspace.marking.marks().is_empty());
}

#[test]
/// 验证有标注后空白宫位点击仍可切换飞宫。
fn blank_palace_click_still_toggles_flying_after_marks_exist() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    tap(&mut runtime, "mark-tool-select");
    tap(&mut runtime, "palace-0");
    assert!(runtime.state.session().view().flying.is_some());
    tap(&mut runtime, "palace-0");
    assert!(runtime.state.session().view().flying.is_none());
}

#[test]
/// 验证绘制工具保留宫位点击语义且清空可撤销。
fn drawing_tools_preserve_palace_clicks_and_support_undoable_clear() {
    let mut runtime = runtime();
    tap(&mut runtime, "palace-0");
    assert!(runtime.state.session().view().flying.is_some());

    for (key, tool, start, end) in [
        (
            "mark-tool-rectangle",
            Tool::Rectangle,
            (60.0, 70.0),
            (120.0, 110.0),
        ),
        (
            "mark-tool-ellipse",
            Tool::Ellipse,
            (230.0, 70.0),
            (290.0, 110.0),
        ),
        (
            "mark-tool-arrow",
            Tool::Arrow,
            (360.0, 70.0),
            (420.0, 110.0),
        ),
        ("mark-tool-line", Tool::Line, (60.0, 250.0), (120.0, 290.0)),
        ("mark-tool-pen", Tool::Pen, (230.0, 250.0), (290.0, 290.0)),
    ] {
        tap(&mut runtime, key);
        assert_eq!(runtime.state.workspace.marking.tool(), tool);
        draw(&mut runtime, start, end);
        assert!(runtime.state.session().view().flying.is_some());
    }
    let marks = runtime.state.workspace.marking.marks();
    assert_eq!(marks.len(), 5);
    assert!(matches!(marks[0].kind, MarkKind::Rectangle(..)));
    assert!(matches!(marks[1].kind, MarkKind::Ellipse(..)));
    assert!(matches!(marks[2].kind, MarkKind::Arrow(..)));
    assert!(matches!(marks[3].kind, MarkKind::Line(..)));
    assert!(matches!(marks[4].kind, MarkKind::Pen(..)));
    let originals = marks.to_vec();
    tap(&mut runtime, "mark-clear");
    assert!(runtime.state.workspace.marking.marks().is_empty());
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks(), originals);
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks().len(), 4);
    tap(&mut runtime, "mark-tool-select");
    tap(&mut runtime, "palace-0");
    assert!(runtime.state.session().view().flying.is_none());
}

#[test]
/// 验证文字组合输入、配色及导出前提交。
fn text_supports_ime_color_and_commits_before_export() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-text");
    assert!(runtime.state.workspace.marking.palette_open());
    tap(&mut runtime, "mark-color-4");
    tap(&mut runtime, "mark-weight-2");
    assert!(runtime.state.workspace.marking.palette_open());
    let (x, y) = chart_point(&runtime, 250.0, 200.0);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert!(!runtime.state.workspace.marking.palette_open());
    assert!(runtime.state.workspace.marking.text().unwrap().1.focused);
    runtime.ime(rune::Ime::Preedit("ming".into(), Some((4, 4)), Vec::new()));
    runtime.ime(rune::Ime::Commit("命宫".into()));
    runtime.frame(0.0);
    assert_eq!(
        runtime.state.workspace.marking.text().unwrap().1.text,
        "命宫"
    );
    tap(&mut runtime, "export-image");
    assert!(runtime.file_dialog().is_some());
    assert!(runtime.state.workspace.marking.text().is_none());
    let mark = &runtime.state.workspace.marking.marks()[0];
    assert_eq!(mark.ink, Ink::Gold);
    assert_eq!(mark.weight, Weight::Thick);
    assert!(matches!(&mark.kind, MarkKind::Text { value, .. } if value == "命宫"));
}

#[test]
/// 验证回车及外部点击提交文字，快捷键随后可撤销。
fn text_commits_on_enter_and_clicking_outside_then_shortcut_undoes_it() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-text");
    for (at, value, enter) in [
        ((200.0, 200.0), "第一处", true),
        ((280.0, 260.0), "第二处", false),
    ] {
        let (x, y) = chart_point(&runtime, at.0, at.1);
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);
        runtime.ime(rune::Ime::Commit(value.into()));
        runtime.frame(0.0);
        if enter {
            runtime.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            runtime.frame(0.0);
        } else {
            tap_blank(&mut runtime);
        }
        assert!(runtime.state.workspace.marking.text().is_none());
    }
    assert_eq!(runtime.state.workspace.marking.marks().len(), 2);
    runtime.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    runtime.frame(0.0);
    assert_eq!(runtime.state.workspace.marking.marks().len(), 1);
    assert!(
        matches!(&runtime.state.workspace.marking.marks()[0].kind, MarkKind::Text { value, .. } if value == "第一处")
    );
}

#[test]
fn text_editor_grows_to_show_lines_wrapped_at_chart_edge() {
    let mut ui = runtime();
    tap(&mut ui, "mark-tool-text");
    click_chart(&mut ui, (570.0, 250.0));
    let initial = ui.presented("annotation-text").unwrap().0[3];
    ui.ime(rune::Ime::Commit("这是需要换行的备注内容".repeat(5)));
    ui.frame(0.0);
    let editing = ui.presented("annotation-text").unwrap().0[3];
    ui.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    ui.frame(0.0);
    let committed = ui.presented("annotation-object-0").unwrap().0[3];
    assert!(committed > initial * 2.0);
    assert!(editing >= committed, "{editing} < {committed}");
}

#[test]
/// 验证 Shift 加回车输入多行文字。
fn text_supports_multiple_lines_with_shift_enter() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-text");
    let (x, y) = chart_point(&runtime, 240.0, 210.0);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    let initial_height = runtime.presented("annotation-text").unwrap().0[3];
    runtime.ime(rune::Ime::Commit("第一行".into()));
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    runtime.ime(rune::Ime::Commit("第二行".into()));
    runtime.frame(0.0);
    assert!(runtime.presented("annotation-text").unwrap().0[3] > initial_height);
    runtime.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(
        matches!(&runtime.state.workspace.marking.marks()[0].kind, MarkKind::Text { value, .. } if value == "第一行\n第二行")
    );
}

#[test]
/// 验证取消的手势及文字不产生标注。
fn cancelled_gesture_and_text_do_not_create_marks() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-arrow");
    let (x, y) = chart_point(&runtime, 200.0, 200.0);
    runtime.pointer_down(x, y);
    runtime.pointer_move(x + 60.0, y + 40.0);
    runtime.frame(0.0);
    assert!(runtime.state.workspace.marking.preview().is_some());
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(runtime.state.workspace.marking.preview().is_none());
    assert!(runtime.state.workspace.marking.marks().is_empty());
    tap(&mut runtime, "mark-tool-text");
    let (x, y) = chart_point(&runtime, 260.0, 260.0);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    runtime.ime(rune::Ime::Commit("草稿".into()));
    runtime.frame(0.0);
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(runtime.state.workspace.marking.text().is_none());
    assert!(runtime.state.workspace.marking.marks().is_empty());
}

#[test]
/// 验证侧栏收起时标注跟随命盘。
fn annotations_follow_the_chart_when_the_sidebar_collapses() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-line");
    draw(&mut runtime, (200.0, 200.0), (300.0, 300.0));
    let before = runtime.state.workspace.marking.marks().to_vec();
    tap(&mut runtime, "toggle-sidebar");
    runtime.frame(1.2);
    assert_eq!(runtime.state.workspace.marking.marks(), before);
    tap(&mut runtime, "mark-tool-select");
    let (x, y) = chart_point(&runtime, 500.0, 400.0);
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    tap(&mut runtime, "mark-tool-line");
    draw(&mut runtime, (220.0, 200.0), (320.0, 300.0));
    let marks = runtime.state.workspace.marking.marks();
    assert_eq!(marks.len(), 2);
    let (MarkKind::Line(a, b), MarkKind::Line(c, d)) = (&marks[0].kind, &marks[1].kind) else {
        panic!("expected two lines")
    };
    assert!((a[0] + 20.0 - c[0]).abs() < 0.1);
    assert!((a[1] - c[1]).abs() < 0.1);
    assert!((b[0] + 20.0 - d[0]).abs() < 0.1);
    assert!((b[1] - d[1]).abs() < 0.1);
}

#[test]
/// 验证更多菜单尺寸紧凑并相对触发器居中。
fn more_menu_is_compact_and_centered_on_its_trigger() {
    for (width, height) in [(1300.0, 800.0), (900.0, 600.0)] {
        let mut runtime = Runtime::new(
            AppState::default(),
            view,
            (width, height),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        for collapsed in [false, true] {
            if collapsed {
                tap(&mut runtime, "toggle-sidebar");
                runtime.frame(1.0);
            }
            tap(&mut runtime, "mark-more");
            runtime.frame(1.0);
            let ([x, y, w, h], _) = runtime.presented("marking-more-menu").unwrap();
            let ([button_x, button_y, button_w, _], _) = runtime.presented("mark-more").unwrap();
            assert_eq!(w, 112.0);
            assert!((x + w / 2.0 - button_x - button_w / 2.0).abs() < 0.1);
            assert!((button_y - y - h - 8.0).abs() < 0.1);
            assert!(x >= 0.0 && x + w <= width && y >= 0.0);
            tap(&mut runtime, "mark-more");
            runtime.frame(1.0);
        }
    }
}

#[test]
/// 验证隐藏标注不丢弃对象且可恢复显示。
fn more_menu_hides_marks_without_discarding_them_and_restores_them() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    tap(&mut runtime, "mark-more");
    assert!(runtime.presented("marking-more-menu").is_some());
    tap(&mut runtime, "mark-toggle-visible");
    assert!(!runtime.state.workspace.marking.visible());
    assert_eq!(runtime.state.workspace.marking.marks().len(), 1);
    assert!(runtime.presented("annotation-layer").is_none());
    assert!(runtime.presented("annotation-surface").is_none());
    tap(&mut runtime, "mark-more");
    tap(&mut runtime, "mark-toggle-visible");
    assert!(runtime.state.workspace.marking.visible());
    assert!(runtime.presented("annotation-layer").is_some());
}

#[test]
/// 验证十二宫右键按实际宫支设置大限，同时更新侧栏且不改动本命或流年输入。
fn palace_context_sets_decade_for_each_palace() {
    for size in [(1300.0, 800.0), (900.0, 600.0)] {
        let mut runtime = Runtime::new(
            AppState::with_input(sample_input(true)),
            view,
            size,
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        let before = runtime.state.session().input().clone();
        for index in 0..12 {
            let branch = runtime.state.session().chart().palaces[index].branch;
            let (x, y) = runtime.find(&format!("palace-{index}")).unwrap();
            runtime.secondary_down(x, y);
            runtime.secondary_up(x, y);
            runtime.frame(0.0);
            let ([x, y, width, height], _) = runtime.presented("palace-context-menu").unwrap();
            assert!(x >= 0.0 && y >= 0.0 && x + width <= size.0 && y + height <= size.1);
            tap(&mut runtime, "palace-set-decade");
            assert!(
                !runtime.state.workspace.menu_open(),
                "宫位 {index} 的菜单未关闭"
            );
            assert_eq!(runtime.state.session().chart().decade, Some(branch));
            assert_eq!(runtime.state.session().input().decade, Some(branch));
            assert_eq!(runtime.state.session().input().main, before.main);
            assert_eq!(runtime.state.session().input().yearly, before.yearly);
            assert!(runtime.state.session().view().flying.is_none());
            runtime.frame(0.3);
            assert!(runtime.presented("palace-context-menu").is_none());
            assert_selected_indicator(&runtime, "decade", &branch.index().to_string());
        }
    }
}

#[test]
/// 验证中央空白、命宫前置条件、键盘打开与关闭，以及关闭后的宫位焦点。
fn palace_context_respects_incomplete_input_and_keyboard_focus() {
    let mut incomplete = Runtime::new(
        AppState::default(),
        view,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    incomplete.on_key = Some(on_key);
    incomplete.frame(0.0);
    let (x, y) = chart_point(&incomplete, 330.0, 330.0);
    incomplete.secondary_down(x, y);
    incomplete.secondary_up(x, y);
    incomplete.frame(0.0);
    assert!(incomplete.presented("palace-context-menu").is_none());
    assert!(incomplete.presented("chart-context-menu").is_some());
    incomplete.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    incomplete.frame(0.0);
    let (x, y) = incomplete.find("palace-0").unwrap();
    incomplete.secondary_down(x, y);
    incomplete.secondary_up(x, y);
    incomplete.frame(0.0);
    assert!(incomplete.elements().iter().any(|element| {
        element.key.as_deref() == Some("palace-set-decade") && !element.focusable
    }));
    tap(&mut incomplete, "palace-set-decade");
    assert!(incomplete.state.session().input().decade.is_none());

    let mut runtime = runtime();
    let before = runtime.state.session().chart().decade;
    runtime.update(|_, tx| tx.focus("palace-1", true));
    for (key, mods) in [
        (Key::ContextMenu, Mods::default()),
        (Key::Escape, Mods::default()),
        (
            Key::Function(10),
            Mods {
                shift: true,
                ..Mods::default()
            },
        ),
        (Key::Enter, Mods::default()),
    ] {
        runtime.key(KeyEvent {
            key: key.clone(),
            mods,
        });
        runtime.frame(0.0);
        match key {
            Key::ContextMenu | Key::Function(10) => {
                assert!(runtime.elements().iter().any(|element| {
                    element.key.as_deref() == Some("palace-set-decade") && element.focused
                }))
            }
            Key::Escape => {
                assert!(runtime.presented("palace-context-menu").is_none());
                assert_eq!(runtime.state.session().chart().decade, before);
            }
            _ => {
                let chart = runtime.state.session().chart();
                assert_eq!(chart.decade, Some(chart.palaces[1].branch));
            }
        }
    }
    assert!(
        runtime
            .elements()
            .iter()
            .any(|element| { element.key.as_deref() == Some("palace-1") && element.focused })
    );
}

#[test]
/// 验证右键复制、层级、删除和重做操作。
fn context_menu_duplicates_reorders_and_deletes_with_redo() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-rectangle");
    draw(&mut runtime, (200.0, 200.0), (300.0, 260.0));
    tap(&mut runtime, "mark-tool-select");
    // 标注交互层覆盖整个盘面，未命中标注时仍可打开宫位菜单。
    let (x, y) = chart_point(&runtime, 40.0, 40.0);
    runtime.secondary_down(x, y);
    runtime.secondary_up(x, y);
    runtime.frame(0.0);
    assert!(runtime.presented("palace-context-menu").is_some());
    tap_blank(&mut runtime);
    assert!(runtime.presented("palace-context-menu").is_none());
    let (x, y) = chart_point(&runtime, 240.0, 200.0);
    runtime.secondary_down(x, y);
    runtime.secondary_up(x, y);
    runtime.frame(0.0);
    assert!(runtime.presented("marking-context-menu").is_some());
    assert!(runtime.presented("palace-context-menu").is_none());
    tap(&mut runtime, "mark-duplicate");
    assert_eq!(runtime.state.workspace.marking.marks().len(), 2);
    let before = runtime.state.workspace.marking.marks().to_vec();
    let (x, y) = chart_point(&runtime, 252.0, 212.0);
    runtime.secondary_down(x, y);
    runtime.secondary_up(x, y);
    runtime.frame(0.0);
    tap(&mut runtime, "mark-layer-backward");
    assert_ne!(runtime.state.workspace.marking.marks(), before);
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks(), before);
    tap(&mut runtime, "mark-redo");
    assert_ne!(runtime.state.workspace.marking.marks(), before);
    let (x, y) = chart_point(&runtime, 252.0, 212.0);
    runtime.secondary_down(x, y);
    runtime.secondary_up(x, y);
    runtime.frame(0.0);
    tap(&mut runtime, "mark-delete");
    assert_eq!(runtime.state.workspace.marking.marks().len(), 1);
    tap(&mut runtime, "mark-undo");
    assert_eq!(runtime.state.workspace.marking.marks().len(), 2);
}

#[test]
/// 验证拖动中按住 Shift 会约束形状。
fn shift_held_during_pointer_drag_constrains_the_shape() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-tool-ellipse");
    runtime.physical_input(rune::PhysicalInput::Modifiers(Mods {
        shift: true,
        ..Default::default()
    }));
    draw(&mut runtime, (100.0, 100.0), (170.0, 120.0));
    runtime.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    assert!(matches!(
        runtime.state.workspace.marking.marks()[0].kind,
        MarkKind::Ellipse([100.0, 100.0], [170.0, 170.0])
    ));
}

#[test]
/// 验证草稿菜单保存和恢复命盘及可编辑标注。
fn draft_menu_saves_and_restores_chart_and_editable_annotations() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.ziwei");
    let mut runtime = runtime();
    runtime.poll = Some(AppState::poll);
    tap(&mut runtime, "mark-tool-highlighter");
    draw(&mut runtime, (100.0, 100.0), (180.0, 130.0));
    let original = runtime.state.workspace.marking.marks().to_vec();
    tap(&mut runtime, "mark-more");
    tap(&mut runtime, "draft-save");
    assert_eq!(runtime.file_dialog().unwrap().0, FileDialogKind::Save);
    runtime.resolve_file_dialog(Some(path.clone())).unwrap();
    let wait = |runtime: &mut Runtime<AppState>| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        runtime.frame(0.0);
        while runtime.state.document.is_working() {
            runtime.frame(0.0);
            assert!(
                std::time::Instant::now() < deadline,
                "draft worker timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        runtime.frame(0.0);
    };
    wait(&mut runtime);
    assert!(path.exists());
    tap(&mut runtime, "mark-clear");
    assert!(runtime.state.workspace.marking.marks().is_empty());
    tap(&mut runtime, "mark-more");
    tap(&mut runtime, "draft-open");
    assert_eq!(runtime.file_dialog().unwrap().0, FileDialogKind::Open);
    runtime.resolve_file_dialog(Some(path)).unwrap();
    wait(&mut runtime);
    assert!(runtime.presented("document-unsaved").is_some());
    tap(&mut runtime, "document-discard");
    assert_eq!(runtime.state.workspace.marking.marks(), original);
    assert!(runtime.state.workspace.marking.select_at([100.0, 100.0]));
    assert!(runtime.state.workspace.marking.nudge_selected([5.0, 0.0]));
}

#[test]
/// 验证各文字和字重使用的内嵌字体及有效字形。
fn representative_text_uses_expected_embedded_faces() {
    use parley::PositionedLayoutItem;
    let _language = crate::fonts::language_scope(crate::fonts::DEFAULT_LANGUAGE);
    assert_eq!(
        crate::fonts::FONTS.families.0.split(',').next(),
        Some(zhiji_ui::FONT_FAMILY)
    );
    let mut text = crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE);
    for (sample, weight, expected) in [
        ("命", 400.0, &[0][..]),
        ("命", 600.0, &[0]),
        ("命", 700.0, &[0]),
        ("ABCD", 900.0, &[0]),
        ("简体中文 繁體中文", 400.0, &[0]),
        ("體國龍龜鬱龘", 400.0, &[0]),
        ("ABC 123 ·•°", 400.0, &[0]),
        ("𠯫", 400.0, &[1]),
    ] {
        let layout = text.layout_rich(sample, &[], zhiji_ui::font(16.0, weight), 1.0, None);
        let mut faces = Vec::new();
        for item in layout.lines().flat_map(|line| line.items()) {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                faces.push(
                    crate::fonts::FONTS
                        .files
                        .iter()
                        .position(|face| run.run().font().data.as_ref() == *face)
                        .expect("文字应使用内嵌字体"),
                );
                assert!(
                    run.glyphs().all(|glyph| glyph.id != 0),
                    "{sample:?} 存在缺字"
                );
            }
        }
        assert_eq!(faces, expected, "{sample:?} 字重 {weight}");
    }
}

#[test]
/// 验证思源宋体的简体、台湾繁体及香港繁体字形可以分别取到。
fn chinese_font_exposes_regional_locale_variants() {
    /// 按语言标签收集排版后的字形编号。
    fn glyphs(language: &'static str) -> Vec<u32> {
        let _language = crate::fonts::language_scope(language);
        let mut text = crate::fonts::text_system(language);
        let layout = text.layout_rich(
            "骨直今門戶",
            &[],
            zhiji_ui::fixed_font(16.0, 400.0, 16.0),
            1.0,
            None,
        );
        layout
            .lines()
            .flat_map(|line| line.items())
            .filter_map(|item| match item {
                parley::PositionedLayoutItem::GlyphRun(run) => Some(run),
                _ => None,
            })
            .flat_map(|run| run.glyphs().map(|glyph| glyph.id).collect::<Vec<_>>())
            .collect()
    }
    let simplified = glyphs("zh-Hans");
    let traditional = glyphs("zh-Hant");
    let hong_kong = glyphs("zh-HK");
    assert!(simplified.iter().all(|id| *id != 0));
    assert!(traditional.iter().all(|id| *id != 0));
    assert!(hong_kong.iter().all(|id| *id != 0));
    assert_ne!(simplified, traditional);
    assert_ne!(traditional, hong_kong);
    crate::fonts::select_language(crate::fonts::DEFAULT_LANGUAGE);
}

#[test]
/// 验证标注菜单和草稿对话框使用内嵌字体。
fn marking_menus_and_draft_dialog_use_the_embedded_faces() {
    use parley::PositionedLayoutItem;
    let _language = crate::fonts::language_scope(crate::fonts::DEFAULT_LANGUAGE);
    let mut text = crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE);
    for (label, weight, face) in [
        ("复制图片", 400.0, 0),
        ("隐藏标注", 400.0, 0),
        ("显示标注", 400.0, 0),
        ("新建草稿", 400.0, 0),
        ("保存草稿", 400.0, 0),
        ("保存草稿…", 400.0, 0),
        ("打开草稿", 400.0, 0),
        ("复制标注", 400.0, 0),
        ("上移一层", 400.0, 0),
        ("下移一层", 400.0, 0),
        ("删除标注", 400.0, 0),
        ("当前盘面和标注将被替换，请先保存需要保留的内容。", 400.0, 0),
        ("替换已有草稿？", 600.0, 0),
        ("打开草稿？", 600.0, 0),
    ] {
        let layout = text.layout_rich(label, &[], zhiji_ui::font(13.0, weight), 1.0, None);
        let mut runs = 0;
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    runs += 1;
                    assert!(
                        run.run().font().data.as_ref() == crate::fonts::FONTS.files[face],
                        "system font fallback in menu label {label:?}"
                    );
                    assert!(
                        run.glyphs().all(|glyph| glyph.id != 0),
                        "missing glyph in {label:?}"
                    );
                }
            }
        }
        assert!(runs > 0, "menu label did not shape");
    }
}

#[test]
/// 验证动态简繁中文标注使用内嵌字体。
fn annotation_text_uses_embedded_font_for_dynamic_chinese() {
    use parley::PositionedLayoutItem;
    let _language = crate::fonts::language_scope(crate::fonts::DEFAULT_LANGUAGE);
    let mut text = crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE);
    let layout = text.layout_rich(
        "标注说明：北京市 / 繁體：臺灣、香港、澳門 / ABC 123",
        &[],
        crate::annotation::annotation_text_style(14.0),
        1.0,
        None,
    );
    let mut count = 0;
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                count += 1;
                assert!(
                    crate::fonts::FONTS
                        .files
                        .iter()
                        .any(|face| run.run().font().data.as_ref() == *face),
                    "标注文字使用了系统字体"
                );
                assert!(run.glyphs().all(|glyph| glyph.id != 0), "标注文字存在缺字");
            }
        }
    }
    assert!(count > 0);
}

#[test]
/// 验证标注光标居中闪烁且不打断编辑。
fn annotation_caret_is_centered_and_blinks_without_disrupting_editing() {
    for weight in 0..3 {
        let mut runtime = runtime();
        tap(&mut runtime, "mark-tool-text");
        tap(&mut runtime, &format!("mark-weight-{weight}"));
        click_chart(&mut runtime, (220.0, 200.0));
        runtime.frame(0.1);
        let editor = runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("annotation-text"))
            .unwrap();
        let caret = editor.caret.expect("text editor caret");
        assert!(
            ((caret[1] + caret[3] / 2.0) - (editor.target[1] + editor.target[3] / 2.0)).abs() < 2.0,
            "weight {weight}: caret {caret:?}, editor {:?}",
            editor.target
        );
        let blink = runtime
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("annotation-caret-blink"))
            .expect("blink overlay");
        assert!(((blink.rect[0] - editor.rect[0]) - (caret[0] - editor.target[0])).abs() < 1.0);
        assert!(
            ((blink.rect[1] - editor.rect[1]) - (caret[1] - editor.target[1] + caret[3] * 0.1))
                .abs()
                < 1.0
        );
        let first = runtime
            .presented("annotation-caret-blink")
            .expect("blink overlay")
            .1;
        runtime.frame(0.5);
        let second = runtime.presented("annotation-caret-blink").unwrap().1;
        assert!((first - second).abs() > 0.5, "blink {first}, {second}");
        runtime.ime(rune::Ime::Commit("命宫".into()));
        runtime.frame(0.1);
        assert_eq!(
            runtime.state.workspace.marking.text().unwrap().1.text,
            "命宫"
        );
        let after_typing = runtime.presented("annotation-caret-blink").unwrap().0;
        runtime.key(KeyEvent {
            key: Key::Left,
            mods: Mods::default(),
        });
        runtime.frame(0.1);
        let after_moving = runtime.presented("annotation-caret-blink").unwrap().0;
        assert!(
            after_moving[0] < after_typing[0],
            "caret must follow the insertion point"
        );
        runtime.ime(rune::Ime::Preedit("ming".into(), Some((4, 4)), Vec::new()));
        runtime.frame(0.0);
        assert!(runtime.find("annotation-caret-blink").is_none());
        runtime.ime(rune::Ime::Preedit(String::new(), None, Vec::new()));
        runtime.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        runtime.frame(0.0);
        assert!(runtime.state.workspace.marking.text().is_none());
        assert!(runtime.find("annotation-caret-blink").is_none());
    }
}

#[test]
/// 验证减少动效时文字光标仍可见。
fn annotation_caret_remains_visible_with_reduced_motion() {
    let mut runtime = runtime();
    runtime.set_system_reduced_motion(true);
    tap(&mut runtime, "mark-tool-text");
    click_chart(&mut runtime, (220.0, 200.0));
    runtime.frame(0.2);
    let first = runtime.presented("annotation-caret-blink").unwrap().1;
    runtime.frame(0.7);
    let second = runtime.presented("annotation-caret-blink").unwrap().1;
    assert!(
        first < 0.01 && second < 0.01,
        "caret cover must stay transparent: {first}, {second}"
    );
}

#[test]
/// 更多菜单打开后可直接用方向键导航，取消后焦点回到工具栏。
fn more_menu_keyboard_focus_stays_with_the_trigger_and_items() {
    let mut runtime = runtime();
    tap(&mut runtime, "mark-more");
    let focused_item = |ui: &Runtime<AppState>, key: &str| {
        ui.elements().iter().any(|element| {
            element.key.as_deref() == Some(key) && element.role == "menuitem" && element.focused
        })
    };
    assert!(focused_item(&runtime, "draft-new"));
    runtime.key(KeyEvent {
        key: Key::Down,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(focused_item(&runtime, "draft-open"));
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(runtime.find("marking-more-menu").is_none());
    assert!(
        runtime
            .elements()
            .iter()
            .any(|element| { element.key.as_deref() == Some("mark-more") && element.focused })
    );
}
