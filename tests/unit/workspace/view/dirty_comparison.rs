use super::*;
use crate::annotation::{Ink, Mark, MarkKind, Weight};
use crate::draft::DraftState;
use crate::workspace::{ValidatedWorkspaceContent, WorkspaceContent};
use std::hint::black_box;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// 用固定路径装载一个实际可保存的多层工作区。
fn dirty_runtime(points_per_layer: usize) -> Runtime<AppState> {
    let mut state = AppState::with_input(sample_input(false));
    let path = |offset: f32, points: usize| Mark {
        ink: Ink::Black,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Pen(
            (0..points)
                .map(|i| {
                    [
                        100.0 + (i % 300) as f32 * 0.25 + offset,
                        150.0 + (i % 170) as f32 * 0.25,
                    ]
                })
                .collect(),
        ),
    };
    let session = state.workspace.session();
    let content = ValidatedWorkspaceContent::try_from_content(WorkspaceContent {
        meta: session.meta().clone(),
        input: session.input().clone(),
        display: session.display().clone(),
        palette: session.palette().clone(),
        flying: session.view().flying,
        marks: vec![path(0.0, points_per_layer)].try_into().unwrap(),
        visible: false,
        comments: vec![
            crate::workspace::comments::Comment {
                position: [100.0, 120.0],
                title: "批注甲".into(),
                body: "隐藏长路径".into(),
                marks: vec![path(10.0, points_per_layer)],
                visible: false,
            },
            crate::workspace::comments::Comment {
                position: [200.0, 120.0],
                title: "批注乙".into(),
                body: "编辑末层".into(),
                marks: vec![path(20.0, 16)],
                visible: false,
            },
        ],
    })
    .unwrap();
    state.workspace.restore(content);
    state.document.mark_clean(state.workspace.draft_snapshot());
    assert!(state.workspace.select_comment(Some(1)));
    assert!(state.workspace.marking_mut_for_test().select_index(0));
    let mut runtime = runtime_with_app_fonts(state, (1300.0, 800.0));
    runtime.poll = Some(AppState::poll);
    runtime
}

/// 改变末层笔迹颜色，使前两层保持可比较的相同内容。
fn change_last_layer(runtime: &mut Runtime<AppState>, ink: Ink) {
    runtime.state.workspace.marking_mut_for_test().set_ink(ink);
}

#[test]
/// 缓存命中后，拖动、取消手势和文字输入仍按实际文档内容计算。
fn dirty_check_observes_transient_edits() {
    let mut runtime = dirty_runtime(64);
    let marking = runtime.state.workspace.marking_mut_for_test();
    marking.toggle_visibility();
    assert!(marking.select_index(0));
    runtime
        .state
        .document
        .mark_clean(runtime.state.workspace.draft_snapshot());
    assert!(!runtime.state.document_modified());

    let marking = runtime.state.workspace.marking_mut_for_test();
    marking.gesture(rune::Phase::Down, false, [121.75, 151.75]);
    marking.gesture(rune::Phase::Move, false, [141.75, 171.75]);
    assert!(runtime.state.document_modified());
    runtime
        .state
        .workspace
        .marking_mut_for_test()
        .gesture(rune::Phase::Up, true, [141.75, 171.75]);
    assert!(!runtime.state.document_modified());

    let marking = runtime.state.workspace.marking_mut_for_test();
    marking.select(crate::annotation::Tool::Text);
    marking.gesture(rune::Phase::Down, false, [300.0, 300.0]);
    marking.gesture(rune::Phase::Up, false, [300.0, 300.0]);
    marking
        .text_edit()
        .ime(&rune::Ime::Preedit("未上屏".into(), None, Vec::new()));
    assert!(!runtime.state.document_modified());
    runtime
        .state
        .workspace
        .marking_mut_for_test()
        .text_edit()
        .ime(&rune::Ime::Commit("已上屏".into()));
    assert!(runtime.state.document_modified());
    runtime.state.workspace.marking_mut_for_test().cancel_text();
    assert!(!runtime.state.document_modified());
}

#[test]
/// 保存成功更换比较基线，即使期间编辑又撤销回了发起保存时的内容。
fn dirty_check_uses_the_new_baseline_after_async_save() {
    let mut runtime = dirty_runtime(64);
    let original = runtime.state.workspace.draft_snapshot();
    assert!(!runtime.state.document_modified());

    change_last_layer(&mut runtime, Ink::Red);
    let (releaser, pending) = mpsc::channel();
    runtime.state.document =
        DraftState::saving_until(runtime.state.workspace.draft_snapshot(), pending);
    runtime.state.document.mark_clean(original);
    change_last_layer(&mut runtime, Ink::Blue);
    runtime.state.workspace.marking_mut_for_test().undo();
    assert!(runtime.state.document_modified());

    finish_test_save(&mut runtime, releaser);
    assert!(!runtime.state.document_modified());
    assert!(runtime.state.workspace.select_comment(Some(0)));
    assert!(!runtime.state.document_modified());
    assert!(runtime.state.workspace.select_comment(Some(1)));
    runtime.state.workspace.marking_mut_for_test().redo();
    assert!(runtime.state.document_modified());
}

#[test]
/// 同一快照内的两个标注层各自比较，避免批注下标移动时沿用旧结果。
fn dirty_check_distinguishes_layers_within_the_same_baseline() {
    let runtime = dirty_runtime(64);
    let marking = runtime.state.workspace.marking();
    let original = marking.marks().to_vec();
    let mut changed = original.clone();
    changed[0].ink = Ink::Red;
    let snapshot = std::sync::Arc::new(());
    assert!(marking.matches_saved_marks(&snapshot, 1, &original));
    assert!(!marking.matches_saved_marks(&snapshot, 2, &changed));
    assert!(marking.matches_saved_marks(&snapshot, 1, &original));
}

/// 释放测试保存任务的闸门，由真实应用轮询接收结果。
fn finish_test_save(runtime: &mut Runtime<AppState>, releaser: mpsc::Sender<()>) {
    assert!(runtime.state.document.is_working());
    releaser.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while runtime.state.document.is_working() {
        runtime.update_if(|state, tx| state.poll(0.0, tx));
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
}

/// 输出热比较和包含原始视图的完整 CPU 帧的分位数。
fn measure_dirty_state(runtime: &mut Runtime<AppState>, name: &str, dirty: bool) {
    const WARMUP: usize = 8;
    const SAMPLES: usize = 40;
    const CHECKS: u32 = 16;
    let mut checks = Vec::with_capacity(SAMPLES);
    let mut frames = Vec::with_capacity(SAMPLES);
    for sample in 0..WARMUP + SAMPLES {
        let began = Instant::now();
        for _ in 0..CHECKS {
            assert_eq!(black_box(runtime.state.document_modified()), dirty);
        }
        let checked = began.elapsed() / CHECKS;
        let began = Instant::now();
        runtime.invalidate();
        black_box(runtime.frame(0.0));
        if sample >= WARMUP {
            checks.push(checked);
            frames.push(began.elapsed());
        }
    }
    for (metric, samples) in [("check", &mut checks), ("cpu_frame", &mut frames)] {
        samples.sort_unstable();
        let micros = |value: Duration| value.as_secs_f64() * 1_000_000.0;
        println!(
            "{name} {metric}: n={SAMPLES} p50={:.3}us p95={:.3}us",
            micros(samples[SAMPLES / 2 - 1]),
            micros(samples[SAMPLES * 95 / 100 - 1]),
        );
    }
}

#[test]
#[ignore = "manual draft dirty-state performance measurement"]
/// 手动测量真实工作区的干净、修改、撤销及后台保存中继续编辑的状态。
fn measure_draft_dirty_comparison() {
    let points_per_layer = std::env::var("ZHIJI_DRAFT_LAYER_POINTS")
        .map_or(499_992, |value| value.parse::<usize>().unwrap());
    println!("points={}", points_per_layer * 2 + 16);
    let _language = crate::fonts::language_scope(crate::fonts::DEFAULT_LANGUAGE);
    let mut runtime = dirty_runtime(points_per_layer);
    let original = runtime.state.workspace.draft_snapshot();
    measure_dirty_state(&mut runtime, "clean", false);

    change_last_layer(&mut runtime, Ink::Red);
    measure_dirty_state(&mut runtime, "edited", true);

    runtime.state.workspace.marking_mut_for_test().undo();
    measure_dirty_state(&mut runtime, "undone", false);
    runtime.state.workspace.marking_mut_for_test().redo();
    assert!(runtime.state.document_modified());

    let (releaser, pending) = mpsc::channel();
    runtime.state.document =
        DraftState::saving_until(runtime.state.workspace.draft_snapshot(), pending);
    runtime.state.document.mark_clean(original);
    change_last_layer(&mut runtime, Ink::Blue);
    measure_dirty_state(&mut runtime, "saving_then_edited", true);
    finish_test_save(&mut runtime, releaser);
    assert!(runtime.state.document_modified());
    runtime.state.workspace.marking_mut_for_test().undo();
    assert!(!runtime.state.document_modified());
}
