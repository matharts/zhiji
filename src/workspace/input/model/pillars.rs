//! 四柱反推草稿、五虎遁/五鼠遁联动规则与六十年年份组分页。

use zhiji_core::{Branch, Stem};

use super::CivilDate;

#[repr(usize)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PillarKey {
    Year,
    Month,
    Day,
    Hour,
}

impl PillarKey {
    pub(crate) const ALL: [Self; 4] = [Self::Year, Self::Month, Self::Day, Self::Hour];

    /// 返回四柱字段的稳定键标识。
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Year => "year",
            Self::Month => "month",
            Self::Day => "day",
            Self::Hour => "hour",
        }
    }

    /// 返回四柱字段的中文名称。
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Year => "年柱",
            Self::Month => "月柱",
            Self::Day => "日柱",
            Self::Hour => "时柱",
        }
    }

    /// 返回年、月、日、时柱的固定数组下标。
    const fn index(self) -> usize {
        self as usize
    }

    /// 月柱依赖年柱、时柱依赖日柱，其余无上级柱。
    fn parent(self) -> Option<Self> {
        match self {
            Self::Month => Some(Self::Year),
            Self::Hour => Some(Self::Day),
            _ => None,
        }
    }

    /// 返回需要随当前柱联动的月柱或时柱。
    fn child(self) -> Option<Self> {
        match self {
            Self::Year => Some(Self::Month),
            Self::Day => Some(Self::Hour),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PillarPart {
    Stem,
    Branch,
}

impl PillarPart {
    /// 返回天干或地支的字段名称。
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Stem => "天干",
            Self::Branch => "地支",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pillar {
    pub(crate) stem: Option<Stem>,
    pub(crate) branch: Option<Branch>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct YearCycle {
    pub(crate) from: u16,
    pub(crate) to: u16,
}

impl YearCycle {
    /// 保留以公元 4 年为原点的组号，仅开放与历法支持范围有交集的组。
    pub(crate) const FIRST: usize = (zhiji_calendar::BIRTH_REVERSE_MIN_YEAR as usize - 4) / 60;
    pub(crate) const LAST: usize = (zhiji_calendar::BIRTH_REVERSE_MAX_YEAR as usize - 4) / 60;

    /// 将当前六十年组裁切到出生反推支持范围，无交集时返回空值。
    pub(crate) fn birth_reverse_range(self) -> Option<(i32, i32)> {
        let start = i32::from(self.from).max(zhiji_calendar::BIRTH_REVERSE_MIN_YEAR);
        let end = i32::from(self.to).min(zhiji_calendar::BIRTH_REVERSE_MAX_YEAR);
        (start <= end).then_some((start, end))
    }

    /// 按从公元 4 年起的六十年组序号构造区间。
    pub(crate) fn at(index: usize) -> Option<Self> {
        (Self::FIRST..=Self::LAST).contains(&index).then(|| Self {
            from: 4 + index as u16 * 60,
            to: 63 + index as u16 * 60,
        })
    }

    /// 格式化包含起止年份的选择标签。
    pub(crate) fn label(self) -> String {
        format!("{}–{}", self.from, self.to)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PillarDraft {
    pillars: [Pillar; 4],
    cycle_index: usize,
    cycle_page_start: usize,
}

impl PillarDraft {
    /// 初始化未选择的四柱，并尽量定位到今天所属的六十年组。
    pub(super) fn new(today: CivilDate) -> Self {
        let cycle_index = usize::from(today.year().saturating_sub(4) / 60)
            .clamp(YearCycle::FIRST, YearCycle::LAST);
        Self {
            pillars: [Pillar::default(); 4],
            cycle_index,
            cycle_page_start: YearCycle::FIRST,
        }
    }

    /// 读取指定柱当前已选的天干地支。
    pub(crate) fn pillar(&self, key: PillarKey) -> Pillar {
        self.pillars[key.index()]
    }

    /// 返回已选六十年组下标。
    pub(crate) fn cycle_index(&self) -> usize {
        self.cycle_index
    }

    /// 返回由内部有效下标保证存在的年份组。
    pub(crate) fn cycle(&self) -> YearCycle {
        YearCycle::at(self.cycle_index).expect("validated birth reverse cycle")
    }

    /// 返回当前年份组分页起点。
    pub(crate) fn cycle_page_start(&self) -> usize {
        self.cycle_page_start
    }

    /// 选择有效六十年组，越界不修改状态。
    pub(crate) fn select_cycle(&mut self, index: usize) -> bool {
        if !(YearCycle::FIRST..=YearCycle::LAST).contains(&index) {
            return false;
        }
        self.cycle_index = index;
        true
    }

    /// 一次性写入完整四柱与年份组（用于从命例起盘来源回填）。
    pub(crate) fn set_pillars(&mut self, pillars: [(Stem, Branch); 4], cycle_index: usize) {
        self.pillars = pillars.map(|(stem, branch)| Pillar {
            stem: Some(stem),
            branch: Some(branch),
        });
        self.cycle_index = cycle_index.clamp(YearCycle::FIRST, YearCycle::LAST);
        self.open_cycles();
    }

    /// 在年份组范围内移动选择。
    pub(crate) fn move_cycle(&mut self, delta: i16) {
        self.cycle_index = (self.cycle_index as i32 + i32::from(delta))
            .clamp(YearCycle::FIRST as i32, YearCycle::LAST as i32)
            as usize;
    }

    /// 打开年份组菜单时使当前选择处于可见六项窗口内。
    pub(crate) fn open_cycles(&mut self) {
        self.cycle_page_start = self
            .cycle_index
            .saturating_sub(1)
            .clamp(YearCycle::FIRST, YearCycle::LAST - 5);
    }

    /// 每次移动六个年份组，保持完整菜单页不越界。
    pub(crate) fn move_cycle_page(&mut self, delta: i16) {
        self.cycle_page_start = (self.cycle_page_start as i32 + i32::from(delta) * 6)
            .clamp(YearCycle::FIRST as i32, YearCycle::LAST as i32 - 5)
            as usize;
    }

    /// 按参考界面的五虎遁、五鼠遁规则从上级天干和本柱地支推导天干。
    fn derived_stem(&self, key: PillarKey, branch: Branch) -> Option<Stem> {
        let parent_stem = self.pillar(key.parent()?).stem?.index();
        let offset = if key == PillarKey::Month {
            2 + (branch.index() + 10) % 12
        } else {
            branch.index()
        };
        Stem::from_index((parent_stem % 5 * 2 + offset) % 10)
    }

    /// 有依赖的柱仅在上级天干已选择后开放天干选择。
    pub(crate) fn stem_enabled(&self, key: PillarKey) -> bool {
        key.parent()
            .is_none_or(|parent| self.pillar(parent).stem.is_some())
    }

    /// 检查干支配对及上下柱联动，子时兼容两种时干日界。
    pub(crate) fn branch_enabled(&self, key: PillarKey, branch: Branch) -> bool {
        let current = self.pillar(key);
        if key.parent().is_some() {
            self.stem_enabled(key)
                && current.stem.is_none_or(|stem| {
                    self.derived_stem(key, branch).is_some_and(|base| {
                        base == stem
                            || (key == PillarKey::Hour
                                && branch.index() == 0
                                && (base.index() + 2) % 10 == stem.index())
                    })
                })
        } else {
            current
                .stem
                .is_some_and(|stem| stem.index() % 2 == branch.index() % 2)
        }
    }

    /// 更新天干、清除不兼容地支，并重推已选下级柱天干。
    pub(crate) fn choose_stem(&mut self, key: PillarKey, stem: Stem) -> bool {
        if !self.stem_enabled(key) {
            return false;
        }
        if self.pillar(key).stem == Some(stem) {
            return true;
        }
        self.pillars[key.index()].stem = Some(stem);
        if self
            .pillar(key)
            .branch
            .is_some_and(|branch| !self.branch_enabled(key, branch))
        {
            self.pillars[key.index()].branch = None;
        }
        if let Some(child) = key.child()
            && let Some(branch) = self.pillar(child).branch
        {
            self.pillars[child.index()].stem = self.derived_stem(child, branch);
        }
        true
    }

    /// 仅选择可用地支，依赖柱同步推干并保留已选子时时干口径。
    pub(crate) fn choose_branch(&mut self, key: PillarKey, branch: Branch) -> bool {
        if !self.branch_enabled(key, branch) {
            return false;
        }
        self.pillars[key.index()].branch = Some(branch);
        if key.parent().is_some() {
            let selected = self.pillar(key).stem;
            self.pillars[key.index()].stem =
                if key == PillarKey::Hour && branch.index() == 0 && selected.is_some() {
                    selected
                } else {
                    self.derived_stem(key, branch)
                };
        }
        true
    }

    /// 将完整且配对有效的四柱选择转换为历法干支类型。
    pub(crate) fn four_pillars(&self) -> Option<zhiji_calendar::FourPillars> {
        let get = |key| {
            let pillar = self.pillar(key);
            let stem = pillar.stem?.index();
            let branch = pillar.branch?.index();
            (0..60)
                .find(|i| i % 10 == stem && i % 12 == branch)
                .and_then(|i| zhiji_calendar::Ganzhi::new(i).ok())
        };
        Some(zhiji_calendar::FourPillars {
            year: get(PillarKey::Year)?,
            month: get(PillarKey::Month)?,
            day: get(PillarKey::Day)?,
            hour: get(PillarKey::Hour)?,
        })
    }

    /// 按年到时、先干后支的顺序返回首个缺失字段。
    pub(super) fn first_missing(&self) -> Option<(PillarKey, PillarPart)> {
        for key in PillarKey::ALL {
            let pillar = self.pillar(key);
            if pillar.stem.is_none() {
                return Some((key, PillarPart::Stem));
            }
            if pillar.branch.is_none() {
                return Some((key, PillarPart::Branch));
            }
        }
        None
    }
}
