//! 验证真实 headless 应用切换简繁、交错复制/导出及关闭时，窗口帧不会占住排版锁。

#[allow(dead_code)]
#[path = "support/visual.rs"]
mod visual;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::json;

/// 探针记录：进程内相对时间、事件名及其余字段。
#[derive(Debug)]
struct ProbeLine {
    at: u128,
    event: String,
    rest: String,
}

/// 解析探针文本并按时间排序，后台线程写文件时可能短暂乱序。
fn probe_lines(path: &Path) -> Vec<ProbeLine> {
    let text = std::fs::read_to_string(path).expect("read typesetting probe");
    let mut lines = text
        .lines()
        .map(|line| {
            let (time, rest) = line.split_once(' ').expect("probe line has a time");
            let at = time
                .strip_prefix("us=")
                .expect("probe time is microseconds")
                .parse()
                .expect("probe time is numeric");
            let (event, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            ProbeLine {
                at,
                event: event.to_owned(),
                rest: rest.to_owned(),
            }
        })
        .collect::<Vec<_>>();
    lines.sort_by_key(|line| line.at);
    lines
}

/// 找到某类事件的第一条，返回其时间。
fn event_time(lines: &[ProbeLine], event: &str, filter: impl Fn(&ProbeLine) -> bool) -> u128 {
    lines
        .iter()
        .find(|line| line.event == event && filter(line))
        .unwrap_or_else(|| panic!("missing probe event {event}"))
        .at
}

/// 找到某类事件在指定时间之后的第一条。
fn event_after(
    lines: &[ProbeLine],
    event: &str,
    after: u128,
    filter: impl Fn(&ProbeLine) -> bool,
) -> u128 {
    lines
        .iter()
        .find(|line| line.event == event && line.at >= after && filter(line))
        .unwrap_or_else(|| panic!("missing probe event {event} after {after}"))
        .at
}

/// 统计某段时间内窗口帧回调的次数，用来证明离屏任务与窗口帧确实交错。
fn frames_between(lines: &[ProbeLine], start: u128, end: u128) -> usize {
    lines
        .iter()
        .filter(|line| line.event == "frame" && (start..=end).contains(&line.at))
        .count()
}

/// 检查探针记录的语言和成功结果。
fn assert_variant(lines: &[ProbeLine], language: &str, export: &Path, export_scale: &str) {
    let copy_start = event_time(lines, "copy-start", |line| {
        line.rest == format!("lang={language}")
    });
    let raster_done = event_after(lines, "copy-raster-done", copy_start, |line| {
        line.rest == "ok=true"
    });
    event_after(lines, "copy-preview", raster_done, |line| {
        line.rest == "ok=true"
    });
    assert!(
        raster_done > copy_start,
        "{language}: copy rasterization did not follow its start"
    );
    assert!(
        frames_between(lines, copy_start, raster_done) > 0,
        "{language}: no window frame completed while copy was rasterizing"
    );

    let export_start = event_time(lines, "export-start", |line| {
        line.rest.starts_with(&format!("lang={language} "))
    });
    let export_done = event_after(lines, "export-done", export_start, |line| {
        line.rest == "ok=true"
    });
    assert!(
        export_done > export_start,
        "{language}: export completion did not follow its start"
    );
    assert!(
        frames_between(lines, export_start, export_done) > 0,
        "{language}: no window frame completed while export was running"
    );
    assert!(
        lines.iter().any(|line| {
            line.event == "export-start"
                && line.rest
                    == format!(
                        "lang={language} scale={export_scale} path={}",
                        export.display()
                    )
        }),
        "{language}: export did not use the expected frozen variant and path"
    );
}

/// 复制固定 2×，导出使用默认 2×；窗口命盘检查使用 1× 以缩短运行。
fn script(export_root: &Path) -> serde_json::Value {
    let traditional = export_root.join("traditional.png");
    let simplified = export_root.join("simplified.png");
    json!({
        "events": [
            {"t": 0.1, "type": "tap", "key": "open-settings"},
            {"t": 0.2, "type": "tap", "key": "settings-category-appearance"},
            {"t": 0.3, "type": "tap", "key": "setting-chinese-variant-traditional"},
            {"t": 0.4, "type": "tap", "key": "setting-chart-chinese-variant-traditional"},
            {"t": 0.5, "type": "tap", "key": "settings-back"},
            {"t": 0.6, "type": "tap", "key": "mark-more"},
            {"t": 0.7, "type": "tap", "key": "mark-copy-image"},
            {"t": 0.8, "type": "tap", "key": "export-image"},
            {"t": 0.9, "type": "file-dialog", "path": traditional},
            {"t": 1.0, "type": "tap", "key": "export-status", "wait_s": 60},
            {"t": 8.0, "type": "tap", "key": "open-settings"},
            {"t": 8.1, "type": "tap", "key": "settings-category-appearance"},
            {"t": 8.2, "type": "tap", "key": "setting-chinese-variant-simplified"},
            {"t": 8.3, "type": "tap", "key": "setting-chart-chinese-variant-simplified"},
            {"t": 8.4, "type": "tap", "key": "settings-back"},
            {"t": 8.5, "type": "tap", "key": "mark-more"},
            {"t": 8.6, "type": "tap", "key": "mark-copy-image"},
            {"t": 8.7, "type": "tap", "key": "export-image"},
            {"t": 8.8, "type": "file-dialog", "path": simplified},
            {"t": 9.0, "type": "tap", "key": "export-status", "wait_s": 60},
            {"t": 40.0, "close_request": true},
            {"t": 45.0, "type": "mark", "name": "end"}
        ]
    })
}

/// 复制稳定可执行文件，避免并行 Cargo 命令替换正在运行的产物。
fn isolated_binary() -> (tempfile::TempDir, PathBuf) {
    let binary = Path::new(env!("CARGO_BIN_EXE_zhiji"));
    let directory = tempfile::tempdir().expect("create isolated executable directory");
    let copy = directory
        .path()
        .join(binary.file_name().expect("binary file name"));
    std::fs::copy(binary, &copy).expect("copy desktop executable");
    (directory, copy)
}

/// 运行真实桌面程序并把标准输出保留到临时文件，超时视为排版锁未释放。
fn run(binary: &Path, script: &Path, export_root: &Path, probe: &Path) -> String {
    let config = tempfile::tempdir().expect("create isolated configuration");
    let log = tempfile::tempfile().expect("create desktop log");
    let mut child = Command::new(binary)
        .args([
            "--scene",
            "reference",
            "--script",
            script.to_str().unwrap(),
            "--snap",
            export_root.join("final.png").to_str().unwrap(),
            "--crop",
            "chart",
            "--size",
            "1300x800",
            "--scale",
            "1",
        ])
        .env("ZHIJI_CONFIG_DIR", config.path())
        .env("ZHIJI_TYPESETTING_PROBE", probe)
        .stdout(Stdio::from(log.try_clone().unwrap()))
        .stderr(Stdio::from(log.try_clone().unwrap()))
        .spawn()
        .expect("run desktop headlessly");
    let deadline = Instant::now() + Duration::from_secs(180);
    let status = loop {
        if let Some(status) = child.try_wait().expect("check desktop process") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("typesetting probe timed out; the frame language latch was not released");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    use std::io::{Read, Seek, SeekFrom};
    let mut output = String::new();
    let mut log = log;
    log.seek(SeekFrom::Start(0)).unwrap();
    log.read_to_string(&mut output).unwrap();
    assert!(status.success(), "desktop failed: {status}\n{output}");
    output
}

#[test]
#[ignore = "requires a GPU adapter for headless rendering"]
/// 真实窗口帧与后台复制/导出交错时，锁必须逐帧释放，窗口命盘和导出都保持固定参考。
fn typesetting_lock_releases_between_window_frames_and_offscreen_work() {
    let (_binary_directory, binary) = isolated_binary();
    let output = tempfile::tempdir().expect("create probe output directory");
    let export_root = output.path().join("exports");
    std::fs::create_dir(&export_root).unwrap();
    let script_path = output.path().join("script.json");
    std::fs::write(
        &script_path,
        serde_json::to_vec(&script(&export_root)).unwrap(),
    )
    .unwrap();
    let probe = output.path().join("probe.txt");
    let log = run(&binary, &script_path, &export_root, &probe);
    assert!(probe.exists(), "probe was not written\n{log}");

    let lines = probe_lines(&probe);
    let frames = lines.iter().filter(|line| line.event == "frame").count();
    assert!(
        frames >= 10,
        "expected repeated window frames, got {frames}"
    );
    assert!(
        lines
            .iter()
            .all(|line| { line.event != "frame" || line.rest.contains("frame_scope_clear=true") }),
        "a window frame callback returned while its thread still held the language latch"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.event == "frame" && line.rest.contains("outcome=Drawn")),
        "no drawn frame was reported"
    );

    let traditional = export_root.join("traditional.png");
    let simplified = export_root.join("simplified.png");
    assert_variant(&lines, "zh-Hant", &traditional, "2");
    assert_variant(&lines, "zh-Hans", &simplified, "2");
    assert!(
        lines.iter().all(|line| line.event != "export-abandon"),
        "an in-flight export was abandoned instead of finishing"
    );
    for event in ["copy-raster-done", "copy-preview"] {
        let outcomes: Vec<_> = lines
            .iter()
            .filter(|line| line.event == event)
            .map(|line| line.rest.as_str())
            .collect();
        assert_eq!(outcomes, ["ok=true"; 2], "unexpected {event} outcomes");
    }

    let traditional = visual::Image::read(&traditional);
    let simplified = visual::Image::read(&simplified);
    assert_eq!(
        (traditional.width, traditional.height),
        (1320, 1320),
        "traditional export dimensions"
    );
    assert_eq!(
        (simplified.width, simplified.height),
        (1320, 1320),
        "simplified export dimensions"
    );
    assert_ne!(
        traditional.rgba, simplified.rgba,
        "switching the chart variant did not change the offscreen glyphs"
    );
    for (sequence, export) in [(1, &traditional), (2, &simplified)] {
        let copy = visual::Image::read(&probe.with_extension(format!("copy-{sequence}.png")));
        assert_eq!((copy.width, copy.height), (export.width, export.height));
        assert!(
            copy.rgba == export.rgba,
            "copy {sequence} and export did not render the same frozen chart"
        );
    }
    visual::assert_matches_fixture(
        "export-simplified",
        "2",
        &visual::fixture("export.png"),
        &simplified,
        "Scene: reference chart exported at 2x after switching to traditional and back.\n\
         mise exec -- cargo test --locked -p zhiji --test typesetting_lock --all-features \
         typesetting_lock_releases_between_window_frames_and_offscreen_work -- --ignored --exact --test-threads=1",
    );
    let window = visual::Image::read(&export_root.join("final.png"));
    visual::assert_matches_fixture(
        "window-chart-simplified",
        "1",
        &visual::fixture("chart-original-1x.png"),
        &window,
        "Scene: reference chart cropped from the window after switching to traditional and back.\n\
         mise exec -- cargo test --locked -p zhiji --test typesetting_lock --all-features \
         typesetting_lock_releases_between_window_frames_and_offscreen_work -- --ignored --exact --test-threads=1",
    );

    let close = event_time(&lines, "close", |_| true);
    let last_export = lines
        .iter()
        .rfind(|line| line.event == "export-done" && line.rest == "ok=true")
        .expect("both exports finished")
        .at;
    assert!(
        close > last_export,
        "close was processed before the last export finished"
    );
    // macOS 关窗仅隐藏窗口，无头循环继续跑完后续帧；Linux/Windows 关窗触发 tx.quit() 立即退出。
    if cfg!(target_os = "macos") {
        let frames_after_close = lines
            .iter()
            .filter(|line| line.event == "frame" && line.at > close)
            .count();
        assert!(
            frames_after_close > 0,
            "close produced no further window frame to check"
        );
    }
}
