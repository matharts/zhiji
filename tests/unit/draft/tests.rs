use super::document::VERSION;
use super::format::{DraftComment, DraftMarkKind};
use super::*;
use crate::annotation::{Ink, Mark, MarkKind, Marking, Tool, ValidationError, Weight};
use crate::color::Rgb;
use crate::session::{Action, DateChartInput, Session, Visibility};
use crate::workspace::{ValidatedWorkspaceContent, Workspace};
use rune::Phase;
use std::sync::{Arc, Mutex};
use zhiji_core::{Branch, Gender, Month, StarId, Stem, Transformation};

#[test]
fn restart_save_error_survives_timeout_without_blocking_external_files() {
    let mut store = DraftState::default();
    store.fail(WorkKind::Save, DraftError::TooLarge);
    assert!(store.restart_save_feedback().is_none());
    store.mark_feedback_before_restart();
    assert!(matches!(
        store.restart_save_feedback(),
        Some((FeedbackKind::Failure, reason)) if reason.contains("删减")
    ));
    store.feedback.as_mut().unwrap().until = Instant::now() - Duration::from_secs(1);
    assert!(!store.expire_feedback());
    assert!(!store.holds_external_open());
    assert!(store.restart_save_feedback().is_some());
    store.clear_feedback();
    assert!(store.restart_save_feedback().is_none());
}

/// 有界等待草稿后台操作结束。
fn wait(store: &mut DraftState) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while store.is_working() {
        store.poll();
        assert!(Instant::now() < deadline, "draft worker timed out");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
/// 保存结果和线程异常在首次唤醒时均可读取，工作线程退出尚可等待。
fn save_result_is_readable_before_the_worker_exits() {
    for panics in [false, true] {
        let (notify, notified) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let released = Mutex::new(released);
        let wake: Waker = Arc::new(move || {
            let _ = notify.send(());
            let _ = released.lock().unwrap().recv();
        });
        let snapshot = Workspace::with_input(Default::default()).draft_snapshot();
        let mut store = DraftState::default();
        store.start_save(snapshot, Some(wake), move || {
            assert!(!panics, "simulated draft worker panic");
            Ok(SaveResult::Saved {
                path: PathBuf::from("test.ziwei"),
                fingerprint: blake3::hash(b"test"),
                version: VERSION,
                meta: None,
            })
        });

        notified.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(store.poll());
        assert!(!store.is_working());
        let expected = if panics {
            assert!(store.feedback().unwrap().1.contains("命例处理任务异常"));
            SaveOutcome::Failed
        } else {
            SaveOutcome::Saved
        };
        assert_eq!(store.take_save_outcome(), Some(expected));
        release.send(()).unwrap();
    }
}

/// 创建含排盘、飞宫和标注的完整样例。
fn example() -> (Session, Marking) {
    let mut session = Session::with_input(crate::scenes::sample_input(false));
    session.apply(Action::Toggle(Visibility::Palace));
    session
        .palette_mut()
        .set_color(Transformation::B, Rgb(18, 52, 86));
    session.palette_mut().set_opacity(Transformation::C, 117);
    session.toggle_flying("寅".parse().unwrap());
    let mut marking = Marking::default();
    marking.select(Tool::Highlighter);
    marking.gesture(Phase::Down, false, [100.0, 100.0]);
    marking.gesture(Phase::Move, false, [120.0, 130.0]);
    marking.gesture(Phase::Up, false, [160.0, 150.0]);
    marking.set_ink(Ink::Custom(18, 52, 86));
    marking.select(Tool::Text);
    marking.gesture(Phase::Down, false, [320.0, 320.0]);
    marking.gesture(Phase::Up, false, [320.0, 320.0]);
    marking.text_edit().replace_text("命宫\n重点");
    marking.commit_text();
    marking.toggle_visibility();
    (session, marking)
}

/// 将已校验恢复结果安装到测试工作区。
fn install(content: ValidatedWorkspaceContent) -> Workspace {
    let mut workspace = Workspace::with_input(Default::default());
    workspace.restore(content);
    workspace
}

/// 模拟应用层先恢复工作区，再提交对应的文件身份。
fn apply_opened(store: &mut DraftState, workspace: &mut Workspace, draft: OpenedDraft) {
    let (content, path, fingerprint, version) = draft.into_parts();
    workspace.restore(content);
    store.accept_opened(path, fingerprint, version, workspace.draft_snapshot());
}

#[test]
/// 验证草稿往返保留命盘、显示、飞宫及可编辑标注。
fn draft_round_trip_preserves_chart_display_flying_and_editable_marks() {
    let (session, marking) = example();
    let bytes = serde_json::to_vec(&Draft::capture(&session, &marking)).unwrap();
    let mut restored = install(
        serde_json::from_slice::<Draft>(&bytes)
            .unwrap()
            .decode_content()
            .unwrap(),
    );
    assert_eq!(restored.session().chart(), session.chart());
    assert_eq!(restored.session().display(), session.display());
    assert_eq!(restored.session().palette(), session.palette());
    assert_eq!(restored.session().view().flying, session.view().flying);
    assert_eq!(restored.marking_for_test().marks(), marking.marks());
    assert!(!restored.marking_for_test().visible());
    let editable = restored.marking_mut_for_test();
    editable.toggle_visibility();
    assert!(editable.select_at([120.0, 130.0]));
    assert!(editable.nudge_selected([5.0, 0.0]));
    editable.undo();
    assert_eq!(editable.marks(), marking.marks());
}

#[test]
/// 不合法的取数回填保留原盘，下一次保存仍可重新打开。
fn invalid_date_birth_pair_leaves_the_original_draft_reopenable() {
    let (session, marking) = example();
    let mut workspace = install(Draft::capture(&session, &marking).decode_content().unwrap());
    let original = workspace.draft_snapshot();
    workspace.edit_colors().open_color(Transformation::A);
    workspace.apply_date_input(DateChartInput {
        gender: Gender::Female,
        stem: "甲".parse().unwrap(),
        branch: "丑".parse().unwrap(),
        ziwei: "亥".parse().unwrap(),
        month: Month::new(8).unwrap(),
        hour: "午".parse().unwrap(),
    });

    assert!(workspace.matches_draft(&original));
    assert_eq!(workspace.session().chart(), session.chart());
    assert!(workspace.color_editor().active_target().is_some());
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("same-chart.ziwei");
    let saved = Draft::from_snapshot(workspace.capture_draft());
    assert!(matches!(
        save_checked(saved, path.clone(), None),
        Ok(SaveResult::Saved { .. })
    ));
    let reopened = install(open_file(path).unwrap().into_parts().0);
    assert!(reopened.matches_draft(&original));
    assert_eq!(reopened.session().chart(), session.chart());
}

#[test]
/// 按六十甲子枚举的合法集合，核对手动选择、取数和草稿读写的配对规则。
fn date_input_manual_choices_and_drafts_accept_the_same_sixty_pairs() {
    let mut cycle_pairs = [[false; 12]; 10];
    for cycle_index in 0..60 {
        let pair = zhiji_calendar::Ganzhi::new(cycle_index).unwrap();
        cycle_pairs[usize::from(pair.stem())][usize::from(pair.branch())] = true;
    }
    for stem_index in 0..10 {
        let stem = Stem::from_index(stem_index).unwrap();
        let mut partial = Session::default();
        assert!(partial.apply(Action::Stem(stem)));
        assert!(partial.input().branch.is_none());
        let partial_draft = Draft::capture(&partial, &Marking::default());
        assert!(partial_draft.validate_for_save().is_ok());
        assert!(partial_draft.decode_content().is_ok());

        for branch_index in 0..12 {
            let branch = Branch::from_index(branch_index).unwrap();
            let expected = cycle_pairs[usize::from(stem_index)][usize::from(branch_index)];

            let mut manual = Session::default();
            assert!(manual.apply(Action::Stem(stem)));
            assert_eq!(manual.apply(Action::Branch(branch)), expected);

            let mut date = Session::default();
            date.apply_date_input(DateChartInput {
                gender: Gender::Female,
                stem,
                branch,
                ziwei: branch,
                month: Month::new(1).unwrap(),
                hour: branch,
            });
            assert_eq!(date.input().branch, expected.then_some(branch));

            let mut draft = Draft::capture(&manual, &Marking::default());
            draft.input.branch = Some(branch_index);
            assert_eq!(draft.validate_for_save().is_ok(), expected);
            assert_eq!(draft.decode_content().is_ok(), expected);
        }
    }
}

#[test]
/// 将分数坐标的矩形和画笔拖到盘边，再保存并恢复完整标注。
fn draft_round_trips_marks_resized_to_the_chart_edge() {
    use crate::annotation::MarkKind;
    use crate::chart::SIZE;

    let directory = tempfile::tempdir().unwrap();
    let session = Session::default();
    let original_corner = [620.0_f32.next_up(), 150.0];
    let chart_edge = [SIZE, original_corner[1]];

    for tool in [Tool::Rectangle, Tool::Pen] {
        let mut marking = Marking::default();
        marking.select(tool);
        marking.gesture(Phase::Down, false, [610.0, 120.0]);
        marking.gesture(Phase::Move, false, [615.0, 135.0]);
        marking.gesture(Phase::Up, false, original_corner);
        marking.select(Tool::Select);
        assert!(marking.select_index(0));
        marking.gesture(Phase::Down, false, original_corner);
        marking.gesture(Phase::Move, false, chart_edge);
        marking.gesture(Phase::Up, false, chart_edge);

        let path = directory.path().join(format!("{tool:?}.ziwei"));
        let saved = save_checked(Draft::capture(&session, &marking), path.clone(), None)
            .unwrap_or_else(|error| panic!("resized {tool:?} could not be saved: {error:?}"));
        assert!(matches!(saved, SaveResult::Saved { .. }));
        let opened = open_file(path).unwrap();
        let restored = install(opened.into_parts().0);
        assert_eq!(restored.marking_for_test().marks(), marking.marks());
        let corner = match &marking.marks()[0].kind {
            MarkKind::Rectangle(_, corner) => *corner,
            MarkKind::Pen(points) => *points.last().unwrap(),
            kind => panic!("unexpected annotation: {kind:?}"),
        };
        assert_eq!(corner, chart_edge, "{tool:?}");
    }
}

#[test]
/// 验证独立保存的 v4 样例仍可读取和往返。
fn previously_saved_v4_draft_remains_readable_and_round_trips() {
    let bytes = include_bytes!("../../fixtures/draft/v4-before-validation.ziwei");
    let mut expected: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    let (restored, version) = Draft::decode_bytes(bytes).unwrap();
    assert_eq!(version, 4);
    let mut workspace = install(restored);
    assert_eq!(
        workspace.session().input().gender,
        zhiji_core::Gender::Female
    );
    assert_eq!(workspace.session().input().stem, Stem::from_index(0));
    assert!(workspace.session().input().branch.is_none());
    assert!(!workspace.session().display().stem);
    assert!(matches!(
        workspace.marking_for_test().marks()[0].kind,
        crate::annotation::MarkKind::Rectangle(..)
    ));
    let saved = Draft::from_snapshot(workspace.capture_draft());
    let saved: serde_json::Value =
        serde_json::from_slice(&serde_json::to_vec_pretty(&saved).unwrap()).unwrap();
    expected["version"] = serde_json::json!(VERSION);
    assert_eq!(saved, expected);
}

#[test]
fn v4_opens_omitted_nullable_fields_and_writes_explicit_nulls() {
    let fixture = include_bytes!("../../fixtures/draft/v4-before-validation.ziwei");
    let mut expected: serde_json::Value = serde_json::from_slice(fixture).unwrap();
    expected["input"]["stem"] = serde_json::Value::Null;
    let mut sparse = expected.clone();
    sparse.as_object_mut().unwrap().remove("flying");
    sparse["input"]
        .as_object_mut()
        .unwrap()
        .retain(|_, value| !value.is_null());

    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("sparse.ziwei");
    let output = directory.path().join("saved.ziwei");
    std::fs::write(&input, serde_json::to_vec(&sparse).unwrap()).unwrap();
    let mut workspace = install(open_file(input).unwrap().into_parts().0);
    let draft = Draft::from_snapshot(workspace.capture_draft());
    assert!(matches!(
        save_checked(draft, output.clone(), None).unwrap(),
        SaveResult::Saved { .. }
    ));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(output).unwrap()).unwrap();
    expected["version"] = serde_json::json!(VERSION);
    assert_eq!(saved, expected);
}

#[test]
/// 历史命宫数值原样优先，重选月时后改用已支持的空值推算，写回为当前 v5 版本。
fn v4_main_round_trips_until_month_or_hour_is_reselected() {
    let fixture = include_bytes!("../../fixtures/draft/v4-before-validation.ziwei");
    for stored_main in [None, Some(2), Some(6)] {
        let mut archived: serde_json::Value = serde_json::from_slice(fixture).unwrap();
        archived["input"]["month"] = 1.into();
        archived["input"]["hour"] = 0.into();
        archived["input"]["main"] = serde_json::json!(stored_main);
        archived["input"]["decade"] = 8.into();
        let (decoded, version) =
            Draft::decode_bytes(&serde_json::to_vec(&archived).unwrap()).unwrap();
        assert_eq!(version, 4);
        let mut workspace = install(decoded);
        assert_eq!(
            workspace.session().input().main,
            stored_main.and_then(Branch::from_index)
        );
        assert_eq!(
            workspace.session().chart().main,
            Branch::from_index(stored_main.unwrap_or(2))
        );
        assert_eq!(workspace.session().chart().decade, Branch::from_index(8));
        let snapshot = Draft::from_snapshot(workspace.capture_draft());
        let saved: serde_json::Value =
            serde_json::from_slice(&serde_json::to_vec(&snapshot).unwrap()).unwrap();
        archived["version"] = serde_json::json!(VERSION);
        assert_eq!(saved, archived);

        workspace.apply(Action::Month(Month::new(2).unwrap()));
        let saved = Draft::from_snapshot(workspace.capture_draft());
        assert!(saved.input.main.is_none());
        assert_eq!(saved.version, VERSION);
        assert!(saved.validate_for_save().is_ok());
        let reopened = install(saved.decode_content().unwrap());
        assert_eq!(reopened.session().chart().main, Branch::from_index(3));
        assert_eq!(reopened.session().chart().decade, Branch::from_index(3));
    }
}

#[test]
/// 拒绝无法定位、空白主题、过长正文、无效组内标注和未知批注字段。
fn draft_rejects_invalid_comment_data_on_read_and_save() {
    let (session, marking) = example();
    for comment in [
        serde_json::json!({"position": [-1.0, 40.0], "title": "财富", "body": "判断"}),
        serde_json::json!({"position": [10.0, 40.0], "title": " ", "body": "判断"}),
        serde_json::json!({"position": [10.0, 40.0], "title": "财富", "body": "中".repeat(4001)}),
        serde_json::json!({"position": [10.0, 40.0], "title": "财富", "body": "判断", "marks": [
            {"ink": "Indigo", "weight": "Medium", "stroke_width": 2.5,
             "kind": {"Rectangle": [[-1.0, 40.0], [40.0, 60.0]]}}
        ]}),
    ] {
        let mut data = serde_json::to_value(Draft::capture(&session, &marking)).unwrap();
        data["comments"] = serde_json::json!([comment]);
        let invalid = serde_json::from_value::<Draft>(data).unwrap();
        assert!(invalid.validate_for_save().is_err());
        assert!(invalid.decode_content().is_err());
    }
    let mut data = serde_json::to_value(Draft::capture(&session, &marking)).unwrap();
    data["comments"] = serde_json::json!([
        {"position": [10.0, 40.0], "title": "财富", "body": "判断", "extra": 1}
    ]);
    assert!(serde_json::from_value::<Draft>(data).is_err());
}

#[test]
/// 验证保存的飞宫保持原样直到输入变化。
fn saved_flying_is_preserved_until_input_changes() {
    let (session, marking) = example();
    let selected = session.view().flying.unwrap();
    let palace_stem = session
        .chart()
        .palaces
        .iter()
        .find(|palace| palace.branch == selected.branch)
        .unwrap()
        .stem
        .unwrap();
    let saved_stem = Stem::from_index((palace_stem.index() + 1) % 10).unwrap();
    let saved_stars = saved_stem.transformed_star_ids();
    assert_ne!(saved_stars, selected.stars);
    let dir = tempfile::tempdir().unwrap();

    {
        let version = VERSION;
        let mut draft = Draft::capture(&session, &marking);
        draft.version = version;
        draft.flying.as_mut().unwrap().stars = saved_stem.transformed_stars().map(str::to_owned);
        let path = dir.path().join(format!("flying-v{version}.ziwei"));
        std::fs::write(&path, serde_json::to_vec(&draft).unwrap()).unwrap();

        let restored = open_file(path.clone()).unwrap();
        let mut restored = install(restored.into_parts().0);
        assert_eq!(restored.session().view().flying.unwrap().stars, saved_stars);
        restored.apply(Action::Stem(restored.session().input().stem.unwrap()));
        restored.apply(Action::Toggle(Visibility::Palace));
        assert_eq!(restored.session().view().flying.unwrap().stars, saved_stars);

        restored.apply(Action::Toggle(Visibility::LocationStars));
        assert_eq!(restored.session().view().flying, Some(selected));
    }
}

#[test]
/// v4 四化星名按旧拼写往返，即使界面用字不同也保留顺序与重复项。
fn v4_flying_names_round_trip_with_stable_star_ids() {
    use StarId::*;

    let (session, marking) = example();
    let mut json = serde_json::to_value(Draft::capture(&session, &marking)).unwrap();
    let cases = [
        (
            [Ziwei, Tianji, Taiyang, Wuqu],
            ["紫微", "天機", "太陽", "武曲"],
        ),
        (
            [Tiantong, Lianzhen, Taiyin, Tanlang],
            ["天同", "廉貞", "太陰", "貪狼"],
        ),
        (
            [Jumen, Tianliang, Pojun, Zuofu],
            ["巨門", "天梁", "破軍", "左辅"],
        ),
        (
            [Youbi, Wenchang, Wenqu, Youbi],
            ["右弼", "文昌", "文曲", "右弼"],
        ),
    ];
    for (ids, names) in cases {
        json["flying"]["stars"] = serde_json::json!(names);
        let draft = serde_json::from_value::<Draft>(json.clone()).unwrap();
        let mut workspace = install(draft.decode_content().unwrap());
        assert_eq!(workspace.session().view().flying.unwrap().stars, ids);
        let _variant = crate::i18n::scope(crate::i18n::ChineseVariant::Traditional);
        let saved = Draft::from_snapshot(workspace.capture_draft());
        assert!(saved.validate_for_save().is_ok());
        assert_eq!(
            serde_json::to_value(saved).unwrap()["flying"],
            json["flying"]
        );
    }

    for invalid in ["廉贞", "左輔", "天府", "未知星曜"] {
        json["flying"]["stars"][0] = invalid.into();
        let draft = serde_json::from_value::<Draft>(json.clone()).unwrap();
        assert!(matches!(
            draft.validate_for_save(),
            Err(DraftError::InvalidFlyingStars)
        ));
        assert!(matches!(
            draft.decode_content(),
            Err(DraftError::InvalidFlyingStars)
        ));
    }
}

#[test]
/// 验证覆盖文件和替换会话均需明确确认。
fn save_does_not_overwrite_until_confirmed_and_open_is_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft.ziwei");
    std::fs::write(&path, b"original").unwrap();
    let (session, marking) = example();
    let mut store = DraftState::default();
    assert!(store.begin_save(DraftSnapshot::for_test(&session, &marking)));
    store.save_answer(Ok(Some(path.clone())), None);
    wait(&mut store);
    assert!(matches!(
        store.confirmation(),
        Some(Confirmation::ReplaceFile(_))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    assert!(store.take_save_outcome().is_none());
    store.confirm(false, None);
    assert_eq!(store.take_save_outcome(), Some(SaveOutcome::Cancelled));
    assert!(store.feedback().is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    assert!(store.begin_save(DraftSnapshot::for_test(&session, &marking)));
    store.save_answer(Ok(Some(path.clone())), None);
    wait(&mut store);
    store.confirm(true, None);
    wait(&mut store);
    assert_eq!(store.take_save_outcome(), Some(SaveOutcome::Saved));
    assert_ne!(std::fs::read(&path).unwrap(), b"original");
    assert!(store.begin_open());
    store.open_answer(Ok(Some(path)), None);
    wait(&mut store);
    assert!(matches!(
        store.confirmation(),
        Some(Confirmation::ReplaceSession)
    ));
    let opened = store.confirm(true, None).unwrap();
    assert!(store.feedback().is_none());
    let mut restored = Workspace::with_input(Default::default());
    apply_opened(&mut store, &mut restored, opened);
    assert_eq!(restored.marking_for_test().marks(), marking.marks());
    assert_eq!(restored.session().chart(), session.chart());
    assert!(!store.is_modified(&restored));
}

#[test]
/// 验证确认操作不会丢弃无关在途保存。
fn confirmation_does_not_discard_an_unrelated_save_in_progress() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("draft.ziwei");
    let (session, marking) = example();
    let mut store = DraftState::default();
    assert!(store.begin_save(DraftSnapshot::for_test(&session, &marking)));
    for accept in [false, true] {
        assert!(store.confirm(accept, None).is_none());
        assert!(store.is_busy());
    }

    store.save_answer(Ok(Some(path.clone())), None);
    assert!(store.is_saving());
    for accept in [false, true] {
        assert!(store.confirm(accept, None).is_none());
        assert!(store.is_saving());
    }
    wait(&mut store);
    assert!(matches!(store.feedback(), Some((true, _))));
    assert!(path.is_file());
}

#[test]
/// 验证无效或未来格式在替换会话前被拒绝。
fn invalid_or_future_drafts_are_rejected_before_session_replacement() {
    let (session, marking) = example();
    for version in [1, 2, 3] {
        let mut old = Draft::capture(&session, &marking);
        old.version = version;
        assert!(
            matches!(old.decode_content(), Err(DraftError::UnsupportedVersion(value)) if value == version)
        );
    }
    let mut unknown = serde_json::to_value(Draft::capture(&session, &marking)).unwrap();
    unknown["birth"] = serde_json::json!({});
    assert!(serde_json::from_value::<Draft>(unknown).is_err());
    let mut future = Draft::capture(&session, &marking);
    future.version = VERSION + 1;
    assert!(
        matches!(future.decode_content(), Err(DraftError::UnsupportedVersion(value)) if value == VERSION + 1)
    );
    let mut invalid = Draft::capture(&session, &marking);
    invalid.input.month = Some(99);
    assert!(matches!(
        invalid.decode_content(),
        Err(DraftError::InvalidInput)
    ));
    let mut invalid = Draft::capture(&session, &marking);
    invalid.input.branch = Some(1);
    assert!(matches!(
        invalid.validate_for_save(),
        Err(DraftError::BirthPair)
    ));
    assert!(matches!(
        invalid.decode_content(),
        Err(DraftError::BirthPair)
    ));
    let mut invalid = Draft::capture(&session, &marking);
    invalid.input.stem = None;
    assert!(matches!(
        invalid.decode_content(),
        Err(DraftError::BirthPair)
    ));
    let mut invalid = Draft::capture(&session, &marking);
    invalid.marks[0].stroke_width = f32::INFINITY;
    assert!(invalid.decode_content().is_err());
    let mut invalid = Draft::capture(&session, &marking);
    invalid.input.month = Some(99);
    invalid.marks[0].stroke_width = f32::INFINITY;
    assert!(matches!(
        invalid.decode_content(),
        Err(DraftError::Annotations(ValidationError::InvalidStroke))
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.ziwei");
    std::fs::write(&path, b"not json").unwrap();
    let mut store = DraftState::default();
    assert!(store.begin_open());
    store.open_answer(Ok(Some(path)), None);
    wait(&mut store);
    assert!(store.confirmation().is_none());
    let (ok, message) = store.feedback().unwrap();
    assert!(!ok);
    assert!(message.contains("无效的命例"));
    let _locale = crate::i18n::scope(crate::i18n::ChineseVariant::Traditional);
    assert!(crate::i18n::message(message).contains("無效的命例"));
}

#[test]
/// 默认草稿诊断只保留错误类别，不复制私人路径、日期或批注文字。
fn default_draft_diagnostics_exclude_private_payloads() {
    const SECRET: &str = "/Users/private/2026-12-06 私人批注";
    let decode = serde_json::from_str::<serde_json::Value>(SECRET).unwrap_err();
    for (error, expected) in [
        (
            DraftError::Decode(decode),
            "draft save failed reason=decode kind=Syntax",
        ),
        (
            DraftError::Comments(SECRET),
            "draft save failed reason=invalid_comments",
        ),
        (
            DraftError::Annotations(ValidationError::TextTooLong),
            "draft save failed reason=invalid_annotations kind=TextTooLong",
        ),
        (
            DraftError::Panicked,
            "draft save failed reason=worker_panicked",
        ),
    ] {
        let line = crate::diagnostics::DiagnosticEvent::DraftFailed {
            operation: crate::diagnostics::DraftOperation::Save,
            failure: error.diagnostic(),
        }
        .line();
        assert!(line.contains(expected));
        assert!(!line.contains(SECRET));
        assert!(!line.contains("/Users/private"));
        assert!(!line.contains("2026-12-06"));
    }
}

#[test]
/// 验证嵌套草稿数据拒绝未知字段。
fn unknown_fields_in_nested_draft_data_are_rejected() {
    let (session, marking) = example();
    let draft = serde_json::to_value(Draft::capture(&session, &marking)).unwrap();
    for path in ["/display", "/palette", "/marks/0", "/marks/1/kind/Text"] {
        let mut unknown = draft.clone();
        unknown
            .pointer_mut(path)
            .and_then(serde_json::Value::as_object_mut)
            .unwrap_or_else(|| panic!("missing draft object: {path}"))
            .insert("unknown".into(), serde_json::json!(true));
        assert!(
            serde_json::from_value::<Draft>(unknown).is_err(),
            "unknown field was accepted at {path}"
        );
    }
}

#[test]
/// 验证保存面板返回前已冻结内容。
fn save_captures_content_before_the_user_finishes_the_dialog() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("frozen.ziwei");
    let (session, mut marking) = example();
    let saved_marks = marking.marks().to_vec();
    let mut store = DraftState::default();
    assert!(store.begin_save(DraftSnapshot::for_test(&session, &marking)));
    marking.clear();
    store.save_answer(Ok(Some(path.clone())), None);
    wait(&mut store);
    let restored: Draft = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let restored = install(restored.decode_content().unwrap());
    assert_eq!(restored.marking_for_test().marks(), saved_marks);
    assert!(marking.marks().is_empty());
}

#[test]
/// 验证无法恢复的标注不会写入目标。
fn saving_unreadable_annotations_fails_without_touching_the_target() {
    let directory = tempfile::tempdir().unwrap();
    let session = Session::with_input(Default::default());
    let mut marking = Marking::default();
    // 绕过编辑入口验证写盘仍会拒绝无效标注。
    marking.restore(
        vec![Mark {
            ink: Ink::Indigo,
            weight: Weight::Medium,
            stroke_width: 2.5,
            kind: MarkKind::Text {
                origin: [200.0, 200.0],
                value: "中".repeat(33_334),
                size: 18.0,
            },
        }],
        true,
    );
    let original = marking.marks().to_vec();
    assert_eq!(original.len(), 1);

    for existing in [false, true] {
        let path = directory.path().join(format!("{existing}.ziwei"));
        if existing {
            std::fs::write(&path, b"existing").unwrap();
        }
        let mut store = DraftState::default();
        assert!(store.begin_save(DraftSnapshot::for_test(&session, &marking)));
        store.save_answer(Ok(Some(path.clone())), None);
        wait(&mut store);
        assert!(matches!(
            store.feedback(),
            Some((false, message)) if message.contains("单条文字标注过长") && message.contains("缩短")
        ));
        assert_eq!(store.take_save_outcome(), Some(SaveOutcome::Failed));
        assert!(store.confirmation().is_none());
        if existing {
            assert_eq!(std::fs::read(path).unwrap(), b"existing");
        } else {
            assert!(!path.exists());
        }
        assert_eq!(marking.marks(), original);
    }
}

#[test]
/// 验证达到文字上限仍可保存和恢复。
fn text_at_the_draft_limit_saves_and_restores() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("limit.ziwei");
    let value = format!("{}a", "中".repeat(33_333));
    assert_eq!(value.len(), 100_000);
    let session = Session::with_input(Default::default());
    let mut marking = Marking::default();
    marking.select(Tool::Text);
    marking.gesture(Phase::Down, false, [200.0, 200.0]);
    marking.gesture(Phase::Up, false, [200.0, 200.0]);
    marking.text_edit().replace_text(&value);
    marking.commit_text();

    let mut store = DraftState::default();
    assert!(store.begin_save(DraftSnapshot::for_test(&session, &marking)));
    store.save_answer(Ok(Some(path.clone())), None);
    wait(&mut store);
    assert!(matches!(store.feedback(), Some((true, _))));
    let restored = open_file(path).unwrap();
    let workspace = install(restored.into_parts().0);
    assert_eq!(workspace.marking_for_test().marks(), marking.marks());
}

#[test]
/// 验证保存报告标注资源超限。
fn save_reports_exceeded_annotation_limits() {
    let (session, marking) = example();
    let mut draft = Draft::capture(&session, &marking);
    let mark = draft.marks[0].clone();
    draft.marks = vec![mark.clone(); 10_001];
    assert!(matches!(
        draft.validate_for_save(),
        Err(DraftError::Annotations(ValidationError::TooManyMarks))
    ));

    let mut excessive_path = mark;
    excessive_path.kind = DraftMarkKind::Pen(vec![[1.0, 1.0]; 1_000_001]);
    draft.marks = vec![excessive_path];
    assert!(matches!(
        draft.validate_for_save(),
        Err(DraftError::Annotations(ValidationError::TooManyPoints))
    ));
}

#[test]
/// 读取和保存按整份草稿计算通用标注与各批注的总额度。
fn draft_annotation_limits_cover_all_layers() {
    let (session, marking) = example();
    let mut draft = Draft::capture(&session, &marking);
    let mark = draft.marks[0].clone();
    draft.comments = serde_json::from_value(serde_json::json!([
        {"position": [20.0, 40.0], "title": "批注一", "body": ""},
        {"position": [40.0, 60.0], "title": "批注二", "body": ""}
    ]))
    .unwrap();
    draft.marks = vec![mark.clone(); 9_999];
    draft.comments[0].marks.push(mark.clone());
    assert!(draft.validate_for_save().is_ok());
    draft.comments[1].marks.push(mark);
    assert!(matches!(
        draft.validate_for_save(),
        Err(DraftError::Annotations(ValidationError::TooManyMarks))
    ));
    assert!(matches!(
        draft.decode_content(),
        Err(DraftError::Annotations(ValidationError::TooManyMarks))
    ));

    let mut draft = Draft::capture(&session, &marking);
    let mut path = draft.marks[0].clone();
    path.kind = DraftMarkKind::Pen(vec![[1.0, 1.0]; 500_000]);
    draft.marks = vec![path.clone()];
    let mut comment: DraftComment = serde_json::from_value(
        serde_json::json!({"position": [20.0, 40.0], "title": "批注", "body": ""}),
    )
    .unwrap();
    comment.marks.push(path.clone());
    draft.comments.push(comment);
    assert!(draft.validate_for_save().is_ok());
    path.kind = DraftMarkKind::Pen(vec![[1.0, 1.0]]);
    draft.comments[0].marks.push(path);
    assert!(matches!(
        draft.validate_for_save(),
        Err(DraftError::Annotations(ValidationError::TooManyPoints))
    ));
    assert!(matches!(
        draft.decode_content(),
        Err(DraftError::Annotations(ValidationError::TooManyPoints))
    ));
}

#[test]
/// 同一草稿有多种错误时，读取和保存分别给出既有优先顺序的错误。
fn draft_validation_preserves_error_order_for_each_operation() {
    let (session, marking) = example();
    let mut draft = Draft::capture(&session, &marking);
    draft.marks[0].stroke_width = f32::INFINITY;
    draft.comments = serde_json::from_value(serde_json::json!([
        {"position": [20.0, 40.0], "title": " ", "body": ""}
    ]))
    .unwrap();
    assert!(matches!(
        draft.validate_for_save(),
        Err(DraftError::Comments(_))
    ));
    assert!(matches!(
        draft.decode_content(),
        Err(DraftError::Annotations(ValidationError::InvalidStroke))
    ));

    let mut draft = Draft::capture(&session, &marking);
    draft.input.branch = Some(1);
    draft.flying.as_mut().unwrap().branch = u8::MAX;
    assert!(matches!(
        draft.validate_for_save(),
        Err(DraftError::BirthPair)
    ));
    assert!(matches!(
        draft.decode_content(),
        Err(DraftError::InvalidFlyingBranch)
    ));
}

#[test]
/// 验证总大小超限的合法数据不会替换目标。
fn oversized_valid_draft_is_rejected_without_touching_the_target() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("existing.ziwei");
    std::fs::write(&path, b"existing").unwrap();
    let (session, marking) = example();
    let mut draft = Draft::capture(&session, &marking);
    let mut mark = draft.marks[1].clone();
    let DraftMarkKind::Text { value, .. } = &mut mark.kind else {
        panic!("expected a text annotation");
    };
    *value = "x".repeat(100_000);
    draft.marks = vec![mark; 168];

    assert!(matches!(
        save_checked(draft, path.clone(), None),
        Err(DraftError::TooLarge)
    ));
    assert_eq!(std::fs::read(path).unwrap(), b"existing");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
/// 验证序列化保持既有草稿格式。
fn valid_draft_serialization_keeps_the_existing_format() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("draft.ziwei");
    let (session, marking) = example();
    let draft = Draft::capture(&session, &marking);
    let expected = serde_json::to_vec_pretty(&draft).unwrap();
    assert!(matches!(
        save_checked(draft, path.clone(), None),
        Ok(SaveResult::Saved { .. })
    ));
    assert_eq!(std::fs::read(path).unwrap(), expected);
}

#[test]
/// 验证再次保存采用当前路径并检测外部修改。
fn saving_again_uses_the_current_path_and_detects_external_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("current.ziwei");
    let (mut session, marking) = example();
    let mut store = DraftState::default();
    assert!(store.begin_save(DraftSnapshot::for_test(&session, &marking)));
    store.save_answer(Ok(Some(path.clone())), None);
    wait(&mut store);
    assert_eq!(store.path(), Some(path.as_path()));
    session.apply(Action::Toggle(Visibility::Palace));
    assert!(store.save_current(DraftSnapshot::for_test(&session, &marking), None));
    wait(&mut store);
    assert!(store.confirmation().is_none());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved["display"],
        serde_json::to_value(session.display()).unwrap()
    );
    std::fs::write(&path, b"external edit").unwrap();
    assert!(store.save_current(DraftSnapshot::for_test(&session, &marking), None));
    wait(&mut store);
    assert!(matches!(
        store.confirmation(),
        Some(Confirmation::ExternalChange(_))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"external edit");
    store.confirm(false, None);
    assert_eq!(store.path(), Some(path.as_path()));
    assert_eq!(std::fs::read(&path).unwrap(), b"external edit");
}

#[test]
/// 保存成功更新路径，且保存快照不清除之后的新编辑。
fn saved_snapshot_does_not_clear_new_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.ziwei");
    let mut workspace = Workspace::with_input(Default::default());
    let mut store = DraftState::default();
    store.mark_clean(workspace.draft_snapshot());
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(path.clone())), None);
    workspace.apply(Action::Toggle(Visibility::Palace));
    wait(&mut store);
    assert!(store.is_modified(&workspace));
    assert_eq!(store.path(), Some(path.as_path()));
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(None), None);
    assert_eq!(store.path(), Some(path.as_path()));
    assert!(store.is_modified(&workspace));
}

#[test]
/// 覆盖确认等待期间产生的新编辑不会进入已冻结的文件或保存基线。
fn overwrite_commits_the_original_snapshot_and_keeps_new_edits_dirty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("existing.ziwei");
    std::fs::write(&path, b"existing").unwrap();
    let mut workspace = Workspace::with_input(Default::default());
    let mut store = DraftState::default();
    store.mark_clean(workspace.draft_snapshot());

    workspace.apply(Action::Toggle(Visibility::Palace));
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(path.clone())), None);
    wait(&mut store);
    assert!(matches!(
        store.confirmation(),
        Some(Confirmation::ReplaceFile(_))
    ));
    assert!(store.is_modified(&workspace));
    assert_eq!(std::fs::read(&path).unwrap(), b"existing");

    workspace.apply(Action::Toggle(Visibility::Palace));
    assert!(!store.is_modified(&workspace));
    store.confirm(true, None);
    wait(&mut store);
    assert_eq!(store.take_save_outcome(), Some(SaveOutcome::Saved));
    assert!(store.is_modified(&workspace));
    let (saved, _, _, _) = open_file(path).unwrap().into_parts();
    assert!(!store.is_modified(&install(saved)));
}

#[test]
/// 外部版本在确认期间变化时，重新询问并继续使用同一份冻结草稿。
fn changed_overwrite_target_requires_fresh_confirmation() {
    for (save_as, prior_bytes) in [
        (false, None),
        (false, Some(b"first external revision".as_slice())),
        (true, Some(b"first external revision".as_slice())),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("current.ziwei");
        let mut workspace = Workspace::with_input(Default::default());
        let mut store = DraftState::default();
        assert!(store.begin_save(workspace.capture_draft()));
        store.save_answer(Ok(Some(path.clone())), None);
        wait(&mut store);
        assert_eq!(store.take_save_outcome(), Some(SaveOutcome::Saved));

        if let Some(prior_bytes) = prior_bytes {
            std::fs::write(&path, prior_bytes).unwrap();
        } else {
            std::fs::remove_file(&path).unwrap();
        }
        workspace.apply(Action::Toggle(Visibility::Palace));
        let frozen = workspace.capture_draft();
        let frozen_bytes =
            serde_json::to_vec_pretty(&Draft::from_snapshot(frozen.clone())).unwrap();
        if save_as {
            assert!(store.begin_save(frozen));
            store.save_answer(Ok(Some(path.clone())), None);
        } else {
            assert!(store.save_current(frozen, None));
        }
        wait(&mut store);
        assert!(matches!(
            (save_as, store.confirmation()),
            (true, Some(Confirmation::ReplaceFile(_)))
                | (false, Some(Confirmation::ExternalChange(_)))
        ));

        std::thread::scope(|scope| {
            scope
                .spawn(|| std::fs::write(&path, b"new external revision").unwrap())
                .join()
                .unwrap();
        });
        workspace.apply(Action::Toggle(Visibility::Palace));
        store.confirm(true, None);
        wait(&mut store);
        assert!(matches!(
            store.confirmation(),
            Some(Confirmation::ExternalChange(target)) if target == path
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"new external revision");
        assert_eq!(store.take_save_outcome(), None);

        store.confirm(true, None);
        wait(&mut store);
        assert_eq!(store.take_save_outcome(), Some(SaveOutcome::Saved));
        let mut written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut expected: serde_json::Value = serde_json::from_slice(&frozen_bytes).unwrap();
        assert!(written["meta"]["id"].is_string());
        written.as_object_mut().unwrap().remove("meta");
        expected.as_object_mut().unwrap().remove("meta");
        assert_eq!(written, expected);
        assert!(store.is_modified(&workspace));
    }
}

#[test]
/// 验证删除后的目标需确认，另存为只在成功后变更路径。
fn deleted_current_file_requires_confirmation_and_save_as_adopts_only_successful_paths() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old.ziwei");
    let new = dir.path().join("new.ziwei");
    let mut workspace = Workspace::with_input(Default::default());
    let mut store = DraftState::default();
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(old.clone())), None);
    wait(&mut store);
    std::fs::remove_file(&old).unwrap();
    assert!(store.save_current(workspace.capture_draft(), None));
    wait(&mut store);
    assert!(matches!(
        store.confirmation(),
        Some(Confirmation::ExternalChange(_))
    ));
    assert!(!old.exists());
    store.confirm(true, None);
    wait(&mut store);
    assert!(old.exists());
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(dir.path().join("missing/fail.ziwei"))), None);
    wait(&mut store);
    assert_eq!(store.path(), Some(old.as_path()));
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(new.clone())), None);
    wait(&mut store);
    assert_eq!(store.path(), Some(new.as_path()));
}

#[cfg(unix)]
#[test]
/// 验证保存符号链接文档更新目标并保留链接。
fn saving_an_opened_symlink_updates_the_target_without_replacing_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target.ziwei");
    let link = dir.path().join("link.ziwei");
    let mut workspace = Workspace::with_input(Default::default());
    let mut store = DraftState::default();
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(target.clone())), None);
    wait(&mut store);
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(store.begin_open());
    store.open_answer(Ok(Some(link.clone())), None);
    wait(&mut store);
    let opened = store.confirm(true, None).unwrap();
    apply_opened(&mut store, &mut workspace, opened);
    workspace.apply(Action::Toggle(Visibility::Palace));
    assert!(store.save_current(workspace.capture_draft(), None));
    wait(&mut store);
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(target).unwrap()).unwrap();
    assert_eq!(
        saved["display"],
        serde_json::to_value(workspace.session().display()).unwrap()
    );
}

#[cfg(unix)]
#[test]
/// 链接改指相同内容的另一文件时，旧授权不会覆盖新目标。
fn retargeting_a_symlink_requires_fresh_overwrite_confirmation() {
    let directory = tempfile::tempdir().unwrap();
    let old = directory.path().join("old.ziwei");
    let new = directory.path().join("new.ziwei");
    let link = directory.path().join("link.ziwei");
    let original = b"same contents";
    std::fs::write(&old, original).unwrap();
    std::fs::write(&new, original).unwrap();
    std::os::unix::fs::symlink(&old, &link).unwrap();
    let mut workspace = Workspace::with_input(Default::default());
    let mut store = DraftState::default();
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(link.clone())), None);
    wait(&mut store);
    assert!(matches!(
        store.confirmation(),
        Some(Confirmation::ReplaceFile(_))
    ));

    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&new, &link).unwrap();
    store.confirm(true, None);
    wait(&mut store);
    assert!(matches!(
        store.confirmation(),
        Some(Confirmation::ExternalChange(target)) if target == link
    ));
    assert_eq!(std::fs::read_link(&link).unwrap(), new);
    assert_eq!(std::fs::read(old).unwrap(), original);
    assert_eq!(std::fs::read(new).unwrap(), original);
}

#[cfg(unix)]
#[test]
/// 验证确认期间链接目标丢失也不会替换链接。
fn losing_a_symlink_target_during_confirmation_never_replaces_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target.ziwei");
    let link = dir.path().join("link.ziwei");
    let mut workspace = Workspace::with_input(Default::default());
    let mut store = DraftState::default();
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(target.clone())), None);
    wait(&mut store);
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(store.begin_open());
    store.open_answer(Ok(Some(link.clone())), None);
    wait(&mut store);
    let opened = store.confirm(true, None).unwrap();
    apply_opened(&mut store, &mut workspace, opened);
    std::fs::write(&target, b"external").unwrap();
    assert!(store.save_current(workspace.capture_draft(), None));
    wait(&mut store);
    assert!(matches!(
        store.confirmation(),
        Some(Confirmation::ExternalChange(_))
    ));
    std::fs::remove_file(&target).unwrap();
    store.confirm(true, None);
    wait(&mut store);
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert!(store.feedback().is_some_and(|(success, _)| !success));
    assert!(store.save_current(workspace.capture_draft(), None));
    wait(&mut store);
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert!(store.feedback().is_some_and(|(success, _)| !success));
}

#[test]
/// v4 历史文件读入时保留原版本与字节，并严格拒绝未知字段。
fn v4_fixture_reads_without_mutating_disk_and_rejects_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.ziwei");
    let fixture = include_bytes!("../../fixtures/draft/v4-before-validation.ziwei");
    std::fs::write(&path, fixture).unwrap();

    let (content, _, _, version) = open_file(path.clone()).unwrap().into_parts();
    assert_eq!(version, 4);
    assert!(install(content).session().meta().is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), fixture);

    let mut invalid_v4: serde_json::Value = serde_json::from_slice(fixture).unwrap();
    invalid_v4["meta"] = serde_json::json!({ "title": "不应允许" });
    let err = Draft::decode_bytes(&serde_json::to_vec(&invalid_v4).unwrap());
    assert!(matches!(err, Err(DraftError::Decode(_))));
}

#[test]
/// 保存已打开的 v4 命例时先请求升级确认；备份并升级会在同目录留存 `.v4.bak`。
fn saving_v4_requests_upgrade_confirmation_and_optional_backup() {
    let fixture = include_bytes!("../../fixtures/draft/v4-before-validation.ziwei");

    for backup in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.ziwei");
        std::fs::write(&path, fixture).unwrap();

        let mut workspace = Workspace::with_input(Default::default());
        let mut store = DraftState::default();
        assert!(store.open_path(path.clone(), None));
        wait(&mut store);
        let opened = store.confirm(true, None).unwrap();
        apply_opened(&mut store, &mut workspace, opened);
        assert_eq!(store.file_version(), Some(4));

        assert!(store.save_current(workspace.capture_draft(), None));
        assert!(matches!(
            store.confirmation(),
            Some(Confirmation::UpgradeFormat(target)) if target == path.as_path()
        ));
        assert_eq!(std::fs::read(&path).unwrap(), fixture);

        store.confirm_upgrade(backup, None);
        wait(&mut store);
        assert_eq!(store.file_version(), Some(5));
        let upgraded: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(upgraded["version"], 5);
        assert!(upgraded["meta"]["id"].is_string());

        let backup_path = dir.path().join("legacy.ziwei.v4.bak");
        if backup {
            assert_eq!(std::fs::read(&backup_path).unwrap(), fixture);
        } else {
            assert!(!backup_path.exists());
        }
        if let Some(meta) = store.take_saved_meta() {
            workspace.set_case_meta(meta);
        }
        assert!(!store.is_modified(&workspace));
    }
}

#[test]
/// v5 完整往返保留元信息与各类起盘来源记录，并拒绝越界元信息。
fn v5_meta_and_case_sources_round_trip_and_validate() {
    use crate::session::{CaseMeta, CaseSource, DivinationKind};
    let sources = [
        CaseSource::Manual,
        CaseSource::Solar {
            date_time: "1990-05-12 08:30:00".into(),
            place: Some("北京市".into()),
            timezone: Some("Asia/Shanghai".into()),
            longitude: Some(116.4),
            late_zi_next: true,
        },
        CaseSource::Lunar {
            year: 1990,
            month: 4,
            leap: false,
            day: 18,
            hour_branch: 4,
        },
        CaseSource::Pillars {
            pillars: "庚午 辛巳 乙丑 庚辰".into(),
            selected_time: "1990-05-12 08:30:00".into(),
            late_zi_next: false,
            pillar_day_start_zi: true,
        },
        CaseSource::Divination {
            kind: DivinationKind::Clock,
            local_date_time: "2026-12-24 19:00:00".into(),
            late_zi_next: false,
        },
    ];
    for source in sources {
        let mut session = Session::with_input(crate::scenes::sample_input(false));
        let meta = CaseMeta {
            id: Some("0123456789abcdef0123456789abcdef".into()),
            title: "示例命例".into(),
            note: "背景备注".into(),
            tags: vec!["复盘".into()],
            created_at: Some(1_700_000_000),
            updated_at: Some(1_700_000_123),
            source: Some(source),
        };
        session.set_meta(meta.clone());
        let bytes = serde_json::to_vec(&Draft::capture(&session, &Marking::default())).unwrap();
        let (decoded, version) = Draft::decode_bytes(&bytes).unwrap();
        assert_eq!(version, VERSION);
        let restored = install(decoded);
        assert_eq!(restored.session().meta(), &meta);
    }

    let mut invalid = Draft::capture(
        &Session::with_input(crate::scenes::sample_input(false)),
        &Marking::default(),
    );
    invalid.meta.id = Some("not-hex!".into());
    assert!(matches!(
        invalid.validate_for_save(),
        Err(DraftError::Meta(_))
    ));
}

#[test]
/// 另存为新路径会分配新编号并保留内容元信息，原地保存保留当前编号和创建时间。
fn save_as_mints_new_case_identity_while_in_place_save_preserves_it() {
    use crate::session::{CaseMeta, CaseSource};
    let dir = tempfile::tempdir().unwrap();
    let path_a = dir.path().join("case-a.ziwei");
    let path_b = dir.path().join("case-b.ziwei");

    let mut workspace = Workspace::with_input(crate::scenes::sample_input(false));
    workspace.set_case_meta(CaseMeta {
        id: None,
        title: "测试命例".into(),
        note: "备注内容".into(),
        tags: vec!["标签".into()],
        created_at: None,
        updated_at: None,
        source: Some(CaseSource::Manual),
    });
    let mut store = DraftState::default();
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(path_a.clone())), None);
    wait(&mut store);
    if let Some(meta) = store.take_saved_meta() {
        workspace.set_case_meta(meta);
    }
    let id_a = workspace.session().meta().id.clone().unwrap();
    assert!(!store.is_modified(&workspace));

    // 另存为不同路径时生成新 id，但保留标题、备注、标签和起盘来源。
    assert!(store.begin_save(workspace.capture_draft()));
    store.save_answer(Ok(Some(path_b.clone())), None);
    wait(&mut store);
    if let Some(meta) = store.take_saved_meta() {
        workspace.set_case_meta(meta);
    }
    let meta_b = workspace.session().meta().clone();
    let id_b = meta_b.id.clone().unwrap();
    let created_b = meta_b.created_at.unwrap();
    assert_ne!(id_b, id_a);
    assert_eq!(meta_b.title, "测试命例");
    assert_eq!(meta_b.note, "备注内容");
    assert_eq!(meta_b.tags, vec!["标签".to_owned()]);
    assert_eq!(meta_b.source, Some(CaseSource::Manual));
    assert!(!store.is_modified(&workspace));

    // 原地保存保留 id_b 与 created_b。
    assert!(store.save_current(workspace.capture_draft(), None));
    wait(&mut store);
    if let Some(meta) = store.take_saved_meta() {
        workspace.set_case_meta(meta);
    }
    assert_eq!(
        workspace.session().meta().id.as_deref(),
        Some(id_b.as_str())
    );
    assert_eq!(workspace.session().meta().created_at, Some(created_b));
    assert!(!store.is_modified(&workspace));
}
