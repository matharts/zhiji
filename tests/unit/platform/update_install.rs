use super::*;

#[test]
/// 当前平台只接受对应安装格式，不能把另一个系统的包交给安装器。
fn only_the_platform_package_format_is_supported() {
    for (system, format) in [
        ("macos", UpdateFormat::App),
        ("windows", UpdateFormat::Nsis),
        ("linux", UpdateFormat::AppImage),
    ] {
        assert_eq!(supports(format), system == std::env::consts::OS);
    }
    assert!(!supports(UpdateFormat::Wix));
}

#[cfg(unix)]
/// 安装目录的标记能识别用副本替换原目录的意外行为。
fn test_bundle(root: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let app = root.join("test.app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("resource"), b"original bundle").unwrap();
    fs::set_permissions(&app, fs::Permissions::from_mode(0o750)).unwrap();
    #[cfg(target_os = "macos")]
    assert!(
        Command::new("/usr/bin/xattr")
            .args([
                "-w",
                "com.matharts.zhiji.recovery-test",
                "original attribute"
            ])
            .arg(&app)
            .status()
            .unwrap()
            .success()
    );
    app
}

#[cfg(unix)]
/// 除内容和权限外，确认恢复的目录仍是原来的对象。
fn assert_original_bundle(app: &Path, inode: u64) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let metadata = fs::metadata(app).unwrap();
    assert_eq!(fs::read(app.join("resource")).unwrap(), b"original bundle");
    assert_eq!(metadata.ino(), inode);
    assert_eq!(metadata.permissions().mode() & 0o777, 0o750);
    #[cfg(target_os = "macos")]
    {
        let attribute = Command::new("/usr/bin/xattr")
            .args(["-p", "com.matharts.zhiji.recovery-test"])
            .arg(app)
            .output()
            .unwrap();
        assert!(attribute.status.success());
        assert_eq!(attribute.stdout, b"original attribute\n");
    }
}

#[cfg(unix)]
/// 暂存副本写入失败时原应用及其元数据保持完整。
#[test]
fn staging_failure_does_not_replace_the_installed_bundle() {
    use std::os::unix::fs::MetadataExt;
    let directory = tempfile::tempdir().unwrap();
    let app = test_bundle(directory.path());
    let inode = fs::metadata(&app).unwrap().ino();
    let mut staging = None;
    let result = with_recovery(
        &app,
        |replacement| {
            fs::create_dir(replacement)?;
            staging = Some(replacement.to_owned());
            Err(io::Error::other("controlled staging failure"))
        },
        |_| panic!("staging failure must not restart"),
        |_, _| panic!("staging failure must not exchange or roll back"),
    );
    assert_eq!(result, Err(UpdateError::InstallBeforeReplace));
    assert_original_bundle(&app, inode);
    assert!(!staging.unwrap().exists());
}

#[cfg(unix)]
/// 首次原子交换失败时只尝试一次，不另外交换旧版本。
#[test]
fn initial_exchange_failure_skips_restart_and_rollback() {
    use std::{cell::Cell, os::unix::fs::MetadataExt};
    let directory = tempfile::tempdir().unwrap();
    let app = directory.path().join("zhiji.AppImage");
    fs::write(&app, b"original image").unwrap();
    let inode = fs::metadata(&app).unwrap().ino();
    let exchanges = Cell::new(0);
    let result = with_recovery(
        &app,
        |replacement| fs::write(replacement, b"new image"),
        |_| panic!("exchange failure must not restart"),
        |_, _| {
            exchanges.set(exchanges.get() + 1);
            Err(io::ErrorKind::PermissionDenied.into())
        },
    );
    assert_eq!(result, Err(UpdateError::InstallBeforeReplace));
    assert_eq!(exchanges.get(), 1);
    assert_eq!(fs::read(&app).unwrap(), b"original image");
    assert_eq!(fs::metadata(&app).unwrap().ino(), inode);
}

#[cfg(unix)]
/// 已交换但未成功启动时，换回原应用并清除失败的新副本。
#[test]
fn failed_restart_restores_the_original_bundle_and_its_metadata() {
    use std::os::unix::fs::MetadataExt;
    let directory = tempfile::tempdir().unwrap();
    let app = test_bundle(directory.path());
    let inode = fs::metadata(&app).unwrap().ino();
    let mut staging = None;
    let mut launched_resource = None;
    let result = with_recovery(
        &app,
        |replacement| {
            staging = Some(replacement.to_owned());
            fs::create_dir(replacement)?;
            fs::write(replacement.join("resource"), b"new bundle")
        },
        |target| {
            launched_resource = Some(fs::read(target.join("resource"))?);
            Err(io::ErrorKind::PermissionDenied.into())
        },
        exchange,
    );
    assert_eq!(result, Err(UpdateError::InstallRolledBack));
    assert_eq!(launched_resource.as_deref(), Some(b"new bundle".as_slice()));
    assert_original_bundle(&app, inode);
    assert!(!staging.unwrap().exists());
}

#[cfg(unix)]
/// 回滚失败时保留原文件，界面获得可定位的备份而非恢复成功。
#[test]
fn failed_rollback_reports_and_retains_the_original_image() {
    use std::{cell::Cell, os::unix::fs::MetadataExt};
    let directory = tempfile::tempdir().unwrap();
    let app = directory.path().join("知几 test.AppImage");
    fs::write(&app, b"original image").unwrap();
    let inode = fs::metadata(&app).unwrap().ino();
    let exchanged = Cell::new(false);
    let result = with_recovery(
        &app,
        |replacement| fs::write(replacement, b"new image"),
        |_| Err(io::Error::other("controlled restart failure")),
        |replacement, target| {
            if exchanged.replace(true) {
                Err(io::ErrorKind::PermissionDenied.into())
            } else {
                exchange(replacement, target)
            }
        },
    );
    let Err(UpdateError::InstallRecoveryFailed(backup)) = result else {
        panic!("expected retained backup, got {result:?}");
    };
    assert_eq!(backup.file_name(), app.file_name());
    assert_eq!(backup.parent().unwrap().parent(), app.parent());
    assert_eq!(fs::read(&backup).unwrap(), b"original image");
    assert_eq!(fs::metadata(&backup).unwrap().ino(), inode);
    assert_eq!(fs::read(&app).unwrap(), b"new image");
}

#[cfg(unix)]
/// 外部安装器已经换上另一份应用时，留下它和本次安装的原始备份。
#[test]
fn rollback_keeps_an_external_replacement_in_place() {
    use std::os::unix::fs::MetadataExt;
    let directory = tempfile::tempdir().unwrap();
    let app = directory.path().join("zhiji.AppImage");
    fs::write(&app, b"original image").unwrap();
    let original_inode = fs::metadata(&app).unwrap().ino();
    let moved_update = directory.path().join("moved update");
    let result = with_recovery(
        &app,
        |replacement| fs::write(replacement, b"our update"),
        |target| {
            fs::rename(target, &moved_update)?;
            fs::write(target, b"external update")?;
            Err(io::Error::other("controlled restart failure"))
        },
        exchange,
    );
    let Err(UpdateError::InstallRecoveryFailed(backup)) = result else {
        panic!("expected retained backup, got {result:?}");
    };
    assert_eq!(fs::read(&app).unwrap(), b"external update");
    assert_eq!(fs::read(moved_update).unwrap(), b"our update");
    assert_eq!(fs::read(&backup).unwrap(), b"original image");
    assert_eq!(fs::metadata(backup).unwrap().ino(), original_inode);
}

#[cfg(unix)]
/// 目标消失时能恢复到空位置。其他写入者抢先创建新文件时保留双方。
#[test]
fn rollback_to_a_missing_destination_cannot_overwrite_another_writer() {
    use std::cell::Cell;
    for competing_write in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let app = directory.path().join("zhiji.AppImage");
        fs::write(&app, b"original image").unwrap();
        let exchanged = Cell::new(false);
        let result = with_recovery(
            &app,
            |replacement| fs::write(replacement, b"update image"),
            |target| {
                if !competing_write {
                    fs::remove_file(target)?;
                }
                Err(io::Error::other("controlled restart failure"))
            },
            |replacement, target| {
                if exchanged.replace(true) && competing_write {
                    fs::remove_file(target).unwrap();
                    let result = exchange(replacement, target);
                    assert_eq!(result.as_ref().unwrap_err().kind(), io::ErrorKind::NotFound);
                    fs::write(target, b"competing image").unwrap();
                    result
                } else {
                    exchange(replacement, target)
                }
            },
        );
        if competing_write {
            let Err(UpdateError::InstallRecoveryFailed(backup)) = result else {
                panic!("expected retained backup, got {result:?}");
            };
            assert_eq!(fs::read(backup).unwrap(), b"original image");
            assert_eq!(fs::read(&app).unwrap(), b"competing image");
        } else {
            assert_eq!(result, Err(UpdateError::InstallRolledBack));
            assert_eq!(fs::read(&app).unwrap(), b"original image");
        }
    }
}

#[cfg(unix)]
/// 完成交换和启动后保留新内容，移除暂存位置上的旧版本。
#[test]
fn successful_installation_preserves_the_new_version() {
    let directory = tempfile::tempdir().unwrap();
    let app = directory.path().join("zhiji.AppImage");
    fs::write(&app, b"old").unwrap();
    let mut staging = None;
    with_recovery(
        &app,
        |replacement| {
            staging = Some(replacement.to_owned());
            fs::write(replacement, b"new")
        },
        |_| Ok(()),
        exchange,
    )
    .unwrap();
    assert_eq!(fs::read(&app).unwrap(), b"new");
    assert!(!staging.unwrap().exists());
}

#[cfg(target_os = "macos")]
#[test]
/// 在隔离目录执行真实解包、原子替换与重启命令；合成程序只记录启动参数，不打开窗口。
fn valid_mac_archive_replaces_and_restarts_an_isolated_bundle() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let installed = directory.path().join("知几 ' installed.app");
    fs::create_dir_all(installed.join("Contents")).unwrap();
    fs::write(installed.join("Contents/obsolete"), b"old resource").unwrap();
    let info = br#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>test.zhiji</string><key>CFBundleShortVersionString</key><string>2.0.0</string></dict></plist>"#;
    fs::write(
        installed.join("Contents/Info.plist"),
        std::str::from_utf8(info).unwrap().replace("2.0.0", "1.0.0"),
    )
    .unwrap();
    let source = directory.path().join("source.app");
    fs::create_dir_all(source.join("Contents/MacOS")).unwrap();
    fs::write(source.join("Contents/Info.plist"), info).unwrap();
    let executable = source.join("Contents/MacOS/zhiji");
    fs::write(
        &executable,
        b"#!/bin/sh\n[ \"$1\" = '--zhiji-update-restart-parent' ] || exit 1\nprintf '%s' \"$2\" > \"$(dirname \"$0\")/../../../restarted\"\n",
    )
    .unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::default(),
    ));
    archive.append_dir_all("知几.app", source).unwrap();
    let bytes = archive.into_inner().unwrap().finish().unwrap();
    let update = Update {
        config: cargo_packager_updater::Config::default(),
        current_version: "1.0.0".into(),
        version: "2.0.0".into(),
        body: None,
        date: None,
        target: cargo_packager_updater::target().unwrap(),
        extract_path: installed.clone(),
        download_url: "https://github.com/matharts/zhiji/releases/download/v2.0.0/test.tar.gz"
            .parse()
            .unwrap(),
        signature: String::new(),
        timeout: None,
        headers: Default::default(),
        format: UpdateFormat::App,
    };
    install(update, bytes).unwrap();
    assert!(!installed.join("Contents/obsolete").exists());
    assert_eq!(
        fs::read(installed.join("Contents/Info.plist")).unwrap(),
        info
    );
    let marker = directory.path().join("restarted");
    let expected = std::process::id().to_string();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while fs::read_to_string(&marker).ok().as_deref() != Some(expected.as_str()) {
        assert!(std::time::Instant::now() < deadline, "更新后的程序未启动");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(target_os = "macos")]
#[test]
/// 非 tar、缺少应用身份或错误结构在写入安装目录之前就被拒绝。
fn malformed_mac_archive_cannot_modify_the_installed_app() {
    let directory = tempfile::tempdir().unwrap();
    let app = directory.path().join("知几.app");
    fs::create_dir_all(app.join("Contents")).unwrap();
    fs::write(app.join("Contents/Info.plist"), br#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>test.zhiji</string></dict></plist>"#).unwrap();
    let before = fs::read(app.join("Contents/Info.plist")).unwrap();
    assert_eq!(
        validate_mac_archive(b"not an update", "2.0.0", &app),
        Err(UpdateError::InvalidRelease)
    );
    assert_eq!(fs::read(app.join("Contents/Info.plist")).unwrap(), before);
}

#[cfg(unix)]
/// 暂存和启动异常遵循已完成的交换阶段，原文件始终保留。
#[test]
fn panic_recovery_respects_the_exchange_stage() {
    use std::os::unix::fs::MetadataExt;
    for panic_during_staging in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let app = directory.path().join("知几 ' test.AppImage");
        fs::write(&app, b"old").unwrap();
        let inode = fs::metadata(&app).unwrap().ino();
        let result = with_recovery(
            &app,
            |replacement| {
                fs::write(replacement, b"new")?;
                assert!(!panic_during_staging, "controlled installer panic");
                Ok(())
            },
            |_| panic!("controlled restart panic"),
            exchange,
        );
        let failure = if panic_during_staging {
            UpdateError::InstallBeforeReplace
        } else {
            UpdateError::InstallRolledBack
        };
        assert_eq!(result, Err(failure));
        assert_eq!(fs::read(&app).unwrap(), b"old");
        assert_eq!(fs::metadata(&app).unwrap().ino(), inode);
    }
}
