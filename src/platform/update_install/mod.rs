//! 更新包格式适配和安装失败保护；三端共享上层的检查、验签与退出流程。

#[cfg(target_os = "macos")]
mod authorized;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::{install, managed_by_deb};
#[cfg(target_os = "macos")]
use macos::MacBundle;
#[cfg(target_os = "macos")]
pub(crate) use macos::{StagedMac, install_staged_mac, stage_mac_archive, verify_mac_signer};
#[cfg(all(target_os = "macos", test))]
use macos::{mac_destination, validate_mac_archive};
#[cfg(all(target_os = "macos", test))]
use unix::copy_tree;
#[cfg(unix)]
use unix::wait_for_parent;
#[cfg(all(unix, test))]
use unix::{exchange, with_recovery};
#[cfg(target_os = "windows")]
pub(crate) use windows::install;
#[cfg(target_os = "windows")]
use windows::wait_for_parent;

use super::update_restart::InstallMode;
use crate::updates::UpdateError;
use cargo_packager_updater::UpdateFormat;
#[cfg(all(unix, test))]
use std::fs;
#[cfg(all(unix, test))]
use std::io;
use std::{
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

#[cfg(unix)]
fn relaunch_if_needed(target: &Path, mode: InstallMode) -> std::io::Result<()> {
    if mode.relaunch() {
        restart_command(target, mode).spawn().map(drop)
    } else {
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
fn use_external_image(path: &Path, mode: InstallMode) -> Result<Installed, UpdateError> {
    #[cfg(unix)]
    relaunch_if_needed(path, mode).map_err(|_| UpdateError::Install)?;
    #[cfg(not(unix))]
    if mode.relaunch() {
        restart_command(path, mode)
            .spawn()
            .map_err(|_| UpdateError::Install)?;
    }
    Ok(Installed::External)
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

/// 从当前进程确定安装位置，不接受下载元数据中的目标路径。
pub(crate) fn destination() -> Result<PathBuf, ManualReason> {
    let executable = std::env::current_exe().map_err(|_| ManualReason::UnrecognizedInstall)?;
    #[cfg(target_os = "macos")]
    {
        macos::mac_destination(&executable)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = executable;
        linux::destination()
    }
    #[cfg(target_os = "windows")]
    {
        windows::destination(&executable)
    }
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

#[cfg(test)]
#[path = "../../../tests/unit/platform/update_install.rs"]
mod tests;
