//! 农历输入草稿、闰月月长缓存与传统月日/时辰展示规则。

use zhiji_core::Branch;

use super::CivilDate;

const LUNAR_MONTHS: [&str; 12] = [
    "正月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "冬月", "腊月",
];
pub(crate) const LUNAR_DAYS: [&str; 30] = [
    "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十", "十一", "十二",
    "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十", "廿一", "廿二", "廿三", "廿四",
    "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LunarPage {
    Year,
    Month,
    #[default]
    Day,
}

#[derive(Clone, Debug)]
pub(crate) struct LunarDraft {
    year: u16,
    month: u8,
    day: u8,
    shichen: Branch,
    leap: bool,
    month_days: u8,
    pub(crate) page: LunarPage,
    year_start: u16,
}

impl LunarDraft {
    /// 创建当前年份正月初一午时的编辑值，不代表已完成历法有效性校验。
    pub(super) fn new(today: CivilDate) -> Self {
        let mut draft = Self {
            year: today.year(),
            month: 1,
            day: 1,
            shichen: Branch::from_index(6).expect("午 is a valid branch"),
            leap: false,
            month_days: 0,
            page: LunarPage::Day,
            year_start: (((today.year() - 1) / 12) * 12 + 1).clamp(1, 9988),
        };
        draft.refresh_month_days();
        draft
    }

    /// 返回编辑中的农历年份。
    pub(crate) fn year(&self) -> u16 {
        self.year
    }

    /// 返回农历月号，闰月由独立标记表达。
    pub(crate) fn month(&self) -> u8 {
        self.month
    }

    /// 返回编辑中的农历日期。
    pub(crate) fn day(&self) -> u8 {
        self.day
    }

    /// 返回地支时辰。
    pub(crate) fn shichen(&self) -> Branch {
        self.shichen
    }

    /// 返回是否按闰月解释月号。
    pub(crate) fn leap(&self) -> bool {
        self.leap
    }

    /// 返回当前十二年选择页的起始年份。
    pub(crate) fn year_start(&self) -> u16 {
        self.year_start
    }

    /// 月份不存在或历法不支持时没有可选日期，提交时按具体错误反馈。
    pub(crate) fn month_days(&self) -> u8 {
        self.month_days
    }

    /// 仅在年月或闰月切换时查询月长，避免每一帧重复换算。
    fn refresh_month_days(&mut self) {
        self.month_days = zhiji_calendar::LunarMonth::new(self.month, self.leap)
            .and_then(|month| {
                zhiji_calendar::Calendar.lunar_month_days(i32::from(self.year), month)
            })
            .unwrap_or(0);
        if self.month_days > 0 {
            self.day = self.day.min(self.month_days);
        }
    }

    /// 切换闰月标记并重新核对日期。
    pub(crate) fn toggle_leap(&mut self) {
        self.leap = !self.leap;
        self.refresh_month_days();
    }

    /// 打开年月选择页，再次点击同页时回到日期页。
    pub(crate) fn toggle_page(&mut self, page: LunarPage) {
        self.page = if self.page == page {
            LunarPage::Day
        } else {
            page
        };
    }

    /// 每次移动十二年，并保持完整选择页在有效范围内。
    pub(crate) fn move_year_page(&mut self, direction: i16) {
        self.year_start =
            (i32::from(self.year_start) + i32::from(direction) * 12).clamp(1, 9988) as u16;
    }

    /// 校验农历年份数值后返回日期页，实际可换算性另行校验。
    pub(crate) fn set_year(&mut self, year: u16) -> bool {
        if !(1..=9999).contains(&year) {
            return false;
        }
        self.year = year;
        self.refresh_month_days();
        self.page = LunarPage::Day;
        true
    }

    /// 校验月号并返回日期页。
    pub(crate) fn set_month(&mut self, month: u8) -> bool {
        if !(1..=12).contains(&month) {
            return false;
        }
        self.month = month;
        self.refresh_month_days();
        self.page = LunarPage::Day;
        true
    }

    /// 只接受当前农历月内的有效日期。
    pub(crate) fn set_day(&mut self, day: u8) -> bool {
        if !(1..=self.month_days).contains(&day) {
            return false;
        }
        self.day = day;
        self.page = LunarPage::Day;
        true
    }

    /// 替换当前地支时辰。
    pub(crate) fn set_shichen(&mut self, branch: Branch) {
        self.shichen = branch;
    }

    /// 一次性写入完整农历日期与时辰（用于从命例起盘来源回填）。
    pub(crate) fn set_date(
        &mut self,
        year: u16,
        month: u8,
        leap: bool,
        day: u8,
        shichen: Branch,
    ) -> bool {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
            return false;
        }
        self.year = year;
        self.month = month;
        self.leap = leap;
        self.year_start = (((year - 1) / 12) * 12 + 1).clamp(1, 9988);
        self.refresh_month_days();
        if self.month_days > 0 && (1..=self.month_days).contains(&day) {
            self.day = day;
        }
        self.shichen = shichen;
        self.page = LunarPage::Day;
        true
    }

    /// 组合闰月前缀和传统月份名称。
    pub(crate) fn month_label(&self) -> String {
        lunar_month_label(self.month, self.leap)
    }

    /// 返回传统农历日期名称。
    pub(crate) fn day_label(&self) -> &'static str {
        LUNAR_DAYS[usize::from(self.day - 1)]
    }
}

/// 按月份序数与闰月标记组合传统农历月名。
pub(crate) fn lunar_month_label(month: u8, leap: bool) -> String {
    format!(
        "{}{}",
        if leap { "闰" } else { "" },
        LUNAR_MONTHS[usize::from(month - 1)]
    )
}

/// 将地支时辰格式化为两小时范围，子时跨午夜。
pub(crate) fn shichen_range(branch: Branch) -> String {
    let index = branch.index();
    format!(
        "{:02}:00–{:02}:00",
        (index * 2 + 23) % 24,
        (index * 2 + 1) % 24
    )
}
