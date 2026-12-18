//! 公历输入草稿、字段选择范围与必填项校验。

use zhiji_calendar::{CivilDateTime, GregorianMonth, TimeOfDay};

use super::CivilDate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SolarSelect {
    Year,
    Month,
    Hour,
    Minute,
}

impl SolarSelect {
    /// 返回各字段允许选择的闭区间 `(first, last)`。
    pub(crate) const fn bounds(self) -> (u16, u16) {
        match self {
            Self::Year => (1, 9999),
            Self::Month => (1, 12),
            Self::Hour => (0, 23),
            Self::Minute => (0, 59),
        }
    }

    /// 读取当前草稿中该字段的已选值。
    pub(crate) fn current(self, solar: &SolarDraft) -> Option<u16> {
        match self {
            Self::Year => Some(solar.year()),
            Self::Month => Some(u16::from(solar.month())),
            Self::Hour => solar.hour().map(u16::from),
            Self::Minute => solar.minute().map(u16::from),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SolarField {
    Day,
    Hour,
    Minute,
}

#[derive(Clone, Debug)]
pub(crate) struct SolarDraft {
    year: u16,
    month: u8,
    preferred_day: Option<u8>,
    hour: Option<u8>,
    minute: Option<u8>,
}

impl SolarDraft {
    /// 以今天的年月初始化视图，日期和时分仍要求用户选择。
    pub(super) fn new(today: CivilDate) -> Self {
        Self {
            year: today.year(),
            month: today.month(),
            preferred_day: None,
            hour: None,
            minute: None,
        }
    }

    /// 返回当前日历视图年份。
    pub(crate) fn year(&self) -> u16 {
        self.year
    }

    /// 返回当前日历视图月份。
    pub(crate) fn month(&self) -> u8 {
        self.month
    }

    /// 保留用户明确选择的日号，短月内仅显示和提交该月最后一天。
    pub(crate) fn day(&self) -> Option<u8> {
        self.preferred_day
            .map(|day| day.min(self.month_info().days))
    }

    /// 返回已选 24 小时制小时。
    pub(crate) fn hour(&self) -> Option<u8> {
        self.hour
    }

    /// 返回已选分钟。
    pub(crate) fn minute(&self) -> Option<u8> {
        self.minute
    }

    /// 返回当前有效年月的月长及星期起点。
    pub(crate) fn month_info(&self) -> GregorianMonth {
        GregorianMonth::new(i32::from(self.year), self.month).expect("validated solar month")
    }

    /// 更换年份并将已选日截断到新月的有效范围。
    pub(crate) fn set_year(&mut self, year: u16) -> bool {
        self.set_month_view(year, self.month)
    }

    /// 更换月份并修正超出月长的已选日。
    pub(crate) fn set_month(&mut self, month: u8) -> bool {
        self.set_month_view(self.year, month)
    }

    /// 校验并一次性切换年月，保留或截断已有日期选择。
    pub(crate) fn set_month_view(&mut self, year: u16, month: u8) -> bool {
        if GregorianMonth::new(i32::from(year), month).is_err() {
            return false;
        }
        self.year = year;
        self.month = month;
        true
    }

    /// 选择当前月份内的有效日期，越界不修改状态。
    pub(crate) fn choose_day(&mut self, day: u8) -> bool {
        if !(1..=self.month_info().days).contains(&day) {
            return false;
        }
        self.preferred_day = Some(day);
        true
    }

    /// 安装给定有效日期，不改变已选时分。
    pub(crate) fn choose_today(&mut self, today: CivilDate) {
        self.year = today.year();
        self.month = today.month();
        self.preferred_day = Some(today.day());
    }

    /// 设置或清空小时，拒绝 24 及以上数值。
    pub(crate) fn set_hour(&mut self, hour: Option<u8>) -> bool {
        if hour.is_some_and(|hour| hour >= 24) {
            return false;
        }
        self.hour = hour;
        true
    }

    /// 设置或清空分钟，拒绝 60 及以上数值。
    pub(crate) fn set_minute(&mut self, minute: Option<u8>) -> bool {
        if minute.is_some_and(|minute| minute >= 60) {
            return false;
        }
        self.minute = minute;
        true
    }

    /// 跨年移动月份，在支持年份之外停止。
    pub(crate) fn move_month(&mut self, delta: i16) -> bool {
        let target = i32::from(self.year - 1) * 12 + i32::from(self.month - 1) + i32::from(delta);
        if !(0..9999 * 12).contains(&target) {
            return false;
        }
        self.set_month_view((target / 12 + 1) as u16, (target % 12 + 1) as u8)
    }

    /// 从焦点日期按日移动并选择结果，超出年份边界时不提交变化。
    pub(crate) fn move_day(&mut self, focused_day: u8, delta: i16) -> bool {
        let Some(date) = CivilDate::new(self.year, self.month, focused_day)
            .and_then(|date| date.checked_add_days(i32::from(delta)))
        else {
            return false;
        };
        self.choose_today(date);
        true
    }

    /// 按日期、小时、分钟的顺序检查必填项，完整时返回民用时刻。
    pub(super) fn clock(&self) -> Result<CivilDateTime, SolarField> {
        let day = self.day().ok_or(SolarField::Day)?;
        let hour = self.hour.ok_or(SolarField::Hour)?;
        let minute = self.minute.ok_or(SolarField::Minute)?;
        let date = CivilDate::new(self.year, self.month, day).expect("validated solar date");
        let time = TimeOfDay::new(hour, minute, 0).expect("validated hour and minute");
        Ok(CivilDateTime { date: date.0, time })
    }
}
