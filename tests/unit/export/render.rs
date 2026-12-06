use super::*;
use crate::app::AppState;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[test]
#[ignore = "requires a GPU adapter for offscreen rendering"]
/// 验证导出与复制按发起时的主题与印色绘制，并区分印底与篆文。
fn image_renders_the_captured_seal_appearance() {
    use crate::chart::{SealAppearance, SealPreset};
    use crate::color::Rgb;

    let mut appearance = SealAppearance::default();
    appearance.select_preset(SealPreset::Celadon);
    let mut state = AppState::with_input(crate::scenes::sample_input(false));
    state.workspace.set_night_mode(true);
    state.workspace.set_seal_appearance(appearance);
    let exported = state.workspace.capture_export_image();

    appearance.select_custom(Rgb(220, 210, 180));
    state.workspace.set_night_mode(false);
    state.workspace.set_seal_appearance(appearance);
    let copied = state.workspace.capture_copy_image();
    state
        .workspace
        .set_seal_appearance(SealAppearance::default());

    for (image, surface, ink) in [
        (exported, [56, 84, 63, 255], [201, 222, 196, 255]),
        (copied, [220, 210, 180, 255], [0, 0, 0, 255]),
    ] {
        let raster = rasterize(image, 2).unwrap();
        let width = raster.width as usize;
        let pixels = raster.rgba.as_chunks::<4>().0;
        assert_eq!(pixels[680 * width + 970], surface);
        assert!((662..738).any(|y| pixels[y * width + 962..y * width + 1004].contains(&ink)));
    }
}

#[test]
#[ignore = "requires a GPU adapter for offscreen rendering"]
/// 验证夜间导出使用任务发起时冻结的盘面背景。
fn night_export_uses_the_captured_chart_background() {
    let mut state = AppState::with_input(crate::scenes::sample_input(false));
    state.workspace.set_night_mode(true);
    let snapshot = state.workspace.capture_export_image();
    state.workspace.set_night_mode(false);
    let image = rasterize(snapshot, 2).unwrap();
    assert_eq!(&image.rgba[..4], &[0x1b, 0x19, 0x21, 0xff]);
}

#[test]
#[ignore = "requires a GPU adapter for offscreen rendering"]
/// 验证线身样式冻结到复制与导出中，绘制差异仅落在内框范围。
fn image_renders_the_captured_inward_label_position() {
    use crate::chart::InwardLabelPosition;

    let mut state = AppState::with_input(crate::scenes::sample_input(false));
    state
        .workspace
        .set_inward_label_position(InwardLabelPosition::Inline);
    let exported = state.workspace.capture_export_image();
    let copied = state.workspace.capture_copy_image();
    state
        .workspace
        .set_inward_label_position(InwardLabelPosition::BesideTip);
    let beside = rasterize(state.workspace.capture_export_image(), 1).unwrap();
    let inline = rasterize(exported, 1).unwrap();
    let copy = rasterize(copied, 1).unwrap();
    assert!(inline.rgba == copy.rgba);

    let width = beside.width as usize;
    let mut changed = false;
    for (index, (a, b)) in beside
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(inline.rgba.as_chunks::<4>().0)
        .enumerate()
    {
        if a != b {
            changed = true;
            assert!((180..480).contains(&(index % width)));
            assert!((180..480).contains(&(index / width)));
        }
    }
    assert!(changed, "两种样式应绘制出不同的向心字母和箭线");
}

#[test]
#[ignore = "requires a GPU adapter for offscreen rendering"]
/// 验证后台离屏输出使用冻结的命盘用字，且不会串改线程上的界面用字。
fn export_uses_chart_variant_independently_of_interface() {
    use crate::i18n::{self, ChineseVariant};

    let _window_locale = i18n::scope(ChineseVariant::Traditional);
    let mut traditional_chart = AppState::with_input(crate::scenes::sample_input(false));
    traditional_chart
        .workspace
        .set_chinese_variant(ChineseVariant::Simplified);
    traditional_chart
        .workspace
        .set_chart_chinese_variant(ChineseVariant::Traditional);
    let snapshot = traditional_chart.workspace.capture_export_image();
    let traditional = std::thread::spawn(move || {
        assert_eq!(i18n::variant(), ChineseVariant::Simplified);
        let _worker_locale = i18n::scope(ChineseVariant::Traditional);
        let image = rasterize(snapshot, 1).unwrap();
        assert_eq!(i18n::variant(), ChineseVariant::Traditional);
        image
    })
    .join()
    .unwrap();
    assert_eq!(i18n::variant(), ChineseVariant::Traditional);

    let mut simplified_chart = AppState::with_input(crate::scenes::sample_input(false));
    simplified_chart
        .workspace
        .set_chinese_variant(ChineseVariant::Simplified);
    simplified_chart
        .workspace
        .set_chart_chinese_variant(ChineseVariant::Simplified);
    let simplified = rasterize(simplified_chart.workspace.capture_export_image(), 1).unwrap();

    assert_eq!(
        (traditional.width, traditional.height),
        (simplified.width, simplified.height)
    );
    assert_ne!(traditional.rgba, simplified.rgba);
}

#[test]
#[ignore = "requires a GPU adapter for offscreen rendering"]
/// 验证离屏导出不会把命盘字体语言留在窗口线程。
fn export_restores_the_interface_font_language() {
    use crate::i18n::ChineseVariant;
    use parley::fontique::Language;

    let mut state = AppState::with_input(crate::scenes::sample_input(false));
    crate::fonts::select_language(ChineseVariant::Traditional.tag());
    state
        .workspace
        .set_chinese_variant(ChineseVariant::Simplified);
    state
        .workspace
        .set_chart_chinese_variant(ChineseVariant::Traditional);
    let traditional = Language::parse(ChineseVariant::Traditional.tag()).ok();
    let mut text = crate::fonts::text_system(ChineseVariant::Traditional.tag());
    let sample = "骨直今門戶";
    let style = zhiji_ui::fixed_font(16.0, 400.0, 16.0);
    text.layout_rich(sample, &[], style, 1.0, None);
    assert_eq!(text.language(), traditional);

    let image = rasterize(state.workspace.capture_export_image(), 1).unwrap();

    assert_eq!(image.width, crate::chart::SIZE as u32);
    text.layout_rich(sample, &[], style, 1.0, None);
    assert_eq!(text.language(), traditional);
    crate::fonts::select_language(crate::fonts::DEFAULT_LANGUAGE);
}

#[test]
#[ignore = "manual GPU performance measurement"]
/// 对同一份命盘分别计时离屏绘制各阶段和内存 PNG 编码。
fn measure_repeated_rasterization() {
    let state = AppState::with_input(crate::scenes::sample_input(false));
    let snapshot = crate::workspace::ImageSnapshot::from(state.workspace.session().snapshot());
    measure_export_workload(
        [
            "text_setup",
            "layout",
            "gpu_device",
            "gpu_submit",
            "gpu_readback",
            "png_memory",
            "raster_and_png",
        ],
        |_| {
            let snapshot = snapshot.clone();
            let start = Instant::now();
            let mut previous = start;
            let mut raster_stages = [Duration::ZERO; 5];
            let raster = rasterize_with_checkpoints(snapshot, 2, |stage| {
                let now = Instant::now();
                raster_stages[stage as usize] = now.duration_since(previous);
                previous = now;
            })
            .unwrap();
            let start_encode = Instant::now();
            let mut png = Vec::new();
            super::super::file::encode_png(&mut png, raster.width, raster.height, &raster.rgba)
                .unwrap();
            let encoded = Instant::now();
            assert_eq!((raster.width, raster.height), (1320, 1320));
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            let [text, layout, device, submit, readback] = raster_stages;
            [
                text,
                layout,
                device,
                submit,
                readback,
                encoded.duration_since(start_encode),
                encoded.duration_since(start),
            ]
        },
    );
}

#[test]
#[ignore = "manual GPU performance measurement"]
/// 从复制命令送达计到内存剪贴板回报后的应用反馈帧。
fn measure_repeated_copy_feedback() {
    let (mut runtime, wake) = export_profile_runtime();
    let clipboard = rune::clipboard::memory();
    runtime.use_clipboard(&clipboard);

    measure_export_workload(["copy_to_feedback"], |_| {
        wake.try_iter().for_each(drop);
        let start = Instant::now();
        runtime.update(|state, tx| state.request_copy_image(tx));
        wait_for_profile_feedback(&mut runtime, &wake, |state| {
            !state.tasks.copy_image.is_busy()
        });
        let elapsed = start.elapsed();
        assert_eq!(
            runtime.state.tasks.copy_image.feedback(),
            Some((true, "已复制"))
        );
        assert_eq!(
            clipboard.content().unwrap().image().unwrap().size(),
            (1320, 1320)
        );
        [elapsed]
    });
}

#[test]
#[ignore = "manual GPU performance measurement"]
/// 分开计时打开模拟面板和提交路径后写入真实文件的应用反馈。
fn measure_repeated_export_feedback() {
    use crate::export::Status;

    let (mut runtime, wake) = export_profile_runtime();
    let directory = tempfile::tempdir().unwrap();

    measure_export_workload(["export_to_picker", "path_to_export_feedback"], |run| {
        let output = directory.path().join(format!("chart-{run}.png"));
        let requested = Instant::now();
        runtime.update(|state, tx| state.request_export(tx));
        runtime.frame(0.0);
        let picker = requested.elapsed();
        assert!(runtime.file_dialog().is_some());

        wake.try_iter().for_each(drop);
        let selected = Instant::now();
        runtime.resolve_file_dialog(Some(output.clone())).unwrap();
        wait_for_profile_feedback(&mut runtime, &wake, |state| !state.tasks.export.is_busy());
        let saved = selected.elapsed();
        assert!(matches!(runtime.state.tasks.export.status(), Status::Done));
        let input = std::io::BufReader::new(std::fs::File::open(&output).unwrap());
        let png = png::Decoder::new(input).read_info().unwrap();
        assert_eq!((png.info().width, png.info().height), (1320, 1320));
        drop(png);
        std::fs::remove_file(output).unwrap();
        [picker, saved]
    });
}

/// 同一无窗口运行时反复发起请求，并使用应用的后台唤醒推进反馈。
fn export_profile_runtime() -> (Runtime<AppState>, Receiver<()>) {
    let (wake, receiver) = mpsc::channel();
    let mut state = AppState::with_input(crate::scenes::sample_input(false));
    state.set_test_waker(Arc::new(move || {
        let _ = wake.send(());
    }));
    let mut runtime = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.poll = Some(AppState::poll);
    runtime.frame(0.0);
    (runtime, receiver)
}

/// 处理后端唤醒并等待可读取反馈的 CPU 帧，不通过忙轮询等待 GPU。
fn wait_for_profile_feedback(
    runtime: &mut Runtime<AppState>,
    wake: &Receiver<()>,
    finished: impl Fn(&AppState) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut wait = Duration::from_secs(30);
    loop {
        runtime.frame(0.0);
        if finished(&runtime.state) {
            return;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "export profile did not reach application feedback"
        );
        match wake.recv_timeout(wait.min(remaining)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                panic!("export profile wake channel closed")
            }
        }
        // 内存剪贴板的回报在接下来的帧里处理，没有额外的原生窗口唤醒。
        wait = Duration::from_millis(1);
    }
}

/// 报告首轮，另外预热三轮后采样三十轮。内存采样在动作计时之外。
fn measure_export_workload<const N: usize>(
    names: [&str; N],
    mut sample: impl FnMut(usize) -> [Duration; N],
) {
    let first_only = std::env::var_os("ZHIJI_EXPORT_FIRST_ONLY").is_some();
    let runs = if first_only { 1 } else { 34 };
    let mut warm: [Vec<Duration>; N] = std::array::from_fn(|_| Vec::with_capacity(30));
    if !first_only {
        report_export_rss(0);
    }
    for run in 1..=runs {
        for (index, elapsed) in sample(run).into_iter().enumerate() {
            if run == 1 {
                println!(
                    "first stage={} ms={:.3}",
                    names[index],
                    elapsed.as_secs_f64() * 1_000.0
                );
            } else if run > 4 {
                warm[index].push(elapsed);
            }
        }
        if !first_only && [1, 4, 14, 24, 34].contains(&run) {
            report_export_rss(run);
        }
    }
    if !first_only {
        for (name, mut values) in names.into_iter().zip(warm) {
            values.sort_unstable();
            let at = |percent: usize| values[(values.len() * percent).div_ceil(100) - 1];
            println!(
                "warm stage={name} n={} p50_ms={:.3} p95_ms={:.3}",
                values.len(),
                at(50).as_secs_f64() * 1_000.0,
                at(95).as_secs_f64() * 1_000.0,
            );
        }
    }
}

/// 记录类 Unix 测试进程的驻留内存，包含可见的共享页。
fn report_export_rss(run: usize) {
    #[cfg(unix)]
    if let Ok(output) = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        && output.status.success()
        && let Ok(kib) = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u64>()
    {
        println!("memory after_run={run} rss_kib={kib}");
    }
    #[cfg(not(unix))]
    let _ = run;
}

#[test]
#[ignore = "requires a GPU adapter for offscreen rendering"]
/// 验证拖动后固定命盘坐标在所有支持倍率的 PNG 上落到对应像素。
fn rasterizer_honors_every_export_scale() {
    use crate::annotation::{Ink, Mark, MarkKind, Weight};

    let mut state = AppState::with_input(crate::scenes::sample_input(false));
    state.workspace.marking_mut_for_test().restore(
        vec![Mark {
            ink: Ink::Custom(18, 52, 86),
            weight: Weight::Medium,
            stroke_width: 5.0,
            kind: MarkKind::Line([270.0, 290.0], [430.0, 290.0]),
        }],
        true,
    );
    let snapshot = state.workspace.capture_export_image();
    let dir = tempfile::tempdir().unwrap();
    for scale in 1..=3 {
        let path = dir.path().join(format!("chart-{scale}x.png"));
        save(
            snapshot.clone(),
            &path,
            rasterize,
            scale,
            &super::super::CommitControl::default(),
        )
        .unwrap();
        let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        let side = 660 * scale;
        assert_eq!((info.width, info.height), (side, side));
        assert_eq!(info.color_type, png::ColorType::Rgba);
        let pixel = |x, y| rgba.as_chunks::<4>().0[(y * side + x) as usize];
        let ink = [18, 52, 86, 255];
        assert_eq!(pixel(350 * scale, 290 * scale), ink);
        assert_ne!(pixel(315 * scale, 240 * scale), ink);
    }
}

/// 用颜色编辑入口设置待导出的测试配色。
fn set_color(state: &mut AppState, value: &str) {
    state
        .workspace
        .edit_colors()
        .open_color(zhiji_core::Transformation::A);
    state
        .workspace
        .edit_colors()
        .edit(crate::preferences::color_editor::ColorField::Hex)
        .replace_text(value);
    state.workspace.edit_colors().input_changed(
        crate::preferences::color_editor::ColorField::Hex,
        crate::preferences::color_editor::EditPhase::Change,
    );
    state.workspace.edit_colors().close_color();
}

#[test]
/// 验证图片快照保持请求命盘且不包含宫位交互层。
fn snapshot_keeps_the_requested_chart_without_interactive_palaces() {
    let mut app = AppState::with_input(crate::scenes::sample_input(false));
    let original = app.session().palette().color(zhiji_core::Transformation::A);
    let snapshot = crate::workspace::ImageSnapshot::from(app.workspace.session().snapshot());
    set_color(&mut app, "010203");
    assert_eq!(
        snapshot.view().palette.color(zhiji_core::Transformation::A),
        original
    );
    assert!(
        snapshot
            .view()
            .chart
            .palaces
            .iter()
            .any(|palace| palace.stem.is_some())
    );

    let state = ExportView {
        snapshot,
        seal_images: crate::chart::seal_images(Arc::new(|| {})),
    };
    let mut runtime = Runtime::new(state, view, (660.0, 660.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    assert!(runtime.find("palace-0").is_none());
}

#[test]
/// 验证标注进入导出，而编辑用选择柄不进入图片。
fn export_renders_annotations_without_selection_handles() {
    use crate::annotation::Tool;
    use rune::Phase;

    let mut app = AppState::with_input(crate::scenes::sample_input(false));
    app.workspace.marking_mut_for_test().select(Tool::Rectangle);
    app.workspace
        .marking_mut_for_test()
        .gesture(Phase::Down, false, [200.0, 200.0]);
    app.workspace
        .marking_mut_for_test()
        .gesture(Phase::Up, false, [300.0, 260.0]);
    assert!(app.workspace.marking_for_test().selected().is_some());
    let snapshot = crate::workspace::ImageSnapshot::from(app.workspace.session().snapshot())
        .with_annotations(app.workspace.marking_for_test().marks().to_vec());
    let state = ExportView {
        snapshot,
        seal_images: crate::chart::seal_images(Arc::new(|| {})),
    };
    let mut runtime = Runtime::new(state, view, (660.0, 660.0), Env::new(false, 1.0));
    runtime.frame(0.0);
    assert!(runtime.presented("annotation-layer").is_some());
    assert!(runtime.presented("annotation-selection").is_none());
    assert!(runtime.presented("annotation-handle-se").is_none());
}

#[test]
#[ignore = "requires a GPU adapter for offscreen rendering"]
/// 验证导出包含当前配色并保留方角边框。
fn export_contains_current_color_and_square_corners() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("chart.png");
    let mut state = AppState::with_input(crate::scenes::sample_input(false));
    state.workspace.toggle_flying("寅".parse().unwrap());
    set_color(&mut state, "123456");
    state.workspace.apply(crate::session::Action::ToggleAll(
        crate::session::Transformations::SelfTransform,
    ));
    save(
        crate::workspace::ImageSnapshot::from(state.workspace.session().snapshot()),
        &output,
        rasterize,
        2,
        &super::super::CommitControl::default(),
    )
    .unwrap();
    let file = std::io::BufReader::new(std::fs::File::open(&output).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (1320, 1320));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert!(pixels.as_chunks::<4>().0.contains(&[18, 52, 86, 255]));
    // 在 2× 缩放下检查四个边框角点内部的实色区域。
    for x in (34..46).chain(1274..1286) {
        for y in (34..46).chain(1274..1286) {
            let offset = (y * 1320 + x) * 4;
            assert_eq!(&pixels[offset..offset + 4], &[0, 0, 0, 255]);
        }
    }
    state
        .workspace
        .edit_colors()
        .open_color(zhiji_core::Transformation::A);
    state
        .workspace
        .edit_colors()
        .edit(crate::preferences::color_editor::ColorField::Opacity)
        .replace_text("50");
    state.workspace.edit_colors().input_changed(
        crate::preferences::color_editor::ColorField::Opacity,
        crate::preferences::color_editor::EditPhase::Change,
    );
    state.workspace.edit_colors().close_color();
    let translucent_output = dir.path().join("translucent.png");
    save(
        crate::workspace::ImageSnapshot::from(state.workspace.session().snapshot()),
        &translucent_output,
        rasterize,
        2,
        &super::super::CommitControl::default(),
    )
    .unwrap();
    let file = std::io::BufReader::new(std::fs::File::open(&translucent_output).unwrap());
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    assert!(pixels.as_chunks::<4>().0.contains(&[136, 153, 170, 255]));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}
