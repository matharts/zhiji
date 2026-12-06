use tz::{DateTime, TimeZoneRef, UtcDateTime, datetime::FoundDateTimeKind};

use crate::{CivilCalendar, CivilDateTime, Error, Result, SolarDate, TimeOfDay, UtcOffset};

/// 当地时钟到唯一物理瞬间的一种映射，保留 UTC 和实际偏移。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedLocalTime {
    pub local: CivilDateTime,
    pub utc: CivilDateTime,
    pub offset: UtcOffset,
}

/// 时区转换时，当地时刻可能唯一、重复或不存在。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalTimeResolution {
    Unique(ResolvedLocalTime),
    Ambiguous {
        earlier: ResolvedLocalTime,
        later: ResolvedLocalTime,
    },
    Nonexistent,
}

/// 检查内嵌时区数据库是否认识该 IANA 标识。
pub fn valid_time_zone(zone: &str) -> bool {
    lookup(zone).is_ok()
}

/// 从嵌入的 IANA 数据读取规则，所有平台使用同一份历史与远期定义。
pub(crate) fn lookup(zone: &str) -> Result<TimeZoneRef<'static>> {
    tzdb_data::find_tz(zone.as_bytes())
        .copied()
        .ok_or(Error::InvalidTimeZone)
}

/// 从已投影的时区日期时间中读取前推格里高利历字段。
fn civil(value: DateTime) -> Result<CivilDateTime> {
    Ok(CivilDateTime {
        date: SolarDate::new(
            value.year(),
            value.month(),
            value.month_day(),
            CivilCalendar::ProlepticGregorian,
        )?,
        time: TimeOfDay::new(value.hour(), value.minute(), value.second())?,
    })
}

/// 将 UTC 字段投影到指定时区，保留该瞬间实际采用的历史偏移。
pub(crate) fn local_at_utc(zone: TimeZoneRef<'_>, utc: CivilDateTime) -> Result<ResolvedLocalTime> {
    let instant = UtcDateTime::new(
        utc.date.year(),
        utc.date.month(),
        utc.date.day(),
        utc.time.hour(),
        utc.time.minute(),
        utc.time.second(),
        0,
    )
    .map_err(|_| Error::InvalidTime)?;
    let projected = instant.project(zone).map_err(|_| Error::InvalidTime)?;
    Ok(ResolvedLocalTime {
        local: civil(projected)?,
        utc,
        offset: UtcOffset::from_seconds(projected.local_time_type().ut_offset())?,
    })
}

/// 用内嵌 IANA 数据库解析前推格里高利历当地时刻，不替调用方选择重复时刻。
/// 1970 年前的记录可能无法完整反映每个地点的历史。
pub fn resolve_local_time(zone: &str, local: CivilDateTime) -> Result<LocalTimeResolution> {
    if local.date.calendar() != CivilCalendar::ProlepticGregorian {
        return Err(Error::InvalidSearchRange);
    }
    let matches = DateTime::find(
        local.date.year(),
        local.date.month(),
        local.date.day(),
        local.time.hour(),
        local.time.minute(),
        local.time.second(),
        0,
        lookup(zone)?,
    )
    .map_err(|_| Error::InvalidTime)?;
    let resolve = |value: DateTime| -> Result<ResolvedLocalTime> {
        Ok(ResolvedLocalTime {
            local,
            utc: civil(
                value
                    .project(TimeZoneRef::utc())
                    .map_err(|_| Error::InvalidTime)?,
            )?,
            offset: UtcOffset::from_seconds(value.local_time_type().ut_offset())?,
        })
    };
    use FoundDateTimeKind::{Normal, Skipped};
    match matches.into_inner().as_slice() {
        [Normal(value)] => Ok(LocalTimeResolution::Unique(resolve(*value)?)),
        [Normal(earlier), Normal(later)] => Ok(LocalTimeResolution::Ambiguous {
            earlier: resolve(*earlier)?,
            later: resolve(*later)?,
        }),
        [Skipped { .. }] => Ok(LocalTimeResolution::Nonexistent),
        _ => Err(Error::BackendInconsistent),
    }
}
