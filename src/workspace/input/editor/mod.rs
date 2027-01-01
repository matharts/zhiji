//! 日期编辑与确认流程；视图借用步骤和草稿状态，提交必须经校验操作完成。

mod lunar;
mod pillars;
mod solar;

use std::collections::BTreeMap;

use rune::{TextEdit, Waker};
use zhiji_core::Gender;

use crate::session::DateChartInput;

use super::reverse::ReverseSearch;
use super::solar_menu::SolarMenu;
use super::{calculation, clock, model, places};
use model::{CivilDate, DateMode, DatePopup, InputStatus};

#[cfg(test)]
use super::reverse::ReverseOutcome;
#[cfg(test)]
use model::PillarKey;
#[cfg(test)]
use pillars::reverse_failure_status;

/// 日期确认过程一次只展示一个步骤，候选选择与候选列表共同生存。
#[derive(Default)]
pub(super) enum InputStep {
    #[default]
    Editing,
    Zone(places::CommittedPlace),
    Fold {
        place: Option<places::PlaceSelection>,
        options: [zhiji_calendar::ResolvedLocalTime; 2],
    },
    Candidates {
        values: Vec<zhiji_calendar::BirthInterval>,
        selected: Option<usize>,
    },
}

/// 一次提交的可见结果；校验失败由视图决定焦点目标。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SubmitOutcome {
    Applied(DateChartInput),
    NeedsFocus(model::DateValidation),
    Pending,
    Failed,
}

/// 分别记录紫微取数的生日规则和四柱反推的日柱规则。
#[derive(Default)]
struct DateRules {
    late_zi_next: bool,
    pillar_day_start_zi: bool,
}

/// 确认状态与后台请求私有持有，仅表单草稿和局部视图状态在输入模块内共享。
pub(crate) struct InputEditor {
    pub(super) draft: model::InputDraft,
    pub(super) search: TextEdit,
    solar_menu: SolarMenu,
    pub(super) today: CivilDate,
    pub(super) focus_versions: BTreeMap<String, u64>,
    rules: DateRules,
    zone_choice: Option<(places::PlaceSelection, String)>,
    fold_choice: Option<(
        Option<places::PlaceSelection>,
        zhiji_calendar::ResolvedLocalTime,
    )>,
    last_result: Option<calculation::DerivedInput>,
    last_source: Option<crate::session::CaseSource>,
    step: InputStep,
    reverse: ReverseSearch,
    waker: Option<Waker>,
    step_back: bool,
    pub(super) month_direction: i8,
}

impl InputEditor {
    /// 返回排盘生日的晚子换日规则。
    pub(crate) fn late_zi_next(&self) -> bool {
        self.rules.late_zi_next
    }

    /// 更新晚子规则并使在途反推和旧候选失效。
    pub(crate) fn set_late_zi_next(&mut self, value: bool) {
        self.invalidate_reverse();
        self.rules.late_zi_next = value;
        self.step = InputStep::Editing;
    }

    /// 返回四柱日柱是否按子初换日。
    pub(crate) fn pillar_day_start_zi(&self) -> bool {
        self.rules.pillar_day_start_zi
    }

    /// 更新四柱日界并使旧反推候选失效。
    pub(crate) fn set_pillar_day_start_zi(&mut self, value: bool) {
        self.invalidate_reverse();
        self.rules.pillar_day_start_zi = value;
        self.step = InputStep::Editing;
    }

    /// 初始化独立编辑草稿、焦点版本和后台请求状态，不加载地点目录。
    pub(crate) fn new(today: CivilDate, gender: Gender) -> Self {
        Self {
            draft: model::InputDraft::new(today, gender),
            search: TextEdit::new(""),
            solar_menu: SolarMenu::default(),
            today,
            focus_versions: BTreeMap::new(),
            rules: DateRules::default(),
            zone_choice: None,
            fold_choice: None,
            last_result: None,
            last_source: None,
            step: InputStep::Editing,
            reverse: ReverseSearch::default(),
            waker: None,
            step_back: false,
            month_direction: 1,
        }
    }

    /// 打开时刷新本地今天和性别，并阻止旧后台请求提交。
    pub(crate) fn open(&mut self, gender: Gender) {
        self.invalidate_reverse();
        self.today = clock::today();
        self.fold_choice = None;
        self.draft.open(gender);
        self.step = InputStep::Editing;
        self.step_back = false;
        self.zone_choice = None;
    }

    /// 关闭主面板并清理候选及嵌套提示，保留用户日期草稿。
    pub(crate) fn close(&mut self) {
        self.invalidate_reverse();
        self.draft.close();
        self.step = InputStep::Editing;
        self.search.focused = false;
    }

    /// 保存后台反推完成时使用的窗口唤醒器。
    pub(crate) fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    /// 判断主取数面板是否打开。
    pub(crate) fn is_open(&self) -> bool {
        self.draft.is_open
    }

    /// 只读借用当前确认步骤，视图不能改写步骤或候选集合。
    pub(super) fn step(&self) -> &InputStep {
        &self.step
    }

    /// 返回是否采用返回上一步的过渡方向。
    pub(super) fn is_returning(&self) -> bool {
        self.step_back
    }

    #[cfg(test)]
    /// 测试读取最近一次成功解析的追溯信息，不开放写入入口。
    pub(super) fn last_result(&self) -> Option<&calculation::DerivedInput> {
        self.last_result.as_ref()
    }

    /// 处理 Escape；返回是否有面板状态变化，按键消费由视图负责。
    pub(crate) fn escape(&mut self) -> bool {
        if !self.is_open() {
            return false;
        }
        if !matches!(self.step, InputStep::Editing) {
            self.back();
        } else {
            self.draft.escape();
            if !self.is_open() {
                self.invalidate_reverse();
            }
        }
        self.search.focused = false;
        true
    }

    /// 返回编辑步骤并清除对应未确认选择；主编辑步骤则关闭面板。
    pub(super) fn back(&mut self) {
        self.step_back = true;
        match std::mem::take(&mut self.step) {
            InputStep::Editing => self.close(),
            InputStep::Zone(_) => self.zone_choice = None,
            InputStep::Fold { .. } => self.fold_choice = None,
            InputStep::Candidates { .. } => {}
        }
        self.draft.status.clear();
        self.search.focused = false;
    }

    /// 关闭子弹层并释放搜索焦点。
    pub(super) fn dismiss_popup(&mut self) {
        self.draft.popup = DatePopup::None;
        self.search.focused = false;
    }

    /// 切换取数方式并作废旧后台请求。
    pub(crate) fn set_mode(&mut self, mode: DateMode) {
        self.invalidate_reverse();
        self.draft.set_mode(mode);
        self.step = InputStep::Editing;
        self.search.focused = false;
    }

    /// 递增目标焦点版本，使相同控件也可再次请求获焦。
    pub(super) fn request_focus(&mut self, key: impl Into<String>) {
        let version = self.focus_versions.entry(key.into()).or_default();
        *version = version.wrapping_add(1);
    }

    /// 校验所选输入，依次处理时区、夏令时歧义和反推候选，完整时返回可应用参数。
    pub(super) fn submit(&mut self) -> SubmitOutcome {
        use model::SubmitFeedback;
        self.step_back = false;
        match self.draft.submit() {
            SubmitFeedback::Invalid(invalid) => SubmitOutcome::NeedsFocus(invalid),
            SubmitFeedback::Solar(clock) => self.submit_solar(clock),
            SubmitFeedback::Lunar => self.submit_lunar(),
            SubmitFeedback::Pillars => self.submit_pillars(),
        }
    }

    fn fail(&mut self, status: InputStatus) -> SubmitOutcome {
        self.draft.status = status;
        SubmitOutcome::Failed
    }

    /// 取走最近一次成功取数的来源记录，供工作区随排盘结果写入命例元信息。
    pub(crate) fn take_last_source(&mut self) -> Option<crate::session::CaseSource> {
        self.last_source.take()
    }

    /// 成功时保存追溯结果和来源记录并关闭面板，失败时保留草稿供修正。
    fn finish_with_source(
        &mut self,
        result: Result<calculation::DerivedInput, calculation::DateInputError>,
        source: Option<crate::session::CaseSource>,
    ) -> SubmitOutcome {
        match result {
            Ok(value) => {
                let input = value.input;
                self.last_result = Some(value);
                self.last_source = source;
                self.close();
                SubmitOutcome::Applied(input)
            }
            Err(error) => self.fail(date_input_status(error)),
        }
    }
}

/// 将换算错误映射到界面反馈；错误类别写入脱敏诊断，界面只保留可操作提示。
fn date_input_status(error: calculation::DateInputError) -> InputStatus {
    use calculation::DateInputError;
    use zhiji_calendar::{Error, UnsupportedReason};

    let diagnostic = match error {
        DateInputError::InvalidHour => crate::diagnostics::DateInputFailure::InvalidHour,
        DateInputError::SolarTime(error) => crate::diagnostics::DateInputFailure::SolarTime(error),
        DateInputError::Calendar(error) => crate::diagnostics::DateInputFailure::Calendar(error),
        DateInputError::MissingFiveElement => {
            crate::diagnostics::DateInputFailure::MissingFiveElement
        }
    };
    crate::diagnostics::record(crate::diagnostics::DiagnosticEvent::DateInputFailed(
        diagnostic,
    ));
    match error {
        DateInputError::SolarTime(Error::UnsupportedDate(UnsupportedReason::SolarModelRange))
        | DateInputError::Calendar(Error::UnsupportedDate(UnsupportedReason::SolarModelRange)) => {
            InputStatus::SolarModelRange
        }
        DateInputError::InvalidHour
        | DateInputError::MissingFiveElement
        | DateInputError::SolarTime(_)
        | DateInputError::Calendar(Error::BackendInconsistent) => {
            InputStatus::CalendarCalculationFailed
        }
        DateInputError::Calendar(_) => InputStatus::CalendarOutOfRange,
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/workspace/input/editor.rs"]
mod tests;
