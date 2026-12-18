//! 独立更新状态机、传输协议及恢复行为回归。

use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::Cursor;
use std::sync::mpsc;

fn empty_payload() -> PreparedPayload {
    #[cfg(target_os = "macos")]
    {
        PreparedPayload::Bundle(crate::platform::update_install::StagedMac::empty())
    }
    #[cfg(not(target_os = "macos"))]
    {
        PreparedPayload::Bytes(vec![])
    }
}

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
            Ok(std::path::Path::new("/test")),
        );
        assert!(matches!(result, Ok(Outcome::Checked(Some(_)))) == available);
    }
}

#[test]
fn manual_location_uses_only_a_verified_release_page_in_both_entry_points() {
    use crate::{app::AppState, preferences::Category};
    use rune::{Env, Runtime};
    let target = cargo_packager_updater::target().unwrap();
    let (bytes, key) = envelope("2.0.0", Some("新版说明"));
    let (_, wrong_key) = envelope("2.0.0", None);
    let reason = ManualReason::Unwritable(std::path::PathBuf::from("/shared/apps"));
    assert!(matches!(
        transport::parse(&bytes, &wrong_key, &target, "1.0.0", Err(&reason)),
        Err(UpdateError::Signature)
    ));
    assert!(matches!(
        transport::parse(&bytes, &key, &target, "2.0.0", Err(&reason)),
        Ok(Outcome::Checked(None))
    ));
    let verified = transport::check_with_fallback(
        transport::parse(&bytes, &key, &target, "1.0.0", Err(&reason)),
        || panic!("已验签的新版无需重复请求"),
    )
    .unwrap();
    let mut state = AppState::default();
    state.updates.finish_work(Ok(verified));
    assert!(!state.updates.has_download_offer());
    assert!(!state.updates.can_install_on_quit());
    state.workspace.set_settings_open(true);
    state.workspace.set_settings_category(Category::About);
    let mut runtime = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    let elements = runtime.elements();
    assert!(elements.iter().any(|el| {
        el.key.as_deref() == Some("titlebar-update")
            && el
                .help
                .as_deref()
                .is_some_and(|help| help.contains("/shared/apps") && help.contains("可写目录"))
    }));
    assert!(
        elements
            .iter()
            .any(|el| el.text.as_deref() == Some(reason.guidance().as_str()))
    );
    assert!(runtime.find("update-manual-download").is_none());
    for key in ["titlebar-update", "update-open-release"] {
        let (x, y) = runtime.find(key).unwrap();
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.0);
        assert_eq!(
            runtime.take_url_requests(),
            ["https://github.com/matharts/zhiji/releases/tag/v2.0.0"]
        );
        assert!(runtime.state.updates.pending.is_none());
        assert!(runtime.state.updates.take_restart_request().is_none());
    }
    let asset = match std::env::consts::OS {
        "macos" => "test.app.tar.gz",
        "windows" => "test-setup.exe",
        _ => "test.AppImage",
    };
    let envelope: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let payload = envelope["payload"]
        .as_str()
        .unwrap()
        .replace("update.bin", asset);
    let (key, signature) = signed(payload.as_bytes());
    let bytes =
        serde_json::to_vec(&serde_json::json!({ "payload": payload, "signature": signature }))
            .unwrap();
    let verified = transport::parse(&bytes, &key, &target, "1.0.0", Err(&reason)).unwrap();
    runtime.update(|s, tx| {
        s.updates.finish_work(Ok(verified));
        tx.instant();
    });
    runtime.frame(0.0);
    let (x, y) = runtime.find("update-manual-download").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert_eq!(
        runtime.take_url_requests(),
        [format!(
            "https://github.com/matharts/zhiji/releases/download/v2.0.0/{asset}"
        )]
    );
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
            Ok(std::path::Path::new("/test")),
        )
    };
    let Ok(Outcome::Checked(Some(offer))) = transport::check_with_fallback(make_offer(), || {
        panic!("verified mirror must not query GitHub")
    }) else {
        panic!("expected a verified mirror offer");
    };
    assert_eq!(
        transport::mirror_asset_url(&transport::ReleaseFeed::default(), &offer),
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
            Ok(std::path::Path::new("/test"))
        ),
        Err(UpdateError::Signature)
    ));
    assert!(matches!(
        transport::parse(
            &bytes,
            &key,
            "other-architecture",
            "1.0.0",
            Ok(std::path::Path::new("/test"))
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
                Ok(std::path::Path::new("/test"))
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
        transport::read_bounded(Cursor::new(b"123456"), 5, &cancelled),
        Err(UpdateError::Download)
    );
    cancelled.cancel();
    assert_eq!(
        transport::read_bounded(Cursor::new(b"123"), 5, &cancelled),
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
fn progress_and_verification_follow_refresh_deadlines_while_completion_is_immediate() {
    let (finish, wait) = mpsc::channel();
    let mut updates = Updates {
        status: UpdateStatus::Downloading {
            release: ReleaseDetails {
                version: "2.0.0".into(),
                notes: None,
            },
            percent: Some(0),
            activity: DownloadActivity::Starting,
        },
        wake: Some(Arc::new(|| {})),
        ..Default::default()
    };
    updates.spawn(None, move |_, _| {
        wait.recv().unwrap();
        Err(UpdateError::Signature)
    });
    let PendingPhase::Running {
        progress,
        next_progress,
        ..
    } = &updates.pending.as_ref().unwrap().phase
    else {
        unreachable!()
    };
    let progress = progress.clone();
    let due = *next_progress;
    let millisecond = Duration::from_millis(1);
    progress.record(due - PROGRESS_REFRESH, 48, Some(100));
    assert!(!updates.poll_at(due - millisecond));
    assert!(updates.poll_at(due));
    assert!(matches!(
        updates.status(),
        UpdateStatus::Downloading {
            percent: Some(48),
            ..
        }
    ));
    progress.set_activity(DownloadActivity::Verifying);
    let second = due + Duration::from_millis(700);
    assert!(!updates.poll_at(second - millisecond));
    assert!(updates.poll_at(second));
    assert!(matches!(
        updates.status(),
        UpdateStatus::Downloading {
            activity: DownloadActivity::Verifying,
            ..
        }
    ));
    finish.send(()).unwrap();
    let timeout = Instant::now() + Duration::from_secs(2);
    while !updates.poll_at(second + millisecond) {
        assert!(Instant::now() < timeout);
        std::thread::yield_now();
    }
    assert_eq!(
        updates.status(),
        &UpdateStatus::Failed(UpdateError::PackageSignature)
    );
}

#[test]
fn waiting_reviews_repeat_every_fifteen_hundred_milliseconds() {
    let mut updates = Updates::default();
    updates.arm_restart(RestartWaitOrigin::Background);
    let start = updates.restart_wait.unwrap().since;
    for (elapsed, due) in [
        (0, false),
        (1499, false),
        (1500, true),
        (1501, false),
        (2999, false),
        (3000, true),
    ] {
        assert_eq!(
            updates.review_restart_wait(start + Duration::from_millis(elapsed)),
            due
        );
    }
}

#[test]
fn only_the_completed_download_can_request_restart() {
    for restart in [false, true] {
        let (bytes, key) = envelope("2.0.0", None);
        let target = cargo_packager_updater::target().unwrap();
        let Ok(Outcome::Checked(Some(offer))) = transport::parse(
            &bytes,
            &key,
            &target,
            "1.0.0",
            Ok(std::path::Path::new("/test")),
        ) else {
            panic!("测试更新应通过验签");
        };
        let mut updates = Updates {
            wake: Some(Arc::new(|| {})),
            ..Updates::default()
        };
        updates.spawn(None, move |_, _| {
            Ok(Outcome::Downloaded {
                prepared: Prepared {
                    offer,
                    payload: empty_payload(),
                },
                restart,
            })
        });
        settle(&mut updates);
        assert_eq!(updates.waiting(), restart);
        assert!(!updates.review_restart_wait(Instant::now()));
        assert!(updates.take_restart_request().is_none());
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
        "### 安装\n- 不应出现的安装步骤\n### 新增\n- [调整向心标记的位置](https://example.org/notes)\n",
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
    state.updates.auto_download = false;
    state.updates.spawn(None, move |_, _| {
        transport::parse(
            &bytes,
            &key,
            &target,
            "1.0.0",
            Ok(std::path::Path::new("/test")),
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
    runtime.state.updates.spawn(None, move |_, _| {
        Ok(Outcome::Downloaded {
            prepared: Prepared {
                offer,
                payload: empty_payload(),
            },
            restart: false,
        })
    });
    settle(&mut runtime.state.updates);
    runtime.update(|state, tx| {
        state.workspace.set_settings_open(false);
        tx.instant();
    });
    runtime.frame(0.0);
    assert!(runtime.find("titlebar-update").is_some());
    tap(&mut runtime, "titlebar-update");
    assert!(!runtime.state.workspace.presentation().settings_open());
    assert!(runtime.find("update-confirm").is_some());
    assert!(find_text(&runtime, "部分图片导出失败").is_some());
    assert!(
        runtime
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("update-confirm-restart") && e.focused)
    );
    assert!(find_text(&runtime, "不应出现的安装步骤").is_none());
    let link = find_text(&runtime, "调整向心标记的位置").unwrap().rect;
    runtime.pointer_down(link[0] + 5.0, link[1] + link[3] / 2.0);
    runtime.pointer_up(link[0] + 5.0, link[1] + link[3] / 2.0);
    runtime.frame(0.0);
    assert_eq!(runtime.take_url_requests(), ["https://example.org/notes"]);
    assert!(runtime.state.updates.confirm_open);
    runtime.pointer_down(4.0, 100.0);
    runtime.pointer_up(4.0, 100.0);
    runtime.frame(0.3);
    assert!(!runtime.state.updates.confirm_open);
    assert!(runtime.state.updates.take_restart_request().is_none());
    tap(&mut runtime, "titlebar-update");
    tap(&mut runtime, "update-later");
    assert!(runtime.find("update-confirm").is_none());
    assert!(runtime.state.updates.take_restart_request().is_none());
    runtime.update(|state, tx| {
        state.check_updates(tx);
        state.updates.toggle_notes();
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
    assert_eq!(restart.rect[3], 28.0);
    let caption = find_text(&runtime, "重启并更新").unwrap();
    assert!(caption.rect[2] <= restart.rect[2] && !caption.text_cut);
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
        assert_eq!(action.fill, rune::Color::TRANSPARENT);
        let action_text = elements
            .iter()
            .find(|el| el.text.as_deref() == Some("重启并更新"))
            .unwrap();
        assert_eq!(
            action_text.text_color,
            Some(ColorToken::Accent.resolve(night))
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
        percent: Some(48),
        activity: DownloadActivity::default(),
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
    let ([left, top, width, height], _) = runtime.presented("titlebar-update").unwrap();
    let (date_button, _) = runtime.presented("date-source-toggle").unwrap();
    assert!(left + width < date_button[0]);
    assert_eq!((top, height), (date_button[1], date_button[3]));
    assert!(
        runtime
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("titlebar-update")
                && e.label.as_deref() == Some("正在下载… 48%")
                && e.help.as_deref().is_some_and(|help| help.contains("48%")))
    );
    assert!(runtime.elements().iter().any(|element| {
        element.text.as_deref() == Some("正在下载 · 48%") && element.visible == element.rect
    }));
    let (x, y) = runtime.find("update-cancel").unwrap();
    runtime.pointer_down(x, y);
    runtime.pointer_up(x, y);
    runtime.frame(0.0);
    assert_eq!(runtime.state.updates.status(), &UpdateStatus::Idle);
    assert!(runtime.find("update-progress").is_none());
    assert!(runtime.find("titlebar-update").is_none());
    assert_eq!(
        runtime.presented("date-source-toggle").unwrap().0,
        date_button
    );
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
    updates.spawn(Some(CHECK_TIMEOUT), |_, _| Err(UpdateError::Network));
    settle(&mut updates);
    assert_eq!(
        updates.status(),
        &UpdateStatus::Failed(UpdateError::Network)
    );
    updates.status = UpdateStatus::Checking;
    updates.spawn(Some(CHECK_TIMEOUT), |_, _| Ok(Outcome::Checked(None)));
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
        percent: Some(0),
        activity: DownloadActivity::default(),
    };
    updates.spawn(None, move |cancel, _| {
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
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _| {
        started.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(Outcome::Unpublished)
    });
    old_started.recv_timeout(Duration::from_secs(2)).unwrap();
    updates.cancel();
    updates.status = UpdateStatus::Checking;
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _| {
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
            percent: Some(0),
            activity: DownloadActivity::default(),
        },
        ..Updates::default()
    };
    updates.spawn(Some(Duration::ZERO), move |cancel, _| {
        let read = transport::read_bounded(BlockedRead(started, wait), 1, &cancel);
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
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _| {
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
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _| {
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(Outcome::Unpublished)
    });
    updates.cancel();
    updates.status = UpdateStatus::Checking;
    updates.spawn(Some(CHECK_TIMEOUT), move |_, _| {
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
    assert!(!updates.resume_install(crate::platform::update_restart::InstallMode::User));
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
    updates.spawn(None, |_, _| {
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
/// 提交安装后保留工作区，只有状态栏显示重启进度，并保护已保存的草稿。
fn installation_keeps_workspace_visible_and_restart_in_titlebar() {
    use crate::app::AppState;
    use rune::{Env, Pick, Runtime};
    let mut state = AppState::default();
    state.updates = Updates::with_status(UpdateStatus::Installing);
    let mut runtime = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.3);
    assert!(runtime.presented("update-installing").is_none());
    let ([_, y, _, h], _) = runtime.presented("titlebar-update").unwrap();
    assert!(y + h <= 44.0);
    assert!(runtime.presented("chart-workspace").is_some());
    let (x, y) = runtime.find("open-settings").unwrap();
    let hit = runtime.element_at_with(x, y, Pick::new().interactive(true));
    assert_ne!(hit.as_ref().and_then(|el| el.key()), Some("open-settings"));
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
        Ok(std::path::Path::new("/unused")),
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
    assert_eq!(Some(artifact.len() as u64), offer.size);
    transport::verify(&artifact, &offer.update.signature, key).unwrap();
    let mut altered = artifact;
    let middle = altered.len() / 2;
    altered[middle] ^= 1;
    assert_eq!(
        transport::verify(&altered, &offer.update.signature, key),
        Err(UpdateError::Signature)
    );
}

#[test]
fn unsigned_header_size_controls_progress_but_never_the_download_cap() {
    let cancel = Cancellation::default();
    let progress = ProgressSlot::default();
    let mut bytes = Vec::new();
    for (headers, want) in [("", None), ("Content-Length: 3\r\n", Some(100))] {
        let response = format!("HTTP/1.1 200 OK\r\n{headers}\r\nabc")
            .parse()
            .unwrap();
        transport::receive_download(response, None, &mut bytes, &cancel, &progress).unwrap();
        assert_eq!(bytes, b"abc");
        assert_eq!(progress.percent(), want);
    }
    let response =
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-4/5\r\nContent-Length: 2\r\n\r\nde"
            .parse()
            .unwrap();
    transport::receive_download(response, None, &mut bytes, &cancel, &progress).unwrap();
    assert_eq!(bytes, b"abcde");
    assert_eq!(progress.percent(), Some(100));
    let response = "HTTP/1.1 200 OK\r\nContent-Length: 268435457\r\n\r\n"
        .parse()
        .unwrap();
    assert_eq!(
        transport::receive_download(response, None, &mut bytes, &cancel, &progress),
        Err(UpdateError::Download)
    );
}

#[test]
fn signed_release_without_total_size_can_report_speed_without_percent() {
    let (bytes, _) = envelope("2.0.0", None);
    let outer: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let mut payload: serde_json::Value =
        serde_json::from_str(outer["payload"].as_str().unwrap()).unwrap();
    for size in [None, Some(0)] {
        if let Some(n) = size {
            payload["size"] = serde_json::json!(n);
        } else {
            payload.as_object_mut().unwrap().remove("size");
        }
        let text = payload.to_string();
        let (key, signature) = signed(text.as_bytes());
        let bytes =
            serde_json::to_vec(&serde_json::json!({"payload":text,"signature":signature})).unwrap();
        let Ok(Outcome::Checked(Some(offer))) = transport::parse(
            &bytes,
            &key,
            &cargo_packager_updater::target().unwrap(),
            "1.0.0",
            Ok(Path::new("/test")),
        ) else {
            panic!("签名有效但没有总大小的更新应可下载")
        };
        assert_eq!(offer.size, None);
        let start = Instant::now();
        let mut sample = DownloadSample::default();
        sample.record(start, 0, offer.size);
        let now = start + Duration::from_secs(1);
        sample.record(now, 2_400_000, offer.size);
        assert_eq!(sample.percent, None);
        assert_eq!(
            sample.activity_at(now).label(sample.percent),
            "正在下载… · 2.4 MB/s"
        );
    }
    assert_eq!(
        transport::parse_range(Some("bytes 7-12/13"), 7, None, None).and_then(|r| r.total),
        Some(13)
    );
    assert_eq!(
        transport::parse_range(Some("bytes 7-12/268435457"), 7, None, None).and_then(|r| r.total),
        None
    );
}

#[test]
fn download_speed_uses_recent_bytes_and_stops_during_verification() {
    let start = Instant::now();
    let mut sample = DownloadSample::default();
    let total = Some(100_000_000);
    sample.record(start, 0, total);
    let half = start + Duration::from_millis(500);
    sample.record(half, 1_200_000, total);
    assert_eq!(sample.activity_at(half).label(sample.percent), "1%");
    let next = start + Duration::from_secs(1);
    sample.record(next, 2_400_000, total);
    assert_eq!(
        sample.activity_at(next).label(sample.percent),
        "2% · 2.4 MB/s"
    );
    let stalled = next + Duration::from_secs(7);
    assert_eq!(sample.activity_at(stalled).label(sample.percent), "2%");
    sample.activity = DownloadActivity::Verifying;
    assert_eq!(
        sample.activity_at(stalled).label(Some(100)),
        "正在校验签名…"
    );
}

#[test]
fn titlebar_download_speed_collapses_only_when_the_header_runs_out_of_room() {
    use crate::app::AppState;
    use rune::{Env, Runtime};

    for (width, settings, show_speed) in [
        (800.0, false, true),
        (800.0, true, false),
        (1300.0, true, true),
    ] {
        let mut state = AppState::default();
        state.window_size = Some((width, 600.0));
        state.workspace.set_settings_open(settings);
        state.updates = Updates::with_status(UpdateStatus::Downloading {
            release: ReleaseDetails {
                version: "2.0.0".into(),
                notes: None,
            },
            percent: Some(63),
            activity: DownloadActivity::Receiving(2_400_000),
        });
        let mut runtime = Runtime::with_text(
            state,
            crate::app::view::render,
            (width, 600.0),
            Env::new(false, 1.0),
            crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
        );
        runtime.frame(0.0);
        let (button, _) = runtime.presented("titlebar-update").unwrap();
        let (tools, _) = runtime.presented("date-source-toggle").unwrap();
        let speed = runtime
            .elements()
            .into_iter()
            .any(|e| e.text.as_deref() == Some("正在下载… 63% · 2.4 MB/s") && e.rect[1] < 44.0);
        assert_eq!(speed, show_speed, "width={width}, settings={settings}");
        assert_eq!(button[2] > 27.0, show_speed);
        assert!(button[0] + button[2] < tools[0]);
    }
}

#[test]
fn narrow_update_and_hide_have_independent_click_targets() {
    use crate::app::AppState;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    let mut state = AppState::default();
    state.window_size = Some((650.0, 600.0));
    state.workspace.set_settings_open(true);
    state.updates = Updates::with_status(UpdateStatus::Ready(ReleaseDetails {
        version: "2.0.0".into(),
        notes: Some("修正示例".into()),
    }));
    let mut rt = Runtime::with_text(
        state,
        crate::app::view::render,
        (650.0, 600.0),
        Env::new(false, 1.0),
        crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
    );
    rt.frame(0.0);
    let ([x, y, w, h], _) = rt.presented("titlebar-update").unwrap();
    assert_eq!(w, 27.0);
    let ([bx, _, bw, _], _) = rt.presented("settings-back").unwrap();
    let heading = rt
        .elements()
        .into_iter()
        .find(|element| {
            element.path.contains("app-titlebar") && element.text.as_deref() == Some("设置")
        })
        .unwrap()
        .rect;
    assert!(bx + bw <= heading[0]);
    assert!(
        heading[0] + heading[2] + 7.5 <= x,
        "设置标题 {heading:?} 遮住 A 位 {x}"
    );

    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.frame(0.2);
    let ([sx, sy, sw, sh], _) = rt.presented("titlebar-update-hide").unwrap();
    assert!(sx >= x + w, "update ends at {}, hide begins at {sx}", x + w);
    for (px, py) in [(x + w - 3.0, y + 5.0), (x + w / 2.0, y + h / 2.0)] {
        rt.pointer_move(px, py);
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(0.016);
        assert!(rt.state.updates.confirm_open);
        assert!(!rt.state.updates.snooze_confirmation());
        let (later_x, later_y) = rt.find("update-later").unwrap();
        rt.pointer_down(later_x, later_y);
        rt.pointer_up(later_x, later_y);
        rt.frame(0.3);
    }
    let show_again = |rt: &mut Runtime<AppState>| {
        rt.update(|s, tx| {
            s.updates.restore_notice();
            tx.instant();
        });
        rt.frame(0.31);
    };
    rt.secondary_down(x + w / 2.0, y + h / 2.0);
    rt.secondary_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.016);
    assert!(rt.state.updates.snooze_confirmation());
    show_again(&mut rt);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.frame(0.2);
    rt.pointer_move(sx + sw / 2.0, sy + sh / 2.0);
    rt.pointer_down(sx + sw / 2.0, sy + sh / 2.0);
    rt.pointer_up(sx + sw / 2.0, sy + sh / 2.0);
    rt.frame(0.016);
    assert!(rt.state.updates.snooze_confirmation());
    assert!(!rt.state.updates.confirm_open);
    show_again(&mut rt);
    rt.pointer_move(0.0, 200.0);
    rt.frame(0.31);
    for _ in 0..32 {
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        rt.frame(0.016);
        if rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("titlebar-update-hide") && e.focused)
        {
            break;
        }
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("titlebar-update-hide") && e.focused)
    );
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    rt.frame(0.016);
    assert!(rt.state.updates.snooze_confirmation());
    show_again(&mut rt);
    let (back_x, back_y) = rt.find("settings-back").unwrap();
    rt.pointer_down(back_x, back_y);
    rt.pointer_up(back_x, back_y);
    rt.frame(0.016);
    assert!(!rt.state.workspace.presentation().settings_open());
    assert!(!rt.state.updates.confirm_open && !rt.state.updates.snooze_confirmation());
    eprintln!(
        "650×600 窄窗口：更新 [{x},{y},{w},{h}]；隐藏 [{sx},{sy},{sw},{sh}]。点更新右上部和中心均打开确认，独立的 × 和键盘空格均能隐藏。"
    );
}

#[test]
fn narrow_discovered_update_starts_the_request_at_the_old_hide_corner() {
    use crate::app::AppState;
    use rune::{Env, Runtime};

    let (response, key) = envelope("2.0.0", None);
    let (url, server) = test_update_server(vec![response]);
    let offer = signed_offer("2.0.0", None);
    let mut state = AppState::default();
    state.window_size = Some((650.0, 600.0));
    state.workspace.set_settings_open(true);
    state.updates = Updates::with_status(UpdateStatus::Available(offer.details()));
    state.updates.offer = Some(offer);
    state.updates.feed = transport::ReleaseFeed::fixture(url, key);
    state.updates.start(Arc::new(|| {}));
    let mut rt = Runtime::with_text(
        state,
        crate::app::view::render,
        (650.0, 600.0),
        Env::new(false, 1.0),
        crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
    );
    rt.frame(0.0);
    let ([x, y, w, _], _) = rt.presented("titlebar-update").unwrap();
    assert_eq!(w, 27.0);
    rt.pointer_move(x + w - 3.0, y + 5.0);
    rt.frame(0.2);
    rt.pointer_down(x + w - 3.0, y + 5.0);
    rt.pointer_up(x + w - 3.0, y + 5.0);
    rt.frame(0.016);
    assert_eq!(rt.state.updates.status(), &UpdateStatus::Checking);
    assert!(rt.state.updates.foreground_download);
    assert!(rt.presented("titlebar-update-hide").is_none());
    let ([busy_x, busy_y, busy_w, _], _) = rt.presented("titlebar-update").unwrap();
    assert_eq!(x + w, busy_x + busy_w, "A 位的右边缘在点击后仍应对齐");
    rt.secondary_down(busy_x + busy_w / 2.0, busy_y + 10.0);
    rt.secondary_up(busy_x + busy_w / 2.0, busy_y + 10.0);
    rt.frame(0.016);
    assert!(!rt.state.updates.snooze_confirmation());
    assert_eq!(
        server.join().unwrap(),
        [format!(
            "/latest-{}.json",
            cargo_packager_updater::target().unwrap()
        )]
    );
}

#[test]
fn titlebar_update_enters_once_and_download_failure_keeps_the_update_face() {
    use crate::app::AppState;
    use rune::{Env, Runtime};

    let mut runtime = Runtime::new(
        AppState::default(),
        crate::app::view::render,
        (1000.0, 700.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    runtime.update(|s, tx| {
        s.updates.status = UpdateStatus::Available(ReleaseDetails {
            version: "2.0.0".into(),
            notes: None,
        });
        tx.instant()
    });
    runtime.frame(0.0);
    runtime.frame(0.08);
    let opacity = runtime.presented("titlebar-update-entry").unwrap().1;
    assert!(opacity > 0.0 && opacity < 1.0, "{opacity}");
    runtime.frame(0.23);
    assert_eq!(runtime.presented("titlebar-update-entry").unwrap().1, 1.0);
    runtime.update(|s, tx| {
        s.updates.offer = Some(signed_offer("2.0.0", None));
        s.updates.status = UpdateStatus::Failed(UpdateError::Download);
        s.updates.failure_detail = Some("HTTP 503".into());
        tx.instant()
    });
    runtime.frame(0.0);
    let button = runtime
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("titlebar-update"))
        .unwrap();
    assert_eq!(button.label.as_deref(), Some("更新"));
    let help = button.help.unwrap();
    assert!(help.contains("2.0.0") && help.contains("HTTP 503") && help.contains("重新下载"));
    assert_eq!(runtime.presented("titlebar-update-entry").unwrap().1, 1.0);
}

#[test]
fn passive_download_and_snoozed_ready_leave_the_toolbar_clear() {
    use crate::app::AppState;
    use rune::{Env, Runtime};
    let mut state = AppState::default();
    let release = || ReleaseDetails {
        version: "2.0.0".into(),
        notes: None,
    };
    state.updates = Updates::with_status(UpdateStatus::Downloading {
        release: release(),
        percent: Some(36),
        activity: DownloadActivity::Receiving(2_000_000),
    });
    state.updates.foreground_download = false;
    let mut runtime = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.0);
    assert!(runtime.find("titlebar-update").is_none());
    runtime.update(|s, tx| {
        s.updates.status = UpdateStatus::Ready(release());
        tx.instant()
    });
    runtime.frame(0.0);
    assert!(runtime.find("titlebar-update").is_some());
    runtime.update(|s, tx| s.snooze_update(tx));
    runtime.frame(0.0);
    assert!(runtime.find("titlebar-update").is_none());
    let ([_, y, _, _], _) = runtime.presented("update-snoozed").unwrap();
    assert!(y >= 40.0);
    assert!(
        (259199..=259200).contains(&(runtime.state.updates.hidden_until - Updates::now_seconds()))
    );
    runtime.update(|s, tx| {
        s.updates.hidden_until = 1;
        assert!(s.updates.poll());
        tx.instant()
    });
    runtime.frame(0.0);
    assert!(runtime.find("titlebar-update").is_none());
    runtime.update(|s, tx| {
        s.updates.status = UpdateStatus::Ready(ReleaseDetails {
            version: "2.0.1".into(),
            notes: None,
        });
        tx.instant();
    });
    runtime.frame(0.0);
    assert!(runtime.find("titlebar-update").is_some());
}

#[test]
fn waiting_double_click_does_not_request_exit() {
    use crate::app::AppState;
    let mut state = AppState::default();
    state.updates = Updates::with_status(UpdateStatus::Ready(ReleaseDetails {
        version: "2.0.0".into(),
        notes: None,
    }));
    state
        .updates
        .arm_restart(RestartWaitOrigin::InstallResponse);
    state.open_titlebar_update(&mut rune::Tx::default());
    assert!(state.updates.waiting());
    assert!(!state.file_prompt_active());
    assert!(!state.updates.confirm_open);
}

#[test]
fn slow_restart_reply_starts_the_double_click_guard_when_waiting_appears() {
    use crate::{app::AppState, session::Action};
    use rune::{Env, Runtime};

    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("知几.app");
    let (manifest, package, key) = signed_update_package(&installed);
    let slow_response = Duration::from_millis(1700);
    let (url, server) = test_update_server_with_delays(vec![
        (manifest.clone(), Duration::ZERO),
        (package, Duration::ZERO),
        (manifest, slow_response),
    ]);
    let feed = transport::ReleaseFeed::fixture(url, key);
    let mut state = AppState::default();
    state
        .workspace
        .apply(Action::Gender(zhiji_core::Gender::Female));
    state.updates.feed = feed.clone();
    state.updates.wake = Some(Arc::new(|| {}));
    state.updates.set_auto_restart(false);
    state.updates.status = UpdateStatus::Checking;
    state.updates.spawn(Some(CHECK_TIMEOUT), move |cancel, _| {
        transport::check(&feed, Ok(&installed), &cancel)
    });
    settle(&mut state.updates);
    assert!(state.updates.prepared.is_some() && !state.updates.waiting());

    let mut rt = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.32);
    let click = |rt: &mut Runtime<AppState>, key| {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    };
    click(&mut rt, "titlebar-update");
    assert!(rt.presented("update-confirm").is_some());
    rt.frame(0.32);
    let clicked_at = Instant::now();
    click(&mut rt, "update-confirm-restart");
    assert!(rt.state.updates.checking_restart());
    rt.state.restart_feedback_drawn();
    // 模拟文件任务在等待 HTTP 回复期间收尾。该任务的保护窗口让这次安装进入等待。
    rt.state.updates.observe_work(true);
    rt.state.updates.observe_work(false);
    std::thread::sleep(slow_response);
    settle(&mut rt.state.updates);
    rt.update(|s, tx| {
        s.poll(0.7, tx);
        tx.instant();
    });
    rt.frame(0.016);
    assert!(rt.state.updates.requested_wait());
    let armed = rt.state.updates.restart_wait.unwrap().since;
    assert!(armed.duration_since(clicked_at) >= slow_response);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("titlebar-update")
                && e.label.as_deref() == Some("等待重启"))
    );

    let early = armed.elapsed();
    assert!(early < Duration::from_millis(1500));
    click(&mut rt, "titlebar-update");
    assert!(rt.state.updates.waiting());
    assert!(rt.presented("document-unsaved").is_none());
    std::thread::sleep(Duration::from_millis(1510).saturating_sub(armed.elapsed()));
    let late = armed.elapsed();
    click(&mut rt, "titlebar-update");
    assert!(!rt.state.updates.waiting());
    assert!(rt.presented("document-unsaved").is_some());
    rt.frame(0.32);
    click(&mut rt, "document-cancel");
    assert!(rt.state.document_modified() && !rt.state.file_prompt_active());
    let latest = format!("/latest-{}.json", cargo_packager_updater::target().unwrap());
    assert_eq!(
        server.join().unwrap(),
        [&latest, "/v2.0.0/update.bin", &latest]
    );
    println!(
        "实测从确认重启到收到等待回复 {:.1} ms；回复后 {:.1} ms 点击仍等待，{:.1} ms 点击进入草稿保护，取消保留草稿。",
        armed.duration_since(clicked_at).as_secs_f64() * 1000.,
        early.as_secs_f64() * 1000.,
        late.as_secs_f64() * 1000.
    );
}

#[test]
fn first_click_immediately_after_a_background_download_protects_the_draft() {
    use crate::{app::AppState, session::Action};
    use rune::{Env, Runtime};

    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("知几.app");
    let (manifest, package, key) = signed_update_package(&installed);
    let (url, server) = test_update_server(vec![manifest.clone(), package, manifest]);
    let feed = transport::ReleaseFeed::fixture(url, key);
    let mut state = AppState::default();
    state
        .workspace
        .apply(Action::Gender(zhiji_core::Gender::Female));
    state.updates.feed = feed.clone();
    state.updates.wake = Some(Arc::new(|| {}));
    state.updates.set_auto_restart(true);

    // 仅将查询目标切到临时安装目录。发现新版、自动下载、验签和等待均走同一生产路径。
    state.updates.status = UpdateStatus::Checking;
    state.updates.spawn(Some(CHECK_TIMEOUT), move |cancel, _| {
        transport::check(&feed, Ok(&installed), &cancel)
    });
    let mut rt = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt.update(|s, tx| {
        settle(&mut s.updates);
        tx.instant();
    });
    assert!(rt.state.updates.waiting() && !rt.state.updates.requested_wait());
    assert!(rt.state.updates.prepared.is_some() && !rt.state.updates.foreground_download);
    let ready_at = rt.state.updates.restart_wait.unwrap().since;
    rt.frame(0.0);
    rt.frame(0.31);
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("titlebar-update"))
        .unwrap();
    assert_eq!(button.label.as_deref(), Some("等待重启"));
    let (x, y) = rt.find("titlebar-update").unwrap();
    let click_after = ready_at.elapsed();
    assert!(click_after < Duration::from_millis(1500));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(!rt.state.updates.waiting());
    assert!(rt.state.updates.refreshing());
    rt.state.restart_feedback_drawn();
    rt.update(|_, tx| tx.instant());
    rt.frame(0.016);
    let feedback = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("titlebar-update"))
        .unwrap();
    assert_eq!(feedback.label.as_deref(), Some("正在重启…"));
    // 即使重查期间有其他任务刚收尾，「立即重启」也继续走草稿保护，不会再次排队等待。
    rt.state.updates.observe_work(true);
    rt.state.updates.observe_work(false);
    settle(&mut rt.state.updates);
    rt.update(|s, tx| {
        s.poll(0.35, tx);
        tx.instant();
    });
    rt.frame(0.016);
    assert!(rt.presented("document-unsaved").is_some());
    assert_ne!(*rt.state.updates.status(), UpdateStatus::Installing);
    let requests = server.join().unwrap();
    let latest = format!("/latest-{}.json", cargo_packager_updater::target().unwrap());
    assert_eq!(requests, [&latest, "/v2.0.0/update.bin", &latest]);
    println!(
        "后台验签就绪后 {:.1} ms 点击「等待重启」一次；已重新核实版本并显示草稿保存提示，尚未安装。HTTP 请求 {requests:?}",
        click_after.as_secs_f64() * 1000.0
    );
}

#[test]
fn about_failure_checks_once_in_place() {
    use crate::{app::AppState, preferences::Category};
    use rune::{Env, Runtime};

    for error in [UpdateError::Download, UpdateError::PackageSignature] {
        let mut state = AppState::default();
        state.workspace.set_settings_open(true);
        state.workspace.set_settings_category(Category::About);
        state.updates.wake = Some(Arc::new(|| {}));
        let (release, wait) = mpsc::channel();
        state.updates.spawn(None, move |_, _| {
            wait.recv().unwrap();
            Err(UpdateError::Cancelled)
        });
        state.updates.pending.as_mut().unwrap().retire();
        state.updates.status = UpdateStatus::Failed(error);
        let mut rt = Runtime::new(
            state,
            crate::app::view::render,
            (1300.0, 800.0),
            Env::new(false, 1.0),
        );
        rt.frame(0.0);
        let point = rt.find("settings-releases").unwrap();
        for _ in 0..2 {
            rt.pointer_down(point.0, point.1);
            rt.pointer_up(point.0, point.1);
            rt.frame(0.016);
            assert_eq!(rt.state.updates.status(), &UpdateStatus::Checking);
            assert!(rt.state.updates.download_request == Some(DownloadRequest::ManualCheck));
            let button = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("settings-releases"))
                .unwrap();
            assert!(!button.focusable);
            assert_eq!(rt.find("settings-releases"), Some(point));
        }
        rt.state.updates.cancel();
        release.send(()).unwrap();
        settle(&mut rt.state.updates);
    }
}

#[test]
fn toolbar_retry_rechecks_the_feed_and_cancellation_discards_the_intent() {
    use crate::app::AppState;
    let (payload, key) = envelope("2.0.0", None);
    let Ok(Outcome::Checked(Some(offer))) = transport::parse(
        &payload,
        &key,
        &cargo_packager_updater::target().unwrap(),
        "1.0.0",
        Ok(Path::new("/test")),
    ) else {
        panic!("测试清单应通过签名校验")
    };
    let mut state = AppState::default();
    let updates = &mut state.updates;
    updates.wake = Some(Arc::new(|| {}));
    updates.offer = Some(offer);
    updates.spawn(None, |_, _| Err(UpdateError::Download));
    settle(updates);
    let retry_at = updates.automatic_retry().unwrap();
    assert!((1798..=1800).contains(&retry_at.duration_since(Instant::now()).as_secs()));
    updates.auto_download = false;
    assert!(updates.automatic_retry().is_none());
    updates.auto_download = true;
    updates.set_automatic(false);
    assert!(updates.automatic_retry().is_none());
    updates.set_automatic(true);
    assert_eq!(
        updates.status(),
        &UpdateStatus::Failed(UpdateError::Download)
    );
    // 占住正在回收的工作槽，验证重试排队与取消，不向外部下载源发请求。
    let (release, wait) = mpsc::channel();
    updates.spawn(None, move |_, _| {
        wait.recv().unwrap();
        Err(UpdateError::Cancelled)
    });
    updates.pending.as_mut().unwrap().retire();
    state.open_titlebar_update(&mut rune::Tx::default());
    assert_eq!(state.updates.status(), &UpdateStatus::Checking);
    assert!(state.updates.refreshing());
    assert_eq!(state.updates.checking_label(), "正在下载…");
    assert!(state.updates.download_request == Some(DownloadRequest::DownloadAndRestart));
    assert!(state.updates.foreground_download);
    assert!(matches!(
        state.updates.pending.as_ref().unwrap().phase,
        PendingPhase::Retiring(Some(_))
    ));
    state.updates.cancel();
    release.send(()).unwrap();
    settle(&mut state.updates);
    assert!(state.updates.package_size().is_none() && !state.updates.waiting());
    assert_eq!(state.updates.status(), &UpdateStatus::Idle);
}

#[test]
fn input_delays_only_automatic_restarts_and_expires_in_the_foreground() {
    let mut updates = Updates::default();
    updates.observe_input(Some(Instant::now() - Duration::from_secs(121)), false);
    assert!(!updates.recently_used());
    updates.observe_input(Some(Instant::now() - Duration::from_secs(118)), false);
    assert!(updates.recently_used());
    updates.arm_restart(RestartWaitOrigin::InstallResponse);
    assert!(!updates.recently_used());
    updates.arm_restart(RestartWaitOrigin::Background);
    updates.observe_input(Some(Instant::now() - Duration::from_secs(180)), true);
    assert!(updates.recently_used());
    updates.observe_input(Some(Instant::now() - Duration::from_secs(901)), true);
    assert!(!updates.recently_used());
}

#[test]
fn hidden_restart_and_deferred_dialog_preserve_installed_notes_until_drawn() {
    use crate::app::AppState;
    use rune::{Env, Runtime};

    let dir = tempfile::tempdir().unwrap();
    let release = ReleaseDetails {
        version: env!("CARGO_PKG_VERSION").into(),
        notes: Some("更新内容".into()),
    };
    notes::remember_install(
        dir.path(),
        &release,
        crate::platform::update_restart::InstallMode::Quit,
    )
    .unwrap();
    assert!(notes::read_installed(dir.path(), "0.0.0").is_none());

    let launch = || {
        let mut state = AppState::default();
        state.updates.pending_notes_dir = Some(dir.path().to_owned());
        Runtime::new(
            state,
            crate::app::view::render,
            (1300.0, 800.0),
            Env::new(false, 1.0),
        )
    };
    let mut hidden = launch();
    hidden.set_live_visible(false);
    hidden.update(|s, tx| {
        s.poll(0.0, tx);
    });
    assert!(hidden.state.updates.installed_notes.is_none());
    drop(hidden);
    assert!(dir.path().join("update-notes.json").exists());

    let mut reopened = launch();
    reopened.update(|s, tx| {
        s.preferences_dialog = true;
        s.poll(0.0, tx);
    });
    assert!(reopened.state.updates.installed_notes.is_none());
    reopened.update(|s, tx| {
        s.preferences_dialog = false;
        s.poll(0.0, tx);
    });
    reopened.frame(0.3);
    assert!(reopened.presented("update-complete").is_some());
    assert!(dir.path().join("update-notes.json").exists());
    reopened
        .state
        .updates
        .acknowledge_installed_notes(reopened.state.updates.installed_notes.as_ref().unwrap());
    assert!(!dir.path().join("update-notes.json").exists());
    let mut again = launch();
    again.update(|s, tx| {
        s.poll(0.0, tx);
    });
    assert!(again.state.updates.installed_notes.is_none());
    again.update(|s, tx| {
        s.workspace.set_settings_open(true);
        s.workspace
            .set_settings_category(crate::preferences::Category::About);
        tx.instant();
    });
    again.frame(0.3);
    let (x, y) = again.find("update-read-installed-notes").unwrap();
    again.pointer_down(x, y);
    again.pointer_up(x, y);
    again.frame(0.3);
    assert_eq!(again.state.updates.installed_notes.as_ref(), Some(&release));
    assert!(again.find("update-notes-quiet-today").is_none());
    assert!(again.presented("update-complete").is_some());
    assert!(!dir.path().join("update-notes.json").exists());

    notes::remember_install(
        dir.path(),
        &release,
        crate::platform::update_restart::InstallMode::Quit,
    )
    .unwrap();
    let mut quiet = launch();
    quiet.update(|s, tx| {
        s.updates.show_changes = false;
        s.poll(0.0, tx);
    });
    assert!(quiet.state.updates.installed_notes.is_none());
    assert_eq!(quiet.state.updates.last_install.as_ref(), Some(&release));
    assert!(!dir.path().join("update-notes.json").exists());
}

#[test]
fn release_notes_respect_install_intent_and_local_day_across_launches() {
    use crate::app::AppState;
    use crate::platform::update_restart::{InstallMode, WindowState};
    use rune::{Env, Runtime};
    let dir = tempfile::tempdir().unwrap();
    let release = ReleaseDetails {
        version: env!("CARGO_PKG_VERSION").into(),
        notes: Some("离线保留的本次更新说明".into()),
    };
    let launch = || {
        let mut state = AppState::default();
        state.updates.pending_notes_dir = Some(dir.path().to_owned());
        state.updates.present_installed_notes();
        state
    };

    notes::remember_install(dir.path(), &release, InstallMode::User).unwrap();
    let manual = launch();
    assert!(manual.updates.installed_notes.is_none());
    assert_eq!(manual.updates.last_install.as_ref(), Some(&release));

    let mode = InstallMode::Automatic(WindowState::Hidden);
    notes::remember_install(dir.path(), &release, mode).unwrap();
    let mut runtime = Runtime::new(
        launch(),
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    runtime.frame(0.4);
    let (x, y) = runtime.find("update-notes-quiet-today").unwrap();
    for checked in [true, false, true] {
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(0.4);
        assert_eq!(runtime.state.updates.notes_quiet_today(), checked);
        assert_eq!(
            runtime.state.updates.installed_notes.as_ref(),
            Some(&release)
        );
    }
    runtime.pointer_down(35.0, 120.0);
    runtime.pointer_up(35.0, 120.0);
    runtime.frame(0.4);
    assert!(
        runtime.state.updates.installed_notes.is_none(),
        "点遮罩关闭说明"
    );
    notes::remember_install(dir.path(), &release, mode).unwrap();
    let silent = launch();
    assert!(silent.updates.installed_notes.is_none());
    assert_eq!(silent.updates.last_install.as_ref(), Some(&release));

    std::fs::write(dir.path().join("update-notes-quiet-day"), "2000-01-01").unwrap();
    notes::remember_install(dir.path(), &release, mode).unwrap();
    assert_eq!(launch().updates.installed_notes.as_ref(), Some(&release));
    let empty = ReleaseDetails {
        notes: Some("  ".into()),
        ..release
    };
    notes::remember_install(dir.path(), &empty, mode).unwrap();
    let empty_launch = launch();
    assert!(empty_launch.updates.installed_notes.is_none());
    assert_eq!(empty_launch.updates.last_install.as_ref(), Some(&empty));
}

#[test]
fn slow_recheck_preserves_the_dialog_and_restart_response_deadlines() {
    for action in [
        ReadyAction::Confirm,
        ReadyAction::Restart(RestartTiming::Now),
    ] {
        let offer = signed_offer("2.0.0", None);
        let mut u = Updates::with_status(UpdateStatus::Ready(offer.details()));
        u.prepared = Some(Arc::new(Prepared {
            offer,
            payload: empty_payload(),
        }));
        u.wake = Some(Arc::new(|| {}));
        u.recheck = Some(ReadyAction::Background);
        let (send, receive) = mpsc::channel();
        u.spawn(Some(CHECK_TIMEOUT), move |_, _| receive.recv().unwrap());
        let before = Instant::now();
        assert!(u.refresh_ready(action));
        let deadline = u.recheck_ui_until.unwrap();
        let limit = Duration::from_secs(if action == ReadyAction::Confirm {
            15
        } else {
            10
        });
        assert!(deadline >= before + limit && deadline <= Instant::now() + limit);
        assert!(!u.poll_at(deadline - Duration::from_millis(1)));
        assert!(u.poll_at(deadline));
        assert!(u.pending.is_some() && u.recheck_ui_until.is_none());
        if action == ReadyAction::Confirm {
            assert!(u.confirm_open && u.recheck == Some(ReadyAction::NotesShown));
        } else {
            assert!(!u.checking_restart() && u.refreshing());
            assert_eq!(u.checking_label(), "正在检查更新…");
        }
        send.send(Ok(Outcome::Checked(Some(signed_offer(
            "2.0.0",
            Some("补发说明"),
        )))))
        .unwrap();
        settle(&mut u);
        if action == ReadyAction::Confirm {
            assert!(u.confirm_open && u.status().release().unwrap().notes.is_none());
            u.close_confirm();
        }
        assert!(!u.confirm_open);
        assert_eq!(
            u.status().release().unwrap().notes.as_deref(),
            Some("补发说明")
        );
        if action == ReadyAction::Confirm {
            assert!(u.take_restart_request().is_none());
        } else {
            assert!(u.take_restart_request() == Some(RestartTiming::Now));
        }
    }
}

#[test]
fn late_confirmation_keeps_the_other_dialog_in_front() {
    use crate::app::AppState;
    let mut state = AppState::default();
    let offer = signed_offer("2.0.0", None);
    state.updates = Updates::with_status(UpdateStatus::Checking);
    state.updates.prepared = Some(Arc::new(Prepared {
        offer,
        payload: empty_payload(),
    }));
    state.updates.recheck = Some(ReadyAction::Confirm);
    state.updates.recheck_ui_until = Some(Instant::now());
    state.preferences_dialog = true;
    state.poll(0.0, &mut rune::Tx::default());
    assert!(state.preferences_dialog && !state.updates.confirm_open);
    state.preferences_dialog = false;
    state.poll(0.0, &mut rune::Tx::default());
    assert!(!state.updates.confirm_open);
    assert!(matches!(state.updates.status(), UpdateStatus::Ready(_)));
}

#[test]
fn stale_ready_check_returns_to_the_original_action_offline() {
    let (bytes, key) = envelope("2.0.0", Some("新功能"));
    let Ok(Outcome::Checked(Some(offer))) = transport::parse(
        &bytes,
        &key,
        &cargo_packager_updater::target().unwrap(),
        "1.0.0",
        Ok(Path::new("/test")),
    ) else {
        panic!()
    };
    for action in [
        ReadyAction::Confirm,
        ReadyAction::Restart(RestartTiming::WhenSafe),
        ReadyAction::WhenIdle,
    ] {
        let mut u = Updates {
            prepared: Some(Arc::new(Prepared {
                offer: offer.clone(),
                payload: empty_payload(),
            })),
            wake: Some(Arc::new(|| {})),
            status: UpdateStatus::Checking,
            recheck: Some(action),
            ..Updates::default()
        };
        u.spawn(None, |_, _| Err(UpdateError::Network));
        settle(&mut u);
        assert!(matches!(u.status(),UpdateStatus::Ready(r) if r.version=="2.0.0"));
        assert_eq!(u.confirm_open, action == ReadyAction::Confirm);
        assert_eq!(
            u.restart_requested.is_some(),
            action == ReadyAction::Restart(RestartTiming::WhenSafe)
        );
        assert_eq!(u.waiting(), action == ReadyAction::WhenIdle);
    }
}

#[test]
fn urgent_signed_history_respects_the_installed_version_and_explicit_dismissal() {
    let (base, _) = envelope("2.2.0", Some("## 界面\n- 新版更新提示"));
    let outer: serde_json::Value = serde_json::from_slice(&base).unwrap();
    let mut data: serde_json::Value =
        serde_json::from_str(outer["payload"].as_str().unwrap()).unwrap();
    data["prior_urgent"] = "2.1.1".into();
    data["history"] = serde_json::json!([
        {"version":"2.1.0","notes":"## 外观\n- 增加夜间模式"},
        {"version":"2.0.0","notes":"已经看过"}
    ]);
    let payload = data.to_string();
    let (key, signature) = signed(payload.as_bytes());
    let bytes =
        serde_json::to_vec(&serde_json::json!({"payload":payload,"signature":signature})).unwrap();
    let Ok(Outcome::Checked(Some(offer))) = transport::parse(
        &bytes,
        &key,
        &cargo_packager_updater::target().unwrap(),
        "2.0.0",
        Ok(Path::new("/test")),
    ) else {
        panic!()
    };
    let notes = offer.details().notes.unwrap();
    assert!(
        notes.contains("2.2.0 · 界面")
            && notes.contains("2.1.0 · 外观")
            && !notes.contains("已经看过")
    );
    let mut u = Updates {
        status: UpdateStatus::Available(offer.details()),
        offer: Some(offer),
        hidden_until: Updates::now_seconds() + 600,
        hidden_version: [2, 1, 0],
        ..Updates::default()
    };
    assert!(!u.quiet());
    u.hidden_version = [2, 1, 1];
    assert!(!u.quiet(), "新版本包含尚未安装的安全修复");
    u.snooze();
    assert!(u.quiet(), "同一个版本仍然尊重明确的隐藏操作");
    let current = u.offer.clone().unwrap();
    u.set_auto_download(false);
    u.finish_work(Ok(Outcome::Checked(Some(current))));
    u.finish_work(Ok(Outcome::Checked(Some(signed_offer("2.3.0", None)))));
    assert!(!u.quiet(), "后续清单省略历史时保留已验证的紧急版本");
    u.show_badge = false;
    assert!(u.quiet());
}

pub(super) fn signed_offer(version: &str, notes: Option<&str>) -> Offer {
    let (payload, key) = envelope(version, notes);
    let Ok(Outcome::Checked(Some(offer))) = transport::parse(
        &payload,
        &key,
        &cargo_packager_updater::target().unwrap(),
        "1.0.0",
        Ok(Path::new("/test")),
    ) else {
        panic!("测试发布版本应通过验签")
    };
    offer
}

#[test]
fn declining_install_authorization_preserves_the_staged_package_for_manual_restart() {
    let mut u = Updates::with_status(UpdateStatus::Installing);
    let package = Arc::new(Prepared {
        offer: signed_offer("2.0.0", Some("A")),
        payload: empty_payload(),
    });
    u.prepared = Some(package.clone());
    u.wake = Some(Arc::new(|| {}));
    u.auto_restart = true;
    u.spawn(None, |_, _| Err(UpdateError::Cancelled));
    settle(&mut u);

    assert!(matches!(u.status(), UpdateStatus::Ready(r) if r.version == "2.0.0"));
    assert!(Arc::ptr_eq(u.prepared.as_ref().unwrap(), &package));
    assert_eq!(u.take_install_result(), Some(false));
    assert_eq!(u.take_install_result(), None);
    u.sync_auto_restart();
    assert!(!u.waiting() && u.take_restart_request().is_none());
    u.advance();
    assert!(u.take_restart_request().is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn regular_quit_retries_a_pre_swap_failure_once_without_relaunching() {
    use crate::{app::AppState, platform::update_restart::InstallMode};
    use rune::{Env, Runtime};

    // 成功安装会记住说明，把整个 GUI 退出流程放在独立配置目录的进程里运行。
    const CHILD: &str = "ZHIJI_TEST_QUIT_AFTER_FAILED_SWAP";
    if std::env::var_os(CHILD).is_none() {
        let profile = tempfile::tempdir().unwrap();
        let name = std::thread::current().name().unwrap().to_owned();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture"])
            .env(CHILD, "1")
            .env("ZHIJI_CONFIG_DIR", profile.path())
            .status()
            .unwrap();
        assert!(child.success());
        assert!(profile.path().join("update-notes.json").exists());
        return;
    }

    for repair in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("知几.app");
        let (manifest, package, key) = signed_update_package(&installed);
        let (url, server) = test_update_server(vec![manifest, package]);
        let feed = transport::ReleaseFeed::fixture(url, key);
        let destination = installed.clone();
        let mut state = AppState::default();
        state.updates.feed = feed.clone();
        state.updates.wake = Some(Arc::new(|| {}));
        state.updates.status = UpdateStatus::Checking;
        state.updates.spawn(Some(CHECK_TIMEOUT), move |cancel, _| {
            transport::check(&feed, Ok(&destination), &cancel)
        });
        settle(&mut state.updates);
        assert_eq!(server.join().unwrap().len(), 2);
        // 合成进程使用临时应用包的 1.0.0 身份；本测试二进制本身的版本不同。
        let prepared = Arc::get_mut(state.updates.prepared.as_mut().unwrap()).unwrap();
        prepared.offer.update.current_version = "1.0.0".into();
        let PreparedPayload::Bundle(bundle) = &prepared.payload;
        let candidate = bundle.path().join("知几.app");
        let hold = bundle.path().join("hold.app");
        std::fs::rename(&candidate, &hold).unwrap();

        assert!(state.updates.resume_install(InstallMode::User));
        settle(&mut state.updates);
        assert_eq!(
            state.updates.status(),
            &UpdateStatus::Failed(UpdateError::InstallBeforeReplace)
        );
        assert_eq!(state.updates.take_install_result(), Some(false));
        assert!(state.updates.can_install_on_quit());
        if repair {
            std::fs::rename(&hold, &candidate).unwrap();
        }
        let mut rt = Runtime::new(
            state,
            crate::app::view::render,
            (1300.0, 800.0),
            Env::new(false, 1.0),
        );
        rt.frame(0.0);
        rt.update(AppState::request_quit);
        let deadline = Instant::now() + Duration::from_secs(4);
        while rt.state.updates.status() != &UpdateStatus::Installing {
            assert!(Instant::now() < deadline);
            rt.update(|s, tx| {
                s.poll(0.0, tx);
            });
            std::thread::yield_now();
        }
        assert!(rt.state.updates.installing_on_quit);
        settle(&mut rt.state.updates);
        rt.update(|s, tx| {
            s.poll(0.0, tx);
        });
        assert!(matches!(rt.shell_request, Some(rune::Shell::Quit)));
        assert!(rt.state.updates.pending.is_none());
        let info = std::fs::read_to_string(installed.join("Contents/Info.plist")).unwrap();
        assert!(info.contains(if repair { "2.0.0" } else { "1.0.0" }));
    }
    println!(
        "普通退出在替换前失败后静默尝试一次：故障仍在保留 1.0.0 并退出，修复后安装 2.0.0 并退出。"
    );
}

#[test]
fn viewing_notes_or_checking_with_downloads_off_keeps_the_staged_version() {
    for (action, automatic_download) in [
        (ReadyAction::Confirm, true),
        (ReadyAction::Confirm, false),
        (ReadyAction::Background, false),
    ] {
        let old = signed_offer("2.0.0", None);
        let newer = signed_offer("2.1.0", Some("仅适用于 B"));
        let mut u = Updates::with_status(UpdateStatus::Ready(old.details()));
        u.prepared = Some(Arc::new(Prepared {
            offer: old,
            payload: empty_payload(),
        }));
        u.auto_download = automatic_download;
        u.wake = Some(Arc::new(|| {}));
        u.status = UpdateStatus::Checking;
        u.recheck = Some(action);
        u.spawn(None, move |_, _| Ok(Outcome::Checked(Some(newer))));
        settle(&mut u);
        assert_eq!(u.confirm_open, action == ReadyAction::Confirm);
        assert!(
            matches!(u.status(), UpdateStatus::Ready(r) if r.version == "2.0.0" && r.notes.is_none())
        );
        u.confirm_open = false;
        assert!(u.can_install_on_quit());
        assert!(u.offer.is_none() && u.recheck.is_none() && !u.waiting());

        u.auto_download = false;
        u.checked_at = Some(Instant::now() - Duration::from_secs(600));
        assert!(!u.refresh_ready(ReadyAction::Restart(RestartTiming::WhenSafe)));
        assert!(u.pending.is_none());
    }
}

#[test]
fn same_version_recheck_fills_late_notes_for_display_and_install() {
    let old = signed_offer("2.0.0", None);
    let mut u = Updates::with_status(UpdateStatus::Checking);
    u.prepared = Some(Arc::new(Prepared {
        offer: old,
        payload: empty_payload(),
    }));
    u.wake = Some(Arc::new(|| {}));
    u.recheck = Some(ReadyAction::Confirm);
    let enriched = signed_offer("2.0.0", Some("补发的说明"));
    u.spawn(None, move |_, _| Ok(Outcome::Checked(Some(enriched))));
    settle(&mut u);
    assert!(u.confirm_open);
    assert_eq!(
        u.status.release().unwrap().notes.as_deref(),
        Some("补发的说明")
    );
    assert_eq!(
        u.prepared
            .as_ref()
            .unwrap()
            .offer
            .details()
            .notes
            .as_deref(),
        Some("补发的说明")
    );
}

#[test]
fn explicit_fetch_uses_the_newly_signed_version_even_with_automatic_downloads_off() {
    // 工作槽等待回收，可验证下一次真实下载的目标并在它启动前取消。
    let (release, wait) = mpsc::channel();
    let mut u = Updates {
        auto_download: false,
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    u.spawn(None, move |_, _| {
        wait.recv().unwrap();
        Err(UpdateError::Cancelled)
    });
    u.pending.as_mut().unwrap().retire();
    u.offer = Some(signed_offer("2.0.0", None));
    u.status = UpdateStatus::Checking;
    u.download_request = Some(DownloadRequest::DownloadAndRestart);
    u.finish_work(Ok(Outcome::Checked(Some(signed_offer("2.1.0", None)))));
    assert!(
        matches!(u.status(), UpdateStatus::Downloading { release,.. } if release.version == "2.1.0")
    );
    assert_eq!(u.offer.as_ref().unwrap().update.version, "2.1.0");
    u.cancel();
    release.send(()).unwrap();
    settle(&mut u);
}

#[test]
fn restarting_after_reading_notes_can_select_a_new_version_once() {
    let (release, wait) = mpsc::channel();
    let mut u = Updates {
        wake: Some(Arc::new(|| {})),
        prepared: Some(Arc::new(Prepared {
            offer: signed_offer("2.0.0", Some("A")),
            payload: empty_payload(),
        })),
        ..Updates::default()
    };
    let newer = signed_offer("2.1.0", Some("B"));
    u.status = UpdateStatus::Checking;
    u.recheck = Some(ReadyAction::Confirm);
    u.finish_work(Ok(Outcome::Checked(Some(newer.clone()))));
    assert!(matches!(u.status(), UpdateStatus::Ready(r) if r.version == "2.0.0"));
    u.confirm_open = false;
    // 即使刚读过说明，真正点击重启仍重新确认一次目标。阻塞槽避免测试发出外部请求。
    u.status = UpdateStatus::Checking;
    u.recheck = Some(ReadyAction::Restart(RestartTiming::WhenSafe));
    u.spawn(None, move |_, _| {
        wait.recv().unwrap();
        Err(UpdateError::Cancelled)
    });
    u.pending.as_mut().unwrap().retire();
    u.finish_work(Ok(Outcome::Checked(Some(newer.clone()))));
    assert!(
        matches!(u.status(), UpdateStatus::Downloading { release, .. } if release.version == "2.1.0")
    );
    assert!(
        u.prepared.is_none() && u.recheck == Some(ReadyAction::Restart(RestartTiming::WhenSafe))
    );
    u.pending.as_mut().unwrap().retire();
    release.send(()).unwrap();
    settle(&mut u);
    u.finish_work(Ok(Outcome::Downloaded {
        prepared: Prepared {
            offer: newer,
            payload: empty_payload(),
        },
        restart: false,
    }));
    assert!(u.take_restart_request().is_some());
    assert!(!u.refresh_ready(ReadyAction::Restart(RestartTiming::WhenSafe)));
    assert!(u.can_install_on_quit());
}

#[test]
fn restart_that_selected_its_own_target_never_rechecks_it_even_after_a_long_wait() {
    let mut u = Updates::default();
    let offer = signed_offer("2.0.0", None);
    u.prepared = Some(Arc::new(Prepared {
        offer,
        payload: empty_payload(),
    }));
    u.finish_recheck(ReadyAction::WhenIdle);
    u.checked_at = Some(Instant::now() - Duration::from_secs(600));
    assert!(u.waiting() && !u.requested_wait());
    assert!(!u.refresh_ready(ReadyAction::WhenIdle));
    assert!(!u.refresh_ready(ReadyAction::Restart(RestartTiming::WhenSafe)));
}

#[test]
fn resumed_download_matches_the_signed_length_and_exact_offset() {
    for (signed, length, expected) in [
        (None, None, None),
        (None, Some(60), Some(100)),
        (Some(120), Some(60), Some(120)),
    ] {
        let range = transport::parse_range(Some("bytes 40-99/*"), 40, signed, length).unwrap();
        assert_eq!(range.total, expected);
    }
    assert!(transport::parse_range(Some("bytes 40-99/*"), 40, None, Some(4)).is_none());

    assert!(transport::parse_range(Some("bytes 40-99/100"), 40, Some(100), None).is_some());
    for range in [
        None,
        Some("bytes 0-99/100"),
        Some("bytes 40-100/100"),
        Some("bytes 40-30/100"),
        Some("bytes 40-99/101"),
    ] {
        assert!(transport::parse_range(range, 40, Some(100), None).is_none());
    }
}

#[test]
fn fullscreen_holds_only_unattended_restarts() {
    let mut state = crate::app::AppState::default();
    state.updates.full_screen = true;
    state.updates.arm_restart(RestartWaitOrigin::Background);
    assert_eq!(state.restart_blocker(), Some("窗口正在全屏显示"));
    state
        .updates
        .arm_restart(RestartWaitOrigin::InstallResponse);
    assert_ne!(state.restart_blocker(), Some("窗口正在全屏显示"));
}
#[test]
fn a_rejected_feed_cannot_reuse_the_previous_download_offer() {
    let mut state = crate::app::AppState::default();
    state.updates.offer = Some(signed_offer("2.0.0", None));
    state.updates.status = UpdateStatus::Checking;
    state.updates.download_request = Some(DownloadRequest::DownloadAndRestart);
    let (manifest, _) = envelope("2.0.0", None);
    let (_, wrong_key) = envelope("2.0.0", None);
    state.updates.finish_work(transport::parse(
        &manifest,
        &wrong_key,
        &cargo_packager_updater::target().unwrap(),
        "1.0.0",
        Ok(Path::new("/unused")),
    ));
    assert_eq!(
        state.updates.status(),
        &UpdateStatus::Failed(UpdateError::Signature)
    );
    assert!(!state.updates.has_download_offer());
    assert!(!state.updates.retry_download());
    assert!(state.updates.prepared.is_none());
}

/// 创建已签名的测试清单、平台更新包和对应的测试公钥。
fn signed_update_package(installed: &Path) -> (Vec<u8>, Vec<u8>, String) {
    signed_package_with_resource(installed, &[])
}

fn signed_package_with_resource(_installed: &Path, resource: &[u8]) -> (Vec<u8>, Vec<u8>, String) {
    #[cfg(target_os = "macos")]
    let good = {
        use std::{fs, process::Command};
        let installed = _installed;
        let source = installed.with_file_name("candidate.app");
        for (bundle, version) in [(installed, "1.0.0"), (source.as_path(), "2.0.0")] {
            fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
            if bundle == source && !resource.is_empty() {
                fs::create_dir(bundle.join("Contents/Resources")).unwrap();
                fs::write(bundle.join("Contents/Resources/sample.bin"), resource).unwrap();
            }
            let info = format!(
                r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>zhiji</string><key>CFBundlePackageType</key><string>APPL</string><key>CFBundleIdentifier</key><string>com.matharts.zhiji</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
            );
            fs::write(bundle.join("Contents/Info.plist"), info).unwrap();
            fs::copy("/usr/bin/true", bundle.join("Contents/MacOS/zhiji")).unwrap();
            assert!(
                Command::new("/usr/bin/codesign")
                    .args(["--force", "--sign", "-"])
                    .arg(bundle)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::default(),
        ));
        tar.append_dir_all("知几.app", source).unwrap();
        tar.into_inner().unwrap().finish().unwrap()
    };
    #[cfg(not(target_os = "macos"))]
    let good = [b"isolated signed updater fixture".as_slice(), resource].concat();

    let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let key = STANDARD.encode(pair.pk.to_box().unwrap().to_string());
    let manifest = signed_manifest_for_asset(&pair, &good);
    (manifest, good, key)
}

fn signed_manifest_for_asset(pair: &minisign::KeyPair, bytes: &[u8]) -> Vec<u8> {
    let sign = |bytes: &[u8]| {
        STANDARD.encode(
            minisign::sign(None, &pair.sk, Cursor::new(bytes), None, None)
                .unwrap()
                .to_string(),
        )
    };
    let target = cargo_packager_updater::target().unwrap();
    let format = match std::env::consts::OS {
        "macos" => "app",
        "windows" => "nsis",
        _ => "appimage",
    };
    let payload = serde_json::json!({
        "version":"2.0.0", "target":target, "format":format, "size":bytes.len(), "signature":sign(bytes),
        "url":"https://github.com/matharts/zhiji/releases/download/v2.0.0/update.bin"
    }).to_string();
    serde_json::to_vec(&serde_json::json!({"payload":payload,"signature":sign(payload.as_bytes())}))
        .unwrap()
}

/// 每个请求返回队列中的下一个响应，同时保存真实请求顺序。
fn test_update_server(bodies: Vec<Vec<u8>>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    test_update_server_with_delays(
        bodies
            .into_iter()
            .map(|body| (body, Duration::ZERO))
            .collect(),
    )
}

fn test_update_server_with_delays(
    responses: Vec<(Vec<u8>, Duration)>,
) -> (String, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for (body, delay) in responses {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            requests.push(request.split_whitespace().nth(1).unwrap().to_string());
            for line in reader.lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            std::thread::sleep(delay);
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .unwrap();
            socket.write_all(&body).unwrap();
        }
        requests
    });

    (url, server)
}

/// 两次点击同一 A 位。隔离镜像第一次传等长坏包，第二次返回合法包；
/// 两轮都走发布清单验签、HTTP 下载、Minisign 验签以及平台准备流程。
#[test]
fn corrupted_signed_package_retries_in_place_through_verified_feed_and_download() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("知几.app");
    let (manifest, good, key) = signed_update_package(&installed);
    let mut bad = good.clone();
    bad[0] ^= 1;
    assert_bad_package_retries(
        &installed,
        [manifest.clone(), bad, manifest, good],
        key,
        UpdateError::PackageSignature,
        "签名校验失败",
    );
}

#[test]
#[cfg(target_os = "macos")]
fn signed_malformed_archive_and_broken_app_signature_both_offer_a_titlebar_retry() {
    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("知几.app");
    let (_, good, _) = signed_package_with_resource(&installed, b"original signed resource");
    let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
    let key = STANDARD.encode(pair.pk.to_box().unwrap().to_string());
    let valid = signed_manifest_for_asset(&pair, &good);

    let source = dir.path().join("candidate.app");
    std::fs::write(
        source.join("Contents/Resources/sample.bin"),
        b"changed after signing",
    )
    .unwrap();
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::default(),
    ));
    tar.append_dir_all("知几.app", source).unwrap();
    let damaged_app = tar.into_inner().unwrap().finish().unwrap();
    for (bad, error, reason) in [
        (
            b"not an archive".to_vec(),
            UpdateError::InvalidRelease,
            "解压或内容校验失败",
        ),
        (damaged_app, UpdateError::PackageSignature, "签名校验失败"),
    ] {
        let signed_bad = signed_manifest_for_asset(&pair, &bad);
        assert_bad_package_retries(
            &installed,
            [signed_bad, bad, valid.clone(), good.clone()],
            key.clone(),
            error,
            reason,
        );
    }
}

fn assert_bad_package_retries(
    installed: &Path,
    responses: [Vec<u8>; 4],
    key: String,
    error: UpdateError,
    reason: &str,
) {
    use crate::app::AppState;
    use rune::{Env, Runtime};
    let target = cargo_packager_updater::target().unwrap();
    let outcome = transport::parse(&responses[0], &key, &target, "1.0.0", Ok(installed)).unwrap();
    let (url, server) = test_update_server(responses.into());
    let feed = transport::ReleaseFeed::fixture(url, key);

    let mut state = AppState::default();
    state.updates = Updates {
        feed,
        auto_download: false,
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    state.updates.finish_work(Ok(outcome));
    let mut rt = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.4);
    let initial = rt.presented("titlebar-update").unwrap().0;
    for attempt in 1..=2 {
        let (x, y) = rt.find("titlebar-update").expect("原位提供更新入口");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert!(
            rt.state.updates.refreshing(),
            "attempt={attempt} status={:?} request={:?} hit={:?}",
            rt.state.updates.status(),
            rt.state.updates.download_request.is_some(),
            rt.element_at(x, y).and_then(|e| e.key().map(str::to_owned))
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while rt.state.updates.pending.is_some() {
            assert!(Instant::now() < deadline, "本地更新任务超时");
            rt.state.updates.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        rt.update(|_, tx| tx.instant());
        rt.frame(0.32);
        if attempt == 1 {
            assert!(
                matches!(rt.state.updates.status(), UpdateStatus::Failed(actual) if *actual == error)
            );
            assert!(rt.state.updates.prepared.is_none());
            assert!(!rt.state.updates.waiting());
            assert_eq!(rt.presented("titlebar-update").unwrap().0, initial);
            let pill = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("titlebar-update"))
                .unwrap();
            assert_eq!(pill.label.as_deref(), Some("更新"));
            let help = pill.help.unwrap();
            assert!(
                help.contains("2.0.0") && help.contains(reason) && help.contains("重新下载"),
                "{help}"
            );
            println!("坏包: 更新入口位置={initial:?}，标签=更新，提示={help}，无可安装包");
        }
    }
    let requests = server.join().unwrap();
    let latest = format!("/latest-{target}.json");
    assert_eq!(
        requests,
        [&latest, "/v2.0.0/update.bin", &latest, "/v2.0.0/update.bin"]
    );
    assert!(matches!(rt.state.updates.status(),UpdateStatus::Ready(r) if r.version=="2.0.0"));
    assert!(rt.state.updates.prepared.is_some() && rt.state.updates.waiting());
    println!("重试: {requests:?}，Ready 2.0.0，等待重启");
}

#[test]
fn restart_buttons_present_feedback_in_the_first_frame_and_cancel_keeps_the_draft() {
    use crate::{app::AppState, session::Action};
    use rune::{Env, Runtime};

    for (key, expected_label) in [
        ("update-confirm-restart", "正在更新…"),
        ("titlebar-update", "正在重启…"),
    ] {
        let mut state = AppState::default();
        state
            .workspace
            .apply(Action::Gender(zhiji_core::Gender::Female));
        state.updates = Updates::with_status(UpdateStatus::Ready(ReleaseDetails {
            version: "2.0.0".into(),
            notes: None,
        }));
        state.updates.auto_download = false;
        if key == "titlebar-update" {
            state.updates.arm_restart(RestartWaitOrigin::Background);
        } else {
            state.updates.confirm_open = true;
        }
        let mut rt = Runtime::with_text(
            state,
            crate::app::view::render,
            (1300.0, 800.0),
            Env::new(false, 1.0),
            crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
        );
        rt.frame(0.0);
        rt.frame(0.32);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        let (pill, _) = rt.presented("titlebar-update").unwrap();
        let elements = rt.elements();
        assert!(
            elements
                .iter()
                .any(|e| e.key.as_deref() == Some("titlebar-update")
                    && e.label.as_deref() == Some(expected_label))
        );
        assert!(
            elements
                .iter()
                .any(|e| e.text.as_deref() == Some(expected_label)
                    && e.rect[0] >= pill[0]
                    && e.rect[1] >= pill[1]
                    && e.rect[1] < pill[1] + pill[3]
                    && e.rect == e.visible)
        );
        assert!(rt.presented("document-unsaved").is_some());
        rt.state.restart_feedback_drawn();
        let (x, y) = rt.find("document-cancel").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert!(rt.state.document_modified());
        assert!(!rt.state.file_prompt_active());
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("titlebar-update")
                    && e.label.as_deref() == Some("查看更新"))
        );
        println!("点击 {key}，首帧 A 位显示「{expected_label}」，草稿取消后回到查看更新。");
    }
}

#[test]
fn confirming_restart_shows_the_whole_badge_in_its_first_visible_frame() {
    use crate::app::AppState;
    use rune::{Env, Runtime};

    for (width, show_badge) in [
        (650.0, false),
        (1300.0, false),
        (650.0, true),
        (1300.0, true),
    ] {
        let mut rt = Runtime::with_text(
            AppState::default(),
            crate::app::view::render,
            (width, 800.0),
            Env::new(false, 2.0),
            crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
        );
        rt.frame(0.0);
        assert!(rt.find("titlebar-update").is_none());
        rt.update(|state, tx| {
            state.updates = Updates::with_status(UpdateStatus::Ready(ReleaseDetails {
                version: "2.0.0".into(),
                notes: None,
            }));
            state.updates.show_badge = show_badge;
            state.updates.confirm_open = true;
            tx.instant();
        });
        rt.frame(0.05);
        if show_badge {
            let opacity = rt.presented("titlebar-update-entry").unwrap().1;
            assert!(opacity > 0.0 && opacity < 1.0);
        }
        let (x, y) = rt.find("update-confirm-restart").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);

        let elements = rt.elements();
        let badge = elements
            .iter()
            .find(|el| el.key.as_deref() == Some("titlebar-update"))
            .unwrap();
        assert_eq!(badge.label.as_deref(), Some("正在更新…"));
        assert_eq!(badge.visible, badge.rect, "窗口宽度 {width}");
        assert_eq!(rt.presented("titlebar-restart-entry").unwrap().1, 1.0);
        assert!(elements.iter().any(|el| {
            el.path.starts_with(&badge.path)
                && el.text.as_deref() == Some("正在更新…")
                && el.visible == el.rect
        }));
    }
}

#[test]
fn blocked_restart_returns_to_waiting_after_the_click_feedback_is_drawn() {
    use crate::app::AppState;
    use rune::{Env, Runtime};

    let mut state = AppState::default();
    state.updates = Updates::with_status(UpdateStatus::Ready(ReleaseDetails {
        version: "2.0.0".into(),
        notes: None,
    }));
    state.updates.observe_work(true);
    state.updates.observe_work(false);
    state.updates.confirm_open = true;
    let mut rt = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.32);
    let (x, y) = rt.find("update-confirm-restart").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let label = |rt: &Runtime<AppState>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("titlebar-update"))
            .unwrap()
            .label
            .unwrap()
    };
    assert!(rt.state.updates.waiting());
    assert_eq!(label(&rt), "正在更新…");
    rt.state.restart_feedback_drawn();
    rt.update(|s, tx| {
        s.poll(0.35, tx);
    });
    rt.frame(0.016);
    assert_eq!(label(&rt), "等待重启");
}

fn accept_download_request(
    listener: &std::net::TcpListener,
    offset: Option<usize>,
) -> std::net::TcpStream {
    accept_test_request(listener, "/v2.0.0/update.bin", offset)
}

fn accept_test_request(
    listener: &std::net::TcpListener,
    path: &str,
    offset: Option<usize>,
) -> std::net::TcpStream {
    use std::io::{BufRead, BufReader};

    let (stream, _) = listener.accept().unwrap();
    let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
    assert!(lines.next().unwrap().starts_with(&format!("GET {path} ")));
    let headers: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
    let range = headers
        .into_iter()
        .map(|line| line.to_ascii_lowercase())
        .find(|line| line.starts_with("range:"));
    assert_eq!(range, offset.map(|n| format!("range: bytes={n}-")));
    stream
}

#[test]
fn resume_after_disconnect_shows_recent_speed_before_http_headers() {
    use crate::app::AppState;
    use rune::{Env, Runtime};
    use std::io::Write;
    use std::net::TcpListener;

    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("知几.app");
    let mut resource = vec![0; 1024 * 1024];
    getrandom::fill(&mut resource).unwrap();
    let (manifest, bytes, key) = signed_package_with_resource(&installed, &resource);
    let target = cargo_packager_updater::target().unwrap();
    let Ok(Outcome::Checked(Some(offer))) =
        transport::parse(&manifest, &key, &target, "1.0.0", Ok(&installed))
    else {
        panic!("测试包签名清单无效")
    };
    let total = bytes.len();
    let split = total / 2;
    let next = total * 3 / 4;
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (advance, gate) = mpsc::channel();
    let (resuming, resumed_request) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let wait = || gate.recv_timeout(Duration::from_secs(12)).unwrap();
        let mut stream = accept_download_request(&listener, None);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        stream.write_all(&bytes[..split]).unwrap();
        wait();
        drop(stream); // 声明全长，只发半包，强制下一次走 HTTP Range。
        let mut stream = accept_download_request(&listener, Some(split));
        resuming.send(()).unwrap();
        wait(); // 客户端已开始续传，但暂时没有任何响应头或新字节。
        write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {split}-{}/*\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", total - 1, total - split).unwrap();
        stream.write_all(&bytes[split..next]).unwrap();
        wait();
        stream.write_all(&bytes[next..]).unwrap();
    });
    let mut state = AppState::default();
    state.updates.feed = transport::ReleaseFeed::fixture(url, key);
    state.updates.wake = Some(Arc::new(|| {}));
    state
        .updates
        .accept_offer(offer, Some(DownloadRequest::Download));
    assert!(
        matches!(
            &state.updates.pending.as_ref().unwrap().phase,
            PendingPhase::Running { deadline: None, .. }
        ),
        "持续收到字节的慢连接不应有下载总期限"
    );
    let mut rt = Runtime::new(
        state,
        crate::app::view::render,
        (1300.0, 800.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    let mut wait_label = |reconnecting: bool, received: usize| {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            rt.state.updates.poll();
            let hit = match rt.state.updates.status() {
                UpdateStatus::Downloading {
                    activity, percent, ..
                } if *percent == Some((received * 100 / total) as u8) => {
                    matches!(activity, DownloadActivity::Reconnecting) && reconnecting
                        || matches!(activity, DownloadActivity::Receiving(v) if *v > 0)
                            && !reconnecting
                }
                _ => false,
            };
            if hit {
                rt.update(|_, tx| tx.instant());
                rt.frame(0.016);
                return rt
                    .elements()
                    .into_iter()
                    .find(|e| {
                        e.rect[1] < 44.0
                            && e.text.as_deref().is_some_and(|s| {
                                s.contains("KB/s")
                                    || s.contains("MB/s")
                                    || s.contains("正在重新连接")
                            })
                    })
                    .expect("A 位可见文字")
                    .text
                    .unwrap();
            }
            assert!(
                Instant::now() < until,
                "等待 A 位超时: {:?}",
                rt.state.updates.status()
            );
            std::thread::sleep(Duration::from_millis(15));
        }
    };
    let before = wait_label(false, split);
    advance.send(()).unwrap();
    let backoff = wait_label(true, split);
    resumed_request
        .recv_timeout(Duration::from_secs(8))
        .unwrap();
    let headers_withheld = wait_label(false, split);
    advance.send(()).unwrap();
    let after = wait_label(false, next);
    advance.send(()).unwrap();
    server.join().unwrap();
    settle(&mut rt.state.updates);
    assert!(matches!(rt.state.updates.status(), UpdateStatus::Ready(_)));
    println!(
        "HTTP 续传 A 位: {before} → {backoff} → 请求已发、响应头未到: {headers_withheld} → 收到新字节: {after} → 验签就绪。Range: bytes={split}-，全长 {total} 字节。"
    );
}

#[test]
fn refused_range_restarts_immediately_and_permanent_http_error_returns_to_retry() {
    use std::io::Write;
    use std::net::TcpListener;

    for refusal in [
        "416 Range Not Satisfiable",
        "206 Partial Content\r\nContent-Range: bytes 3-4/128",
    ] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut initial = accept_download_request(&listener, None);
            initial
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 128\r\nConnection: close\r\n\r\n1234",
                )
                .unwrap();
            drop(initial);
            let mut resume = accept_download_request(&listener, Some(4));
            write!(
                resume,
                "HTTP/1.1 {refusal}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            drop(resume);
            let start = Instant::now();
            let mut full = accept_download_request(&listener, None);
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "不支持 Range 时应立即重取"
            );
            full.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        });
        let mut updates = Updates {
            feed: transport::ReleaseFeed::fixture(url, String::new()),
            wake: Some(Arc::new(|| {})),
            ..Updates::default()
        };
        updates.accept_offer(signed_offer("2.0.0", None), Some(DownloadRequest::Download));
        let deadline = Instant::now() + Duration::from_secs(5);
        while updates.pending.is_some() {
            updates.poll();
            if Instant::now() > deadline {
                updates.cancel();
                panic!("服务器已拒绝下载，应立即提供重试");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        server.join().unwrap();
        assert!(updates.retry_download());
        assert_eq!(updates.failure_detail.as_deref(), Some("HTTP 404"));
    }
}

#[test]
#[ignore = "实时时钟检查 30 秒无字节后的自动续传"]
fn a_stalled_http_body_is_resumed_after_thirty_seconds_without_bytes() {
    use std::io::Write;
    use std::net::TcpListener;

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut stream = accept_download_request(&listener, None);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 128\r\nConnection: close\r\n\r\n1234")
            .unwrap();
        let stalled = Instant::now();
        // 故意保持第一条 TCP 连接不关闭；客户端只能靠空闲读超时发起续传。
        let mut retry = accept_download_request(&listener, Some(4));
        let elapsed = stalled.elapsed();
        retry
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
        elapsed
    });
    let mut updates = Updates {
        feed: transport::ReleaseFeed::fixture(url, String::new()),
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    updates.accept_offer(signed_offer("2.0.0", None), Some(DownloadRequest::Download));
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut reconnecting = false;
    while updates.pending.is_some() {
        updates.poll();
        reconnecting |= matches!(
            updates.status(),
            UpdateStatus::Downloading {
                activity: DownloadActivity::Reconnecting,
                ..
            }
        );
        assert!(
            Instant::now() < deadline,
            "连接保持打开时，下载必须有无字节超时"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let elapsed = server.join().unwrap();
    assert!(reconnecting && elapsed >= Duration::from_secs(31) && updates.retry_download());
    println!(
        "真实 TCP 停滞后 {:.2} 秒收到带 Range 的第二次请求（含首次 2 秒退避）。",
        elapsed.as_secs_f64()
    );
}

#[test]
fn failed_api_lookup_keeps_retrying_the_direct_asset_and_records_source_errors() {
    use std::io::Write;
    use std::net::TcpListener;

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for (path, code) in [
            ("/v2.0.0/update.bin", "503 Service Unavailable"),
            ("/direct/update.bin", "429 Too Many Requests"),
            ("/api/tags/v2.0.0", "404 Not Found"),
            ("/direct/update.bin", "404 Not Found"),
        ] {
            let mut socket = accept_test_request(&listener, path, None);
            write!(
                socket,
                "HTTP/1.1 {code}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    let mut offer = signed_offer("2.0.0", None);
    offer.update.download_url = format!("{url}/direct/update.bin").parse().unwrap();
    let mut updates = Updates {
        feed: transport::ReleaseFeed::fixture(url, String::new()),
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    updates.accept_offer(offer, Some(DownloadRequest::Download));
    let deadline = Instant::now() + Duration::from_secs(12);
    while updates.pending.is_some() {
        assert!(Instant::now() < deadline, "等待各个本地来源的下载失败反馈");
        updates.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    let help = updates.failure_help("重试");
    assert!(updates.retry_download());
    assert!(
        help.contains("镜像：HTTP 503")
            && help.contains("GitHub API")
            && help.contains("HTTP 429")
            && help.contains("GitHub：HTTP 404"),
        "{help}"
    );
    server.join().unwrap();
    println!("下载失败时 A 位提示：{help}");
}

#[test]
fn cancelling_during_reconnection_prevents_the_next_request() {
    use std::io::Write;
    use std::net::TcpListener;

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let mut updates = Updates {
        feed: transport::ReleaseFeed::fixture(url, String::new()),
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    updates.accept_offer(signed_offer("2.0.0", None), Some(DownloadRequest::Download));
    let mut socket = accept_download_request(&listener, None);
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 128\r\nConnection: close\r\n\r\n1234")
        .unwrap();
    drop(socket);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !matches!(
        updates.status(),
        UpdateStatus::Downloading {
            activity: DownloadActivity::Reconnecting,
            ..
        }
    ) {
        assert!(Instant::now() < deadline);
        updates.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    updates.cancel();
    assert_eq!(updates.status(), &UpdateStatus::Idle);
    settle(&mut updates);
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn incomplete_chunk_framing_with_a_whole_corrupt_file_retries_from_zero() {
    use std::io::Write;
    use std::net::TcpListener;

    let dir = tempfile::tempdir().unwrap();
    let installed = dir.path().join("知几.app");
    let (manifest, good, key) = signed_update_package(&installed);
    let Ok(Outcome::Checked(Some(offer))) = transport::parse(
        &manifest,
        &key,
        &cargo_packager_updater::target().unwrap(),
        "1.0.0",
        Ok(&installed),
    ) else {
        panic!("签名清单应包含测试更新")
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut first = accept_download_request(&listener, None);
        let mut corrupt = good.clone();
        corrupt[0] ^= 1;
        write!(
            first,
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n",
            corrupt.len()
        )
        .unwrap();
        first.write_all(&corrupt).unwrap();
        first.write_all(b"\r\n").unwrap();
        drop(first); // 长度刚好，但 chunked 响应结束前断开，且签名不符。
        let mut retry = accept_download_request(&listener, None);
        write!(
            retry,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            good.len()
        )
        .unwrap();
        retry.write_all(&good).unwrap();
    });
    let mut updates = Updates {
        feed: transport::ReleaseFeed::fixture(url, key),
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    updates.accept_offer(offer, Some(DownloadRequest::Download));
    let deadline = Instant::now() + Duration::from_secs(6);
    while updates.pending.is_some() {
        assert!(Instant::now() < deadline);
        updates.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        matches!(updates.status(), UpdateStatus::Ready(_)),
        "{:?}",
        updates.status()
    );
    server.join().unwrap();
}

#[test]
fn completed_short_response_surfaces_retry_without_network_backoff() {
    let offer = signed_offer("2.0.0", None);
    let (url, server) = test_update_server(vec![vec![1, 2, 3]]);
    let mut updates = Updates {
        feed: transport::ReleaseFeed::fixture(url, String::new()),
        wake: Some(Arc::new(|| {})),
        ..Updates::default()
    };
    let started = Instant::now();
    updates.accept_offer(offer, Some(DownloadRequest::Download));
    settle(&mut updates);
    assert!(updates.retry_download());
    assert!(
        updates
            .failure_help("重新下载")
            .contains("与签名清单的长度不符")
    );
    assert!(updates.prepared.is_none());
    assert_eq!(server.join().unwrap(), ["/v2.0.0/update.bin"]);
    println!(
        "完整收到 3 字节但签名清单载明 128 字节，{:.1} ms 后原位提供重试。",
        started.elapsed().as_secs_f64() * 1000.
    );
}

#[test]
/// 纯状态流转在 deb 托管与手动检查之间产出明确副作用，不依赖后台线程。
fn pure_plan_check_and_deb_managed_policy() {
    let now = Instant::now();
    let mut u = Updates {
        next_check: Some(now + Duration::from_secs(60)),
        ..Updates::default()
    };
    assert!(matches!(u.plan_check_feed(None, true), Effect::None));
    assert!(u.next_check.is_none());
    assert_eq!(u.status(), &UpdateStatus::Idle);

    assert!(matches!(u.plan_check(true), Effect::None));
    assert_eq!(u.status(), &UpdateStatus::Failed(UpdateError::Unavailable));

    let mut u = Updates::default();
    assert!(matches!(
        u.plan_check(false),
        Effect::SpawnCheck { destination: None }
    ));
    assert_eq!(u.status(), &UpdateStatus::Checking);
    assert!(u.download_request == Some(DownloadRequest::ManualCheck));

    let offer = signed_offer("2.0.0", None);
    let mut retry_install = Updates {
        status: UpdateStatus::Failed(UpdateError::Install),
        prepared: Some(Arc::new(Prepared {
            offer,
            payload: empty_payload(),
        })),
        ..Updates::default()
    };
    assert!(matches!(
        retry_install.plan_check(false),
        Effect::SpawnCheck { destination: None }
    ));
    assert!(retry_install.recheck == Some(ReadyAction::Background));
}

#[test]
/// 就绪复查在 300 秒新鲜期内跳过重复请求，过期后产出清单复查副作用并设置界面超时。
fn pure_plan_refresh_ready_respects_freshness_and_emits_effect() {
    let now = Instant::now();
    let offer = signed_offer("2.0.0", Some("说明"));
    let expected_dest = offer.update.extract_path.clone();
    let mut u = Updates {
        status: UpdateStatus::Ready(offer.details()),
        prepared: Some(Arc::new(Prepared {
            offer,
            payload: empty_payload(),
        })),
        checked_at: Some(now),
        ..Updates::default()
    };
    u.arm_restart_at(RestartWaitOrigin::Background, now);

    let (started, effect) =
        u.plan_refresh_ready(ReadyAction::Confirm, now + Duration::from_secs(299));
    assert!(!started);
    assert!(matches!(effect, Effect::None));
    assert!(u.waiting());

    let after = now + Duration::from_secs(300);
    let (started, effect) = u.plan_refresh_ready(ReadyAction::Confirm, after);
    assert!(started);
    assert!(matches!(
        effect,
        Effect::SpawnCheck {
            destination: Some(dest)
        } if dest == expected_dest
    ));
    assert_eq!(u.status(), &UpdateStatus::Checking);
    assert_eq!(u.recheck_ui_until, Some(after + NOTES_DIALOG_WAIT));
    assert!(!u.waiting());

    u.prepared_for_restart = true;
    let (started, effect) =
        u.plan_refresh_ready(ReadyAction::Restart(RestartTiming::WhenSafe), after);
    assert!(!started);
    assert!(matches!(effect, Effect::None));
}

#[test]
/// 超时状态迁移区分就绪复查、下载前校验与普通网络检查。
fn pure_apply_timeout_distinguishes_recheck_download_and_network() {
    let now = Instant::now();
    let offer = signed_offer("2.0.0", None);

    let mut rechecking = Updates {
        status: UpdateStatus::Checking,
        prepared: Some(Arc::new(Prepared {
            offer,
            payload: empty_payload(),
        })),
        recheck: Some(ReadyAction::Confirm),
        recheck_ui_until: Some(now + NOTES_DIALOG_WAIT),
        ..Updates::default()
    };
    rechecking.apply_timeout(now);
    assert!(matches!(rechecking.status(), UpdateStatus::Ready(_)));
    assert!(rechecking.confirm_open);
    assert_eq!(rechecking.checked_at, Some(now));

    let mut dl_check = Updates {
        status: UpdateStatus::Checking,
        download_request: Some(DownloadRequest::Download),
        ..Updates::default()
    };
    dl_check.apply_timeout(now);
    assert_eq!(
        dl_check.status(),
        &UpdateStatus::Failed(UpdateError::Download)
    );
    assert_eq!(
        dl_check.retry_download_at,
        Some(now + DOWNLOAD_RETRY_INTERVAL)
    );
    assert_eq!(dl_check.failure_detail.as_deref(), Some("检查下载版本超时"));

    let mut net_check = Updates {
        status: UpdateStatus::Checking,
        download_request: Some(DownloadRequest::ManualCheck),
        ..Updates::default()
    };
    net_check.apply_timeout(now);
    assert_eq!(
        net_check.status(),
        &UpdateStatus::Failed(UpdateError::Network)
    );
    assert!(net_check.retry_download_at.is_none());
}

#[test]
/// 纯工作结果归并与定时唤醒计算完全由显式时间点驱动。
fn pure_apply_work_result_and_next_wake_at_are_deterministic() {
    let now = Instant::now();
    let now_secs = 1_700_000_000;
    let offer = signed_offer("2.1.0", Some("变更"));

    let mut manual = Updates {
        auto_download: false,
        status: UpdateStatus::Checking,
        ..Updates::default()
    };
    let effect = manual.apply_work_result(Ok(Outcome::Checked(Some(offer.clone()))), now, now_secs);
    assert!(matches!(effect, Effect::None));
    assert!(matches!(manual.status(), UpdateStatus::Available(r) if r.version == "2.1.0"));

    let mut auto = Updates {
        auto_download: true,
        status: UpdateStatus::Checking,
        ..Updates::default()
    };
    let effect = auto.apply_work_result(Ok(Outcome::Checked(Some(offer))), now, now_secs);
    assert!(matches!(
        effect,
        Effect::SpawnDownload { restart: false, .. }
    ));
    assert!(matches!(auto.status(), UpdateStatus::Downloading { .. }));

    let mut wake_state = Updates {
        next_check: Some(now + Duration::from_secs(120)),
        snooze_feedback: Some(now + Duration::from_secs(3)),
        hidden_until: now_secs + 10,
        ..Updates::default()
    };
    assert_eq!(
        wake_state.next_wake_at(now, now_secs),
        Some(Duration::from_secs(3))
    );
    wake_state.snooze_feedback = None;
    assert_eq!(
        wake_state.next_wake_at(now, now_secs),
        Some(Duration::from_secs(10))
    );
}
