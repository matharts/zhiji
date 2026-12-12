//! Windows NSIS 安装目录校验、静默安装启动与旧进程等待。

use super::{
    InstallMode, Installed, ManualReason, image_replaced, remember_image, supports,
    use_external_image,
};
use crate::updates::UpdateError;
use cargo_packager_updater::Update;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn destination(executable: &Path) -> Result<PathBuf, ManualReason> {
    let directory = executable
        .parent()
        .ok_or(ManualReason::UnrecognizedInstall)?;
    if fs::read_to_string(directory.join("updater/public-key.txt"))
        .ok()
        .as_deref()
        .map(str::trim)
        != Some(include_str!("../../../packaging/updates/public-key.txt").trim())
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
    remember_image(executable).map_err(|_| ManualReason::UnrecognizedInstall)?;
    Ok(directory.to_path_buf())
}

/// 只在用户批准重启且下载包已经通过签名校验后调用。
pub(crate) fn install(
    update: Update,
    bytes: Vec<u8>,
    mode: InstallMode,
) -> Result<Installed, UpdateError> {
    if !supports(update.format) {
        return Err(UpdateError::InvalidRelease);
    }
    let path = std::env::current_exe().map_err(|_| UpdateError::Install)?;
    if image_replaced(&path)? {
        return use_external_image(&path, mode);
    }
    install_nsis(&update.extract_path, &bytes, mode).map(|()| Installed::Staged)
}

/// 直接启动已验签的 NSIS，不经过 PowerShell；安装器沿用既有注册及重启流程。
fn install_nsis(directory: &Path, bytes: &[u8], mode: InstallMode) -> Result<(), UpdateError> {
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

pub(super) fn wait_for_parent(parent: u32) -> bool {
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
