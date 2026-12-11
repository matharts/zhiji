//! 独立更新状态机、传输协议及恢复行为回归。

use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Cursor;
use std::sync::mpsc;

/// 独立测试密钥签署任意载荷，不使用或保存正式发布私钥。
fn signed(payload: &[u8]) -> (String, String) {
    let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let signature = minisign::sign(None, &pair.sk, Cursor::new(payload), None, None).unwrap();
    (
        STANDARD.encode(pair.pk.to_box().unwrap().to_string()),
        STANDARD.encode(signature.to_string()),
    )
}

/// 模拟当前平台的正式更新响应，测试资产只使用合成字节。
fn envelope(version: &str, notes: Option<&str>) -> (Vec<u8>, String) {
    let target = cargo_packager_updater::target().unwrap();
    let format = match std::env::consts::OS {
        "macos" => "app",
        "windows" => "nsis",
        _ => "appimage",
    };
    let mut release = serde_json::json!({
        "version": version, "target": target, "format": format,
        "size": 128, "signature": "asset-signature",
        "url": format!("https://github.com/matharts/zhiji/releases/download/v{version}/update.bin")
    });
    if let Some(notes) = notes {
        release["notes"] = serde_json::json!(notes);
    }
    let payload = release.to_string();
    let (key, signature) = signed(payload.as_bytes());
    (
        serde_json::to_vec(&serde_json::json!({ "payload": payload, "signature": signature }))
            .unwrap(),
        key,
    )
}

#[test]
/// 验证完整签名，任何内容、签名或公钥变化都拒绝。
fn signatures_reject_tampering_and_wrong_keys() {
    let (key, signature) = signed(b"verified update");
    assert!(transport::verify(b"verified update", &signature, &key).is_ok());
    assert_eq!(
        transport::verify(b"modified update", &signature, &key),
        Err(UpdateError::Signature)
    );
    let (other, _) = signed(b"verified update");
    assert_eq!(
        transport::verify(b"verified update", &signature, &other),
        Err(UpdateError::Signature)
    );
    assert_eq!(
        transport::verify(b"verified update", "invalid", &key),
        Err(UpdateError::Signature)
    );
}

#[test]
/// 正式签名元数据按版本比较，不能把旧版或构建元信息当成升级。
fn signed_metadata_compares_versions_without_build_precedence() {
    let target = cargo_packager_updater::target().unwrap();
    for (remote, current, available) in [
        ("0.10.0", "0.9.0", true),
        ("1.0.0", "1.0.0", false),
        ("1.0.0", "2.0.0", false),
        ("1.0.0", "1.0.0+build", false),
    ] {
        let (bytes, key) = envelope(remote, None);
        let result = transport::parse(
            &bytes,
            &key,
            &target,
            current,
            std::path::Path::new("/test"),
        );
        assert!(matches!(result, Ok(Outcome::Checked(Some(_)))) == available);
    }
}

#[test]
/// 正常镜像无需请求备用源，过期或失效时从 GitHub 取得同一签名协议的新版。
fn mirror_prefers_a_signed_offer_and_falls_back_when_stale() {
    let make_offer = || {
        let (bytes, key) = envelope("2.0.0", None);
        transport::parse(
            &bytes,
            &key,
            &cargo_packager_updater::target().unwrap(),
            "1.0.0",
            std::path::Path::new("/test"),
        )
    };
    let Ok(Outcome::Checked(Some(offer))) = transport::check_with_fallback(make_offer(), || {
        panic!("verified mirror must not query GitHub")
    }) else {
        panic!("expected a verified mirror offer");
    };
    assert_eq!(
        transport::mirror_asset_url(&offer),
        "https://zhiji.0x219.com/updates/v2.0.0/update.bin"
    );
    for mirror in [
        Ok(Outcome::Unpublished),
        Ok(Outcome::Checked(None)),
        Err(UpdateError::Network),
        Err(UpdateError::Signature),
    ] {
        assert!(matches!(
            transport::check_with_fallback(mirror, make_offer),
            Ok(Outcome::Checked(Some(_)))
        ));
    }
    assert!(matches!(
        transport::check_with_fallback(Ok(Outcome::Checked(None)), || Err(UpdateError::Network)),
        Ok(Outcome::Checked(None))
    ));
    assert!(matches!(
        transport::check_with_fallback(Err(UpdateError::Signature), || Ok(Outcome::Unpublished)),
        Err(UpdateError::Signature)
    ));
    assert!(matches!(
        transport::check_with_fallback(Err(UpdateError::Cancelled), || panic!("check cancelled")),
        Err(UpdateError::Cancelled)
    ));
}

#[test]
/// 元数据签名同时约束版本、架构和下载位置，改写版本也不能通过。
fn metadata_cannot_be_retargeted_or_relabelled() {
    let (bytes, key) = envelope("2.0.0", None);
    let changed = String::from_utf8(bytes.clone())
        .unwrap()
        .replace("2.0.0", "3.0.0");
    let target = cargo_packager_updater::target().unwrap();
    assert!(matches!(
        transport::parse(
            changed.as_bytes(),
            &key,
            &target,
            "1.0.0",
            std::path::Path::new("/test")
        ),
        Err(UpdateError::Signature)
    ));
    assert!(matches!(
        transport::parse(
            &bytes,
            &key,
            "other-architecture",
            "1.0.0",
            std::path::Path::new("/test")
        ),
        Err(UpdateError::InvalidRelease)
    ));
}

#[test]
/// 即使发布者签名正确，跨仓库、协议降级、预发布和超限资产也不能安装。
fn signed_metadata_still_obeys_the_release_boundary() {
    let target = cargo_packager_updater::target().unwrap();
    let (envelope, _) = envelope("2.0.0", None);
    let original: serde_json::Value = serde_json::from_slice(&envelope).unwrap();
    let payload: serde_json::Value =
        serde_json::from_str(original["payload"].as_str().unwrap()).unwrap();
    for (field, value) in [
        (
            "url",
            serde_json::json!(
                "https://example.org/matharts/zhiji/releases/download/v2.0.0/update.bin"
            ),
        ),
        (
            "url",
            serde_json::json!(
                "http://github.com/matharts/zhiji/releases/download/v2.0.0/update.bin"
            ),
        ),
        (
            "url",
            serde_json::json!("https://github.com/other/repo/releases/download/v2.0.0/update.bin"),
        ),
        (
            "url",
            serde_json::json!(
                "https://github.com/matharts/zhiji/releases/download/v2.0.0/update.bin?redirect=evil"
            ),
        ),
        (
            "url",
            serde_json::json!(
                "https://github.com/matharts/zhiji/releases/download/v2.0.0/subdir/update.bin"
            ),
        ),
        ("size", serde_json::json!(0)),
        ("size", serde_json::json!(256 * 1024 * 1024 + 1)),
        ("version", serde_json::json!("2.0.0-rc.1")),
        ("format", serde_json::json!("wix")),
    ] {
        let mut changed = payload.clone();
        changed[field] = value;
        let text = changed.to_string();
        let (key, signature) = signed(text.as_bytes());
        let signed =
            serde_json::to_vec(&serde_json::json!({ "payload": text, "signature": signature }))
                .unwrap();
        assert!(matches!(
            transport::parse(
                &signed,
                &key,
                &target,
                "1.0.0",
                std::path::Path::new("/test")
            ),
            Err(UpdateError::InvalidRelease)
        ));
    }
}

#[test]
/// 下载上限以实际读取字节计算；取消时不继续分配缓冲区。
fn bounded_reader_stops_oversize_and_cancelled_downloads() {
    let cancelled = Cancellation::default();
    assert_eq!(
        transport::read_bounded(Cursor::new(b"123456"), 5, &cancelled, |_, _| {}),
        Err(UpdateError::Download)
    );
    cancelled.cancel();
    assert_eq!(
        transport::read_bounded(Cursor::new(b"123"), 5, &cancelled, |_, _| {}),
        Err(UpdateError::Cancelled)
    );
}

/// 等待单个受控任务完成，不依赖固定休眠时间。
fn settle(updates: &mut Updates) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while updates.pending.is_some() {
        assert!(Instant::now() < deadline);
        updates.poll();
        std::thread::yield_now();
    }
}

#[test]
/// 更新说明在关于页按需展开，重启前始终可以重新查看。
fn signed_release_notes_are_visible_before_restart() {
    use crate::app::AppState;
    use crate::preferences::{Category, settings::UiScale};
    use rune::{Env, Pick, Runtime};
    use zhiji_ui::ColorToken;

    const NOTES: &str = concat!(
        "## 新增\n",
        "- 调整向心标记的位置\n",
        "  在设置的「外观」里选择箭尖旁或线身内。\n",
        "- 命盘配色预设\n",
        "- 按地区浏览地点\n",
        "- 导出时选择图片尺寸\n\n",
        "## 优化\n",
        "- 大限宫职更容易对读\n",
        "  大限宫职会居中显示在对应横栏。\n",
        "- 批注键盘操作\n",
        "- 夜间文字对比度\n",
        "- 应用内帮助导航\n\n",
        "## 修复\n",
        "- 缩放命盘后仍可保存草稿\n",
        "- 长名称遮挡其他文字\n",
        "- 农历输入回退\n",
        "- 部分图片导出失败",
    );
    let (bytes, key) = envelope("2.0.0", Some(NOTES));
    let target = cargo_packager_updater::target().unwrap();
    let mut state = AppState::default();
    state.updates.wake = Some(Arc::new(|| {}));
    state.updates.set_automatic(false);
    state.updates.spawn(None, move |_, _, _| {
        transport::parse(
            &bytes,
            &key,
            &target,
            "1.0.0",
            std::path::Path::new("/test"),
        )
    });
    settle(&mut state.updates);
    state.workspace.set_ui_scale(UiScale::Large);
    state.workspace.set_settings_open(true);
    state.workspace.set_settings_category(Category::About);
    let mut runtime = Runtime::with_text(
        state,
        crate::app::view::render,
        (900.0, 600.0),
        Env::new(false, 1.0),
        crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
    );
    let find_text = |runtime: &Runtime<AppState>, text: &str| {
        runtime
            .elements()
            .into_iter()
            .find(|element| element.text.as_deref() == Some(text))
    };
    let tap = |runtime: &mut Runtime<AppState>, key: &str| {
        let (x, y) = runtime
            .find(key)
            .unwrap_or_else(|| panic!("缺少控件 {key}"));
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);
    };
    runtime.frame(0.0);
    assert!(runtime.find("update-notes-toggle").is_some());
    assert!(runtime.find("update-dialog").is_none());
    assert!(find_text(&runtime, "更新说明").is_some());
    assert!(find_text(&runtime, "新增").is_none());
    assert!(runtime.find("update-notes").is_none());
    tap(&mut runtime, "update-notes-toggle");
    assert!(find_text(&runtime, "新增").is_some());
    assert!(find_text(&runtime, "部分图片导出失败").is_some());
    assert!(runtime.find("update-download").is_some());

    let offer = runtime.state.updates.offer.take().unwrap();
    runtime.state.updates.spawn(None, move |_, _, _| {
        Ok(Outcome::Downloaded(Prepared {
            offer,
            bytes: vec![],
        }))
    });
    settle(&mut runtime.state.updates);
    runtime.update(|state, tx| {
        state.workspace.set_settings_open(false);
        tx.instant();
    });
    runtime.frame(0.0);
    assert!(runtime.find("titlebar-update").is_some());
    tap(&mut runtime, "titlebar-update");
    assert!(runtime.state.workspace.presentation().settings_open());
    assert!(matches!(
        runtime.state.workspace.settings_category(),
        Category::About
    ));
    runtime.update(|state, tx| {
        state.toggle_update_notes(tx);
    });
    runtime.frame(0.0);
    let elements = runtime.elements();
    let notice = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("settings-update-card"))
        .unwrap();
    assert!(notice.border_color.is_none());
    assert_eq!(notice.fill, ColorToken::SurfaceTint.resolve(false));
    assert!(runtime.find("update-backdrop").is_none());
    assert!(runtime.find("update-dialog").is_none());
    let interactive = Pick::new().interactive(true);
    let card_rect = notice.rect;
    assert_ne!(
        runtime
            .element_at_with(
                card_rect[0] + 4.0,
                card_rect[1] + card_rect[3] / 2.0,
                interactive
            )
            .as_ref()
            .and_then(|element| element.key()),
        Some("settings-update-card")
    );
    let (x, y) = runtime.find("open-settings").unwrap();
    assert_eq!(
        runtime
            .element_at_with(x, y, interactive)
            .as_ref()
            .and_then(|element| element.key()),
        Some("open-settings")
    );
    let restart = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("update-restart"))
        .unwrap();
    assert_eq!(restart.rect[2..], [104.0, 28.0]);
    assert_eq!(restart.radius, 5.0);
    assert_eq!(restart.visible, restart.rect);
    let version = find_text(&runtime, "知几 2.0.0").unwrap();
    let notes_title = find_text(&runtime, "更新说明").unwrap();
    let notes_surface = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("update-notes"))
        .unwrap();
    assert!(notes_title.rect[1] + notes_title.rect[3] <= notes_surface.rect[1]);
    let entry = find_text(&runtime, "调整向心标记的位置").unwrap();
    let detail = find_text(&runtime, "在设置的「外观」里选择箭尖旁或线身内。").unwrap();
    assert!(entry.visible[3] > 0.0 && detail.visible[3] > 0.0);
    let title_style = notes_title.text_style.as_ref().unwrap();
    let entry_style = entry.text_style.unwrap();
    assert!(version.text_style.unwrap().size > title_style.size);
    assert!(title_style.weight > entry_style.weight);
    assert!(entry_style.size > detail.text_style.unwrap().size);
    for group in ["新增", "优化", "修复"] {
        let group = find_text(&runtime, group).unwrap();
        let group_style = group.text_style.unwrap();
        assert!(group_style.size > title_style.size);
        assert!(group_style.size > entry_style.size);
        assert!(group_style.weight > entry_style.weight);
        assert_eq!(group.rect[0], entry.rect[0]);
    }
    let first_group = find_text(&runtime, "新增").unwrap();
    let before_group = first_group.rect[1] - (notes_title.rect[1] + notes_title.rect[3]);
    let before_entry = entry.rect[1] - (first_group.rect[1] + first_group.rect[3]);
    assert!(
        before_group >= before_entry + 8.0,
        "分组标题应更靠近自己的正文"
    );
    assert!(entry.rect[0] > notes_title.rect[0], "条目正文应轻微缩进");
    assert!(runtime.find("update-notes-toggle").is_some());
    assert!(runtime.find("update-reader-page").is_none());
    let last = find_text(&runtime, "部分图片导出失败").unwrap();
    assert!(last.visible[3] <= 0.0);
    let (x, y) = runtime.find("settings-panel").unwrap();
    runtime.wheel(x, y, -3000.0);
    runtime.frame(0.3);
    assert!(
        find_text(&runtime, "部分图片导出失败").unwrap().visible[3] > 0.0,
        "最后一项可滚动到正文可见区"
    );
    assert!(runtime.presented("settings-update-card").unwrap().0[1] < card_rect[1]);

    runtime.update(|state, tx| {
        state.workspace.set_settings_open(true);
        tx.instant();
    });
    runtime.frame(0.0);
    assert!(runtime.find("update-restart").is_some());
    assert!(
        find_text(&runtime, "部分图片导出失败").is_some(),
        "回到关于页应保留已下载版本的说明"
    );
}

#[test]
/// 设置滚动区保留更新操作，兼容旧说明并让长条目完整换行。
fn plain_release_notes_fit_the_length_of_the_content() {
    use crate::app::AppState;
    use crate::preferences::{
        Category,
        settings::{AppearanceMode, UiScale},
    };
    use rune::{Env, Runtime};
    use zhiji_ui::ColorToken;

    let long_change = "调整标记位置并说明各设置的用途。".repeat(20);
    for (notes, night) in [
        ("• 调整标记位置\n修复草稿保存", false),
        (&long_change, true),
    ] {
        let mut state = AppState::default();
        state.workspace.set_ui_scale(UiScale::Large);
        state.workspace.set_appearance(AppearanceMode::System);
        state.workspace.set_settings_open(true);
        state.workspace.set_settings_category(Category::About);
        state.updates = Updates::with_status(UpdateStatus::Ready(ReleaseDetails {
            version: "2.0.0".into(),
            notes: Some(notes.to_owned()),
        }));
        let mut runtime = Runtime::with_text(
            state,
            crate::app::view::render,
            (600.0, 400.0),
            Env::new(night, 1.0),
            crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
        );
        runtime.frame(0.0);
        assert!(runtime.find("update-notes-toggle").is_some());
        let ([_, top, _, _], _) = runtime.presented("settings-update-card").unwrap();
        assert!(top >= 44.0);
        let elements = runtime.elements();
        let action = elements
            .iter()
            .find(|el| el.key.as_deref() == Some("update-restart"))
            .unwrap();
        assert_eq!(action.rect, action.visible);
        assert!(action.rect[1] + action.rect[3] <= 400.0);
        assert_eq!(action.fill, ColorToken::InkPrimary.resolve(night));
        let action_text = elements
            .iter()
            .find(|el| el.text.as_deref() == Some("重启并更新"))
            .unwrap();
        assert_eq!(
            action_text.text_color,
            Some(ColorToken::InkOnPrimary.resolve(night))
        );
        assert_eq!(action_text.rect, action_text.visible);
        assert!(!action_text.text_cut && action_text.rect[2] <= action.rect[2]);
        let (x, y) = runtime.find("settings-panel").unwrap();
        runtime.wheel(x, y, -4000.0);
        runtime.frame(0.3);
        let scrolled = runtime.elements();
        for item in notes.trim_start_matches("• ").lines() {
            let text = scrolled
                .iter()
                .find(|el| el.text.as_deref() == Some(item))
                .unwrap();
            assert!(!text.text_cut && text.visible[3] > 0.0);
        }
        runtime.wheel(x, y, 4000.0);
        runtime.frame(0.3);
        let restart = runtime
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some("update-restart"))
            .unwrap();
        assert_eq!(restart.rect, restart.visible);
    }
}

#[test]
/// 下载进度在关于页内更新，取消后保留入口且不打开弹窗。
fn downloading_stays_inline_and_can_be_cancelled() {
    use crate::app::AppState;
    use crate::preferences::{Category, settings::UiScale};
    use rune::{Env, Runtime};

    let mut state = AppState::default();
    state.workspace.set_ui_scale(UiScale::Large);
    state.workspace.set_settings_open(true);
    state.workspace.set_settings_category(Category::About);
    state.updates = Updates::with_status(UpdateStatus::Downloading {
        release: ReleaseDetails {
            version: "2.0.0".into(),
            notes: None,
        },
        percent: 48,
    });
    let mut runtime = Runtime::with_text(
        state,
        crate::app::view::render,
        (900.0, 600.0),
        Env::new(false, 1.0),
        crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
    );
    runtime.frame(0.0);
    assert!(runtime.find("update-dialog").is_none());
    assert!(runtime.find("update-progress").is_some());
    assert!(runtime.elements().iter().any(|element| {
        element.text.as_deref() == Some("正在下载 · 48%") && element.visible == element.rect
    }));
    let (x, y) = runtime.find("update-cancel").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert_eq!(runtime.state.updates.status(), &UpdateStatus::Idle);
    assert!(runtime.find("update-progress").is_none());
    assert!(runtime.find("settings-releases").is_some());
    assert!(runtime.state.workspace.presentation().settings_open());
    assert!(runtime.find("update-dialog").is_none());
}

#[test]
/// 任务故障可恢复，新的成功结果不能被旧接收端覆盖。
fn worker_failure_can_be_retried() {
    let mut updates = Updates {
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    updates.status = UpdateStatus::Checking;
    updates.spawn(Some(CHECK_TIMEOUT), |_, _, _| Err(UpdateError::Network));
    settle(&mut updates);
    assert_eq!(
        updates.status(),
        &UpdateStatus::Failed(UpdateError::Network)
    );
    updates.status = UpdateStatus::Checking;
    updates.spawn(Some(CHECK_TIMEOUT), |_, _, _| Ok(Outcome::Checked(None)));
    settle(&mut updates);
    assert_eq!(updates.status(), &UpdateStatus::Current);
}

#[test]
/// 取消会通知旧任务停止，迟到完成消息不能改变取消后的界面。
fn cancelling_discards_late_results() {
    let (release, wait) = mpsc::channel();
    let (observed, done) = mpsc::channel();
    let mut updates = Updates {
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    updates.status = UpdateStatus::Downloading {
        release: ReleaseDetails {
            version: "2.0.0".into(),
            notes: None,
        },
        percent: 0,
    };
    updates.spawn(Some(DOWNLOAD_TIMEOUT), move |cancel, _, _| {
        wait.recv().unwrap();
        observed.send(cancel.is_cancelled()).unwrap();
        Ok(Outcome::Checked(None))
    });
    updates.cancel();
    release.send(()).unwrap();
    assert!(done.recv_timeout(Duration::from_secs(2)).unwrap());
    settle(&mut updates);
    assert_eq!(updates.status(), &UpdateStatus::Idle);
    assert_eq!(updates.next_wake(), None);
}

#[test]
/// 取消后的同步请求仍占用唯一执行槽，立即重试只能等待旧请求返回。
fn retry_waits_for_cancelled_blocking_request() {
    let (release, wait) = mpsc::channel();
    let (started, old_started) = mpsc::channel();
    let (retry, retry_started) = mpsc::channel();
    let mut updates = Updates {
        wake: Some(Arc::new(|| {})),
        status: UpdateStatus::Checking,
        ..Updates::default()
    };
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _, _| {
        started.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(Outcome::Unpublished)
    });
    old_started.recv_timeout(Duration::from_secs(2)).unwrap();
    updates.cancel();
    updates.status = UpdateStatus::Checking;
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _, _| {
        retry.send(()).unwrap();
        Ok(Outcome::Checked(None))
    });
    let early = retry_started.recv_timeout(Duration::from_millis(250));
    release.send(()).unwrap();
    assert_eq!(early, Err(mpsc::RecvTimeoutError::Timeout));
    settle(&mut updates);
    retry_started.try_recv().unwrap();
    assert_eq!(updates.status(), &UpdateStatus::Current);
}

#[test]
/// 下载读取阻塞时先报告超时，下一次检查在旧线程退出后才启动。
fn timed_out_read_cannot_overlap_or_overwrite_the_retry() {
    use std::io::{self, Read};

    struct BlockedRead(mpsc::Sender<()>, mpsc::Receiver<()>);

    impl Read for BlockedRead {
        /// 让同步读取停在取消检查之后，测试可以控制它何时返回。
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.0.send(()).unwrap();
            self.1.recv_timeout(Duration::from_secs(3)).unwrap();
            buffer[0] = 0;
            Ok(1)
        }
    }

    let (release, wait) = mpsc::channel();
    let (started, reading) = mpsc::channel();
    let (release_retry, wait_retry) = mpsc::channel();
    let (retry_started, retrying) = mpsc::channel();
    let mut updates = Updates {
        wake: Some(Arc::new(|| {})),
        status: UpdateStatus::Downloading {
            release: ReleaseDetails {
                version: "2.0.0".into(),
                notes: None,
            },
            percent: 0,
        },
        ..Updates::default()
    };
    updates.spawn(Some(Duration::ZERO), move |cancel, _, _| {
        let read = transport::read_bounded(BlockedRead(started, wait), 1, &cancel, |_, _| {});
        assert_eq!(read, Err(UpdateError::Cancelled));
        Ok(Outcome::Unpublished)
    });
    reading.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(updates.poll());
    assert_eq!(
        updates.status(),
        &UpdateStatus::Failed(UpdateError::Download)
    );
    assert!(updates.next_wake().is_some());

    updates.status = UpdateStatus::Checking;
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _, _| {
        retry_started.send(()).unwrap();
        wait_retry.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(Outcome::Checked(None))
    });
    assert!(!updates.poll());
    assert_eq!(retrying.try_recv(), Err(mpsc::TryRecvError::Empty));
    release.send(()).unwrap();

    // 宿主按 next_wake 继续轮询，旧线程的迟到结果不会改变重试的 Checking。
    let deadline = Instant::now() + Duration::from_secs(2);
    while retrying.try_recv() == Err(mpsc::TryRecvError::Empty) {
        assert!(updates.next_wake().is_some());
        updates.poll();
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(updates.status(), &UpdateStatus::Checking);
    release_retry.send(()).unwrap();
    settle(&mut updates);
    assert_eq!(updates.status(), &UpdateStatus::Current);
    assert_eq!(updates.next_wake(), None);
}

#[test]
/// 再次取消时清除已排队的重试，旧任务退出后窗口保持空闲。
fn cancelling_a_queued_retry_does_not_start_a_worker() {
    let (release, wait) = mpsc::channel();
    let (started, retrying) = mpsc::channel();
    let mut updates = Updates {
        wake: Some(Arc::new(|| {})),
        status: UpdateStatus::Checking,
        ..Updates::default()
    };
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _, _| {
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(Outcome::Unpublished)
    });
    updates.cancel();
    updates.status = UpdateStatus::Checking;
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _, _| {
        started.send(()).unwrap();
        Ok(Outcome::Checked(None))
    });
    updates.cancel();
    release.send(()).unwrap();
    settle(&mut updates);
    assert_eq!(retrying.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    assert_eq!(updates.status(), &UpdateStatus::Idle);
    assert_eq!(updates.next_wake(), None);
}

#[test]
/// 没有已验签包时不能用普通退出伪装成更新成功。
fn missing_installer_keeps_the_application_running() {
    let mut updates = Updates::with_status(UpdateStatus::Ready(ReleaseDetails {
        version: "2.0.0".into(),
        notes: None,
    }));
    assert!(!updates.resume_install());
    assert_eq!(
        updates.status(),
        &UpdateStatus::Failed(UpdateError::Install)
    );
}

#[test]
/// 未知的安装失败不声称应用已经恢复。
fn generic_installer_failure_does_not_claim_that_rollback_succeeded() {
    let error = UpdateStatus::Failed(UpdateError::Install);
    let message = error.message().unwrap();
    assert!(message.contains("更新安装失败"));
    assert!(!message.contains("旧版"));
    assert!(error.recovery_path().is_none());
}

#[cfg(unix)]
#[test]
/// 人工恢复提示会跨过后续手动检查和定时检查，窗口继续保留。
fn failed_rollback_keeps_recovery_info_until_application_exit() {
    let backup = PathBuf::from("/test/.zhiji-update-sandbox/知几.app");
    let mut updates = Updates {
        wake: Some(Arc::new(|| {})),
        status: UpdateStatus::Installing,
        ..Updates::default()
    };
    let retained = backup.clone();
    updates.spawn(None, |_, _, _| {
        Err(UpdateError::InstallRecoveryFailed(retained))
    });
    settle(&mut updates);
    assert_eq!(updates.take_install_result(), Some(false));
    updates.next_check = Some(Instant::now());
    assert_eq!(updates.next_wake(), None);
    assert!(!updates.poll());
    updates.check();
    assert_eq!(updates.status().recovery_path(), Some(backup.as_path()));
    assert!(updates.pending.is_none());
}

#[cfg(unix)]
#[test]
/// 繁体界面显示并复制未经用字转换的备份路径，避免误点重试。
fn update_recovery_copies_the_original_backup_path() {
    use crate::{app::AppState, i18n::ChineseVariant};
    use rune::{Env, Runtime};

    let backup = "/安装目录/.zhiji-update-sandbox/备份 软件.app";
    let mut state = AppState::default();
    state
        .workspace
        .set_chinese_variant(ChineseVariant::Traditional);
    state.updates = Updates::with_status(UpdateStatus::Failed(UpdateError::InstallRecoveryFailed(
        PathBuf::from(backup),
    )));
    state.workspace.set_settings_open(true);
    state
        .workspace
        .set_settings_category(crate::preferences::Category::About);
    let mut runtime = Runtime::with_text(
        state,
        crate::app::view::render,
        (900.0, 600.0),
        Env::new(false, 1.0),
        crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
    );
    let clipboard = rune::clipboard::memory();
    runtime.use_clipboard(&clipboard);
    runtime.frame(0.0);

    assert!(runtime.find("update-retry").is_none());
    assert!(runtime.find("update-copy-backup").is_some());
    assert!(runtime.elements().iter().any(|element| {
        element.key.as_deref() == Some("update-backup-path")
            && element.label.as_deref() == Some(backup)
    }));
    let (x, y) = runtime.find("update-copy-backup").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert_eq!(clipboard.text().unwrap().as_str(), backup);
}

#[test]
/// 安装不可被下载取消按钮中断，避免丢弃安装结果。
fn cancellation_cannot_abandon_an_installation() {
    let mut updates = Updates::with_status(UpdateStatus::Installing);
    updates.cancel();
    assert_eq!(updates.status(), &UpdateStatus::Installing);
}

#[test]
/// 安装提示居中展示等待状态，安装期间隔离工作区操作。
fn installation_wait_status_is_centered() {
    use crate::app::AppState;
    use rune::{Env, Pick, Runtime};

    let mut state = AppState::default();
    state.updates = Updates::with_status(UpdateStatus::Installing);
    let mut runtime = Runtime::with_text(
        state,
        crate::app::view::render,
        (600.0, 400.0),
        Env::new(false, 1.0),
        crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
    );
    runtime.frame(0.3);

    let elements = runtime.elements();
    let message = elements
        .iter()
        .find(|el| el.text.as_deref() == Some("正在安装更新…"))
        .unwrap();
    let [x, y, width, height] = message.rect;
    assert!((y + height / 2.0 - 200.0).abs() <= 1.0);
    let ([left, top, side, _], _) = runtime.presented("update-installing-indicator").unwrap();
    assert!((top + side / 2.0 - 200.0).abs() <= 1.0);
    assert!(left + side < x);
    assert!(((left + x + width) / 2.0 - 300.0).abs() <= 1.0);

    let (x, y) = runtime.find("open-settings").unwrap();
    let hit = runtime.element_at_with(x, y, Pick::new().interactive(true));
    assert_ne!(
        hit.as_ref().and_then(|element| element.key()),
        Some("open-settings")
    );
}

#[test]
#[ignore = "需要先构建、打包并运行 tools/release/updates.ts prepare"]
/// 用客户端校验器验证真实发布产物，避免发布工具和客户端各自通过却互不兼容。
fn packaged_update_signatures_match_client() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/updates");
    let target = cargo_packager_updater::target().unwrap();
    let bytes = std::fs::read(root.join(format!("latest-{target}.json"))).unwrap();
    let key = include_str!("../../packaging/updates/public-key.txt");
    let result = transport::parse(
        &bytes,
        key,
        &target,
        "0.0.0",
        std::path::Path::new("/unused"),
    );
    let Ok(Outcome::Checked(Some(offer))) = result else {
        panic!("实际更新元数据不能被客户端读取");
    };
    let name = offer
        .update
        .download_url
        .path_segments()
        .unwrap()
        .next_back()
        .unwrap();
    let artifact = std::fs::read(root.join(name)).unwrap();
    assert_eq!(artifact.len() as u64, offer.size);
    transport::verify(&artifact, &offer.update.signature, key).unwrap();
    let mut altered = artifact;
    let middle = altered.len() / 2;
    altered[middle] ^= 1;
    assert_eq!(
        transport::verify(&altered, &offer.update.signature, key),
        Err(UpdateError::Signature)
    );
}
