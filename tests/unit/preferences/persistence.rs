use super::*;
use std::{sync::mpsc, time::Duration};

/// 只等待测试已创建的任务，超时说明队列没有正常推进。
fn settle(writer: &mut PreferenceWriter) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while writer.is_busy() {
        writer.poll();
        assert!(std::time::Instant::now() < deadline, "设置保存未完成");
        std::thread::yield_now();
    }
}

/// 构造只改变界面缩放档位的设置快照。
fn preferences_with_scale(scale: super::super::settings::UiScale) -> Preferences {
    Preferences {
        values: super::super::settings::PreferenceValues {
            workspace: super::super::settings::WorkspacePreferences {
                ui_scale: scale,
                ..super::super::settings::WorkspacePreferences::default()
            },
            ..super::super::settings::PreferenceValues::default()
        },
        ..Preferences::default()
    }
}

/// 列出恢复流程保存在设置目录中的原始文件副本。
fn recovery_backups(directory: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("settings-recovery-")
        })
        .collect()
}

#[test]
/// 阻塞旧写入期间只保留最新快照，旧结果不能提前宣告队列已完成。
fn coalesces_changes_and_serializes_file_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let initial = Preferences::default();
    let old_path = path.clone();
    let (release, wait) = mpsc::channel();
    let (started, start) = mpsc::channel();
    let mut writer = PreferenceWriter {
        revision: 1,
        pending: Some(PendingWrite {
            values: None,
            revision: 1,
            backup_required: false,
            receiver: spawn_detached(
                "blocked-preferences",
                None,
                move || {
                    started.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                    super::super::settings::write(&old_path, &initial).map_err(|error| {
                        WriteFailure {
                            kind: error.kind(),
                            backup_completed: false,
                        }
                    })
                },
                |_| WriteFailure::WORKER,
            )
            .unwrap(),
        }),
        ..PreferenceWriter::default()
    };
    start.recv_timeout(Duration::from_secs(5)).unwrap();
    for scale in [
        super::super::settings::UiScale::Medium,
        super::super::settings::UiScale::Large,
    ] {
        writer.request(
            path.clone(),
            Preferences {
                values: super::super::settings::PreferenceValues {
                    workspace: super::super::settings::WorkspacePreferences {
                        ui_scale: scale,
                        ..super::super::settings::WorkspacePreferences::default()
                    },
                    ..super::super::settings::PreferenceValues::default()
                },
                ..Preferences::default()
            },
            None,
        );
        assert!(!writer.poll());
        assert!(!path.exists());
    }
    release.send(()).unwrap();
    settle(&mut writer);
    assert_eq!(
        super::super::settings::read(&path)
            .unwrap()
            .values
            .workspace
            .ui_scale,
        super::super::settings::UiScale::Large
    );
    assert_eq!(writer.failure(), None);
}

#[test]
/// 同一路径故障修复后必须再次提交才重试，重复轮询不产生写入风暴。
fn failure_is_stable_until_an_explicit_retry() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    std::fs::create_dir(&path).unwrap();
    let mut writer = PreferenceWriter::default();
    writer.request(path.clone(), Preferences::default(), None);
    settle(&mut writer);
    assert!(writer.failure().is_some());
    std::fs::remove_dir(&path).unwrap();
    for _ in 0..100 {
        assert!(!writer.poll());
    }
    assert!(!path.exists());
    writer.request(path.clone(), Preferences::default(), None);
    settle(&mut writer);
    assert_eq!(writer.failure(), None);
    assert_eq!(
        super::super::settings::read(&path),
        Ok(Preferences::default())
    );
}

#[test]
/// 旧任务异常不丢弃排队的新快照。
fn queued_snapshot_survives_a_worker_panic() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let (release, wait) = mpsc::channel();
    let mut writer = PreferenceWriter {
        pending: Some(PendingWrite {
            values: None,
            revision: 0,
            backup_required: false,
            receiver: spawn_detached(
                "panic-preferences",
                None,
                move || {
                    wait.recv_timeout(Duration::from_secs(5)).unwrap();
                    panic!("synthetic worker failure");
                },
                |_| WriteFailure::WORKER,
            )
            .unwrap(),
        }),
        ..PreferenceWriter::default()
    };
    writer.request(path.clone(), Preferences::default(), None);
    release.send(()).unwrap();
    settle(&mut writer);
    assert_eq!(writer.failure(), None);
    assert!(super::super::settings::read(&path).is_ok());
}

#[test]
/// 空闲窗口仅在收到完成唤醒时轮询，串行保存仍完成已接受的最新设置。
fn queued_save_finishes_with_one_wake_per_write() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let (woke, wakeups) = mpsc::channel();
    let wake: rune::Waker = std::sync::Arc::new(move || {
        let _ = woke.send(());
    });
    let mut writer = PreferenceWriter::default();
    let release = writer.hold_next_write_for_test();
    writer.request(path.clone(), Preferences::default(), Some(wake.clone()));
    let latest = preferences_with_scale(super::super::settings::UiScale::Large);
    writer.request(path.clone(), latest.clone(), Some(wake));
    assert!(!writer.poll());
    release.send(()).unwrap();
    for _ in 0..2 {
        wakeups.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(writer.poll());
    }
    assert!(!writer.is_busy());
    assert_eq!(super::super::settings::read(&path), Ok(latest));
}

#[test]
/// 恢复排队期间的新修改合并到最新快照，原始文件只备份一次。
fn recovery_backs_up_once_when_changes_continue_queueing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let original = b"{damaged settings";
    std::fs::write(&path, original).unwrap();
    let mut writer = PreferenceWriter::default();
    let release = writer.hold_write_for_test();
    writer.recover(
        path.clone(),
        preferences_with_scale(super::super::settings::UiScale::Medium),
        None,
    );
    writer.request(
        path.clone(),
        preferences_with_scale(super::super::settings::UiScale::Large),
        None,
    );

    release.send(()).unwrap();
    settle(&mut writer);

    assert_eq!(
        super::super::settings::read(&path)
            .unwrap()
            .values
            .workspace
            .ui_scale,
        super::super::settings::UiScale::Large
    );
    let backups = recovery_backups(directory.path());
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(&backups[0]).unwrap(), original);
    assert_eq!(writer.failure(), None);
}

#[test]
/// 备份失败不会替换原文件；用户重试仍先完成那一次备份。
fn retry_after_backup_failure_repeats_the_protected_recovery() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let original = b"{damaged settings";
    std::fs::write(&path, original).unwrap();
    let mut writer = PreferenceWriter {
        recovery: RecoveryState::BackupPending,
        pending: Some(PendingWrite {
            values: None,
            revision: 0,
            backup_required: true,
            receiver: spawn_detached(
                "backup-failure",
                None,
                || {
                    Err(WriteFailure {
                        kind: std::io::ErrorKind::PermissionDenied,
                        backup_completed: false,
                    })
                },
                |_| WriteFailure::WORKER,
            )
            .unwrap(),
        }),
        ..PreferenceWriter::default()
    };
    settle(&mut writer);

    assert_eq!(writer.failure(), Some(std::io::ErrorKind::PermissionDenied));
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert!(recovery_backups(directory.path()).is_empty());

    writer.recover(
        path.clone(),
        preferences_with_scale(super::super::settings::UiScale::Large),
        None,
    );
    settle(&mut writer);

    let backups = recovery_backups(directory.path());
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(&backups[0]).unwrap(), original);
    assert_eq!(
        super::super::settings::read(&path)
            .unwrap()
            .values
            .workspace
            .ui_scale,
        super::super::settings::UiScale::Large
    );
    assert_eq!(writer.failure(), None);
}

#[test]
/// 备份已完成后替换失败，重试只写最新设置，不再复制已恢复的文件。
fn retry_after_replacement_failure_reuses_the_existing_backup() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let original = b"{damaged settings";
    std::fs::write(&path, original).unwrap();
    super::super::settings::backup_original(&path).unwrap();
    let mut writer = PreferenceWriter {
        recovery: RecoveryState::BackupPending,
        pending: Some(PendingWrite {
            values: None,
            revision: 0,
            backup_required: true,
            receiver: spawn_detached(
                "replacement-failure",
                None,
                || {
                    Err(WriteFailure {
                        kind: std::io::ErrorKind::Other,
                        backup_completed: true,
                    })
                },
                |_| WriteFailure::WORKER,
            )
            .unwrap(),
        }),
        ..PreferenceWriter::default()
    };
    settle(&mut writer);

    assert_eq!(writer.failure(), Some(std::io::ErrorKind::Other));
    assert_eq!(writer.recovery, RecoveryState::BackupComplete);
    writer.recover(
        path.clone(),
        preferences_with_scale(super::super::settings::UiScale::Large),
        None,
    );
    settle(&mut writer);

    assert_eq!(writer.failure(), None);
    let backups = recovery_backups(directory.path());
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(&backups[0]).unwrap(), original);
    assert_eq!(
        super::super::settings::read(&path)
            .unwrap()
            .values
            .workspace
            .ui_scale,
        super::super::settings::UiScale::Large
    );
}

#[test]
/// 外部重新读取成功后结束恢复阶段，之后普通保存不会产生备份。
fn completing_recovery_makes_following_saves_regular() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let mut writer = PreferenceWriter {
        recovery: RecoveryState::BackupPending,
        ..PreferenceWriter::default()
    };
    writer.complete_recovery();
    writer.request(
        path.clone(),
        preferences_with_scale(super::super::settings::UiScale::Large),
        None,
    );
    settle(&mut writer);

    assert!(recovery_backups(directory.path()).is_empty());
    assert!(super::super::settings::read(&path).is_ok());
}
