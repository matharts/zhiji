//! `visual-test` 构建的排版锁与离屏任务生命周期探针。
//!
//! 只有显式设置 `ZHIJI_TYPESETTING_PROBE` 时才写文件，普通视觉场景不受影响。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
static STARTED: OnceLock<Instant> = OnceLock::new();
static WRITE: Mutex<()> = Mutex::new(());
static CLOSE: OnceLock<()> = OnceLock::new();
static COPY_COUNT: AtomicUsize = AtomicUsize::new(0);

/// 仅在调用者显式启用探针时提供输出路径。
fn output_path() -> Option<&'static Path> {
    PATH.get_or_init(|| std::env::var_os("ZHIJI_TYPESETTING_PROBE").map(PathBuf::from))
        .as_deref()
}

/// 保存无头窗口交给剪贴板前的 PNG，供测试核对复制的字形。
pub(crate) fn capture_headless_copy(image: &rune::ClipboardImage) -> bool {
    let Some(probe) = output_path().filter(|_| rune::tooling::is_headless()) else {
        return false;
    };
    let sequence = COPY_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    let path = probe.with_extension(format!("copy-{sequence}.png"));
    let saved = std::fs::File::create_new(path)
        .and_then(|mut file| file.write_all(image.png()))
        .is_ok();
    record(format!("copy-preview ok={saved}"));
    true
}

/// 追加一条带进程内相对时间的探针记录。
pub(crate) fn record(line: impl AsRef<str>) {
    let Some(path) = output_path() else {
        return;
    };
    let elapsed = STARTED.get_or_init(Instant::now).elapsed().as_micros();
    let _write = WRITE.lock().unwrap_or_else(|error| error.into_inner());
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "us={elapsed} {}", line.as_ref());
    }
}

/// 关闭流程每帧都会轮询，只在首次进入时记录一次。
pub(crate) fn record_close() {
    if CLOSE.set(()).is_ok() {
        record("close");
    }
}
