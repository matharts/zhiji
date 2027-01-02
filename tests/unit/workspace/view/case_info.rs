use super::{draft::wait_draft, *};
use crate::session::{
    CaseMeta, CaseSource, DivinationKind, MAX_NOTE_CHARS, MAX_TAG_CHARS, MAX_TAGS, MAX_TITLE_CHARS,
};
use crate::workspace::case_info::parse_tags;
use crate::workspace::input::model::DateMode;
use crate::workspace::view::case_info::{
    NOTE_FIELD, PREFILL_BUTTON, TAGS_FIELD, TITLE_FIELD, format_source,
};
use zhiji_core::Branch;

fn new_runtime() -> Runtime<AppState> {
    let mut runtime =
        runtime_with_app_fonts(AppState::with_input(sample_input(false)), (1300.0, 800.0));
    runtime.on_key = Some(on_key);
    runtime.poll = Some(AppState::poll);
    runtime.frame(0.0);
    runtime
}

fn solar_source() -> CaseSource {
    CaseSource::Solar {
        date_time: "1990-05-15 14:30:00".into(),
        place: Some("北京市 / 朝阳区".into()),
        timezone: Some("Asia/Shanghai".into()),
        longitude: Some(116.4369922),
        late_zi_next: true,
    }
}

#[test]
/// 标题栏、Cmd+I 和更多菜单都可打开命例信息弹窗，取消不修改原数据。
fn entry_points_open_case_info_and_cancel_preserves_meta() {
    let mut runtime = new_runtime();
    let initial = CaseMeta {
        id: Some("0123456789abcdef0123456789abcdef".into()),
        title: "原名".into(),
        note: "原备注".into(),
        tags: vec!["甲".into()],
        created_at: Some(1_700_000_000),
        updated_at: Some(1_700_000_100),
        source: Some(CaseSource::Manual),
    };
    runtime.state.workspace.set_case_meta(initial.clone());
    runtime.frame(0.0);

    // 点击标题栏文档名打开。
    tap(&mut runtime, "document-title");
    assert!(runtime.state.workspace.case_info_dialog_open());
    replace_input(&mut runtime, TITLE_FIELD, "临时修改");
    tap(&mut runtime, "case-info-cancel");
    assert!(!runtime.state.workspace.case_info_dialog_open());
    assert_eq!(runtime.state.workspace.session().meta(), &initial);

    // Cmd+I 打开。
    runtime.key(KeyEvent {
        key: Key::Command('i'),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    runtime.frame(0.0);
    assert!(runtime.state.workspace.case_info_dialog_open());
    runtime.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    runtime.frame(0.0);
    assert!(!runtime.state.workspace.case_info_dialog_open());

    // 更多操作菜单打开。
    tap(&mut runtime, "mark-more");
    tap(&mut runtime, "case-info");
    assert!(runtime.state.workspace.case_info_dialog_open());
    tap(&mut runtime, "case-info-cancel");
    assert!(!runtime.state.workspace.case_info_dialog_open());
}

#[test]
/// 编辑名称、标签（去空白去重）与备注后标记未保存，保存并重开 .ziwei 后完整保留元信息和来源。
fn editing_case_info_dirties_updates_label_and_roundtrips_ziwei() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("meta-case.ziwei");
    let mut runtime = new_runtime();
    let source = solar_source();
    let meta = CaseMeta {
        id: Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
        title: String::new(),
        note: String::new(),
        tags: Vec::new(),
        created_at: Some(1_700_000_000),
        updated_at: Some(1_700_000_000),
        source: Some(source.clone()),
    };
    runtime.state.workspace.set_case_meta(meta);
    runtime.update(AppState::request_save_draft);
    runtime.resolve_file_dialog(Some(path.clone())).unwrap();
    wait_draft(&mut runtime);
    assert!(!runtime.state.document_modified());

    // 先验证无路径时显示命例名称；有路径时保持文件名优先。
    let mut unnamed = new_runtime();
    unnamed.state.workspace.set_case_meta(CaseMeta {
        title: "张先生".into(),
        ..CaseMeta::default()
    });
    assert!(unnamed.state.document_label().starts_with("张先生"));

    tap(&mut runtime, "document-title");
    replace_input(&mut runtime, TITLE_FIELD, "  李先生命例  ");
    replace_input(&mut runtime, TAGS_FIELD, " 事业 , 财运、 事业 ，健康 ");
    replace_input(&mut runtime, NOTE_FIELD, "重点看迁移宫");
    assert!(runtime.state.workspace.has_pending_case_info_edits());
    assert!(runtime.presented("case-info-tags-preview").is_some());
    tap(&mut runtime, "case-info-apply");
    assert!(!runtime.state.workspace.case_info_dialog_open());
    assert!(runtime.state.document_modified());
    assert_eq!(runtime.state.document_label(), "meta-case.ziwei •");

    let committed = runtime.state.workspace.session().meta().clone();
    assert_eq!(
        committed.id.as_deref(),
        Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
    );
    assert_eq!(committed.title, "李先生命例");
    assert_eq!(committed.tags, vec!["事业", "财运", "健康"]);
    assert_eq!(committed.note, "重点看迁移宫");
    assert_eq!(committed.created_at, Some(1_700_000_000));
    assert_eq!(committed.source, Some(source.clone()));

    runtime.update(AppState::request_save_draft);
    wait_draft(&mut runtime);
    assert!(!runtime.state.document_modified());

    // 重新打开验证完整往返。
    let mut reopened = new_runtime();
    reopened.update(AppState::request_open_draft);
    reopened.resolve_file_dialog(Some(path)).unwrap();
    wait_draft(&mut reopened);
    let saved = reopened.state.workspace.session().meta();
    assert_eq!(saved.title, "李先生命例");
    assert_eq!(saved.tags, vec!["事业", "财运", "健康"]);
    assert_eq!(saved.note, "重点看迁移宫");
    assert_eq!(saved.source, Some(source));
}

#[test]
/// 名称、标签数量、单标签字数和备注上限在弹窗内即时拦截。
fn case_info_validation_rejects_oversized_fields() {
    assert_eq!(
        parse_tags(" 甲, 乙，丙、甲 ; 丁；乙\n戊 "),
        vec!["甲", "乙", "丙", "丁", "戊"]
    );

    let mut runtime = new_runtime();
    tap(&mut runtime, "document-title");

    // 名称超限。
    replace_input(&mut runtime, TITLE_FIELD, &"名".repeat(MAX_TITLE_CHARS + 1));
    assert!(runtime.presented("case-info-error").is_some());
    assert!(
        !runtime
            .state
            .workspace
            .commit_case_info(runtime.state.workspace.case_info.dialog().unwrap().1)
    );

    // 标签过多。
    replace_input(&mut runtime, TITLE_FIELD, "合法名称");
    let too_many_tags = (0..=MAX_TAGS)
        .map(|i| format!("t{i}"))
        .collect::<Vec<_>>()
        .join(",");
    replace_input(&mut runtime, TAGS_FIELD, &too_many_tags);
    assert!(runtime.presented("case-info-error").is_some());

    // 单个标签过长。
    replace_input(&mut runtime, TAGS_FIELD, &"签".repeat(MAX_TAG_CHARS + 1));
    assert!(runtime.presented("case-info-error").is_some());

    // 备注超限。
    replace_input(&mut runtime, TAGS_FIELD, "正常");
    replace_input(&mut runtime, NOTE_FIELD, &"注".repeat(MAX_NOTE_CHARS + 1));
    assert!(runtime.presented("case-info-error").is_some());

    // 恢复合法后可提交。
    replace_input(&mut runtime, NOTE_FIELD, "正常备注");
    assert!(runtime.presented("case-info-error").is_none());
    tap(&mut runtime, "case-info-apply");
    assert!(!runtime.state.workspace.case_info_dialog_open());
    assert_eq!(runtime.state.workspace.session().meta().note, "正常备注");
}

#[test]
/// 命例信息弹窗打开或存在未提交修改时，阻止静默退出和并发文件命令。
fn pending_case_info_edits_block_quit_and_commands() {
    let mut runtime = new_runtime();
    tap(&mut runtime, "document-title");
    assert!(runtime.state.workspace.case_info_dialog_open());
    replace_input(&mut runtime, TITLE_FIELD, "尚未完成");
    assert!(runtime.state.workspace.has_pending_case_info_edits());
    assert_eq!(runtime.state.restart_blocker(), Some("命例有未保存的修改"));

    // 弹窗打开期间快捷键新建被忽略，退出意图也不进入关闭或未保存弹窗。
    runtime.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    runtime.update(|s, tx| s.request_quit(tx));
    assert!(!runtime.state.file_prompt_active());
    assert!(runtime.state.workspace.case_info_dialog_open());
}

#[test]
/// 覆盖全部五种 CaseSource 与 None 的只读展示文案及带入按钮可用性。
fn format_source_handles_all_variants_and_none() {
    let solar = format_source(Some(&solar_source()));
    assert_eq!(solar.heading, "公历");
    assert!(solar.can_prefill);
    assert!(
        solar
            .lines
            .iter()
            .any(|l| l.contains("1990-05-15 14:30:00"))
    );
    assert!(solar.lines.iter().any(|l| l.contains("朝阳区")));
    assert!(solar.lines.iter().any(|l| l.contains("Asia/Shanghai")));
    assert!(solar.lines.iter().any(|l| l.contains("晚子时按次日")));

    let lunar = format_source(Some(&CaseSource::Lunar {
        year: 2023,
        month: 2,
        leap: true,
        day: 15,
        hour_branch: 6,
    }));
    assert_eq!(lunar.heading, "农历");
    assert!(lunar.can_prefill);
    assert!(lunar.lines.iter().any(|l| l.contains("2023 年 闰二月十五")));
    assert!(lunar.lines.iter().any(|l| l.contains("午时")));

    let pillars = format_source(Some(&CaseSource::Pillars {
        pillars: "甲子 丙寅 戊辰 庚申".into(),
        selected_time: "1984-02-20 16:00:00".into(),
        late_zi_next: false,
        pillar_day_start_zi: true,
    }));
    assert_eq!(pillars.heading, "干支反推");
    assert!(pillars.can_prefill);
    assert!(
        pillars
            .lines
            .iter()
            .any(|l| l.contains("甲子 丙寅 戊辰 庚申"))
    );
    assert!(
        pillars
            .lines
            .iter()
            .any(|l| l.contains("1984-02-20 16:00:00"))
    );
    assert!(pillars.lines.iter().any(|l| l.contains("日柱子初换日")));

    let random_div = format_source(Some(&CaseSource::Divination {
        kind: DivinationKind::Random,
        local_date_time: "2026-06-01 10:00:00".into(),
        late_zi_next: false,
    }));
    assert_eq!(random_div.heading, "紫占（随机起盘）");
    assert!(!random_div.can_prefill);

    let clock_div = format_source(Some(&CaseSource::Divination {
        kind: DivinationKind::Clock,
        local_date_time: "2026-06-01 10:00:00".into(),
        late_zi_next: true,
    }));
    assert_eq!(clock_div.heading, "紫占（此刻时间盘）");
    assert!(!clock_div.can_prefill);

    let manual = format_source(Some(&CaseSource::Manual));
    assert_eq!(manual.heading, "手动排盘");
    assert!(!manual.can_prefill);

    let none = format_source(None);
    assert_eq!(none.heading, "未记录起盘来源");
    assert!(!none.can_prefill);
}

#[test]
/// 公历、农历和干支三种来源均可从命例信息一键带入日期取数面板并精确回填字段。
fn prefill_button_restores_solar_lunar_and_pillars_into_input_editor() {
    // 1. 公历（含国内出生地与经度/时区）
    let mut runtime = new_runtime();
    runtime.state.workspace.set_case_meta(CaseMeta {
        source: Some(solar_source()),
        ..CaseMeta::default()
    });
    tap(&mut runtime, "document-title");
    replace_input(&mut runtime, TITLE_FIELD, "公历测试");
    tap(&mut runtime, PREFILL_BUTTON);
    assert!(!runtime.state.workspace.case_info_dialog_open());
    assert!(runtime.state.workspace.input_editor_open());
    assert_eq!(runtime.state.workspace.session().meta().title, "公历测试");
    let editor = &runtime.state.workspace.input_editor;
    let draft = editor.draft();
    assert_eq!(draft.mode, DateMode::Solar);
    assert_eq!(draft.solar.year(), 1990);
    assert_eq!(draft.solar.month(), 5);
    assert_eq!(draft.solar.day(), Some(15));
    assert_eq!(draft.solar.hour(), Some(14));
    assert_eq!(draft.solar.minute(), Some(30));
    assert!(editor.late_zi_next());
    let place = draft.places.committed().expect("birthplace restored");
    assert_eq!(place.label, "北京市 / 朝阳区");

    // 2. 农历（含闰月与时辰）
    let mut lunar_rt = new_runtime();
    lunar_rt.state.workspace.set_case_meta(CaseMeta {
        source: Some(CaseSource::Lunar {
            year: 2023,
            month: 2,
            leap: true,
            day: 15,
            hour_branch: 6,
        }),
        ..CaseMeta::default()
    });
    tap(&mut lunar_rt, "document-title");
    tap(&mut lunar_rt, PREFILL_BUTTON);
    assert!(lunar_rt.state.workspace.input_editor_open());
    let lunar = &lunar_rt.state.workspace.input_editor.draft().lunar;
    assert_eq!(
        lunar_rt.state.workspace.input_editor.draft().mode,
        DateMode::Lunar
    );
    assert_eq!(lunar.year(), 2023);
    assert_eq!(lunar.month(), 2);
    assert!(lunar.leap());
    assert_eq!(lunar.day(), 15);
    assert_eq!(lunar.shichen(), Branch::from_index(6).unwrap());

    // 带入后微调并重新提交，确认排盘与起盘来源同步更新。
    tap(&mut lunar_rt, "lunar-day-16");
    tap(&mut lunar_rt, "date-source-submit");
    assert!(!lunar_rt.state.workspace.input_editor_open());
    assert_eq!(
        lunar_rt.state.workspace.session().meta().source,
        Some(CaseSource::Lunar {
            year: 2023,
            month: 2,
            leap: true,
            day: 16,
            hour_branch: 6,
        })
    );

    // 3. 干支反推（含四柱、年份组及规则开关）
    let mut pillars_rt = new_runtime();
    pillars_rt.state.workspace.set_case_meta(CaseMeta {
        source: Some(CaseSource::Pillars {
            pillars: "甲子 丙寅 戊辰 庚申".into(),
            selected_time: "1984-02-20 16:00:00".into(),
            late_zi_next: true,
            pillar_day_start_zi: true,
        }),
        ..CaseMeta::default()
    });
    tap(&mut pillars_rt, "document-title");
    tap(&mut pillars_rt, PREFILL_BUTTON);
    let pe = &pillars_rt.state.workspace.input_editor;
    assert!(pe.is_open());
    assert_eq!(pe.draft().mode, DateMode::Pillars);
    assert!(pe.late_zi_next());
    assert!(pe.pillar_day_start_zi());
    assert!(pe.draft().pillars.four_pillars().is_some());
    assert_eq!(pe.draft().pillars.cycle().from, 1984);
}
