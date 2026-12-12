//! macOS 用户批准的系统级替换。只有系统工具进入授权上下文，应用启动始终在原用户进程执行。
use super::{InstallMode, MacBundle, StagedMac, UpdateError, restart_command};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

pub(super) const TRANSACTION: &str = include_str!("authorized.sh");
const AUTHORIZE: &str = r#"on run argv
    set cmd to "/usr/bin/env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/sh -c"
    repeat with a in argv
        set cmd to cmd & " " & quoted form of (contents of a)
    end repeat
    try
        do shell script cmd with administrator privileges with prompt "知几需要替换「应用程序」中的旧版本。"
    on error msg number n
        if n is -128 then return "cancelled"
        error msg number n
    end try
    return "installed"
end run"#;

pub(super) fn digest(bytes: &[u8]) -> Result<[u8; 32], UpdateError> {
    unsafe extern "C" {
        fn CC_SHA256(data: *const libc::c_void, len: u32, md: *mut u8) -> *mut u8;
    }
    let len = bytes
        .len()
        .try_into()
        .map_err(|_| UpdateError::InvalidRelease)?;
    let mut out = [0; 32];
    // SAFETY: 只借用已限长的输入及完整的 32 字节输出缓冲区。
    unsafe {
        CC_SHA256(bytes.as_ptr().cast(), len, out.as_mut_ptr());
    }
    Ok(out)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn install(
    staged: &StagedMac,
    target: &Path,
    original: &MacBundle,
) -> Result<(), UpdateError> {
    // 不把网络元数据、别名或可控父目录转为特权写入位置。
    if target != Path::new("/Applications/知几.app")
        || fs::canonicalize(target).ok().as_deref() != Some(target)
        || original.identifier != "com.matharts.zhiji"
    {
        return Err(UpdateError::InstallBeforeReplace);
    }
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| UpdateError::InstallBeforeReplace)?;
    let token = hex(&random);
    let signals = tempfile::tempdir().map_err(|_| UpdateError::InstallBeforeReplace)?;
    let parent = target.parent().ok_or(UpdateError::InstallBeforeReplace)?;
    let tx = Path::new("/private/var/tmp").join(format!(".zhiji-update-{token}"));
    let mut child = Command::new("/usr/bin/osascript")
        .args(["-e", AUTHORIZE, "--", TRANSACTION, "zhiji-install"])
        .arg(parent)
        .arg(staged.path().join("release.tar.gz"))
        .arg(hex(&staged.digest))
        .arg(&staged.version)
        .arg(original.identity())
        .arg(token)
        .arg(signals.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| UpdateError::InstallBeforeReplace)?;
    let protected_transaction = || {
        use std::os::unix::fs::MetadataExt;
        fs::symlink_metadata(&tx).is_ok_and(|m| m.is_dir() && m.uid() == 0 && m.mode() & 0o022 == 0)
    };
    let mut launched = None;
    loop {
        if let Some(status) = child.try_wait().map_err(|_| UpdateError::Install)? {
            let output = child.wait_with_output().map_err(|_| UpdateError::Install)?;
            if status.success() && launched.is_none() && output.stdout == b"cancelled\n" {
                return Err(UpdateError::Cancelled);
            }
            if status.success() && launched == Some(true) {
                return Ok(());
            }
            if protected_transaction() {
                return Err(UpdateError::InstallRecoveryFailed(
                    tx.join("private/知几.app"),
                ));
            }
            return Err(if launched.is_some() {
                UpdateError::InstallRolledBack
            } else {
                UpdateError::InstallBeforeReplace
            });
        }
        if launched.is_none()
            && protected_transaction()
            && let Ok(expected) = fs::read_to_string(tx.join("swapped"))
        {
            let target_matches = MacBundle::read(target).is_ok_and(|disk| {
                disk.identifier == original.identifier
                    && disk.version.to_string() == staged.version
                    && expected.trim() == disk.identity()
            });
            let success =
                target_matches && restart_command(target, InstallMode::User).spawn().is_ok();
            launched = Some(success);
            // 若确认写入失败，获授权的事务会在超时后自行回滚。
            let _ = fs::write(
                signals
                    .path()
                    .join(if success { "started" } else { "failed" }),
                [],
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
