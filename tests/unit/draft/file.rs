use super::*;

#[test]
/// 验证缓冲恰好达到上限可写，额外字节被拒绝。
fn bounded_buffer_accepts_its_limit_and_rejects_extra_bytes() {
    let mut output = BoundedBuffer {
        bytes: Vec::new(),
        limit: 5,
        exceeded: false,
    };
    output.write_all(b"abc").unwrap();
    output.write_all(b"de").unwrap();
    assert_eq!(output.bytes, b"abcde");
    assert!(!output.exceeded);
    assert!(output.write_all(b"f").is_err());
    assert!(output.exceeded);
    assert_eq!(output.bytes, b"abcde");
}

#[test]
/// 普通保存完成暂存后，第二个写入者的版本和本次草稿均需保留。
fn current_save_detects_an_external_write_after_staging() {
    use crate::workspace::Workspace;
    use std::sync::mpsc;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("current.ziwei");
    let original = b"original revision";
    let external = b"external revision";
    std::fs::write(&path, original).unwrap();
    let draft = Draft::from_snapshot(Workspace::with_input(Default::default()).draft_snapshot());
    let frozen = serde_json::to_vec_pretty(&draft).unwrap();
    let expected = blake3::hash(original);

    let result = std::thread::scope(|scope| {
        let (staged, notify_staged) = mpsc::channel();
        let (resume, notify_resume) = mpsc::channel();
        let worker_path = path.clone();
        let worker = scope.spawn(move || {
            let draft = stage_draft(draft, worker_path, None, false).unwrap();
            staged.send(()).unwrap();
            notify_resume.recv().unwrap();
            draft.submit(Some(expected)).unwrap()
        });
        notify_staged.recv().unwrap();
        std::fs::write(&path, external).unwrap();
        resume.send(()).unwrap();
        worker.join().unwrap()
    });

    let SaveResult::Conflict(overwrite) = result else {
        panic!("expected a conflict");
    };
    assert!(overwrite.external);
    assert_eq!(std::fs::read(path).unwrap(), external);
    assert_eq!(std::fs::read(overwrite.draft.file.path()).unwrap(), frozen);
}

#[test]
/// 目标内容超出核对上限时保留原文件，并提示另存为。
fn an_unverified_save_target_is_preserved() {
    use crate::workspace::Workspace;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("large.ziwei");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(MAX_BYTES + 1)
        .unwrap();
    let draft = Draft::from_snapshot(Workspace::with_input(Default::default()).draft_snapshot());

    assert!(matches!(
        save_checked(draft, path.clone(), None),
        Err(DraftError::UnverifiedSaveTarget)
    ));
    assert_eq!(std::fs::metadata(path).unwrap().len(), MAX_BYTES + 1);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}
