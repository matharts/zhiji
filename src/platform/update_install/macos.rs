//! macOS 应用包定位、归档校验、代码签名核验与暂存替换。

use super::{
    InstallMode, Installed, ManualReason, authorized,
    restart_command,
    unix::{copy_tree, exchange, replaceable_parent, with_recovery_checked},
};
use crate::updates::UpdateError;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn mac_destination(executable: &Path) -> Result<PathBuf, ManualReason> {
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

pub(crate) struct StagedMac {
    directory: tempfile::TempDir,
    pub(super) digest: [u8; 32],
    target: Option<MacBundle>,
    pub(super) version: String,
}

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

#[derive(PartialEq, Eq)]
pub(super) struct MacBundle {
    pub(super) identifier: String,
    pub(super) version: semver::Version,
    directory: (u64, u64),
    exe: (u64, u64),
}

impl MacBundle {
    pub(super) fn identity(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.directory.0, self.directory.1, self.exe.0, self.exe.1
        )
    }

    pub(super) fn read(path: &Path) -> Result<Self, UpdateError> {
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
