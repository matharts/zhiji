//! 用真实地点弹层测量无窗口 CPU 帧，分开采样耗时和当前线程分配量。

use super::*;
use crate::workspace::input::places::{self, PlaceMode};
use rune::accesskit::Action;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

const WARMUP: usize = 12;
const SAMPLES: usize = 48;
const INDIA: &str = "IN";
const MALDIVES: &str = "MV";

#[derive(Clone, Copy, Default)]
struct Allocations {
    count: usize,
    bytes: usize,
}

thread_local! {
    static ALLOCATIONS: Cell<Option<Allocations>> = const { Cell::new(None) };
}

struct MeasuringAllocator;

#[global_allocator]
static ALLOCATOR: MeasuringAllocator = MeasuringAllocator;

// SAFETY: 所有指针和布局原样传给系统分配器，计数只访问于编译期初始化的线程局部整数。
unsafe impl GlobalAlloc for MeasuringAllocator {
    /// 统计普通分配请求。
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: 满足调用方对 GlobalAlloc::alloc 的原始布局要求。
        unsafe { System.alloc(layout) }
    }

    /// 统计清零分配请求。
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: 满足调用方对 GlobalAlloc::alloc_zeroed 的原始布局要求。
        unsafe { System.alloc_zeroed(layout) }
    }

    /// 原样释放系统分配的内存。
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: 指针和布局由调用方保证匹配，且分配和释放使用同一系统分配器。
        unsafe { System.dealloc(ptr, layout) }
    }

    /// 统计重新分配请求的目标字节数。
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation(new_size);
        // SAFETY: 原布局和新大小均由调用方保证，分配器一致。
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

/// 在分配样本窗口内记录请求次数和字节数，不把它们解释为存活内存。
fn record_allocation(bytes: usize) {
    let _ = ALLOCATIONS.try_with(|sample| {
        if let Some(mut allocations) = sample.get() {
            allocations.count += 1;
            allocations.bytes += bytes;
            sample.set(Some(allocations));
        }
    });
}

/// 以固定视口和应用字体运行实际取数视图。
fn performance_runtime() -> Runtime<State> {
    let mut source = InputEditor::new(CivilDate::new(2024, 1, 31).unwrap(), Gender::Male);
    source.open(Gender::Male);
    let mut runtime = Runtime::with_text(
        State {
            source,
            applied: None,
        },
        view,
        (1180.0, 860.0),
        Env::new(false, 1.0),
        crate::fonts::text_system(crate::fonts::DEFAULT_LANGUAGE),
    );
    runtime.set_system_reduced_motion(true);
    runtime.frame(0.0);
    runtime
}

/// 固定场景复用同一运行时，重置操作和断言均位于计时窗口之外。
fn sample_frames(
    runtime: &mut Runtime<State>,
    label: &str,
    mut setup: impl FnMut(&mut Runtime<State>),
    mut frame: impl FnMut(&mut Runtime<State>),
) {
    let mut times = Vec::with_capacity(SAMPLES);
    let mut counts = Vec::with_capacity(SAMPLES);
    let mut bytes = Vec::with_capacity(SAMPLES);
    for index in 0..(WARMUP + 2 * SAMPLES) {
        setup(runtime);
        if index < WARMUP + SAMPLES {
            let start = Instant::now();
            frame(runtime);
            let elapsed = start.elapsed();
            if index >= WARMUP {
                times.push(elapsed.as_secs_f64() * 1_000.0);
            }
        } else {
            ALLOCATIONS.set(Some(Allocations::default()));
            frame(runtime);
            let sample = ALLOCATIONS.replace(None).unwrap();
            counts.push(sample.count);
            bytes.push(sample.bytes);
        }
    }
    times.sort_unstable_by(f64::total_cmp);
    counts.sort_unstable();
    bytes.sort_unstable();
    let p50 = (SAMPLES - 1) * 50 / 100;
    let p95 = (SAMPLES - 1) * 95 / 100;
    println!(
        "{label} n={SAMPLES} p50_ms={:.3} p95_ms={:.3} allocations_p50={} bytes_p50={}",
        times[p50], times[p95], counts[p50], bytes[p50],
    );
}

/// 确保级联只有选定的洲和可选国家，避免沿用上一个样本的焦点或城市。
fn select_asia(runtime: &mut Runtime<State>, country: Option<&str>) {
    runtime.update(|state, _| {
        let source = &mut state.source;
        source.dismiss_popup();
        source.open_places(PlaceMode::Overseas);
        let catalog = source.catalog().unwrap();
        assert!(source.draft.places.choose_continent(catalog, "AS"));
        if let Some(country) = country {
            assert!(source.draft.places.choose_country(catalog, country));
        }
    });
    runtime.frame(0.0);
}

/// 从真实无障碍节点触发选项动作，滚动位置不影响同一组输入。
fn action(runtime: &mut Runtime<State>, id: &str, action: Action) {
    assert!(runtime.accessibility_action(id, action, None), "{id}");
    runtime.frame(0.0);
}

#[test]
#[ignore = "manual performance measurement"]
/// 测量目录已加载时打开、切换、键盘和无关重建的真实 CPU 帧。
fn measure_birthplace_cascade() {
    let _language = crate::fonts::language_scope(crate::fonts::DEFAULT_LANGUAGE);
    let mut runtime = performance_runtime();
    let catalog = runtime.state.source.ensure_catalog().unwrap();
    let cities = catalog.overseas_country_cities(INDIA);
    let first_city = cities.first().unwrap().id();
    println!("india selectable_cities={}", cities.len());
    let initial_city_focus = format!("birthplace-option-2-{first_city}");
    for (list, country) in [("large", Some(INDIA)), ("empty", None)] {
        let source = &mut runtime.state.source;
        source.clear_birthplace();
        if let Some(country) = country {
            source.draft.places.open(PlaceMode::Overseas, catalog);
            assert!(source.draft.places.choose_continent(catalog, "AS"));
            assert!(source.draft.places.choose_country(catalog, country));
            assert!(source.draft.places.choose_city(catalog, first_city));
            assert!(source.draft.places.confirm(catalog));
        }
        sample_frames(
            &mut runtime,
            &format!("{list}/open"),
            |runtime| {
                runtime.update(|state, _| state.source.dismiss_popup());
                runtime.frame(0.0);
            },
            |runtime| tap(runtime, "birthplace-overseas"),
        );
        runtime.state.source.clear_birthplace();
        sample_frames(
            &mut runtime,
            &format!("{list}/switch"),
            |runtime| select_asia(runtime, Some(MALDIVES)),
            |runtime| {
                let target = if country.is_some() {
                    "birthplace-option-1-IN"
                } else {
                    "birthplace-option-0-EU"
                };
                action(runtime, target, Action::Click);
            },
        );
        sample_frames(
            &mut runtime,
            &format!("{list}/keyboard"),
            |runtime| {
                select_asia(runtime, country);
                if country.is_some() {
                    action(runtime, &initial_city_focus, Action::Focus);
                }
            },
            |runtime| key(runtime, Key::Down),
        );
        select_asia(&mut runtime, country);
        sample_frames(
            &mut runtime,
            &format!("{list}/redraw"),
            |_| {},
            |runtime| {
                runtime.invalidate();
                runtime.frame(0.0);
            },
        );
    }
}

#[test]
#[ignore = "one fresh test process per cold sample"]
/// 冷目录样本从点击海外入口计到第一帧完成，字体和主取数界面已就绪。
fn measure_birthplace_cold_open() {
    let _language = crate::fonts::language_scope(crate::fonts::DEFAULT_LANGUAGE);
    let mut runtime = performance_runtime();
    assert!(places::loaded_catalog().is_none());
    let start = Instant::now();
    tap(&mut runtime, "birthplace-overseas");
    let elapsed = start.elapsed();
    assert!(runtime.state.source.catalog().is_some());
    println!("cold_open_ms={:.3}", elapsed.as_secs_f64() * 1_000.0);
}

#[test]
#[ignore = "manual performance measurement"]
/// 用同一弹层连续输入国内、海外、简繁别名和无匹配查询。
fn measure_birthplace_search() {
    let _language = crate::fonts::language_scope(crate::fonts::DEFAULT_LANGUAGE);
    let mut runtime = performance_runtime();
    for (mode, queries) in [
        (
            PlaceMode::Domestic,
            [("", "安"), ("安", "庆"), ("安", "慶"), ("", "zz_no_place")],
        ),
        (
            PlaceMode::Overseas,
            [
                ("", "New"),
                ("New ", "York"),
                ("紐", "約"),
                ("", "zz_no_place"),
            ],
        ),
    ] {
        runtime.update(|state, _| state.source.open_places(mode));
        runtime.frame(0.0);
        for (prefix, suffix) in queries {
            let query = format!("{prefix}{suffix}");
            sample_frames(
                &mut runtime,
                &format!("{mode:?}/{query}"),
                |runtime| {
                    runtime.update(|state, _| {
                        let mut search = rune::TextEdit::new(prefix);
                        search.set_selection(prefix.len(), prefix.len());
                        search.focused = true;
                        state.source.search = search;
                    });
                    runtime.frame(0.0);
                },
                |runtime| key(runtime, Key::Text(suffix.into())),
            );
            assert_eq!(runtime.state.source.search.text, query);
            let results: Vec<_> = runtime
                .elements()
                .into_iter()
                .filter(|element| {
                    !element.exiting
                        && element
                            .key
                            .as_deref()
                            .is_some_and(|key| key.starts_with("birthplace-result-"))
                })
                .filter_map(|element| element.label)
                .collect();
            assert!(results.len() <= 50);
            assert_eq!(results.is_empty(), query == "zz_no_place");
            let fingerprint = blake3::hash(&serde_json::to_vec(&results).unwrap()).to_hex();
            println!(
                "{mode:?}/{query} results={} ordered_labels={fingerprint}",
                results.len(),
            );
        }
    }
}
