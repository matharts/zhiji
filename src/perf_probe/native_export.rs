//! 原生导出测量使用单独的 AppKit 剪贴板和临时输出目录。

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send_id, sel};
use objc2_foundation::NSString;

struct Probe {
    pasteboard: String,
    exports: PathBuf,
}

static PROBE: OnceLock<Probe> = OnceLock::new();
const DIRECTORY_PREFIX: &str = "zhiji-native-export-";

/// 仅替换测量进程中的剪贴板方法。完成隔离后写出标记，Swift 才会触发复制。
pub(crate) fn setup() -> io::Result<()> {
    if std::env::var_os("ZHIJI_NATIVE_EXPORT_PROBE").is_none() {
        return Ok(());
    }
    let config = std::env::var_os("ZHIJI_CONFIG_DIR")
        .ok_or_else(|| io::Error::other("native export probe needs an isolated config dir"))?;
    let config = PathBuf::from(config).canonicalize()?;
    let temporary = std::env::temp_dir().canonicalize()?;
    let token = config
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix(DIRECTORY_PREFIX))
        .filter(|name| {
            name.split('-').map(str::len).eq([8, 4, 4, 4, 12])
                && name
                    .bytes()
                    .all(|byte| byte == b'-' || byte.is_ascii_hexdigit())
        })
        .filter(|_| config.parent() == Some(temporary.as_path()))
        .ok_or_else(|| io::Error::other("native export probe config is outside its temp dir"))?;
    let exports = config.join("exports");
    if exports.canonicalize()? != exports || !exports.is_dir() {
        return Err(io::Error::other(
            "native export probe needs a real exports directory",
        ));
    }
    let name = format!("org.matharts.zhiji.export-probe.{token}");
    if named_pasteboard(&name).is_none() {
        return Err(io::Error::other(
            "native export probe pasteboard is unavailable",
        ));
    }
    let method = class!(NSPasteboard)
        .class_method(sel!(generalPasteboard))
        .ok_or_else(|| io::Error::other("AppKit pasteboard method is unavailable"))?;
    PROBE
        .set(Probe {
            pasteboard: name.clone(),
            exports,
        })
        .map_err(|_| io::Error::other("native export probe already active"))?;
    type PasteboardMethod = extern "C" fn(&AnyClass, Sel) -> *mut AnyObject;
    // SAFETY: 方法以 Objective-C class/selector 接收器开头，返回约定为 +0 的 AppKit 对象。
    // 进程在建立窗口和 Rune 工作线程之前安装替身，替身从不访问常规剪贴板。
    unsafe {
        method.set_implementation(std::mem::transmute::<PasteboardMethod, Imp>(
            private_pasteboard,
        ))
    };
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(config.join("pasteboard.ready"))?
        .write_all(name.as_bytes())
}

fn named_pasteboard(name: &str) -> Option<Retained<AnyObject>> {
    let name = NSString::from_str(name);
    // SAFETY: AppKit 工厂方法接受 NSString，返回可空的 NSPasteboard。
    unsafe { msg_send_id![class!(NSPasteboard), pasteboardWithName: &*name] }
}

extern "C" fn private_pasteboard(_: &AnyClass, _: Sel) -> *mut AnyObject {
    PROBE
        .get()
        .and_then(|probe| named_pasteboard(&probe.pasteboard))
        .map_or(std::ptr::null_mut(), Retained::autorelease_return)
}

pub(crate) fn directory() -> Option<&'static Path> {
    PROBE.get().map(|probe| probe.exports.as_path())
}

/// 在文件工作线程启动前核对路径，临时测量只允许保存全新的样本。
pub(crate) fn permits_output(path: &Path) -> bool {
    let Some(directory) = directory() else {
        return true;
    };
    path.parent()
        .and_then(|parent| parent.canonicalize().ok())
        .as_deref()
        == Some(directory)
        && matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound)
}
