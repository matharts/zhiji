//! 显式启用后测量真实桌面交互路径的性能。

use super::*;
use std::time::{Duration, Instant};

/// 对测量样本排序并输出统计量，不把单次耗时当作性能结论。
fn report(name: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    let at = |percent: usize| samples[(samples.len() - 1) * percent / 100];
    println!(
        "{name}: n={} p50={:.3}ms p95={:.3}ms p99={:.3}ms max={:.3}ms",
        samples.len(),
        at(50).as_secs_f64() * 1_000.0,
        at(95).as_secs_f64() * 1_000.0,
        at(99).as_secs_f64() * 1_000.0,
        samples.last().unwrap().as_secs_f64() * 1_000.0,
    );
}

/// 构造固定标注场景；场景名也允许每次在独立进程中测量峰值内存。
fn annotation_scenario(name: &str) -> Vec<crate::annotation::Mark> {
    use crate::annotation::{Ink, Mark, MarkKind, Weight};

    let line = |offset: f32| Mark {
        ink: Ink::Black,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Pen(
            (0..128)
                .map(|index| {
                    [
                        40.0 + index as f32 + offset,
                        120.0 + (index as f32 / 8.0).sin() * 20.0,
                    ]
                })
                .collect(),
        ),
    };
    match name {
        "none" => Vec::new(),
        "short" => vec![line(0.0)],
        "many" => (0..48)
            .map(|index| line((index % 4) as f32 * 40.0 + (index / 4) as f32))
            .collect(),
        "long" => vec![Mark {
            ink: Ink::Black,
            weight: Weight::Medium,
            stroke_width: 2.5,
            kind: MarkKind::Pen(
                (0..100_000)
                    .map(|index| {
                        [
                            40.0 + (index % 600) as f32,
                            80.0 + (index % 480) as f32 * 0.5,
                        ]
                    })
                    .collect(),
            ),
        }],
        other => panic!("unknown annotation scenario: {other}"),
    }
}

/// 创建带固定标注并处于夜间主题的桌面运行时。
fn annotation_runtime(name: &str) -> Runtime<AppState> {
    let mut state = AppState::with_input(sample_input(false));
    state.workspace.set_night_mode(true);
    state
        .workspace
        .marking
        .restore(annotation_scenario(name), true);
    state.workspace.marking.select_index(0);
    let mut runtime = Runtime::new(state, view, (1300.0, 800.0), Env::new(false, 1.0));
    runtime.on_key = Some(on_key);
    runtime.frame(0.0);
    runtime
}

#[test]
#[ignore = "manual performance measurement"]
/// 手动测量四类固定标注的纯视图层构造开销。
fn measure_annotation_layer_build() {
    use std::hint::black_box;

    let scenario = std::env::var("ZHIJI_ANNOTATION_SCENARIO").unwrap_or_else(|_| "short".into());
    let marks = annotation_scenario(&scenario);
    let mut fresh = Vec::with_capacity(100);
    for index in 0..120 {
        let start = Instant::now();
        let board = crate::annotation::annotate(rune::el(), marks.iter(), true);
        black_box(board);
        if index >= 20 {
            fresh.push(start.elapsed());
        }
    }
    let mut marking = crate::annotation::Marking::default();
    marking.restore(marks, true);
    let mut cached = Vec::with_capacity(100);
    for index in 0..120 {
        let start = Instant::now();
        let board = crate::annotation::annotate_cached(rune::el(), &marking, true);
        black_box(board);
        if index >= 20 {
            cached.push(start.elapsed());
        }
    }
    println!("scenario={scenario}");
    report("annotation layer build (fresh)", &mut fresh);
    report("annotation layer build (cached)", &mut cached);
}

#[test]
#[ignore = "manual performance measurement"]
/// 手动测量固定标注场景在无关刷新和编辑时的完整 CPU 帧开销。
fn measure_annotation_frame_cost() {
    let scenario = std::env::var("ZHIJI_ANNOTATION_SCENARIO").unwrap_or_else(|_| "short".into());
    let mut runtime = annotation_runtime(&scenario);
    let mut unrelated = Vec::with_capacity(50);
    let mut edited = Vec::with_capacity(50);
    for index in 0..60 {
        let start = Instant::now();
        runtime.update(|_, tx| tx.instant());
        runtime.frame(0.0);
        if index >= 10 {
            unrelated.push(start.elapsed());
        }
    }
    if !runtime.state.workspace.marking().marks().is_empty() {
        for index in 0..60 {
            let start = Instant::now();
            runtime.update(|state, tx| {
                state
                    .workspace
                    .marking_mut_for_test()
                    .set_ink(if index % 2 == 0 {
                        crate::annotation::Ink::Red
                    } else {
                        crate::annotation::Ink::Black
                    });
                tx.instant();
            });
            runtime.frame(0.0);
            if index >= 10 {
                edited.push(start.elapsed());
            }
        }
    }
    println!("scenario={scenario}");
    report("unrelated update + CPU frame", &mut unrelated);
    if !edited.is_empty() {
        report("annotation edit + CPU frame", &mut edited);
    }
}

#[test]
#[ignore = "manual performance measurement"]
/// 手动测量色相拖动交互开销。
fn measure_hue_drag() {
    let _language = crate::fonts::language_scope(crate::fonts::DEFAULT_LANGUAGE);
    let text = crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE);
    let mut state = AppState::with_input(sample_input(false));
    state.workspace.set_settings_open(true);
    state
        .workspace
        .set_settings_category(crate::preferences::Category::Appearance);
    state.seal_images = Some(crate::chart::seal_images(std::sync::Arc::new(|| {})));
    let mut runtime = Runtime::with_text(state, view, (1300.0, 800.0), Env::new(false, 1.0), text);
    runtime.set_font_smoothing(rune::FontSmoothing::Off);
    runtime.frame(0.0);
    tap(&mut runtime, "color-0");
    let ([x, y, width, height], _) = runtime.presented("color-hue").unwrap();
    runtime.pointer_down(x + 1.0, y + height / 2.0);
    runtime.frame(0.0);
    let initial = runtime
        .state
        .session()
        .palette()
        .color(zhiji_core::Transformation::A);
    let mut samples = Vec::with_capacity(500);
    for i in 0..550 {
        let position = ((i * 37) % 193) as f32;
        let start = Instant::now();
        runtime.pointer_move(x + position.min(width - 1.0), y + height / 2.0);
        runtime.frame(0.0);
        let elapsed = start.elapsed();
        if i >= 50 {
            samples.push(elapsed);
        }
    }
    runtime.pointer_up(x + width - 1.0, y + height / 2.0);
    runtime.frame(0.0);
    assert_ne!(
        runtime
            .state
            .session()
            .palette()
            .color(zhiji_core::Transformation::A),
        initial
    );
    report("hue drag event + CPU frame", &mut samples);
}
