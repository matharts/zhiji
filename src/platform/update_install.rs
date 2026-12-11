//! 更新包格式适配和安装失败保护；三端共享上层的检查、验签与退出流程。

use super::update_restart::InstallMode;
use crate::updates::UpdateError;
#[cfg(not(target_os = "macos"))]
use cargo_packager_updater::Update;
use cargo_packager_updater::UpdateFormat;
#[cfg(unix)]
use std::io;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Installed {
    Staged,
    External,
}

/// 只接受当前平台的安装格式，不让跨架构或跨平台资产进入安装器。
pub(crate) fn supports(format: UpdateFormat) -> bool {
    matches!(
        (std::env::consts::OS, format),
        ("macos", UpdateFormat::App)
            | ("windows", UpdateFormat::Nsis)
            | ("linux", UpdateFormat::AppImage)
    )
}

#[cfg(not(target_os = "macos"))]
static RUNNING_IMAGE: std::sync::OnceLock<same_file::Handle> = std::sync::OnceLock::new();

#[cfg(not(target_os = "macos"))]
fn remember_image(path: &Path) -> Result<(), UpdateError> {
    if RUNNING_IMAGE.get().is_none() {
        let handle = same_file::Handle::from_path(path).map_err(|_| UpdateError::Unavailable)?;
        let _ = RUNNING_IMAGE.set(handle);
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn image_replaced(path: &Path) -> Result<bool, UpdateError> {
    let current = same_file::Handle::from_path(path).map_err(|_| UpdateError::Install)?;
    Ok(RUNNING_IMAGE.get().ok_or(UpdateError::Unavailable)? != &current)
}

#[cfg(not(target_os = "macos"))]
fn use_external_image(path: &Path, mode: InstallMode) -> Result<Installed, UpdateError> {
    if mode.relaunch() {
        restart_command(path, mode)
            .spawn()
            .map_err(|_| UpdateError::Install)?;
    }
    Ok(Installed::External)
}

#[cfg(target_os = "linux")]
pub(crate) fn managed_by_deb() -> bool {
    if std::env::var_os("APPIMAGE").is_some() {
        return false;
    }
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    fs::read_to_string("/var/lib/dpkg/info/zhiji.list")
        .is_ok_and(|files| files.lines().any(|file| Path::new(file) == executable))
}

#[cfg(unix)]
fn replaceable_parent(path: &Path) -> bool {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let Some(parent) = path
        .parent()
        .and_then(|dir| CString::new(dir.as_os_str().as_bytes()).ok())
    else {
        return false;
    };
    // SAFETY: 以有效的 C 路径查询当前进程对父目录的写权限，不创建测试文件。
    unsafe { libc::access(parent.as_ptr(), libc::W_OK | libc::X_OK) == 0 }
}

/// 仅描述本地安装位置；下载入口仍由通过签名检查的版本决定。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ManualReason {
    UnrecognizedInstall,
    Unwritable(PathBuf),
    #[cfg(target_os = "macos")]
    Translocated,
    #[cfg(target_os = "macos")]
    DiskImage,
    #[cfg(target_os = "macos")]
    ReadOnlyVolume,
}

impl ManualReason {
    pub(crate) fn guidance(&self) -> String {
        match self {
            #[cfg(target_os = "macos")]
            Self::Translocated => {
                "macOS 正在运行知几的临时副本。请退出知几，将原应用移到“应用程序”后重新打开。"
                    .into()
            }
            #[cfg(target_os = "macos")]
            Self::DiskImage => {
                "知几正从磁盘映像运行。请将知几拖到“应用程序”，再从那里打开。".into()
            }
            #[cfg(target_os = "macos")]
            Self::ReadOnlyVolume => "知几位于只读卷。请将知几复制到“应用程序”后重新打开。".into(),
            #[cfg(windows)]
            Self::Unwritable(dir) => format!(
                "安装目录“{}”不可写。请下载官方安装程序，安装到可写目录后重新打开。",
                dir.display()
            ),
            #[cfg(unix)]
            Self::Unwritable(dir) => format!(
                "安装目录“{}”不可写。请将知几移到可写目录后重新打开。",
                dir.display()
            ),
            #[cfg(target_os = "macos")]
            Self::UnrecognizedInstall => {
                "当前未识别到完整应用包。请下载知几，将应用拖到“应用程序”后打开。".into()
            }
            #[cfg(target_os = "windows")]
            Self::UnrecognizedInstall => {
                "未能验证当前知几的安装位置。请下载并运行官方安装程序。".into()
            }
            #[cfg(target_os = "linux")]
            Self::UnrecognizedInstall => {
                "未识别到可更新的 AppImage。请下载新版 AppImage 后打开。".into()
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn mac_destination(executable: &Path) -> Result<PathBuf, ManualReason> {
    use std::{
        ffi::{CStr, CString},
        mem::MaybeUninit,
        os::unix::ffi::OsStrExt,
    };
    let bundle = executable
        .ancestors()
        .nth(3)
        .filter(|p| {
            p.extension().is_some_and(|e| e == "app")
                && executable.parent() == Some(p.join("Contents/MacOS").as_path())
        })
        .ok_or(ManualReason::UnrecognizedInstall)?;
    if bundle
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        return Err(ManualReason::Translocated);
    }
    if let Ok(name) = CString::new(bundle.as_os_str().as_bytes()) {
        let mut volume = MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: name 持有完整 C 字符串，volume 提供 statfs 所需的可写空间。
        if unsafe { libc::statfs(name.as_ptr(), volume.as_mut_ptr()) } == 0 {
            // SAFETY: statfs 已成功写入整个结构体。
            let volume = unsafe { volume.assume_init() };
            if volume.f_flags & libc::MNT_RDONLY as u32 != 0 {
                // SAFETY: macOS 在 f_mntonname 中返回以 NUL 结尾的挂载点，volume 仍然存活。
                let mount = unsafe { CStr::from_ptr(volume.f_mntonname.as_ptr()) };
                let info = Command::new("/usr/sbin/diskutil")
                    .args(["info", "-plist"])
                    .arg(std::ffi::OsStr::from_bytes(mount.to_bytes()))
                    .output()
                    .ok()
                    .filter(|r| r.status.success())
                    .and_then(|r| plist::Value::from_reader(std::io::Cursor::new(r.stdout)).ok());
                let image = info
                    .as_ref()
                    .and_then(plist::Value::as_dictionary)
                    .and_then(|d| d.get("BusProtocol"))
                    .and_then(plist::Value::as_string)
                    .is_some_and(|s| s.eq_ignore_ascii_case("Disk Image"));
                return Err(if image {
                    ManualReason::DiskImage
                } else {
                    ManualReason::ReadOnlyVolume
                });
            }
        }
    }
    if bundle != Path::new("/Applications/知几.app") && !replaceable_parent(bundle) {
        return Err(ManualReason::Unwritable(
            bundle.parent().unwrap_or(bundle).to_owned(),
        ));
    }
    Ok(bundle.to_owned())
}

/// 从当前进程确定安装位置，不接受下载元数据中的目标路径。
pub(crate) fn destination() -> Result<PathBuf, ManualReason> {
    let executable = std::env::current_exe().map_err(|_| ManualReason::UnrecognizedInstall)?;
    #[cfg(target_os = "macos")]
    {
        mac_destination(&executable)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = executable;
        let image = std::env::var_os("APPIMAGE").ok_or(ManualReason::UnrecognizedInstall)?;
        let image = fs::canonicalize(image).map_err(|_| ManualReason::UnrecognizedInstall)?;
        if !image.is_file() {
            return Err(ManualReason::UnrecognizedInstall);
        }
        if !replaceable_parent(&image) {
            return Err(ManualReason::Unwritable(
                image.parent().unwrap_or(&image).to_owned(),
            ));
        }
        remember_image(&image).map_err(|_| ManualReason::UnrecognizedInstall)?;
        Ok(image)
    }
    #[cfg(target_os = "windows")]
    {
        let directory = executable
            .parent()
            .ok_or(ManualReason::UnrecognizedInstall)?;
        if fs::read_to_string(directory.join("updater/public-key.txt"))
            .ok()
            .as_deref()
            .map(str::trim)
            != Some(include_str!("../../packaging/updates/public-key.txt").trim())
        {
            return Err(ManualReason::UnrecognizedInstall);
        }
        // NSIS 需要在现有目录中写入文件。用 Windows 访问检查打开目录，
        // 既尊重当前用户的 ACL，也不会创建探测文件。
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
        };
        if let Err(error) = fs::OpenOptions::new()
            .access_mode(FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(directory)
        {
            return Err(if error.kind() == std::io::ErrorKind::PermissionDenied {
                ManualReason::Unwritable(directory.to_owned())
            } else {
                ManualReason::UnrecognizedInstall
            });
        }
        remember_image(&executable).map_err(|_| ManualReason::UnrecognizedInstall)?;
        Ok(directory.to_path_buf())
    }
}

#[cfg(not(target_os = "macos"))]
/// 只在用户批准重启且下载包已经通过签名校验后调用。
pub(crate) fn install(
    update: Update,
    bytes: Vec<u8>,
    mode: InstallMode,
) -> Result<Installed, UpdateError> {
    if !supports(update.format) {
        return Err(UpdateError::InvalidRelease);
    }
    #[cfg(target_os = "linux")]
    if bytes.get(8..11) != Some(b"AI\x02") {
        return Err(UpdateError::InvalidRelease);
    }
    #[cfg(target_os = "windows")]
    {
        let path = std::env::current_exe().map_err(|_| UpdateError::Install)?;
        if image_replaced(&path)? {
            return use_external_image(&path, mode);
        }
        return install_windows(&update.extract_path, &bytes, mode).map(|()| Installed::Staged);
    }
    #[cfg(unix)]
    protected_install(&update, bytes, mode)
}

#[cfg(all(unix, not(target_os = "macos")))]
/// 先在隔离副本上安装，再用同一文件系统的交换完成替换。
fn protected_install(
    update: &Update,
    bytes: Vec<u8>,
    mode: InstallMode,
) -> Result<Installed, UpdateError> {
    let path = &update.extract_path;
    if image_replaced(path)? {
        return use_external_image(path, mode);
    }
    let changed = std::cell::Cell::new(false);
    let result = with_recovery_checked(
        &update.extract_path,
        |replacement| {
            // 安装库只接触系统临时目录中的副本，实际应用留在原位置直到交换。
            let staging = tempfile::tempdir()?;
            let candidate = staging.path().join("application");
            copy_tree(&update.extract_path, &candidate)?;
            let mut staged = update.clone();
            staged.extract_path = candidate.clone();
            staged.install(bytes).map_err(io::Error::other)?;
            copy_tree(&candidate, replacement)
        },
        |target| {
            if mode.relaunch() {
                restart_command(target, mode).spawn().map(drop)
            } else {
                Ok(())
            }
        },
        exchange,
        || {
            changed.set(image_replaced(path)?);
            if changed.get() {
                Err(UpdateError::InstallBeforeReplace)
            } else {
                Ok(())
            }
        },
        |_| {},
    );
    if changed.get() {
        use_external_image(path, mode)
    } else {
        result.map(|()| Installed::Staged)
    }
}

#[cfg(all(unix, test))]
/// 交换成功后保留原应用本身。重启失败时换回原件，恢复失败时保留其路径。
fn with_recovery(
    target: &Path,
    prepare: impl FnOnce(&Path) -> io::Result<()>,
    restart: impl FnOnce(&Path) -> io::Result<()>,
    swap_paths: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), UpdateError> {
    with_recovery_checked(target, prepare, restart, swap_paths, || Ok(()), |_| {})
}

#[cfg(unix)]
fn with_recovery_checked(
    target: &Path,
    prepare: impl FnOnce(&Path) -> io::Result<()>,
    restart: impl FnOnce(&Path) -> io::Result<()>,
    swap_paths: impl Fn(&Path, &Path) -> io::Result<()>,
    before_swap: impl Fn() -> Result<(), UpdateError>,
    report_io: impl Fn(&io::Error),
) -> Result<(), UpdateError> {
    use fs2::FileExt;
    use std::{
        os::unix::fs::MetadataExt,
        panic::{AssertUnwindSafe, catch_unwind},
    };

    let parent = target.parent().ok_or(UpdateError::Install)?;
    let name = target.file_name().ok_or(UpdateError::Install)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(parent.join(".zhiji-update.lock"))
        .inspect_err(&report_io)
        .map_err(|_| UpdateError::Install)?;
    lock.try_lock_exclusive()
        .map_err(|_| UpdateError::Install)?;
    before_swap()?;
    let recovery = tempfile::Builder::new()
        .prefix(".zhiji-update-")
        .tempdir_in(parent)
        .inspect_err(&report_io)
        .map_err(|_| UpdateError::InstallBeforeReplace)?;
    let replacement = recovery.path().join(name);
    let prepared = catch_unwind(AssertUnwindSafe(|| prepare(&replacement)));
    if !matches!(prepared, Ok(Ok(()))) {
        return Err(UpdateError::InstallBeforeReplace);
    }
    // 保持句柄打开，即使外部程序移除新应用，也不会复用它的 inode。
    let staged = fs::File::open(&replacement).map_err(|_| UpdateError::InstallBeforeReplace)?;
    let installed = staged
        .metadata()
        .map_err(|_| UpdateError::InstallBeforeReplace)?;
    before_swap()?;
    if let Err(error) = swap_paths(&replacement, target) {
        report_io(&error);
        return Err(UpdateError::InstallBeforeReplace);
    }

    // 交换槽此时就是旧应用。换回原件可保留目录属性和文件身份。
    let restarted = catch_unwind(AssertUnwindSafe(|| restart(target)));
    if matches!(restarted, Ok(Ok(()))) {
        return Ok(());
    }
    // 安装锁只约束知几更新器。其他程序仍可能在核对身份与交换之间改写路径。
    let restored = fs::symlink_metadata(target)
        .and_then(|current| {
            if current.dev() == installed.dev() && current.ino() == installed.ino() {
                swap_paths(&replacement, target)
            } else {
                Err(io::Error::other("更新目标已被外部程序替换"))
            }
        })
        .or_else(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                // 外部移走了目标时，只在原路径仍为空时恢复。
                rename_path(&replacement, target, RenameMode::NoReplace)
            } else {
                Err(error)
            }
        });
    if restored.is_ok() {
        return Err(UpdateError::InstallRolledBack);
    }

    Err(UpdateError::InstallRecoveryFailed(
        recovery.keep().join(name),
    ))
}

#[cfg(unix)]
enum RenameMode {
    Exchange,
    NoReplace,
}

#[cfg(unix)]
/// 原子交换同一文件系统中的两个路径，安装和回滚共用。
fn exchange(replacement: &Path, target: &Path) -> io::Result<()> {
    rename_path(replacement, target, RenameMode::Exchange)
}

#[cfg(unix)]
/// 按指定方式交换路径或无覆盖地恢复已经消失的目标。
fn rename_path(source: &Path, target: &Path, mode: RenameMode) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let source = CString::new(source.as_os_str().as_bytes())?;
    let target = CString::new(target.as_os_str().as_bytes())?;
    #[cfg(target_os = "macos")]
    let flags = match mode {
        RenameMode::Exchange => libc::RENAME_SWAP,
        RenameMode::NoReplace => libc::RENAME_EXCL,
    };
    #[cfg(target_os = "linux")]
    let flags = match mode {
        RenameMode::Exchange => libc::RENAME_EXCHANGE,
        RenameMode::NoReplace => libc::RENAME_NOREPLACE,
    };
    #[cfg(target_os = "macos")]
    // SAFETY: 调用同步借用两个有效的 C 字符串；调用方持有安装锁。
    let result = unsafe {
        libc::renameatx_np(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            target.as_ptr(),
            flags,
        )
    };
    #[cfg(target_os = "linux")]
    // SAFETY: 调用同步借用两个有效的 C 字符串；调用方持有安装锁。
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            target.as_ptr(),
            flags,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(unix)]
/// 复制自身安装内容，符号链接只复制链接本身，不遍历其目标。
fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(source)?, destination)
    } else if metadata.is_dir() {
        fs::create_dir(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_tree(&entry.path(), &destination.join(entry.file_name()))?;
        }
        fs::set_permissions(destination, metadata.permissions())
    } else if metadata.is_file() {
        fs::copy(source, destination).map(|_| ())
    } else {
        Err(io::Error::other("安装目录包含不支持的文件类型"))
    }
}

#[cfg(target_os = "macos")]
mod authorized;
#[cfg(target_os = "macos")]
pub(crate) struct StagedMac {
    directory: tempfile::TempDir,
    digest: [u8; 32],
    target: Option<MacBundle>,
    version: String,
}

#[cfg(target_os = "macos")]
impl StagedMac {
    pub(crate) fn path(&self) -> &Path {
        self.directory.path()
    }

    #[cfg(test)]
    pub(crate) fn empty() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
            digest: [0; 32],
            target: None,
            version: String::new(),
        }
    }
}

#[cfg(target_os = "macos")]
#[derive(PartialEq, Eq)]
struct MacBundle {
    identifier: String,
    version: semver::Version,
    directory: (u64, u64),
    exe: (u64, u64),
}

#[cfg(target_os = "macos")]
impl MacBundle {
    fn identity(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.directory.0, self.directory.1, self.exe.0, self.exe.1
        )
    }

    fn read(path: &Path) -> Result<Self, UpdateError> {
        use std::os::unix::fs::MetadataExt;
        let folder = fs::symlink_metadata(path).map_err(|_| UpdateError::InvalidRelease)?;
        if !folder.is_dir() {
            return Err(UpdateError::InvalidRelease);
        }
        let info = plist::Value::from_file(path.join("Contents/Info.plist"))
            .map_err(|_| UpdateError::InvalidRelease)?;
        let key = |key| {
            info.as_dictionary()
                .and_then(|d| d.get(key))
                .and_then(plist::Value::as_string)
                .ok_or(UpdateError::InvalidRelease)
        };
        let file = fs::symlink_metadata(path.join("Contents/MacOS/zhiji"))
            .map_err(|_| UpdateError::InvalidRelease)?;
        if !file.is_file() {
            return Err(UpdateError::InvalidRelease);
        }
        Ok(Self {
            identifier: key("CFBundleIdentifier")?.into(),
            version: semver::Version::parse(key("CFBundleShortVersionString")?)
                .map_err(|_| UpdateError::InvalidRelease)?,
            directory: (folder.dev(), folder.ino()),
            exe: (file.dev(), file.ino()),
        })
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn stage_mac_archive(
    bytes: &[u8],
    version: &str,
    installed: &Path,
) -> Result<StagedMac, UpdateError> {
    let original = MacBundle::read(installed)?;
    validate_mac_archive(bytes, version, installed)?;
    let directory = tempfile::tempdir().map_err(|_| UpdateError::Install)?;
    tar::Archive::new(flate2::read::GzDecoder::new(bytes))
        .unpack(directory.path())
        .map_err(|_| UpdateError::InvalidRelease)?;
    // 授权安装使用原始验签归档，在受保护目录中复核相同字节后再展开。
    fs::write(directory.path().join("release.tar.gz"), bytes).map_err(|_| UpdateError::Install)?;
    Ok(StagedMac {
        directory,
        target: Some(original),
        digest: authorized::digest(bytes)?,
        version: version.to_owned(),
    })
}

#[cfg(target_os = "macos")]
pub(crate) fn verify_mac_signer(candidate: &Path, installed: &Path) -> Result<(), UpdateError> {
    let signer = |path: &Path| -> Result<Option<String>, UpdateError> {
        let result = Command::new("/usr/bin/codesign")
            .args(["-dv", "--verbose=4"])
            .arg(path)
            .output()
            .map_err(|_| UpdateError::Signature)?;
        if !result.status.success() {
            return Err(UpdateError::Signature);
        }
        Ok(String::from_utf8_lossy(&result.stderr)
            .lines()
            .find_map(|line| line.strip_prefix("TeamIdentifier="))
            .filter(|team| *team != "not set")
            .map(str::to_owned))
    };
    let verified = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(candidate)
        .output()
        .map_err(|_| UpdateError::Signature)?;
    if !verified.status.success() || signer(candidate)? != signer(installed)? {
        return Err(UpdateError::Signature);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn install_staged_mac(
    staged: &StagedMac,
    installed: &Path,
    current_version: &str,
    mode: InstallMode,
) -> Result<Installed, UpdateError> {
    let baseline = staged.target.as_ref().ok_or(UpdateError::InvalidRelease)?;
    let running =
        semver::Version::parse(current_version).map_err(|_| UpdateError::InvalidRelease)?;
    let candidate = staged.path().join("知几.app");
    let current = || -> Result<bool, UpdateError> {
        let disk = MacBundle::read(installed)?;
        if disk.identifier != baseline.identifier {
            return Err(UpdateError::InvalidRelease);
        }
        Ok(disk != *baseline || disk.version > running)
    };
    let externally_installed = || {
        verify_mac_signer(installed, &candidate)?;
        if mode.relaunch() {
            restart_command(installed, mode)
                .spawn()
                .map_err(|_| UpdateError::Install)?;
        }
        Ok(Installed::External)
    };
    if current()? {
        return externally_installed();
    }
    let permission = std::cell::Cell::new(false);
    let changed = std::cell::Cell::new(false);
    let result = with_recovery_checked(
        installed,
        |replacement| {
            copy_tree(&candidate, replacement)?;
            verify_mac_signer(replacement, installed)
                .map_err(|_| io::Error::other("暂存应用签名无法验证"))
        },
        |target| {
            if mode.relaunch() {
                restart_command(target, mode).spawn().map(drop)
            } else {
                Ok(())
            }
        },
        exchange,
        || {
            let external = current()?;
            changed.set(external);
            if external {
                Err(UpdateError::InstallBeforeReplace)
            } else {
                Ok(())
            }
        },
        |e| permission.set(e.kind() == io::ErrorKind::PermissionDenied),
    );
    if changed.get() {
        return externally_installed();
    }
    if result.is_err() && permission.get() && mode.user_requested() {
        if current()? {
            return externally_installed();
        }
        let replaced = authorized::install(staged, installed, baseline);
        if matches!(replaced, Err(UpdateError::InstallBeforeReplace)) && current()? {
            return externally_installed();
        }
        return replaced.map(|()| Installed::Staged);
    }
    result.map(|()| Installed::Staged)
}

#[cfg(target_os = "macos")]
/// 在调用安装库之前限制解压路径、类型和总大小，并核对包内版本及应用标识。
pub(crate) fn validate_mac_archive(
    bytes: &[u8],
    version: &str,
    installed: &Path,
) -> Result<(), UpdateError> {
    use std::io::Read;
    use std::path::Component;
    let current = plist::Value::from_file(installed.join("Contents/Info.plist"))
        .map_err(|_| UpdateError::InvalidRelease)?;
    let identifier = current
        .as_dictionary()
        .and_then(|dict| dict.get("CFBundleIdentifier"))
        .and_then(plist::Value::as_string)
        .ok_or(UpdateError::InvalidRelease)?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    let mut total = 0_u64;
    let mut matched_info = false;
    let mut executable = false;
    for (index, entry) in archive
        .entries()
        .map_err(|_| UpdateError::InvalidRelease)?
        .enumerate()
    {
        if index >= 20_000 {
            return Err(UpdateError::InvalidRelease);
        }
        let mut entry = entry.map_err(|_| UpdateError::InvalidRelease)?;
        let path = entry
            .path()
            .map_err(|_| UpdateError::InvalidRelease)?
            .into_owned();
        let parts: Vec<_> = path.components().collect();
        if parts.is_empty()
            || parts
                .iter()
                .any(|part| !matches!(part, Component::Normal(_)))
            || parts[0].as_os_str() != "知几.app"
            || !(entry.header().entry_type().is_dir() || entry.header().entry_type().is_file())
        {
            return Err(UpdateError::InvalidRelease);
        }
        total = total
            .checked_add(entry.size())
            .ok_or(UpdateError::InvalidRelease)?;
        if total > 512 * 1024 * 1024 {
            return Err(UpdateError::InvalidRelease);
        }
        if path == Path::new("知几.app/Contents/Info.plist") {
            if entry.size() > 64 * 1024 || matched_info {
                return Err(UpdateError::InvalidRelease);
            }
            let mut data = Vec::new();
            entry
                .read_to_end(&mut data)
                .map_err(|_| UpdateError::InvalidRelease)?;
            let value = plist::Value::from_reader(std::io::Cursor::new(data))
                .map_err(|_| UpdateError::InvalidRelease)?;
            let dictionary = value.as_dictionary().ok_or(UpdateError::InvalidRelease)?;
            if dictionary
                .get("CFBundleShortVersionString")
                .and_then(plist::Value::as_string)
                != Some(version)
                || dictionary
                    .get("CFBundleIdentifier")
                    .and_then(plist::Value::as_string)
                    != Some(identifier)
            {
                return Err(UpdateError::InvalidRelease);
            }
            matched_info = true;
        }
        if path == Path::new("知几.app/Contents/MacOS/zhiji")
            && entry.header().entry_type().is_file()
        {
            executable =
                entry.header().mode().is_ok_and(|mode| mode & 0o111 != 0) && entry.size() > 0;
        }
    }
    if matched_info && executable {
        Ok(())
    } else {
        Err(UpdateError::InvalidRelease)
    }
}

#[cfg(target_os = "windows")]
/// 直接启动已验签的 NSIS，不经过 PowerShell；安装器沿用既有注册及重启流程。
fn install_windows(directory: &Path, bytes: &[u8], mode: InstallMode) -> Result<(), UpdateError> {
    use std::os::windows::process::CommandExt;
    if !bytes.starts_with(b"MZ") {
        return Err(UpdateError::InvalidRelease);
    }
    let staging = tempfile::Builder::new()
        .prefix("zhiji-update-")
        .tempdir()
        .map_err(|_| UpdateError::Install)?;
    let installer = staging.path().join("zhiji-update.exe");
    fs::write(&installer, bytes).map_err(|_| UpdateError::Install)?;
    let mut command = Command::new(&installer);
    mode.configure(&mut command);
    command.args(match mode {
        InstallMode::Quit => &["/S"][..],
        InstallMode::User => &["/P", "/R"],
        InstallMode::Automatic(_) => &["/S", "/R"],
    });
    command
        .arg("/NS")
        .raw_arg(format!("/D={}", directory.display()))
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|_| UpdateError::Install)?;
    // Windows 安装器在旧进程退出后仍需读取自身文件，交给系统临时目录清理。
    let _ = staging.keep();
    Ok(())
}

/// 新程序先等待旧进程退出，再启动正常实例，避免 Linux 单实例锁吞掉重启。
fn restart_command(target: &Path, mode: InstallMode) -> Command {
    #[cfg(target_os = "macos")]
    let executable = target.join("Contents/MacOS/zhiji");
    #[cfg(not(target_os = "macos"))]
    let executable = target.to_path_buf();
    let mut command = Command::new(executable);
    mode.configure(&mut command);
    command
        .arg("--zhiji-update-restart-parent")
        .arg(std::process::id().to_string());
    command
}

/// 内部重启助手在 UI 和单实例初始化之前运行，不处理文档或更改用户配置。
pub(crate) fn finish_restart() -> bool {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments
        .first()
        .is_none_or(|arg| arg != "--zhiji-update-restart-parent")
    {
        return false;
    }
    let Some(parent) = arguments
        .get(1)
        .and_then(|arg| arg.to_str())
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|id| *id > 1 && *id != std::process::id() && *id <= i32::MAX as u32)
    else {
        return true;
    };
    if !wait_for_parent(parent) {
        return true;
    }
    #[cfg(not(target_os = "linux"))]
    let executable = std::env::current_exe().ok();
    #[cfg(target_os = "linux")]
    let executable = std::env::var_os("APPIMAGE").map(PathBuf::from);
    if let Some(executable) = executable {
        let mut command = super::update_restart::app_command(&executable);
        #[cfg(target_os = "linux")]
        command
            .env_remove("APPDIR")
            .env_remove("APPIMAGE")
            .env_remove("ARGV0");
        if let Err(error) = command.spawn() {
            eprintln!("更新后重启失败：{error}");
        }
    }
    true
}

#[cfg(unix)]
fn wait_for_parent(parent: u32) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while std::time::Instant::now() < deadline {
        // SAFETY: 信号零只检查旧进程是否仍存在。
        if unsafe { libc::kill(parent as i32, 0) } != 0 {
            return io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

#[cfg(windows)]
fn wait_for_parent(parent: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    // SAFETY: 只请求等待权限，句柄在同步等待后关闭；无对应进程表示父进程已退出。
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, parent);
        if handle.is_null() {
            return GetLastError() == ERROR_INVALID_PARAMETER;
        }
        let done = WaitForSingleObject(handle, 120_000) == WAIT_OBJECT_0;
        CloseHandle(handle);
        done
    }
}

#[cfg(test)]
#[path = "../../tests/unit/platform/update_install.rs"]
mod tests;
