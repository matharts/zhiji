//! 有限的本地诊断日志及系统目录打开任务，不持有命盘数据。

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    panic,
    path::{Path, PathBuf},
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use fs2::FileExt;

const MAX_LOG_BYTES: u64 = 512 * 1024;
const MAX_MESSAGE_BYTES: usize = 4096;
static ENABLED: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK: Once = Once::new();

/// 默认诊断只接受明确事件；格式化后的文本不能携带调用方自由拼接的上下文。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiagnosticEvent {
    Startup,
    PreferencesReadFailed(PreferenceReadFailure),
    PreferencesWriteFailed(io::ErrorKind),
    DraftFailed {
        operation: DraftOperation,
        failure: DraftFailure,
    },
    DateInputFailed(DateInputFailure),
    ExportFailed(ExportFailure),
    #[allow(dead_code)] // Constructed by the update notes flow in its own change.
    UpdateNotesFailed {
        operation: UpdateNotesOperation,
        kind: io::ErrorKind,
    },
    LaunchFailed(LaunchFailure),
    PlatformFailed(PlatformFailure),
    DiagnosticsOpenFailed(io::ErrorKind),
    Panic(PanicThread),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreferenceReadFailure {
    Missing,
    Io(io::ErrorKind),
    TooLarge,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DraftOperation {
    Save,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SerializationFailure {
    Io,
    Syntax,
    Data,
    Eof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AnnotationFailure {
    TooManyMarks,
    TooManyPoints,
    TextTooLong,
    InvalidStroke,
    InvalidMark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DraftFailure {
    UnsupportedVersion(u32),
    Path(io::ErrorKind),
    Read(io::ErrorKind),
    Write(io::ErrorKind),
    Decode(SerializationFailure),
    Encode(SerializationFailure),
    Start(io::ErrorKind),
    InvalidComments,
    InvalidAnnotations(AnnotationFailure),
    TooLarge,
    InvalidInput,
    BirthPair,
    InvalidFlyingBranch,
    InvalidFlyingStars,
    UnavailableLink,
    UnverifiedSaveTarget,
    WorkerPanicked,
    WorkerDisconnected,
    FileDialog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DateInputFailure {
    InvalidHour,
    SolarTime(zhiji_calendar::Error),
    Calendar(zhiji_calendar::Error),
    MissingFiveElement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportFileOperation {
    CreateTemporary,
    EncodePng,
    SaveNew,
    Replace,
    RemoveTemporary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportWorkerOperation {
    RenderAndSave,
    Replace,
    Discard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExportFailure {
    File {
        operation: ExportFileOperation,
        kind: io::ErrorKind,
    },
    Start {
        operation: ExportWorkerOperation,
        kind: io::ErrorKind,
    },
    WorkerPanic {
        operation: ExportWorkerOperation,
    },
    Dialog,
    Render,
    Disconnected,
    Cancelled,
    IdExhausted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Consumed by the update notes flow in its own change.
pub(crate) enum UpdateNotesOperation {
    SaveQuietDay,
    ArchiveInstalled,
    RememberInstall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LaunchFailure {
    ReadMarker(io::ErrorKind),
    WriteMarker(io::ErrorKind),
    StartArtwork(io::ErrorKind),
    LoadArtwork,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlatformFailure {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    MenuUpdate,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    MenuInstall,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    QuitHandlerInstall,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    QuitHandlerPanic,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    DocumentHandlerRegister,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    DocumentHandlerPanic,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    InstanceListen(io::ErrorKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanicThread {
    Main,
    Worker,
}

impl PreferenceReadFailure {
    /// 输出设置读取失败的固定类别，不携带设置路径或内容。
    fn line(self) -> String {
        match self {
            Self::Missing => "missing".into(),
            Self::Io(kind) => format!("io kind={kind:?}"),
            Self::TooLarge => "too_large".into(),
            Self::Invalid => "invalid".into(),
        }
    }
}

impl DraftOperation {
    /// 用稳定的操作名区分保存和打开。
    fn name(self) -> &'static str {
        match self {
            Self::Save => "save",
            Self::Open => "open",
        }
    }
}

impl DraftFailure {
    /// 输出草稿失败阶段和可枚举原因，不复制文件或标注内容。
    fn line(self) -> String {
        match self {
            Self::UnsupportedVersion(version) => {
                format!("unsupported_version version={version}")
            }
            Self::Path(kind) => format!("path kind={kind:?}"),
            Self::Read(kind) => format!("read kind={kind:?}"),
            Self::Write(kind) => format!("write kind={kind:?}"),
            Self::Decode(kind) => format!("decode kind={kind:?}"),
            Self::Encode(kind) => format!("encode kind={kind:?}"),
            Self::Start(kind) => format!("start kind={kind:?}"),
            Self::InvalidComments => "invalid_comments".into(),
            Self::InvalidAnnotations(kind) => format!("invalid_annotations kind={kind:?}"),
            Self::TooLarge => "too_large".into(),
            Self::InvalidInput => "invalid_input".into(),
            Self::BirthPair => "invalid_birth_pair".into(),
            Self::InvalidFlyingBranch => "invalid_flying_branch".into(),
            Self::InvalidFlyingStars => "invalid_flying_stars".into(),
            Self::UnavailableLink => "unavailable_symlink_target".into(),
            Self::UnverifiedSaveTarget => "unverified_save_target".into(),
            Self::WorkerPanicked => "worker_panicked".into(),
            Self::WorkerDisconnected => "worker_disconnected".into(),
            Self::FileDialog => "file_dialog".into(),
        }
    }
}

impl DateInputFailure {
    /// 输出取数失败类别及历法错误枚举，不包含原始日期输入。
    fn line(self) -> String {
        match self {
            Self::InvalidHour => "invalid_hour".into(),
            Self::SolarTime(error) => format!("solar_time error={error:?}"),
            Self::Calendar(error) => format!("calendar error={error:?}"),
            Self::MissingFiveElement => "missing_five_element".into(),
        }
    }
}

impl ExportFailure {
    /// 输出导出阶段、操作和错误类别，不包含路径、渲染文本或异常载荷。
    fn line(self) -> String {
        match self {
            Self::File { operation, kind } => {
                format!("file operation={operation:?} kind={kind:?}")
            }
            Self::Start { operation, kind } => {
                format!("start operation={operation:?} kind={kind:?}")
            }
            Self::WorkerPanic { operation } => {
                format!("worker panic operation={operation:?}")
            }
            Self::Dialog => "dialog failed".into(),
            Self::Render => "render failed".into(),
            Self::Disconnected => "worker disconnected".into(),
            Self::Cancelled => "cancelled".into(),
            Self::IdExhausted => "request id exhausted".into(),
        }
    }
}

impl LaunchFailure {
    /// 输出首次启动或开场资源失败类别，不包含配置路径或底层错误详情。
    fn line(self) -> String {
        match self {
            Self::ReadMarker(kind) => format!("read_marker kind={kind:?}"),
            Self::WriteMarker(kind) => format!("write_marker kind={kind:?}"),
            Self::StartArtwork(kind) => format!("start_artwork kind={kind:?}"),
            Self::LoadArtwork => "load_artwork".into(),
        }
    }
}

impl PlatformFailure {
    /// 输出平台菜单、单实例或系统事件集成失败类别，不携带路径或原始错误文本。
    fn line(self) -> String {
        match self {
            Self::MenuUpdate => "menu_update".into(),
            Self::MenuInstall => "menu_install".into(),
            Self::QuitHandlerInstall => "quit_handler_install".into(),
            Self::QuitHandlerPanic => "quit_handler_panic".into(),
            Self::DocumentHandlerRegister => "document_handler_register".into(),
            Self::DocumentHandlerPanic => "document_handler_panic".into(),
            Self::InstanceListen(kind) => format!("instance_listen kind={kind:?}"),
        }
    }
}

impl DiagnosticEvent {
    /// 只格式化事件允许的字段；不接收调用方拼接的自由文本。
    pub(crate) fn line(self) -> String {
        match self {
            Self::Startup => format!(
                "startup version={} os={} arch={}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH,
            ),
            Self::PreferencesReadFailed(reason) => {
                format!("preferences read failed reason={}", reason.line())
            }
            Self::PreferencesWriteFailed(kind) => {
                format!("preferences write failed kind={kind:?}")
            }
            Self::DraftFailed { operation, failure } => format!(
                "draft {} failed reason={}",
                operation.name(),
                failure.line()
            ),
            Self::DateInputFailed(failure) => {
                format!("date input conversion failed reason={}", failure.line())
            }
            Self::ExportFailed(failure) => format!("export {}", failure.line()),
            Self::UpdateNotesFailed { operation, kind } => {
                format!("update notes failed operation={operation:?} kind={kind:?}")
            }
            Self::LaunchFailed(failure) => format!("launch failed reason={}", failure.line()),
            Self::PlatformFailed(failure) => format!("platform failed reason={}", failure.line()),
            Self::DiagnosticsOpenFailed(kind) => {
                format!("diagnostics open failed kind={kind:?}")
            }
            Self::Panic(thread) => format!(
                "rust panic observed thread={}",
                match thread {
                    PanicThread::Main => "main",
                    PanicThread::Worker => "worker",
                }
            ),
        }
    }
}

/// 仅正常桌面启动启用默认日志；测试和无头工具不会自动写入用户配置。
pub(crate) fn enable() {
    ENABLED.store(true, Ordering::Release);
    if let Some(directory) = default_directory() {
        install_panic_hook(directory);
    }
}

/// 安装一次性的 panic 诊断 hook，同时保留原有输出和进程结束行为。
///
/// panic hook 也会收到随后被 `catch_unwind` 处理的工作线程异常，因此日志使用
/// “observed”而不断言它必然是未捕获异常。写入仍受启用状态、日志上限和脱敏边界约束。
fn install_panic_hook(directory: PathBuf) {
    PANIC_HOOK.call_once(move || {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            // 主线程可能即将退出，使用已有非阻塞文件锁同步尽力落盘。
            // 不读取 hook 参数，且忽略写入错误，避免在异常处理中再次打印敏感内容。
            let marker = if std::thread::current().name() == Some("main") {
                PanicThread::Main
            } else {
                PanicThread::Worker
            };
            let _ = append_event(&directory, DiagnosticEvent::Panic(marker));
            previous(info);
        }));
    });
}

/// 配置目录无法确定时，禁用日志目录操作。
fn default_directory() -> Option<PathBuf> {
    crate::preferences::settings::config_dir()
        .and_then(|path| std::path::absolute(path.join("diagnostics")).ok())
}

/// 写入一条单行记录；只保留当前日志和上一份日志。
fn append(directory: &Path, message: &str) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join(".write.lock"))?;
    // 多实例共用目录时跳过竞争中的记录，不等待文件锁。
    lock.try_lock_exclusive()?;
    let mut message = message.replace(['\r', '\n'], " ");
    if message.len() > MAX_MESSAGE_BYTES {
        let mut end = MAX_MESSAGE_BYTES;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let line = format!("[unix_s={timestamp}] {message}\n");
    let current = directory.join("zhiji.log");
    let size = match fs::metadata(&current) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    if size.saturating_add(line.len() as u64) > MAX_LOG_BYTES {
        let previous = directory.join("zhiji.previous.log");
        match fs::remove_file(&previous) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        fs::rename(&current, previous)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(current)?;
    file.write_all(line.as_bytes())
}

/// 将结构化事件格式化为单行记录。
fn append_event(directory: &Path, event: DiagnosticEvent) -> io::Result<()> {
    append(directory, &event.line())
}

/// 在已有后台任务中写入结构化事件，只保留事件声明允许的字段。
pub(crate) fn write_default(event: DiagnosticEvent) {
    if !ENABLED.load(Ordering::Acquire) {
        return;
    }
    if let Some(directory) = default_directory()
        && let Err(error) = append_event(&directory, event)
    {
        eprintln!("无法写入默认诊断日志：{:?}", error.kind());
    }
}

/// 在独立线程尽力记录结构化事件，不阻塞界面或承诺强制退出时落盘。
pub(crate) fn record(event: DiagnosticEvent) {
    if !ENABLED.load(Ordering::Acquire) {
        return;
    }
    if let Err(error) = std::thread::Builder::new()
        .name("zhiji-diagnostics".into())
        .spawn(move || write_default(event))
    {
        eprintln!("无法启动诊断记录：{:?}", error.kind());
    }
}

/// 显式详细日志不能写回默认日志或其备份，避免绕过脱敏与大小限制。
pub(crate) fn is_reserved_log_path(path: &Path) -> bool {
    default_directory().is_some_and(|directory| is_same_log(&directory, path))
}

/// 同时识别绝对路径和可解析的符号链接；不存在的路径按绝对位置比较。
fn is_same_log(directory: &Path, path: &Path) -> bool {
    let absolute = std::path::absolute(path).ok();
    let canonical = fs::canonicalize(path).ok();
    ["zhiji.log", "zhiji.previous.log"].iter().any(|name| {
        let log = directory.join(name);
        absolute.as_ref() == Some(&log)
            || canonical
                .as_ref()
                .zip(fs::canonicalize(log).ok().as_ref())
                .is_some_and(|(actual, expected)| actual == expected)
    })
}

/// 日志目录的异步打开状态；普通构造不读写磁盘。
pub(crate) struct Diagnostics {
    directory: Option<PathBuf>,
    pending: Option<Receiver<io::Result<()>>>,
    error: Option<String>,
}

/// 设置页所需的只读借用，不携带后台任务或日志写入能力。
#[derive(Clone, Copy)]
pub(crate) struct DiagnosticStatus<'a> {
    pub(crate) directory: Option<&'a Path>,
    pub(crate) opening: bool,
    pub(crate) error: Option<&'a str>,
}

impl Default for Diagnostics {
    /// 固定本次应用使用的诊断目录，不随打开过程重新读取配置。
    fn default() -> Self {
        Self {
            directory: default_directory(),
            pending: None,
            error: None,
        }
    }
}

impl Diagnostics {
    /// 将当前目录和操作结果投影给界面。
    pub(crate) fn status(&self) -> DiagnosticStatus<'_> {
        DiagnosticStatus {
            directory: self.directory(),
            opening: self.is_opening(),
            error: self.error(),
        }
    }

    #[cfg(test)]
    /// 让 Runtime 检查使用合成目录，避免触碰用户配置。
    pub(crate) fn for_directory(directory: Option<PathBuf>) -> Self {
        Self {
            directory,
            pending: None,
            error: None,
        }
    }

    /// 返回可复制的实际目录，保留平台路径编码。
    pub(crate) fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    /// 目录打开尚未完成时禁止重复请求。
    pub(crate) fn is_opening(&self) -> bool {
        self.pending.is_some()
    }

    /// 返回本次操作失败的可采取下一步的提示。
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// 在后台创建目录并交给系统文件管理器，完成后唤醒窗口。
    pub(crate) fn open(&mut self, wake: rune::Waker) {
        self.start(wake, open_directory);
    }

    /// 任务只拥有固定路径和唤醒能力；系统启动器可在测试中替换。
    fn start(&mut self, wake: rune::Waker, opener: fn(&Path) -> io::Result<()>) {
        if self.pending.is_some() {
            return;
        }
        let Some(directory) = self.directory.clone() else {
            self.error = Some("无法确定诊断目录。".into());
            return;
        };
        self.error = None;
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("zhiji-open-diagnostics".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| {
                    fs::create_dir_all(&directory).and_then(|()| opener(&directory))
                })
                .unwrap_or_else(|_| Err(io::Error::other("目录打开任务异常")));
                let _ = sender.send(result);
                wake();
            }) {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => self.fail(error),
        }
    }

    /// 消费任务结果；完成只表示请求交给系统，不声称窗口已可见。
    pub(crate) fn poll(&mut self) -> bool {
        let Some(receiver) = &self.pending else {
            return false;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(io::Error::other("目录打开任务已中断")),
        };
        self.pending = None;
        if let Err(error) = result {
            self.fail(error);
        }
        true
    }

    /// 界面提示保留恢复路径，日志仅记录错误类别。
    fn fail(&mut self, error: io::Error) {
        self.error = Some("无法打开诊断目录，请复制路径后手动打开。".into());
        record(DiagnosticEvent::DiagnosticsOpenFailed(error.kind()));
    }
}

/// 直接传递路径参数，不经过 shell；在后台等待启动命令完成。
fn open_directory(directory: &Path) -> io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let mut path: Vec<u16> = directory.as_os_str().encode_wide().collect();
        if path.contains(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        path.push(0);
        let operation: Vec<u16> = "open\0".encode_utf16().collect();
        // SAFETY: 同步调用期间 UTF-16 缓冲区保持有效；空 HWND 不借用应用窗口。
        // 直接打开目录路径，避免 Explorer 命令行将逗号等文件名字符当作参数。
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                path.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        } as usize;
        if result > 32 {
            Ok(())
        } else {
            Err(io::Error::other(format!("系统目录启动器返回 {result}")))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut command = std::process::Command::new(if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        });
        let status = command
            .arg(directory)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("系统目录启动器返回 {status}")))
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/diagnostics.rs"]
mod tests;
