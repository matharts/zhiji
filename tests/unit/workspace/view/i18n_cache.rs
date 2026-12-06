use super::*;
use crate::i18n::{self, CacheStats};
use crate::preferences::settings::{DateModePreference, MotionMode};
use crate::workspace::input::{InputEditor, model::CivilDate};

/// 从系统读取 macOS 和 Linux 上整个测试进程的 RSS。
fn process_rss_kib() -> Option<u64> {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// 分开记录两套缓存条目、阶段命中情况、保留量及整进程 RSS。
fn report_cache(stage: &str, previous: &mut CacheStats) {
    let stats = i18n::cache_stats();
    let hits = stats.hits - previous.hits;
    let misses = stats.misses - previous.misses;
    println!(
        "{stage}: simplified={} traditional={} retained={} B max_key={} B max_value={} B hits={hits} misses={misses} rss={:?} KiB",
        stats.simplified_entries,
        stats.traditional_entries,
        stats.retained_bytes,
        stats.max_key_bytes,
        stats.max_value_bytes,
        process_rss_kib(),
    );
    *previous = stats;
}

#[test]
#[ignore = "manual i18n cache measurement"]
/// 用真实应用视图和固定公历输入测量转换缓存，无需原生窗口。
fn measure_i18n_cache_growth() {
    i18n::clear_cache();
    let mut previous = i18n::cache_stats();
    let input = sample_input(false);
    let date = CivilDate::new(1989, 6, 15).unwrap();
    let mut state = AppState::with_input(input.clone());
    state.workspace.input_editor = InputEditor::new(date, input.gender);
    state.workspace.set_motion(MotionMode::Off);
    state
        .workspace
        .set_default_date_mode(DateModePreference::Solar);
    let mut runtime = runtime_with_app_fonts(state, (1300.0, 800.0));
    runtime.on_key = Some(on_key);
    runtime.frame(0.0);
    report_cache("initial simplified", &mut previous);

    tap(&mut runtime, "open-settings");
    tap(&mut runtime, "settings-category-appearance");
    tap(&mut runtime, "setting-chinese-variant-traditional");
    report_cache("switch to traditional", &mut previous);
    tap(&mut runtime, "setting-chinese-variant-simplified");
    tap(&mut runtime, "setting-chinese-variant-traditional");
    report_cache("switch back and forth", &mut previous);

    tap(&mut runtime, "settings-back");
    tap(&mut runtime, "date-source-toggle");
    assert!(runtime.elements().iter().any(|element| {
        element.key.as_deref() == Some("solar-next-month")
            && element.label.as_deref() == Some("下個月")
    }));
    for _ in 0..120 {
        tap(&mut runtime, "solar-next-month");
    }
    assert!(runtime.elements().iter().any(|element| {
        element.key.as_deref() == Some("solar-day-1")
            && element.label.as_deref() == Some("1999 年 6 月 1 日")
    }));
    report_cache("120 month advances", &mut previous);

    for _ in 0..20 {
        tap(&mut runtime, "solar-prev-month");
        tap(&mut runtime, "solar-next-month");
    }
    report_cache("40 recent month switches", &mut previous);

    for picker in ["solar-hour", "solar-minute"] {
        tap(&mut runtime, picker);
        for key in [Key::End, Key::Enter] {
            runtime.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            runtime.frame(0.0);
        }
    }
    for index in 0..120 {
        if index > 0 {
            tap(&mut runtime, "date-source-toggle");
        }
        if index > 0 && index % 20 == 0 {
            tap(&mut runtime, "solar-next-month");
        }
        tap(&mut runtime, &format!("solar-day-{}", index % 20 + 1));
        tap(&mut runtime, "date-source-submit");
        assert!(!runtime.state.workspace.input_editor_open());
        assert!(runtime.state.session().chart().main.is_some());
    }
    report_cache("120 successful recasts", &mut previous);
}

#[test]
/// 切换界面用字后重新打开日历，辅助功能名称随界面用字切换。
fn calendar_accessible_names_follow_interface_variant() {
    let mut state = AppState::with_input(sample_input(false));
    state.workspace.set_motion(MotionMode::Off);
    state
        .workspace
        .set_default_date_mode(DateModePreference::Solar);
    let mut runtime = runtime_with_app_fonts(state, (1300.0, 800.0));
    runtime.frame(0.0);

    for (setting, expected) in [
        ("setting-chinese-variant-traditional", "下個月"),
        ("setting-chinese-variant-simplified", "下个月"),
        ("setting-chinese-variant-traditional", "下個月"),
    ] {
        tap(&mut runtime, "open-settings");
        tap(&mut runtime, "settings-category-appearance");
        tap(&mut runtime, setting);
        tap(&mut runtime, "settings-back");
        tap(&mut runtime, "date-source-toggle");
        assert!(runtime.elements().iter().any(|element| {
            element.key.as_deref() == Some("solar-next-month")
                && element.label.as_deref() == Some(expected)
        }));
        tap(&mut runtime, "date-source-close");
    }
}
