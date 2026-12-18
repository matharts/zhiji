//! 农历模式的历法校验与提交流程。

use crate::workspace::input::calculation;
use crate::workspace::input::model::InputStatus;

use super::{InputEditor, SubmitOutcome};

impl InputEditor {
    /// 按明确的农历生日和时辰取数，不引入公历地点或晚子时推日。
    pub(super) fn submit_lunar(&mut self) -> SubmitOutcome {
        use zhiji_calendar::{Error, LunarDate, LunarMonth};
        let lunar = &self.draft.lunar;
        let result = LunarMonth::new(lunar.month(), lunar.leap())
            .and_then(|month| LunarDate::new(i32::from(lunar.year()), month, lunar.day()));
        match result {
            Ok(date) => self.finish(calculation::lunar_input(
                date,
                lunar.shichen().index(),
                self.draft.gender,
            )),
            Err(Error::NonexistentLeapMonth | Error::InvalidLunarDate) => {
                self.fail(InputStatus::NonexistentLunarDate)
            }
            Err(error) => self.finish(Err(calculation::DateInputError::Calendar(error))),
        }
    }
}
