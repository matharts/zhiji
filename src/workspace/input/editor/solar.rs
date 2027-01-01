//! 公历模式的弹层选择、出生地/时区/重复时刻确认与提交流程。

use rune::TextEdit;

use crate::workspace::input::calculation;
use crate::workspace::input::model::{DatePopup, InputStatus, SolarSelect};
use crate::workspace::input::places::{self, PlaceCatalog, PlaceMode};
use crate::workspace::input::solar_menu::SolarMenu;

use super::{InputEditor, InputStep, SubmitOutcome};

impl InputEditor {
    /// 借用年月时分弹层的高亮状态，供视图只读展示。
    pub(in crate::workspace::input) fn solar_menu(&self) -> &SolarMenu {
        &self.solar_menu
    }

    /// 借用弹层键盘状态，由视图适配 Rune 按键。
    pub(in crate::workspace::input) fn solar_menu_mut(&mut self) -> &mut SolarMenu {
        &mut self.solar_menu
    }

    /// 打开或收起年月时分弹层；视图负责焦点、滚动和重绘。
    pub(in crate::workspace::input) fn open_solar(&mut self, select: SolarSelect) -> bool {
        if self.draft.popup == DatePopup::Solar(select) {
            self.dismiss_popup();
            return false;
        }
        self.dismiss_popup();
        self.draft.popup = DatePopup::Solar(select);
        self.solar_menu.open(select, &self.draft.solar);
        true
    }

    /// 应用可转换的年月时分选择，然后关闭子弹层和旧反馈。
    pub(in crate::workspace::input) fn choose_solar(&mut self, select: SolarSelect, value: u16) {
        match select {
            SolarSelect::Year => {
                self.draft.solar.set_year(value);
            }
            SolarSelect::Month => {
                let _ = u8::try_from(value).map(|v| self.draft.solar.set_month(v));
            }
            SolarSelect::Hour => {
                let _ = u8::try_from(value).map(|v| self.draft.solar.set_hour(Some(v)));
            }
            SolarSelect::Minute => {
                let _ = u8::try_from(value).map(|v| self.draft.solar.set_minute(Some(v)));
            }
        }
        self.dismiss_popup();
        self.draft.status.clear();
    }

    /// 仅借用已成功加载的地点目录，不触发加载。
    pub(in crate::workspace::input) fn catalog(&self) -> Option<&'static PlaceCatalog> {
        places::loaded_catalog().and_then(|state| state.as_ref().ok())
    }

    /// 未加载视为可尝试使用，已经加载失败才报告不可用。
    pub(in crate::workspace::input) fn catalog_available(&self) -> bool {
        places::loaded_catalog().is_none_or(|state| state.is_ok())
    }

    /// 首次使用地点时加载共享目录，失败返回空值。
    pub(in crate::workspace::input) fn ensure_catalog(&self) -> Option<&'static PlaceCatalog> {
        places::ensure_catalog().as_ref().ok()
    }

    /// 加载目录后打开对应地点入口，再次点击同一入口则收起。
    pub(in crate::workspace::input) fn open_places(&mut self, mode: PlaceMode) {
        if self.draft.popup == DatePopup::Birthplace && self.draft.places.mode == mode {
            self.dismiss_popup();
            return;
        }
        let Some(catalog) = self.ensure_catalog() else {
            self.draft.status = InputStatus::CatalogUnavailable;
            return;
        };
        self.draft.places.open(mode, catalog);
        self.draft.popup = DatePopup::Birthplace;
        self.search = TextEdit::new("");
        self.search.focused = true;
        self.draft.status.clear();
    }

    /// 清除出生地及依赖它的时区、重复时刻和候选；视图负责把焦点送回地点入口。
    pub(in crate::workspace::input) fn clear_birthplace(&mut self) {
        self.invalidate_reverse();
        self.dismiss_popup();
        self.draft.places.clear();
        self.zone_choice = None;
        self.fold_choice = None;
        self.step = InputStep::Editing;
        self.last_result = None;
        self.draft.status.clear();
    }

    /// 只接受当前地点列出的时区，不允许旧弹层为其他地点提交选择。
    pub(in crate::workspace::input) fn select_zone(&mut self, zone: &str) -> bool {
        let InputStep::Zone(place) = &self.step else {
            return false;
        };
        if !place.timezones.iter().any(|value| value == zone) {
            return false;
        }
        self.zone_choice = Some((place.selection.clone(), zone.to_owned()));
        self.draft.status.clear();
        true
    }

    /// 在当前地点的时区确认步骤中读取选中状态。
    pub(in crate::workspace::input) fn zone_is_selected(&self, zone: &str) -> bool {
        matches!(&self.step, InputStep::Zone(place)
            if self.zone_choice.as_ref().is_some_and(|(selection, value)|
                *selection == place.selection && value == zone))
    }

    /// 只接受当前重复时刻的两个真实瞬间，取消后的旧选择不能重新写入。
    pub(in crate::workspace::input) fn select_fold(
        &mut self,
        value: zhiji_calendar::ResolvedLocalTime,
    ) -> bool {
        let InputStep::Fold { place, options } = &self.step else {
            return false;
        };
        if !options.contains(&value) {
            return false;
        }
        self.fold_choice = Some((place.clone(), value));
        self.draft.status.clear();
        true
    }

    /// 在当前重复时刻步骤中读取选中状态，不暴露可变选择。
    pub(in crate::workspace::input) fn fold_is_selected(
        &self,
        value: zhiji_calendar::ResolvedLocalTime,
    ) -> bool {
        matches!(&self.step, InputStep::Fold { place, .. }
            if self.fold_choice.as_ref().is_some_and(|(selection, selected)|
                selection == place && *selected == value))
    }

    /// 公历先确认地点时区，再解析钟表时间并处理夏令时重复或跳空。
    pub(super) fn submit_solar(&mut self, clock: zhiji_calendar::CivilDateTime) -> SubmitOutcome {
        use zhiji_calendar::{LocalTimeResolution, Longitude};
        let place = self.draft.places.committed().cloned();
        let selection = place.as_ref().map(|p| p.selection.clone());
        let zone = match &place {
            None => Some("Etc/GMT-8".to_owned()),
            Some(place) if place.timezones.len() == 1 => place.timezones.first().cloned(),
            Some(place) => self
                .zone_choice
                .as_ref()
                .filter(|(selection, zone)| {
                    *selection == place.selection && place.timezones.contains(zone)
                })
                .map(|(_, zone)| zone.clone()),
        };
        let Some(zone) = zone else {
            if let Some(place) = place {
                self.step = InputStep::Zone(place);
            }
            return self.fail(InputStatus::BirthplaceZoneRequired);
        };
        if matches!(self.step, InputStep::Zone(_)) {
            self.step = InputStep::Editing;
        }
        let Ok(longitude) = place
            .as_ref()
            .map(|p| Longitude::new(p.longitude))
            .transpose()
        else {
            return self.fail(InputStatus::BirthplaceLongitudeInvalid);
        };
        let resolved = match zhiji_calendar::resolve_local_time(&zone, clock) {
            Ok(LocalTimeResolution::Unique(value)) => value,
            Ok(LocalTimeResolution::Nonexistent) => {
                return self.fail(InputStatus::LocalTimeNonexistent);
            }
            Ok(LocalTimeResolution::Ambiguous { earlier, later }) => {
                match self.fold_choice.as_ref().filter(|(selected, value)| {
                    *selected == selection && (*value == earlier || *value == later)
                }) {
                    Some((_, value)) => *value,
                    None => {
                        self.step = InputStep::Fold {
                            place: selection,
                            options: [earlier, later],
                        };
                        return self.fail(InputStatus::LocalTimeAmbiguous);
                    }
                }
            }
            Err(_) => return self.fail(InputStatus::LocalTimeInvalid),
        };
        let source = crate::session::CaseSource::Solar {
            date_time: format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                clock.date.year(),
                clock.date.month(),
                clock.date.day(),
                clock.time.hour(),
                clock.time.minute(),
                clock.time.second(),
            ),
            place: place.as_ref().map(|p| p.label.clone()),
            timezone: Some(zone),
            longitude: place.as_ref().map(|p| p.longitude),
            late_zi_next: self.rules.late_zi_next,
        };
        self.finish_with_source(
            calculation::solar_input(
                resolved,
                longitude,
                self.rules.late_zi_next,
                self.draft.gender,
            ),
            Some(source),
        )
    }
}
