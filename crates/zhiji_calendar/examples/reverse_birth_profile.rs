// 独立性能采样示例需要直接向标准输出打印延迟与区间结果。
#![allow(clippy::print_stdout)]

use std::{cell::Cell, sync::mpsc, thread, time::Instant};

use tyme4rs::tyme::{
    Tyme,
    solar::{SolarTerm, SolarTime},
};
use zhiji_calendar::{
    BIRTH_REVERSE_MAX_YEAR, BIRTH_REVERSE_MIN_YEAR, CivilCalendar, CivilDateTime, DayBoundary,
    Error, FourPillars, HourStemDay, LocalTimeResolution, Longitude, PillarRules,
    ResolvedLocalTime, SolarDate, TimeOfDay, four_pillars, four_pillars_for_birth,
    resolve_local_time, reverse_birth_pillars, reverse_birth_pillars_cancellable,
};

const BEIJING: &str = "Etc/GMT-8";
const NEW_YORK: &str = "America/New_York";
const SIXTY_YEARS: (i32, i32) = (1984, 2043);
const ALL_YEARS: (i32, i32) = (BIRTH_REVERSE_MIN_YEAR, BIRTH_REVERSE_MAX_YEAR);
const RULES: PillarRules = PillarRules {
    day_boundary: DayBoundary::Midnight,
    hour_stem_day: HourStemDay::NextDayAt23,
};

#[derive(Clone, Copy)]
struct Query {
    zone: &'static str,
    longitude: Option<Longitude>,
    years: (i32, i32),
    rules: PillarRules,
    target: FourPillars,
    expected: ResolvedLocalTime,
}

/// 构造固定输入的公历时钟。
fn clock(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> CivilDateTime {
    CivilDateTime {
        date: SolarDate::new(year, month, day, CivilCalendar::ProlepticGregorian).unwrap(),
        time: TimeOfDay::new(hour, minute, second).unwrap(),
    }
}

/// 只接受唯一的当地时刻，重复与跳空用各自的显式输入处理。
fn unique(zone: &str, local: CivilDateTime) -> ResolvedLocalTime {
    let LocalTimeResolution::Unique(resolved) = resolve_local_time(zone, local).unwrap() else {
        panic!("固定输入应对应唯一时刻");
    };
    resolved
}

/// 由已知时刻正算目标，避免把输入年月日时误当成四柱。
fn query(
    zone: &'static str,
    expected: ResolvedLocalTime,
    longitude: Option<f64>,
    years: (i32, i32),
    rules: PillarRules,
) -> Query {
    let longitude = longitude.map(|value| Longitude::new(value).unwrap());
    let target = match longitude {
        Some(longitude) => four_pillars_for_birth(expected, longitude, rules),
        None => four_pillars(expected.local, rules),
    }
    .unwrap();
    Query {
        zone,
        longitude,
        years,
        rules,
        target,
        expected,
    }
}

/// 把钟表字段投影成 Unix 纪元起算的秒数，便于比较区间与偏移。
fn epoch_seconds(clock: CivilDateTime) -> i64 {
    time::Date::from_calendar_date(
        clock.date.year(),
        time::Month::try_from(clock.date.month()).unwrap(),
        clock.date.day(),
    )
    .unwrap()
    .with_hms(clock.time.hour(), clock.time.minute(), clock.time.second())
    .unwrap()
    .assume_utc()
    .unix_timestamp()
}

/// 验证原时刻与有序半开区间，输出完整结果供改动前后逐项对照。
fn run_case(label: &str, input: Query) {
    let Query {
        zone,
        longitude,
        years: (first, last),
        rules,
        target,
        expected,
    } = input;
    let results = reverse_birth_pillars(target, first, last, zone, longitude, rules).unwrap();
    let instant = epoch_seconds(expected.utc);
    let mut found = false;
    let mut previous_end = i64::MIN;
    for range in results {
        let start = epoch_seconds(range.utc.start);
        let end = epoch_seconds(range.utc.end);
        let local_start = epoch_seconds(range.local.start);
        let local_end = epoch_seconds(range.local.end);
        let offset = range.offset.seconds();
        assert!(previous_end <= start && start < end);
        assert_eq!(local_start - start, i64::from(offset));
        assert_eq!(local_end - end, i64::from(offset));
        found |= (start..end).contains(&instant) && range.offset == expected.offset;
        previous_end = end;
        println!("{label} {start} {end} {local_start} {local_end} {offset}");
    }
    assert!(found, "{label} 未找到原时刻");
}

/// 固定纽约回拨时的两次 01:30。
fn new_york_overlap() -> (ResolvedLocalTime, ResolvedLocalTime) {
    let LocalTimeResolution::Ambiguous { earlier, later } =
        resolve_local_time(NEW_YORK, clock(2024, 11, 3, 1, 30, 0)).unwrap()
    else {
        panic!("纽约回拨样例应包含两个时刻");
    };
    (earlier, later)
}

/// 读取后端节气时钟的前推格里高利历样例字段。
fn term_clock(term: SolarTime) -> CivilDateTime {
    clock(
        term.get_year() as i32,
        term.get_month() as u8,
        term.get_day() as u8,
        term.get_hour() as u8,
        term.get_minute() as u8,
        term.get_second() as u8,
    )
}

/// 执行交节、时区跳变、历史秒偏移、晚子时与 API 两端的固定对照。
fn run_boundaries() {
    let (earlier, later) = new_york_overlap();
    let after_gap = unique(NEW_YORK, clock(2024, 3, 10, 3, 0, 0));
    assert_eq!(
        resolve_local_time(NEW_YORK, clock(2024, 3, 10, 2, 30, 0)).unwrap(),
        LocalTimeResolution::Nonexistent
    );
    let term = SolarTerm::from_index(2024, 3)
        .get_julian_day()
        .get_solar_time();
    let paris = "Europe/Paris";
    let historic = unique(paris, clock(1900, 2, 1, 0, 1, 0));
    assert_eq!(historic.offset.seconds(), 561);
    let zi = unique(BEIJING, clock(2024, 6, 1, 23, 30, 0));
    let zi_rules = PillarRules {
        day_boundary: DayBoundary::StartOfZi,
        ..RULES
    };
    let ny = |at| query(NEW_YORK, at, Some(-74.0), (2024, 2024), RULES);
    run_case("overlap-early", ny(earlier));
    run_case("overlap-late", ny(later));
    run_case("gap-end", ny(after_gap));
    run_case(
        "historic",
        query(paris, historic, Some(2.35), (1900, 1900), zi_rules),
    );
    run_case(
        "late-zi-midnight",
        query(BEIJING, zi, None, (2024, 2024), RULES),
    );
    run_case(
        "late-zi-start",
        query(BEIJING, zi, None, (2024, 2024), zi_rules),
    );
    for (label, at) in [("before-jie", term.next(-1)), ("jie", term)] {
        let at = unique(BEIJING, term_clock(at));
        run_case(label, query(BEIJING, at, None, (2024, 2024), RULES));
    }
    for (label, local) in [
        ("first-year", clock(1801, 1, 1, 0, 0, 0)),
        ("last-year", clock(2199, 12, 31, 23, 59, 59)),
    ] {
        let year = local.date.year();
        run_case(
            label,
            query(BEIJING, unique(BEIJING, local), None, (year, year), RULES),
        );
    }
}

/// 在第 1000 次检查同步发送取消，计入线程唤醒、一次逐秒计算及返回。
fn cancellation_sample(input: Query) -> f64 {
    let (ready_tx, ready_rx) = mpsc::channel();
    let (cancel_tx, cancel_rx) = mpsc::channel();
    thread::scope(move |scope| {
        let worker = scope.spawn(move || {
            let checks = Cell::new(0);
            let sent = Cell::new(None::<Instant>);
            let result = reverse_birth_pillars_cancellable(
                input.target,
                input.years.0,
                input.years.1,
                input.zone,
                input.longitude,
                input.rules,
                || {
                    checks.set(checks.get() + 1);
                    if checks.get() == 1000 {
                        ready_tx.send(()).unwrap();
                        sent.set(Some(cancel_rx.recv().unwrap()));
                        return false;
                    }
                    sent.get().is_some()
                },
            );
            let elapsed = sent.get().unwrap().elapsed();
            assert_eq!(result, Err(Error::Cancelled));
            assert_eq!(checks.get(), 1001);
            elapsed.as_secs_f64() * 1_000_000.0
        });
        ready_rx.recv().unwrap();
        cancel_tx.send(Instant::now()).unwrap();
        worker.join().unwrap()
    })
}

/// 一次进程内测量多次受控取消，等待工作线程进入逐秒计算后才发信号。
fn run_cancellation() {
    let (_, later) = new_york_overlap();
    let input = query(NEW_YORK, later, Some(-74.0), (2024, 2024), RULES);
    for _ in 0..6 {
        cancellation_sample(input);
    }
    let mut samples: Vec<_> = (0..48).map(|_| cancellation_sample(input)).collect();
    samples.sort_by(f64::total_cmp);
    let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
    println!(
        "cancel 48 samples p50_us={:.2} p95_us={:.2}",
        percentile(50),
        percentile(95)
    );
}

/// 每个进程执行一种负载，便于用 Hyperfine 计入真实进程开销。
fn main() {
    let label = std::env::args()
        .nth(1)
        .expect("指定一种负载：beijing-60、beijing-full、ny-60、ny-full、boundaries 或 cancel");
    let years = match label.as_str() {
        "beijing-60" | "ny-60" => SIXTY_YEARS,
        "beijing-full" | "ny-full" => ALL_YEARS,
        "boundaries" => return run_boundaries(),
        "cancel" => return run_cancellation(),
        _ => panic!("未知负载 {label}"),
    };
    let input = if label.starts_with("beijing") {
        let at = unique(BEIJING, clock(2024, 6, 1, 12, 30, 0));
        query(BEIJING, at, None, years, RULES)
    } else {
        let (earlier, _) = new_york_overlap();
        query(NEW_YORK, earlier, Some(-74.0), years, RULES)
    };
    run_case(&label, input);
}
