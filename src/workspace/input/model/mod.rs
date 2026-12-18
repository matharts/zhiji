//! 日期输入的临时编辑状态，不直接修改已生效排盘参数。

mod lunar;
mod pillars;
mod solar;

use zhiji_calendar::{CivilCalendar, CivilDateTime, SolarDate};
use zhiji_core::Gender;

use super::places::PlaceDraft;

pub(crate) use lunar::{LUNAR_DAYS, LunarDraft, LunarPage, lunar_month_label, shichen_range};
#[cfg(test)]
use pillars::Pillar;
pub(crate) use pillars::{PillarDraft, PillarKey, PillarPart, YearCycle};
pub(crate) use solar::{SolarDraft, SolarField, SolarSelect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CivilDate(SolarDate);

impl CivilDate {
    /// 校验 1 至 9999 年内的前推格里高利历日期。
    pub(crate) fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        SolarDate::new(
            i32::from(year),
            month,
            day,
            CivilCalendar::ProlepticGregorian,
        )
        .ok()
        .map(Self)
    }

    /// 返回民用年份。
    pub(crate) fn year(self) -> u16 {
        self.0.year() as u16
    }

    /// 返回一基月份。
    pub(crate) fn month(self) -> u8 {
        self.0.month()
    }

    /// 返回月内日期。
    pub(crate) fn day(self) -> u8 {
        self.0.day()
    }

    /// 按整日移动，越出民用日期范围时返回空值。
    fn checked_add_days(self, days: i32) -> Option<Self> {
        self.0.checked_add_days(days).ok().map(Self)
    }

    /// 从 1970-01-01 的整日偏移恢复日期，用于系统时钟回退。
    pub(crate) fn from_unix_days(days: i64) -> Option<Self> {
        Self::new(1970, 1, 1)?.checked_add_days(i32::try_from(days).ok()?)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DateMode {
    #[default]
    Solar,
    Lunar,
    Pillars,
}

impl From<crate::preferences::settings::DateModePreference> for DateMode {
    /// 由输入功能解释持久化选项，偏好协议不反向依赖编辑器实现。
    fn from(value: crate::preferences::settings::DateModePreference) -> Self {
        use crate::preferences::settings::DateModePreference;
        match value {
            DateModePreference::Solar => Self::Solar,
            DateModePreference::Lunar => Self::Lunar,
            DateModePreference::Pillars => Self::Pillars,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DatePopup {
    #[default]
    None,
    Solar(SolarSelect),
    PillarCycles,
    Birthplace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DateValidation {
    Solar(SolarField),
    Pillar(PillarKey, PillarPart),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubmitFeedback {
    Invalid(DateValidation),
    Solar(CivilDateTime),
    Lunar,
    Pillars,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum InputStatus {
    #[default]
    Clear,
    Required(DateValidation),
    NonexistentLunarDate,
    BirthplaceZoneRequired,
    BirthplaceLongitudeInvalid,
    CandidateRequired,
    PillarsInvalid,
    ReverseRangeUnsupported {
        start: i32,
        end: i32,
    },
    ReverseSearching,
    NoCandidates,
    ReverseSolarRange,
    ReverseFailed,
    ReverseTaskFailed,
    SolarModelRange,
    CalendarCalculationFailed,
    LocalTimeNonexistent,
    LocalTimeAmbiguous,
    LocalTimeInvalid,
    CalendarOutOfRange,
    CatalogUnavailable,
}

impl InputStatus {
    /// 将输入及后台计算状态转换为用户可操作的中文反馈。
    pub(crate) fn message(&self) -> std::borrow::Cow<'static, str> {
        use std::borrow::Cow;
        match self {
            Self::Clear => Cow::Borrowed(""),
            Self::Required(DateValidation::Solar(field)) => Cow::Borrowed(match field {
                SolarField::Day => "请选择出生日期。",
                SolarField::Hour => "请选择小时。",
                SolarField::Minute => "请选择分钟。",
            }),
            Self::Required(DateValidation::Pillar(key, part)) => {
                Cow::Owned(format!("请选择{}{}。", key.title(), part.title()))
            }
            Self::NonexistentLunarDate => Cow::Borrowed("所选农历日期或闰月不存在。"),
            Self::BirthplaceZoneRequired => Cow::Borrowed("请选择出生地使用的时间。"),
            Self::BirthplaceLongitudeInvalid => Cow::Borrowed("出生地经度无效。"),
            Self::CandidateRequired => Cow::Borrowed("请选择候选时间。"),
            Self::PillarsInvalid => Cow::Borrowed("所选四柱无效。"),
            Self::ReverseRangeUnsupported { start, end } => {
                Cow::Owned(format!("所选年份组超出支持范围（{start}–{end} 年）。"))
            }
            Self::ReverseSearching => Cow::Borrowed("正在查询候选时间…"),
            Self::NoCandidates => Cow::Borrowed("没有找到候选时间。"),
            Self::ReverseSolarRange => Cow::Borrowed("查询时间超出真太阳时支持范围。"),
            Self::ReverseFailed => Cow::Borrowed("无法反推所选四柱，请检查查询年份。"),
            Self::ReverseTaskFailed => Cow::Borrowed("查询未能完成，请重试。"),
            Self::SolarModelRange => Cow::Borrowed("所选时间超出真太阳时支持范围。"),
            Self::CalendarCalculationFailed => {
                Cow::Borrowed("无法完成历法或排盘换算，请检查日期。")
            }
            Self::LocalTimeNonexistent => Cow::Borrowed("当地时区调整跳过了这个时间，请重新选择。"),
            Self::LocalTimeAmbiguous => Cow::Borrowed("该时间出现两次，请选择对应时刻。"),
            Self::LocalTimeInvalid => Cow::Borrowed("无法解析出生地时间。"),
            Self::CalendarOutOfRange => Cow::Borrowed("所选日期超出历法支持范围或无法换算。"),
            Self::CatalogUnavailable => Cow::Borrowed("出生地数据未能加载。"),
        }
    }

    #[cfg(test)]
    /// 为测试判断是否不存在反馈。
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Self::Clear)
    }

    /// 清除旧校验或查询反馈。
    pub(crate) fn clear(&mut self) {
        *self = Self::Clear;
    }

    /// 查询进行中不作为错误，其余非空反馈按错误呈现。
    pub(crate) fn is_error(&self) -> bool {
        !matches!(self, Self::Clear | Self::ReverseSearching)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct InputDraft {
    pub(crate) is_open: bool,
    pub(crate) mode: DateMode,
    pub(crate) gender: Gender,
    pub(crate) solar: SolarDraft,
    pub(crate) lunar: LunarDraft,
    pub(crate) pillars: PillarDraft,
    pub(crate) places: PlaceDraft,
    pub(crate) popup: DatePopup,
    pub(crate) status: InputStatus,
}

impl InputDraft {
    /// 同时创建三种输入方式的独立草稿，初始不显示主面板。
    pub(crate) fn new(today: CivilDate, gender: Gender) -> Self {
        Self {
            is_open: false,
            mode: DateMode::Solar,
            gender,
            solar: SolarDraft::new(today),
            lunar: LunarDraft::new(today),
            pillars: PillarDraft::new(today),
            places: PlaceDraft::default(),
            popup: DatePopup::None,
            status: InputStatus::Clear,
        }
    }

    /// 打开面板时刷新当前性别并清除反馈，保留日期选择。
    pub(crate) fn open(&mut self, app_gender: Gender) {
        self.is_open = true;
        self.gender = app_gender;
        self.status.clear();
    }

    /// 取消地点暂存并关闭子弹层和主面板。
    pub(crate) fn close(&mut self) {
        self.popup = DatePopup::None;
        self.is_open = false;
    }

    /// 切换取数方式并取消嵌套地点编辑，不清除各方式的已选日期。
    pub(crate) fn set_mode(&mut self, mode: DateMode) {
        self.popup = DatePopup::None;
        self.mode = mode;
        self.status.clear();
    }

    /// Escape 优先关闭嵌套弹层，再关闭主面板；返回是否消费按键。
    pub(crate) fn escape(&mut self) -> bool {
        if !self.is_open {
            return false;
        }
        if self.popup == DatePopup::None {
            self.close();
        } else {
            self.popup = DatePopup::None;
        }
        true
    }

    /// 检查必填项并记录反馈，后续时区解析与术数换算由外层执行。
    pub(crate) fn submit(&mut self) -> SubmitFeedback {
        let feedback = match self.mode {
            DateMode::Solar => match self.solar.clock() {
                Ok(clock) => SubmitFeedback::Solar(clock),
                Err(field) => SubmitFeedback::Invalid(DateValidation::Solar(field)),
            },
            DateMode::Lunar => SubmitFeedback::Lunar,
            DateMode::Pillars => self
                .pillars
                .first_missing()
                .map_or(SubmitFeedback::Pillars, |(key, part)| {
                    SubmitFeedback::Invalid(DateValidation::Pillar(key, part))
                }),
        };
        self.status = match feedback {
            SubmitFeedback::Invalid(invalid) => InputStatus::Required(invalid),
            _ => InputStatus::Clear,
        };
        feedback
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/workspace/input/model.rs"]
mod tests;
