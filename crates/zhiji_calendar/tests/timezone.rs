use zhiji_calendar::{
    CivilCalendar, CivilDateTime, DayBoundary, Error, HourStemDay, LocalTimeResolution, Longitude,
    PillarRules, SolarDate, TimeOfDay, four_pillars_for_birth, resolve_local_time,
};

/// 构造分钟精度的时区测试时钟。
fn clock(y: i32, m: u8, d: u8, h: u8, min: u8) -> CivilDateTime {
    CivilDateTime {
        date: SolarDate::new(y, m, d, CivilCalendar::ProlepticGregorian).unwrap(),
        time: TimeOfDay::new(h, min, 0).unwrap(),
    }
}
/// 要求给定当地时刻在指定时区唯一，并取出解析结果。
fn unique(zone: &str, t: CivilDateTime) -> zhiji_calendar::ResolvedLocalTime {
    match resolve_local_time(zone, t).unwrap() {
        LocalTimeResolution::Unique(value) => value,
        _ => panic!("expected unique local time"),
    }
}

#[test]
/// 验证纽约夏令时跳空与重复时刻的两个瞬间可区分。
fn new_york_transition_distinguishes_gap_and_both_repeated_instants() {
    assert_eq!(
        resolve_local_time("America/New_York", clock(2024, 3, 10, 2, 30)).unwrap(),
        LocalTimeResolution::Nonexistent
    );
    let LocalTimeResolution::Ambiguous { earlier, later } =
        resolve_local_time("America/New_York", clock(2024, 11, 3, 1, 30)).unwrap()
    else {
        panic!("expected overlap")
    };
    assert_eq!(earlier.offset.seconds(), -4 * 3600);
    assert_eq!(later.offset.seconds(), -5 * 3600);
    assert_eq!(earlier.utc, clock(2024, 11, 3, 5, 30));
    assert_eq!(later.utc, clock(2024, 11, 3, 6, 30));
}

#[test]
/// 验证中国历史夏令时及未知时区的明确处理。
fn china_dst_and_invalid_zone_are_explicit() {
    let summer = unique("Asia/Shanghai", clock(1986, 7, 1, 12, 0));
    let winter = unique("Asia/Shanghai", clock(1986, 1, 1, 12, 0));
    assert_eq!(summer.offset.seconds(), 9 * 3600);
    assert_eq!(winter.offset.seconds(), 8 * 3600);
    assert_eq!(
        resolve_local_time("Not/AZone", clock(2024, 1, 1, 0, 0)),
        Err(Error::InvalidTimeZone)
    );
}

#[test]
/// 验证年月柱按物理交节瞬间，日时柱按当地真太阳时。
fn solar_terms_follow_the_instant_while_day_and_hour_follow_local_sun() {
    let beijing = unique("Asia/Shanghai", clock(2024, 2, 4, 16, 30));
    let new_york = unique("America/New_York", clock(2024, 2, 4, 3, 30));
    assert_eq!(beijing.utc, new_york.utc);
    let rules = PillarRules {
        day_boundary: DayBoundary::Midnight,
        hour_stem_day: HourStemDay::NextDayAt23,
    };
    let a = four_pillars_for_birth(beijing, Longitude::new(116.4).unwrap(), rules).unwrap();
    let b = four_pillars_for_birth(new_york, Longitude::new(-74.0).unwrap(), rules).unwrap();
    assert_eq!((a.year, a.month), (b.year, b.month));
    assert_ne!(a.hour, b.hour);
    let mut invalid = beijing;
    invalid.utc = clock(2024, 2, 4, 8, 29);
    assert_eq!(
        four_pillars_for_birth(invalid, Longitude::new(116.4).unwrap(), rules),
        Err(Error::InvalidTime)
    );
}

#[test]
/// 验证地点反推保留重复时刻，并使用正确节气尺度。
fn location_reverse_finds_both_dst_instants_and_respects_solar_term_scale() {
    use zhiji_calendar::reverse_birth_pillars;
    let rules = PillarRules {
        day_boundary: DayBoundary::Midnight,
        hour_stem_day: HourStemDay::NextDayAt23,
    };
    let lon = Longitude::new(-74.0).unwrap();
    let LocalTimeResolution::Ambiguous { earlier, later } =
        resolve_local_time("America/New_York", clock(2024, 11, 3, 1, 30)).unwrap()
    else {
        panic!("expected repeated time")
    };
    for value in [
        earlier,
        later,
        unique("America/New_York", clock(2024, 2, 4, 3, 30)),
    ] {
        let target = four_pillars_for_birth(value, lon, rules).unwrap();
        let ranges =
            reverse_birth_pillars(target, 2024, 2024, "America/New_York", lon, rules).unwrap();
        let key = |v: CivilDateTime| {
            (
                v.date.year(),
                v.date.month(),
                v.date.day(),
                v.time.hour(),
                v.time.minute(),
                v.time.second(),
            )
        };
        assert!(ranges.iter().any(|x| key(x.utc.start) <= key(value.utc)
            && key(value.utc) < key(x.utc.end)
            && x.offset == value.offset));
        for range in ranges {
            let actual = resolve_local_time("America/New_York", range.local.start).unwrap();
            let valid = match actual {
                LocalTimeResolution::Unique(v) => v.utc == range.utc.start,
                LocalTimeResolution::Ambiguous { earlier, later } => {
                    earlier.utc == range.utc.start || later.utc == range.utc.start
                }
                LocalTimeResolution::Nonexistent => false,
            };
            assert!(valid);
        }
    }
}

#[test]
/// 验证未提供经度时反推与固定北京时间口径一致。
fn reverse_without_longitude_matches_standard_beijing_pillars() {
    let at = clock(2024, 6, 1, 12, 0);
    let rules = PillarRules {
        day_boundary: DayBoundary::Midnight,
        hour_stem_day: HourStemDay::NextDayAt23,
    };
    let target = zhiji_calendar::four_pillars(at, rules).unwrap();
    let results =
        zhiji_calendar::reverse_birth_pillars(target, 2024, 2024, "Etc/GMT-8", None, rules)
            .unwrap();
    assert!(results.iter().any(|v| v.local.start.date == at.date
        && v.local.start.time.hour() == 11
        && v.local.end.time.hour() == 13));
}

#[test]
/// 温哥华和哈瓦那在 2026 年冬季采用更新后的全年偏移。
fn winter_2026_offsets_preserve_the_birth_hour() {
    for (zone, longitude, offset, minute, second) in [
        ("America/Vancouver", -123.113889, -7, 28, 28),
        ("America/Havana", -82.38304, -4, 11, 26),
    ] {
        let birth = unique(zone, clock(2026, 12, 1, 9, 30));
        assert_eq!(birth.offset.seconds(), offset * 3600);
        let solar = zhiji_calendar::apparent_solar_time(
            birth.local,
            Longitude::new(longitude).unwrap(),
            birth.offset,
        )
        .unwrap();
        assert_eq!(
            solar.apparent.time,
            TimeOfDay::new(8, minute, second).unwrap()
        );
    }
}

#[test]
/// 远期出生时间继续使用纽约现行的逐年循环规则。
fn new_york_uses_recurring_dst_after_2100() {
    let summer = unique("America/New_York", clock(2101, 7, 1, 9, 30));
    let winter = unique("America/New_York", clock(2101, 1, 1, 9, 30));
    assert_eq!(winter.offset.seconds(), -5 * 3600);
    assert_eq!(summer.offset.seconds(), -4 * 3600);
    let solar = zhiji_calendar::apparent_solar_time(
        summer.local,
        Longitude::new(-74.006111).unwrap(),
        summer.offset,
    )
    .unwrap();
    assert_eq!(solar.apparent.time, TimeOfDay::new(8, 29, 54).unwrap());
}

#[test]
/// 阿皮亚跨日期线后保留当地春节日期，正反推使用同一太阳日。
fn apia_lunar_new_year_preserves_solar_date_and_reverse_interval() {
    let birth = unique("Pacific/Apia", clock(2024, 2, 10, 12, 0));
    let longitude = Longitude::new(-171.7630955).unwrap();
    let solar = zhiji_calendar::apparent_solar_time(birth.local, longitude, birth.offset).unwrap();
    assert_eq!(solar.apparent.date, birth.local.date);
    assert_eq!(solar.apparent.time, TimeOfDay::new(11, 18, 46).unwrap());
    let lunar = zhiji_calendar::Calendar
        .to_lunar(solar.apparent.date)
        .unwrap();
    assert_eq!(
        (lunar.year(), lunar.month().number(), lunar.day()),
        (2024, 1, 1)
    );
    let rules = PillarRules {
        day_boundary: DayBoundary::Midnight,
        hour_stem_day: HourStemDay::NextDayAt23,
    };
    let target = four_pillars_for_birth(birth, longitude, rules).unwrap();
    let intervals =
        zhiji_calendar::reverse_birth_pillars(target, 2024, 2024, "Pacific/Apia", longitude, rules)
            .unwrap();
    assert!(
        intervals
            .iter()
            .any(|r| r.local.start.date == birth.local.date
                && r.local.end.date == birth.local.date
                && r.local.start.time.hour() < 12
                && r.local.end.time.hour() > 12)
    );
}

#[test]
/// 荷兰战前冬季采用阿姆斯特丹本地的二十分偏移。
fn amsterdam_preserves_prewar_twenty_minute_offset() {
    let birth = unique("Europe/Amsterdam", clock(1939, 1, 15, 8, 55));
    assert_eq!(birth.offset.seconds(), 20 * 60);
    let solar = zhiji_calendar::apparent_solar_time(
        birth.local,
        Longitude::new(4.88969).unwrap(),
        birth.offset,
    )
    .unwrap();
    assert_eq!(solar.apparent.time, TimeOfDay::new(8, 45, 19).unwrap());
}

#[test]
/// 1892 年阿皮亚向后跨过日期线，两次当地正午必须分别反推到正确的 UTC 区间。
fn apia_repeated_date_has_two_distinct_reverse_intervals() {
    let noon = clock(1892, 7, 4, 12, 0);
    let LocalTimeResolution::Ambiguous { earlier, later } =
        resolve_local_time("Pacific/Apia", noon).unwrap()
    else {
        panic!("both occurrences of July 4 must be selectable");
    };
    assert_eq!(
        (earlier.offset.seconds(), later.offset.seconds()),
        (45_184, -41_216)
    );
    let longitude = Longitude::new(-171.7630955).unwrap();
    let rules = PillarRules {
        day_boundary: DayBoundary::StartOfZi,
        hour_stem_day: HourStemDay::NextDayAt23,
    };
    let target = four_pillars_for_birth(earlier, longitude, rules).unwrap();
    assert_eq!(
        four_pillars_for_birth(later, longitude, rules).unwrap(),
        target
    );
    let ranges =
        zhiji_calendar::reverse_birth_pillars(target, 1892, 1892, "Pacific/Apia", longitude, rules)
            .unwrap();
    for visit in [earlier, later] {
        assert!(ranges.iter().any(|r| r.offset == visit.offset
            && r.local.start.date == noon.date
            && r.local.end.date == noon.date
            && r.local.start.time.hour() < 12
            && r.local.end.time.hour() > 12));
    }
}
