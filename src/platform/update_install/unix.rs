//! Unix 平台共享的原子替换、目录复制、写权限探测与旧进程退出等待。

use super::Installed;
use crate::updates::UpdateError;
use std::{fs, io, path::Path};

pub(super) fn replaceable_parent(path: &Path) -> bool {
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

#[cfg(test)]
/// 交换成功后保留原应用本身。重启失败时换回原件，恢复失败时保留其路径。
pub(super) fn with_recovery(
    target: &Path,
    prepare: impl FnOnce(&Path) -> io::Result<()>,
    restart: impl FnOnce(&Path) -> io::Result<()>,
    swap_paths: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Result<(), UpdateError> {
    with_recovery_checked(target, prepare, restart, swap_paths, || Ok(false), |_| {}).map(|_| ())
}

pub(super) fn with_recovery_checked(
    target: &Path,
    prepare: impl FnOnce(&Path) -> io::Result<()>,
    restart: impl FnOnce(&Path) -> io::Result<()>,
    swap_paths: impl Fn(&Path, &Path) -> io::Result<()>,
    before_swap: impl Fn() -> Result<bool, UpdateError>,
    report_io: impl Fn(&io::Error),
) -> Result<Installed, UpdateError> {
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
    if before_swap()? {
        return Ok(Installed::External);
    }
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
    if before_swap()? {
        return Ok(Installed::External);
    }
    if let Err(error) = swap_paths(&replacement, target) {
        report_io(&error);
        return Err(UpdateError::InstallBeforeReplace);
    }

    // 交换槽此时就是旧应用。换回原件可保留目录属性和文件身份。
    let restarted = catch_unwind(AssertUnwindSafe(|| restart(target)));
    if matches!(restarted, Ok(Ok(()))) {
        return Ok(Installed::Staged);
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

enum RenameMode {
    Exchange,
    NoReplace,
}

/// 原子交换同一文件系统中的两个路径，安装和回滚共用。
pub(super) fn exchange(replacement: &Path, target: &Path) -> io::Result<()> {
    rename_path(replacement, target, RenameMode::Exchange)
}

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

/// 复制自身安装内容，符号链接只复制链接本身，不遍历其目标。
pub(super) fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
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

pub(super) fn wait_for_parent(parent: u32) -> bool {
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
