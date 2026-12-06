use super::*;

#[path = "performance.rs"]
mod performance;

/// 构造缓存回归使用的短路径。
fn cached_line(offset: f32) -> Mark {
    Mark {
        ink: Ink::Black,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Pen(
            (0..32)
                .map(|index| [40.0 + index as f32 + offset, 100.0 + (index % 8) as f32])
                .collect(),
        ),
    }
}

#[test]
/// 验证未变化标注复用节点和边界，局部编辑与主题切换只失效必要范围。
fn cached_annotation_layer_reuses_unchanged_nodes_and_bounds() {
    let mut marking = Marking::default();
    marking.restore(
        vec![
            cached_line(0.0),
            cached_line(80.0),
            Mark {
                ink: Ink::Indigo,
                weight: Weight::Medium,
                stroke_width: 2.5,
                kind: MarkKind::Text {
                    origin: [420.0, 500.0],
                    value: "缓存".into(),
                    size: 18.0,
                },
            },
        ],
        true,
    );
    let _ = annotate_cached(rune::el(), &marking, false);
    assert_eq!(
        marking.annotation_cache.borrow().test_build_counts(),
        (3, 0)
    );
    marking
        .annotation_cache
        .borrow_mut()
        .test_reset_build_counts();

    let _ = annotate_cached(rune::el(), &marking, false);
    assert_eq!(
        marking.annotation_cache.borrow().test_build_counts(),
        (0, 0)
    );
    for (index, mark) in marking.visible_marks().iter().enumerate() {
        let _ = cached_bounds(&marking, index, mark);
    }
    assert_eq!(
        marking.annotation_cache.borrow().test_build_counts(),
        (0, 3)
    );
    marking
        .annotation_cache
        .borrow_mut()
        .test_reset_build_counts();

    assert!(marking.select_index(1));
    marking.set_ink(Ink::Red);
    let _ = annotate_cached(rune::el(), &marking, false);
    let _ = cached_bounds(&marking, 1, &marking.marks()[1]);
    assert_eq!(
        marking.annotation_cache.borrow().test_build_counts(),
        (1, 1)
    );
    marking
        .annotation_cache
        .borrow_mut()
        .test_reset_build_counts();

    let _ = annotate_cached(rune::el(), &marking, true);
    for (index, mark) in marking.visible_marks().iter().enumerate() {
        let _ = cached_bounds(&marking, index, mark);
    }
    assert_eq!(
        marking.annotation_cache.borrow().test_build_counts(),
        (3, 3)
    );
    marking
        .annotation_cache
        .borrow_mut()
        .test_reset_build_counts();

    marking.toggle_visibility();
    let _ = annotate_cached(rune::el(), &marking, true);
    marking.toggle_visibility();
    let _ = annotate_cached(rune::el(), &marking, true);
    assert_eq!(
        marking.annotation_cache.borrow().test_build_counts(),
        (0, 0)
    );
}

#[test]
fn cached_text_bounds_follow_the_font_language_and_mark_dimensions() {
    use crate::i18n::{ChineseVariant, scope};

    let mut marking = Marking::default();
    marking.restore(
        vec![
            cached_line(0.0),
            Mark {
                ink: Ink::Indigo,
                weight: Weight::Medium,
                stroke_width: 2.5,
                kind: MarkKind::Text {
                    origin: [420.0, 400.0],
                    value: "原來的批注".into(),
                    size: 18.0,
                },
            },
        ],
        true,
    );
    let font_assets = &crate::fonts::FONTS;
    let _base_fonts = rune::text::with_fonts(font_assets.files, font_assets.families);
    let read_bounds = |marking: &Marking| {
        let marks = marking.visible_marks();
        let _ = cached_bounds(marking, 0, &marks[0]);
        cached_bounds(marking, 1, &marks[1])
    };
    let builds = |marking: &Marking| marking.annotation_cache.borrow().test_build_counts().1;
    {
        let _locale = scope(ChineseVariant::Simplified);
        let _language = crate::fonts::language_scope(ChineseVariant::Simplified.tag());
        assert_eq!(read_bounds(&marking), read_bounds(&marking));
        assert_eq!(builds(&marking), 2);
    }

    let _locale = scope(ChineseVariant::Traditional);
    let _language = crate::fonts::language_scope(ChineseVariant::Traditional.tag());
    let initial = read_bounds(&marking);
    assert_eq!(builds(&marking), 3);
    {
        let _other_font_scope = rune::text::with_fonts(font_assets.files, font_assets.families);
        assert_eq!(read_bounds(&marking), read_bounds(&marking));
        assert_eq!(builds(&marking), 4);
    }
    assert_eq!(read_bounds(&marking), initial);
    assert_eq!(builds(&marking), 5);

    assert!(marking.select_index(1));
    assert!(marking.nudge_selected([95.0, 12.0]));
    let moved = read_bounds(&marking);
    assert_eq!(moved.min, [515.0, 412.0]);
    assert_eq!(builds(&marking), 6);

    assert!(marking.resize_selected([20.0, 10.0]));
    let resized = read_bounds(&marking);
    assert!(resized.height() > moved.height());
    assert_eq!(builds(&marking), 7);

    assert!(marking.begin_edit_text(1));
    marking.text_edit().text = "修改後的批注\n再加一行".into();
    assert!(marking.commit_text());
    assert!(read_bounds(&marking).height() > resized.height());
    assert_eq!(builds(&marking), 8);
}

#[test]
/// 检查路径粗筛保留精确描边命中并跳过不相干的形状边界。
fn pointer_hit_keeps_precise_shape_results() {
    let path = vec![[30.0, 55.75], [140.125, 55.75], [140.125, 290.0]];
    let mut marking = Marking::default();
    for kind in [
        MarkKind::Pen(path.clone()),
        MarkKind::Highlighter(path),
        MarkKind::Pen(vec![[30.0, 55.75]]),
        MarkKind::Arrow([30.0, 56.0], [140.125, 56.0]),
        MarkKind::Rectangle([30.0, 55.75], [140.125, 290.0]),
        MarkKind::Ellipse([30.0, 55.75], [140.125, 290.0]),
    ] {
        marking.restore(
            vec![Mark {
                ink: Ink::Black,
                weight: Weight::Medium,
                stroke_width: 2.5,
                kind,
            }],
            true,
        );
        let mark = &marking.marks()[0];
        for position in [
            [23.75, 55.75],
            [23.75_f32.next_down(), 55.75],
            [30.0, 62.0],
            [85.0, 49.5],
            [85.0, 49.5_f32.next_down()],
            [129.125, 67.0],
            [140.125, 173.0],
            [85.0, 173.0],
            [146.375, 173.0],
            [146.375_f32.next_up(), 173.0],
            [650.0, 650.0],
        ] {
            assert_eq!(
                marking.hit_at(0, position),
                geometry::hit(mark, position, |_| panic!("图形标注不应请求文字度量")),
                "{:?} at {position:?}",
                mark.kind,
            );
        }
    }
}

#[test]
/// 验证移动、取消、撤销、重做与恢复后，命中不会沿用失效路径边界。
fn pointer_hit_bounds_follow_edits_and_restore() {
    let mut marking = Marking::default();
    let original = cached_line(0.0);
    let original_hit = [55.5, 103.5];
    let moved_hit = [255.5, 303.5];
    marking.restore(vec![original.clone(), original.clone()], true);
    assert!(marking.select_at(original_hit));
    assert_eq!(marking.selected_index(), Some(1));
    assert!(marking.delete_selected());
    assert!(marking.select_at(original_hit));
    assert_eq!(marking.selected_index(), Some(0));

    let builds = marking.annotation_cache.borrow().test_build_counts();
    for _ in 0..3 {
        let _ = marking.update_cursor([650.0, 650.0]);
    }
    assert_eq!(
        marking.annotation_cache.borrow().test_build_counts(),
        builds
    );
    assert_eq!(marking.cursor(), Cursor::Default);

    marking.gesture(Phase::Down, false, original_hit);
    marking.gesture(Phase::Move, false, moved_hit);
    assert!(marking.hit_at(0, moved_hit));
    assert!(!marking.hit_at(0, original_hit));
    marking.gesture(Phase::Up, true, moved_hit);
    assert!(marking.hit_at(0, original_hit));
    assert!(!marking.hit_at(0, moved_hit));

    marking.gesture(Phase::Down, false, original_hit);
    marking.gesture(Phase::Up, false, moved_hit);
    assert!(marking.hit_at(0, moved_hit));
    assert!(!marking.hit_at(0, original_hit));
    marking.undo();
    assert!(marking.hit_at(0, original_hit));
    assert!(!marking.hit_at(0, moved_hit));
    marking.redo();
    assert!(marking.hit_at(0, moved_hit));
    assert!(!marking.hit_at(0, original_hit));

    marking.restore(vec![original], true);
    assert!(marking.hit_at(0, original_hit));
    assert!(!marking.hit_at(0, moved_hit));
}

#[test]
/// 验证普通标注默认蓝色、荧光笔默认黄色。
fn new_marks_default_to_blue_and_highlighter_defaults_to_yellow() {
    let mut marking = Marking::default();
    assert_eq!(marking.ink(), Ink::Indigo);
    marking.select(Tool::Rectangle);
    marking.gesture(Phase::Down, false, [30.0, 30.0]);
    marking.gesture(Phase::Up, false, [100.0, 100.0]);
    assert_eq!(marking.marks()[0].ink, Ink::Indigo);
    marking.select(Tool::Highlighter);
    assert_eq!(marking.ink(), Ink::Gold);
}

#[test]
/// 验证新调色板保留旧草稿墨色含义。
fn updated_palette_preserves_legacy_draft_colors() {
    assert_eq!(
        Ink::ALL,
        [
            Ink::Indigo,
            Ink::Teal,
            Ink::Jade,
            Ink::Violet,
            Ink::Gold,
            Ink::Graphite
        ]
    );
    for (name, hex) in [
        ("Red", "#b11f2d"),
        ("Orange", "#c17b20"),
        ("Yellow", "#c9a21d"),
        ("Green", "#318441"),
        ("Blue", "#2673b9"),
        ("Black", "#333333"),
    ] {
        let ink: Ink = serde_json::from_value(name.into()).unwrap();
        assert_eq!(ink.rgb().hex(), hex);
    }
}

#[test]
/// 验证长路径历史压缩且可逐位精确恢复。
fn long_path_history_is_compact_and_exactly_reversible() {
    let points = (0..2000)
        .map(|index| {
            [
                80.0 + (index % 200) as f32 * 0.3,
                120.0 + (index % 75) as f32 * 0.4,
            ]
        })
        .collect();
    let original = Mark {
        ink: Ink::Red,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Pen(points),
    };
    let mut marking = Marking::default();
    marking.restore(vec![original.clone()], true);
    marking.select_index(0);
    assert!(marking.nudge_selected([2.0, 0.0]));
    let moved = marking.marks()[0].clone();
    match marking.undo.last().unwrap() {
        Undo::PathChanged { xor, .. } => {
            assert!(xor.len() < 2000 * std::mem::size_of::<Point>())
        }
        _ => panic!("long path should use its smaller reversible delta"),
    }
    marking.undo();
    assert_eq!(marking.marks()[0], original);
    marking.redo();
    assert_eq!(marking.marks()[0], moved);
    assert!(marking.resize_selected([15.0, 20.0]));
    let resized = marking.marks()[0].clone();
    marking.undo();
    assert_eq!(marking.marks()[0], moved);
    marking.undo();
    assert_eq!(marking.marks()[0], original);
    marking.redo();
    marking.redo();
    assert_eq!(marking.marks()[0], resized);
}

#[test]
/// 验证转存磁盘后的历史仍支持完整撤销和重做。
fn spilled_annotation_history_supports_full_undo_and_redo() {
    let original = Mark {
        ink: Ink::Red,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Pen(
            (0..1500)
                .map(|i| [80.0 + (i % 150) as f32 * 0.5, 100.0 + (i % 80) as f32 * 0.5])
                .collect(),
        ),
    };
    let mut marking = Marking::default();
    marking.restore(vec![original.clone()], true);
    marking.undo = history::History::with_limit(1024);
    marking.redo = history::History::with_limit(1024);
    marking.select_index(0);
    let mut snapshots = vec![original];
    for _ in 0..20 {
        assert!(marking.nudge_selected([1.0, 0.0]));
        snapshots.push(marking.marks()[0].clone());
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !marking.undo.settled() {
        assert!(std::time::Instant::now() < deadline);
        marking.poll_history();
        std::thread::yield_now();
    }
    assert!(marking.undo.spilled_count() > 0);
    for expected in snapshots.iter().rev().skip(1) {
        marking.undo();
        settle_history_request(&mut marking);
        assert_eq!(&marking.marks()[0], expected);
    }
    assert!(!marking.can_undo());
    for expected in snapshots.iter().skip(1) {
        marking.redo();
        settle_history_request(&mut marking);
        assert_eq!(&marking.marks()[0], expected);
    }
    assert!(!marking.can_redo());
    assert!(marking.history_error().is_none());
}

/// 异步磁盘历史只有完成后才应用，等待有界且不修改生产读取策略。
fn settle_history_request(marking: &mut Marking) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while marking.history_request.is_some() {
        marking.poll_history();
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
}

#[test]
/// 用户继续编辑会取消尚未应用的撤销，迟到读取不能覆盖新画面。
fn new_annotation_edit_cancels_a_pending_disk_undo() {
    let mut marking = Marking::default();
    marking.select(Tool::Rectangle);
    marking.gesture(Phase::Down, false, [30.0, 30.0]);
    marking.gesture(Phase::Up, false, [100.0, 100.0]);
    marking.undo = history::History::with_limit(0);
    assert!(marking.nudge_selected([5.0, 0.0]));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !marking.undo.settled() {
        marking.poll_history();
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    let release = marking.undo.hold_read_for_test();
    marking.undo();
    assert!(marking.history_request.is_some());
    assert!(!marking.can_undo());
    assert!(!marking.can_redo());
    let before_latest = marking.marks()[0].clone();
    assert!(marking.nudge_selected([2.0, 0.0]));
    let latest = marking.marks()[0].clone();
    assert!(marking.history_request.is_none());
    release.send(()).unwrap();
    while !marking.undo.settled() {
        marking.poll_history();
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(marking.marks()[0], latest);
    marking.undo();
    settle_history_request(&mut marking);
    assert_eq!(marking.marks()[0], before_latest);
}
#[test]
/// 验证历史写入失败有反馈且不丢失撤销能力。
fn history_write_failure_is_reported_without_losing_undo() {
    let mut marking = Marking::default();
    marking.select(Tool::Rectangle);
    marking.gesture(Phase::Down, false, [30.0, 30.0]);
    marking.gesture(Phase::Up, false, [100.0, 100.0]);
    let before = marking.marks()[0].clone();
    marking.undo = history::History::with_limit(0);
    marking.undo.fail_next_spill();
    assert!(marking.nudge_selected([5.0, 0.0]));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while marking.history_error().is_none() {
        assert!(std::time::Instant::now() < deadline);
        marking.poll_history();
        std::thread::yield_now();
    }
    assert!(marking.can_undo());
    marking.undo();
    assert_eq!(marking.marks()[0], before);
}

#[test]
/// 历史预算淘汰只清理撤销记录，不回滚当前标注，并通过现有反馈提示降级。
fn history_budget_pruning_keeps_the_document_and_reports_feedback() {
    let mut marking = Marking::default();
    marking.select(Tool::Rectangle);
    marking.gesture(Phase::Down, false, [30.0, 30.0]);
    marking.gesture(Phase::Up, false, [100.0, 100.0]);
    let original = marking.marks()[0].clone();
    marking.undo = history::History::with_budgets(0, 1, 1);
    for _ in 0..3 {
        marking.undo.fail_next_spill();
        assert!(marking.nudge_selected([1.0, 0.0]));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !marking.undo.settled() {
        marking.poll_history();
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    marking.poll_history();
    assert_eq!(marking.marks().len(), 1);
    assert_ne!(marking.marks()[0], original);
    assert!(marking.history_error().is_some());
    assert!(marking.undo.degraded());
}

#[test]
/// 验证取消手势不提交对象，清空操作可以撤销。
fn cancelled_gestures_are_discarded_and_clear_can_be_undone() {
    let mut marking = Marking::default();
    marking.select(Tool::Arrow);
    marking.gesture(Phase::Down, false, [20.0, 30.0]);
    marking.gesture(Phase::Up, true, [90.0, 120.0]);
    assert!(marking.marks().is_empty());
    marking.gesture(Phase::Down, false, [20.0, 30.0]);
    marking.gesture(Phase::Up, false, [90.0, 120.0]);
    let saved = marking.marks().to_vec();
    marking.clear();
    assert!(marking.marks().is_empty());
    marking.undo();
    assert_eq!(marking.marks(), saved);
    marking.undo();
    assert!(marking.marks().is_empty());
}

#[test]
/// 验证切换工具提交文字，空白新文字不形成标注。
fn text_commits_on_tool_change_and_empty_text_is_ignored() {
    let mut marking = Marking::default();
    marking.select(Tool::Text);
    marking.gesture(Phase::Down, false, [200.0, 300.0]);
    marking.gesture(Phase::Up, false, [200.0, 300.0]);
    marking.text_edit().replace_text("命宫");
    marking.select(Tool::Pen);
    assert!(matches!(&marking.marks()[0].kind, MarkKind::Text { value, .. } if value == "命宫"));
    marking.select(Tool::Text);
    marking.gesture(Phase::Down, false, [30.0, 30.0]);
    marking.gesture(Phase::Up, false, [30.0, 30.0]);
    marking.select(Tool::Select);
    assert_eq!(marking.marks().len(), 1);
}

#[test]
/// 验证编辑、删除、清空、复制和层级操作均可撤销重做往返。
fn redo_round_trips_edit_delete_clear_duplicate_and_layers() {
    let mut marking = Marking::default();
    marking.select(Tool::Rectangle);
    marking.gesture(Phase::Down, false, [30.0, 30.0]);
    marking.gesture(Phase::Up, false, [100.0, 100.0]);
    let original = marking.marks().to_vec();
    assert!(marking.duplicate_selected());
    let duplicate = marking.marks().to_vec();
    assert!(marking.move_layer(false));
    let reordered = marking.marks().to_vec();
    assert_ne!(reordered, duplicate);
    marking.undo();
    assert_eq!(marking.marks(), duplicate);
    marking.redo();
    assert_eq!(marking.marks(), reordered);
    assert!(marking.delete_selected());
    marking.undo();
    assert_eq!(marking.marks(), reordered);
    marking.redo();
    assert_eq!(marking.marks().len(), 1);
    marking.clear();
    marking.undo();
    assert_eq!(marking.marks().len(), 1);
    marking.redo();
    assert!(marking.marks().is_empty());
    marking.undo();
    marking.undo();
    marking.undo();
    marking.undo();
    assert_eq!(marking.marks(), original);
    assert!(marking.can_redo());
    marking.select_index(0);
    marking.set_ink(Ink::Red);
    assert!(
        !marking.can_redo(),
        "new edits discard the alternate history"
    );
}

#[test]
/// 验证 Shift 绘制约束及命盘边界共同生效。
fn shift_constrains_new_shapes_and_respects_chart_bounds() {
    let mut marking = Marking::default();
    marking.select(Tool::Ellipse);
    marking.interact(Phase::Down, false, [630.0, 600.0], 1, true);
    marking.interact(Phase::Up, false, [650.0, 650.0], 1, true);
    assert!(matches!(
        marking.marks()[0].kind,
        MarkKind::Ellipse([630.0, 600.0], [660.0, 630.0])
    ));
    marking.select(Tool::Line);
    marking.interact(Phase::Down, false, [100.0, 100.0], 1, true);
    marking.interact(Phase::Up, false, [160.0, 120.0], 1, true);
    assert!(matches!(
        marking.marks()[1].kind,
        MarkKind::Line([100.0, 100.0], [160.0, 100.0])
    ));
}

#[test]
/// 验证荧光笔可编辑，切换可见性保留历史。
fn highlighter_is_editable_and_visibility_keeps_history() {
    let mut marking = Marking::default();
    marking.select(Tool::Highlighter);
    marking.gesture(Phase::Down, false, [100.0, 100.0]);
    marking.gesture(Phase::Move, false, [150.0, 120.0]);
    marking.gesture(Phase::Up, false, [180.0, 120.0]);
    assert!(matches!(marking.marks()[0].kind, MarkKind::Highlighter(_)));
    assert_eq!(marking.marks()[0].ink, Ink::Gold);
    assert_eq!(marking.marks()[0].stroke_width, 16.0);
    marking.toggle_visibility();
    assert!(marking.visible_marks().is_empty());
    assert_eq!(marking.marks().len(), 1);
    marking.toggle_visibility();
    assert!(marking.select_at([150.0, 120.0]));
    marking.set_weight(Weight::Thick);
    assert_eq!(marking.marks()[0].stroke_width, 22.0);
    marking.undo();
    assert_eq!(marking.marks()[0].stroke_width, 16.0);
    marking.redo();
    assert_eq!(marking.marks()[0].stroke_width, 22.0);
}
