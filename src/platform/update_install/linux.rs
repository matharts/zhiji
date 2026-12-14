//! Linux AppImage 定位、deb 包识别与隔离交换安装。

use super::{
    InstallMode, Installed, ManualReason, image_replaced, remember_image, restart_command,
    supports,
    unix::{copy_tree, exchange, replaceable_parent, with_recovery_checked},
    use_external_image,
};
use crate::updates::UpdateError;
use cargo_packager_updater::Update;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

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

pub(super) fn destination() -> Result<PathBuf, ManualReason> {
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

/// 只在用户批准重启且下载包已经通过签名校验后调用。
pub(crate) fn install(
    update: Update,
    bytes: Vec<u8>,
    mode: InstallMode,
) -> Result<Installed, UpdateError> {
    if !supports(update.format) || bytes.get(8..11) != Some(b"AI\x02") {
        return Err(UpdateError::InvalidRelease);
    }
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
