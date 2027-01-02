//! 地点暂存选择、国内/海外多级级联筛选与地点解析。

use super::catalog::{PlaceCatalog, PlaceMode};
use super::search::{PlaceSearchResult, PlaceSearchTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlaceSelection {
    Domestic {
        province: String,
        city: String,
        county: String,
    },
    Overseas {
        country: String,
        region: String,
        city: String,
    },
}

impl PlaceSelection {
    /// 根据选择路径判断其属于国内还是海外入口。
    pub(crate) fn mode(&self) -> PlaceMode {
        match self {
            Self::Domestic { .. } => PlaceMode::Domestic,
            Self::Overseas { .. } => PlaceMode::Overseas,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CommittedPlace {
    pub(crate) selection: PlaceSelection,
    pub(crate) label: String,
    pub(crate) longitude: f64,
    pub(crate) timezones: Vec<String>,
}

impl CommittedPlace {
    /// 将经度格式化为东经或西经及五位小数。
    pub(crate) fn longitude_label(&self) -> String {
        format!(
            "{} {:.5}°",
            if self.longitude < 0.0 {
                "西经"
            } else {
                "东经"
            },
            self.longitude.abs()
        )
    }
}

impl PlaceCatalog {
    /// 将完整选择解析为可提交地点，组合消歧标签、经度及候选时区。
    pub(crate) fn resolve(&self, selection: &PlaceSelection) -> Option<CommittedPlace> {
        let (parts, longitude, id) = match selection {
            PlaceSelection::Domestic {
                province,
                city,
                county,
            } => {
                let province_value = self.province(province)?;
                let city_value = self.city(province, city)?;
                if county.is_empty() {
                    (
                        vec![province_value.name.clone(), city_value.name.clone()],
                        city_value.longitude,
                        city,
                    )
                } else {
                    let county_value = self.county(province, city, county)?;
                    (
                        vec![
                            province_value.name.clone(),
                            city_value.name.clone(),
                            county_value.name.clone(),
                        ],
                        county_value.longitude,
                        county,
                    )
                }
            }
            PlaceSelection::Overseas {
                country,
                region,
                city,
            } => {
                let place = self.overseas_city(country, region, city)?;
                let duplicate_name = self.places.iter().any(|other| {
                    other.country() == country && other.name() == place.name() && other.id() != city
                });
                let mut parts = vec![
                    self.continent_name(country).to_owned(),
                    self.country_name(country).to_owned(),
                ];
                if duplicate_name {
                    parts.push(region.clone());
                }
                parts.push(place.name().to_owned());
                (parts, place.longitude(), city)
            }
        };
        let mut display_parts: Vec<String> = Vec::new();
        for part in parts {
            if !part.is_empty() && display_parts.last() != Some(&part) {
                display_parts.push(part);
            }
        }
        Some(CommittedPlace {
            selection: selection.clone(),
            label: display_parts.join(" / "),
            longitude,
            timezones: self
                .timezones
                .as_ref()
                .and_then(|index| index.get(id))
                .cloned()
                .unwrap_or_default(),
        })
    }

    /// 按起盘来源记录的展示标签与可选经度反查内嵌地点目录，便于回填公历出生地。
    pub(crate) fn find_by_label_and_longitude(
        &self,
        label: &str,
        longitude: Option<f64>,
    ) -> Option<CommittedPlace> {
        let matches_lon =
            |candidate: f64| longitude.is_none_or(|lon| (candidate - lon).abs() < 1e-4);
        let dedup_label = |parts: Vec<&str>| {
            let mut display_parts: Vec<&str> = Vec::new();
            for part in parts {
                if !part.is_empty() && display_parts.last() != Some(&part) {
                    display_parts.push(part);
                }
            }
            display_parts.join(" / ")
        };
        for province in &self.provinces {
            for city in &province.cities {
                if matches_lon(city.longitude)
                    && dedup_label(vec![&province.name, &city.name]) == label
                {
                    let selection = PlaceSelection::Domestic {
                        province: province.id.clone(),
                        city: city.id.clone(),
                        county: String::new(),
                    };
                    if let Some(committed) = self.resolve(&selection) {
                        return Some(committed);
                    }
                }
                for county in &city.counties {
                    if matches_lon(county.longitude)
                        && dedup_label(vec![&province.name, &city.name, &county.name]) == label
                    {
                        let selection = PlaceSelection::Domestic {
                            province: province.id.clone(),
                            city: city.id.clone(),
                            county: county.id.clone(),
                        };
                        if let Some(committed) = self.resolve(&selection) {
                            return Some(committed);
                        }
                    }
                }
            }
        }
        for place in &self.places {
            if !matches_lon(place.longitude()) {
                continue;
            }
            let selection = PlaceSelection::Overseas {
                country: place.country().to_owned(),
                region: place.region().to_owned(),
                city: place.id().to_owned(),
            };
            if let Some(committed) = self.resolve(&selection)
                && committed.label == label
            {
                return Some(committed);
            }
        }
        None
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PlaceDraft {
    pub(crate) mode: PlaceMode,
    continent: Option<String>,
    country: Option<String>,
    region: Option<String>,
    city: Option<String>,
    county: Option<String>,
    committed: Option<CommittedPlace>,
}

impl PlaceDraft {
    /// 清除暂存和已提交出生地，恢复无地点状态。
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// 直接安装已解析的出生地（用于从命例起盘来源回填）。
    pub(crate) fn set_committed(&mut self, committed: CommittedPlace) {
        let mode = committed.selection.mode();
        self.clear_staging();
        self.mode = mode;
        self.committed = Some(committed);
    }

    /// 借用最后一次明确确认的地点。
    pub(crate) fn committed(&self) -> Option<&CommittedPlace> {
        self.committed.as_ref()
    }
    /// 返回暂存国家代码。
    pub(crate) fn country(&self) -> Option<&str> {
        self.country.as_deref()
    }
    /// 返回暂存洲代码。
    pub(crate) fn continent(&self) -> Option<&str> {
        self.continent.as_deref()
    }
    /// 国内返回省级标识，海外返回一级地区名称。
    pub(crate) fn region(&self) -> Option<&str> {
        self.region.as_deref()
    }
    /// 返回暂存城市标识。
    pub(crate) fn city(&self) -> Option<&str> {
        self.city.as_deref()
    }
    /// 返回暂存县级标识，空值可表示只选择城市。
    pub(crate) fn county(&self) -> Option<&str> {
        self.county.as_deref()
    }

    fn clear_staging(&mut self) {
        self.continent = None;
        self.country = None;
        self.region = None;
        self.city = None;
        self.county = None;
    }

    fn install_selection(&mut self, catalog: &PlaceCatalog, selection: &PlaceSelection) {
        match selection {
            PlaceSelection::Domestic {
                province,
                city,
                county,
            } => {
                self.region = Some(province.clone());
                self.city = Some(city.clone());
                self.county = Some(county.clone());
            }
            PlaceSelection::Overseas {
                country,
                region,
                city,
            } => {
                self.continent = catalog.country(country).map(|item| item.continent.clone());
                self.country = Some(country.clone());
                self.region = Some(region.clone());
                self.city = Some(city.clone());
                self.county = None;
            }
        }
    }

    /// 准备指定模式的暂存选择，仅在模式一致时恢复已提交路径。
    pub(crate) fn open(&mut self, mode: PlaceMode, catalog: &PlaceCatalog) {
        self.mode = mode;
        self.clear_staging();
        if let Some(selection) = self
            .committed
            .as_ref()
            .filter(|committed| committed.selection.mode() == mode)
            .map(|committed| committed.selection.clone())
        {
            self.install_selection(catalog, &selection);
        }
    }
    /// 校验海外洲选择并清空全部下级暂存值。
    pub(crate) fn choose_continent(&mut self, catalog: &PlaceCatalog, continent: &str) -> bool {
        if self.mode != PlaceMode::Overseas
            || !catalog.continents().any(|(code, _)| code == continent)
        {
            return false;
        }
        self.clear_staging();
        self.continent = Some(continent.to_owned());
        true
    }
    /// 仅选择当前洲内的国家，并清空地区及城市选择。
    pub(crate) fn choose_country(&mut self, catalog: &PlaceCatalog, country: &str) -> bool {
        if self.mode != PlaceMode::Overseas
            || !catalog
                .country(country)
                .is_some_and(|item| Some(item.continent.as_str()) == self.continent())
        {
            return false;
        }
        self.country = Some(country.to_owned());
        self.region = None;
        self.city = None;
        self.county = None;
        true
    }
    /// 选择国内省级地区并清除市县；海外不使用该级联入口。
    pub(crate) fn choose_region(&mut self, catalog: &PlaceCatalog, region: &str) -> bool {
        if self.mode != PlaceMode::Domestic || catalog.province(region).is_none() {
            return false;
        }
        self.region = Some(region.to_owned());
        self.city = None;
        self.county = None;
        true
    }
    /// 校验城市父级后暂存选择，海外城市同时补齐其一级地区。
    pub(crate) fn choose_city(&mut self, catalog: &PlaceCatalog, city: &str) -> bool {
        match self.mode {
            PlaceMode::Domestic => {
                if self
                    .region()
                    .and_then(|region| catalog.city(region, city))
                    .is_none()
                {
                    return false;
                }
            }
            PlaceMode::Overseas => {
                let Some(region) = self.country().and_then(|country| {
                    catalog
                        .places
                        .iter()
                        .find(|place| place.country() == country && place.id() == city)
                        .map(|place| place.region().to_owned())
                }) else {
                    return false;
                };
                self.region = Some(region);
            }
        }
        self.city = Some(city.to_owned());
        self.county = None;
        true
    }
    /// 选择当前城市下的县级地区，空字符串表示使用城市本身。
    pub(crate) fn choose_county(&mut self, catalog: &PlaceCatalog, county: &str) -> bool {
        if self.mode != PlaceMode::Domestic {
            return false;
        }
        let Some((province, city)) = self.region().zip(self.city()) else {
            return false;
        };
        if county.is_empty() {
            if catalog.city(province, city).is_none() {
                return false;
            }
            self.county = None;
            return true;
        }
        if catalog.county(province, city, county).is_none() {
            return false;
        }
        self.county = Some(county.to_owned());
        true
    }
    /// 从暂存级联值组合完整路径，必要父级缺失时返回空值。
    pub(crate) fn selection(&self) -> Option<PlaceSelection> {
        match self.mode {
            PlaceMode::Domestic => Some(PlaceSelection::Domestic {
                province: self.region.clone()?,
                city: self.city.clone()?,
                county: self.county.clone().unwrap_or_default(),
            }),
            PlaceMode::Overseas => Some(PlaceSelection::Overseas {
                country: self.country.clone()?,
                region: self.region.clone()?,
                city: self.city.clone()?,
            }),
        }
    }
    /// 仅在当前暂存路径可被目录完整解析时允许确认。
    pub(crate) fn can_confirm(&self, catalog: &PlaceCatalog) -> bool {
        self.selection()
            .and_then(|selection| catalog.resolve(&selection))
            .is_some()
    }
    /// 成功解析后替换已提交地点。
    pub(crate) fn confirm(&mut self, catalog: &PlaceCatalog) -> bool {
        let Some(committed) = self
            .selection()
            .and_then(|selection| catalog.resolve(&selection))
        else {
            return false;
        };
        self.committed = Some(committed);
        true
    }
    /// 将合法搜索结果安装到暂存级联，仍需用户确认后才成为生效地点。
    pub(crate) fn choose_search_result(
        &mut self,
        catalog: &PlaceCatalog,
        result: &PlaceSearchResult,
    ) -> bool {
        match &result.target {
            PlaceSearchTarget::City { province, city } => {
                if self.mode != PlaceMode::Domestic || catalog.city(province, city).is_none() {
                    return false;
                }
                self.region = Some(province.clone());
                self.city = Some(city.clone());
                self.county = None;
            }
            PlaceSearchTarget::Selection(selection) => {
                if self.mode != selection.mode() || catalog.resolve(selection).is_none() {
                    return false;
                }
                self.install_selection(catalog, selection);
            }
        }
        true
    }
}
