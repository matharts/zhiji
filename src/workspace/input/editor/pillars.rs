//! 四柱模式的干支编辑、异步出生反推调度与候选时间确认。

use crate::workspace::input::calculation;
use crate::workspace::input::model::{DateMode, InputStatus, PillarKey};
use crate::workspace::input::reverse::{ReverseOutcome, ReverseRequest};

use super::{InputEditor, InputStep, SubmitOutcome};

impl InputEditor {
    #[cfg(test)]
    /// 测试只借用当前候选，不暴露可构造无效步骤的可变入口。
    pub(in crate::workspace::input) fn candidates(
        &self,
    ) -> Option<&[zhiji_calendar::BirthInterval]> {
        match &self.step {
            InputStep::Candidates { values, .. } => Some(values),
            _ => None,
        }
    }

    /// 仅接受当前候选集合内的选择，错误步骤或越界不改变选择与反馈。
    pub(in crate::workspace::input) fn select_candidate(&mut self, index: usize) -> bool {
        let InputStep::Candidates { values, selected } = &mut self.step else {
            return false;
        };
        if index >= values.len() {
            return false;
        }
        *selected = Some(index);
        self.draft.status.clear();
        true
    }

    /// 修改四柱天干前使旧反推失效，再交给草稿维护联动。
    pub(crate) fn choose_stem(&mut self, key: PillarKey, stem: zhiji_core::Stem) -> bool {
        self.invalidate_reverse();
        self.draft.pillars.choose_stem(key, stem)
    }

    /// 修改四柱地支前使旧反推失效，再校验干支配对。
    pub(crate) fn choose_branch(&mut self, key: PillarKey, branch: zhiji_core::Branch) -> bool {
        self.invalidate_reverse();
        self.draft.pillars.choose_branch(key, branch)
    }

    /// 更换查询年份组并使旧反推请求失效。
    pub(crate) fn select_cycle(&mut self, index: usize) -> bool {
        self.invalidate_reverse();
        self.draft.pillars.select_cycle(index)
    }

    /// 移动年份组选择并使在途反推失效。
    pub(crate) fn move_cycle(&mut self, delta: i16) {
        self.invalidate_reverse();
        self.draft.pillars.move_cycle(delta);
    }

    /// 使结果失效并停止旧计算；执行槽保留到线程真正退出。
    pub(super) fn invalidate_reverse(&mut self) {
        self.reverse.cancel();
        if matches!(self.step, InputStep::Candidates { .. }) {
            self.step = InputStep::Editing;
        }
        if self.draft.status == InputStatus::ReverseSearching {
            self.draft.status.clear();
        }
    }

    /// 发起查询和结果核验共用唯一请求构造，固定北京时间与年份裁剪口径。
    fn reverse_request(&self) -> Result<ReverseRequest, InputStatus> {
        let target = self
            .draft
            .pillars
            .four_pillars()
            .ok_or(InputStatus::PillarsInvalid)?;
        let (start_year, end_year) = self.draft.pillars.cycle().birth_reverse_range().ok_or(
            InputStatus::ReverseRangeUnsupported {
                start: zhiji_calendar::BIRTH_REVERSE_MIN_YEAR,
                end: zhiji_calendar::BIRTH_REVERSE_MAX_YEAR,
            },
        )?;
        let rules = zhiji_calendar::PillarRules {
            day_boundary: if self.rules.pillar_day_start_zi {
                zhiji_calendar::DayBoundary::StartOfZi
            } else {
                zhiji_calendar::DayBoundary::Midnight
            },
            hour_stem_day: zhiji_calendar::HourStemDay::NextDayAt23,
        };
        Ok(ReverseRequest {
            target,
            start_year,
            end_year,
            zone: "Etc/GMT-8".into(),
            longitude: None,
            rules,
        })
    }

    /// 冻结输入并提交有界执行槽，重复提交复用相同任务。
    fn start_reverse(&mut self, request: ReverseRequest) {
        self.step = InputStep::Editing;
        self.draft.status = InputStatus::ReverseSearching;
        self.reverse.submit(request, self.waker.clone());
    }

    /// 非阻塞接收候选，只有世代和完整输入仍匹配才提交。
    pub(crate) fn poll_reverse(&mut self) -> bool {
        let Some((request, outcome)) = self.reverse.poll() else {
            return false;
        };
        if !self.is_open()
            || self.draft.mode != DateMode::Pillars
            || self.reverse_request().as_ref().ok() != Some(&request)
        {
            if self.draft.status == InputStatus::ReverseSearching {
                self.draft.status.clear();
                return true;
            }
            return false;
        }
        match outcome {
            ReverseOutcome::Finished(Ok(values)) => {
                self.draft.status = if values.is_empty() {
                    InputStatus::NoCandidates
                } else {
                    InputStatus::Clear
                };
                self.step = InputStep::Candidates {
                    values,
                    selected: None,
                };
            }
            outcome => self.draft.status = reverse_failure_status(outcome),
        }
        true
    }

    /// 判断界面是否处于反推查询中。
    pub(crate) fn is_searching(&self) -> bool {
        self.draft.status == InputStatus::ReverseSearching
    }

    /// 已取消任务仍需回收，不能仅按界面查询状态决定是否继续轮询。
    pub(crate) fn is_working(&self) -> bool {
        self.reverse.is_working()
    }

    /// 干支先查询再明确选择候选，地点始终为空且不应用真太阳时。
    pub(super) fn submit_pillars(&mut self) -> SubmitOutcome {
        if let InputStep::Candidates { values, selected } = &self.step {
            let Some(candidate) = selected.and_then(|index| values.get(index)).copied() else {
                return self.fail(if values.is_empty() {
                    InputStatus::NoCandidates
                } else {
                    InputStatus::CandidateRequired
                });
            };
            let resolved = zhiji_calendar::ResolvedLocalTime {
                local: candidate.local.start,
                utc: candidate.utc.start,
                offset: candidate.offset,
            };
            let pillars = self
                .draft
                .pillars
                .four_pillars()
                .map(|fp| {
                    let pair = |p: zhiji_calendar::Ganzhi| {
                        format!(
                            "{}{}",
                            zhiji_core::Stem::from_index(p.stem())
                                .map_or("", zhiji_core::Stem::name),
                            zhiji_core::Branch::from_index(p.branch())
                                .map_or("", zhiji_core::Branch::name),
                        )
                    };
                    format!(
                        "{} {} {} {}",
                        pair(fp.year),
                        pair(fp.month),
                        pair(fp.day),
                        pair(fp.hour),
                    )
                })
                .unwrap_or_default();
            let selected_time = format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                candidate.local.start.date.year(),
                candidate.local.start.date.month(),
                candidate.local.start.date.day(),
                candidate.local.start.time.hour(),
                candidate.local.start.time.minute(),
                candidate.local.start.time.second(),
            );
            let source = crate::session::CaseSource::Pillars {
                pillars,
                selected_time,
                late_zi_next: self.rules.late_zi_next,
                pillar_day_start_zi: self.rules.pillar_day_start_zi,
            };
            return self.finish_with_source(
                calculation::solar_input(
                    resolved,
                    None,
                    self.rules.late_zi_next,
                    self.draft.gender,
                ),
                Some(source),
            );
        }
        match self.reverse_request() {
            Ok(request) => {
                self.start_reverse(request);
                SubmitOutcome::Pending
            }
            Err(status) => self.fail(status),
        }
    }
}

/// 反推失败按历法范围、任务异常和普通查询失败分别反馈。
pub(super) fn reverse_failure_status(outcome: ReverseOutcome) -> InputStatus {
    match outcome {
        ReverseOutcome::Finished(Err(zhiji_calendar::Error::UnsupportedDate(
            zhiji_calendar::UnsupportedReason::SolarModelRange,
        ))) => InputStatus::ReverseSolarRange,
        ReverseOutcome::Finished(Err(zhiji_calendar::Error::Cancelled)) => InputStatus::Clear,
        ReverseOutcome::Finished(Err(_)) => InputStatus::ReverseFailed,
        ReverseOutcome::Panicked | ReverseOutcome::SpawnFailed => InputStatus::ReverseTaskFailed,
        ReverseOutcome::Finished(Ok(_)) => InputStatus::Clear,
    }
}
