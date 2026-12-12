//! 官方国内区划与独立来源的海外地点目录、查询和暂存选择。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct County {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) longitude: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct City {
    #[serde(default)]
    pub(crate) longitude: f64,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) counties: Vec<County>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Province {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) cities: Vec<City>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Country {
    pub(crate) code: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) continent: String,
}

pub(crate) const CONTINENTS: [(&str, &str); 7] = [
    ("AS", "亚洲"),
    ("EU", "欧洲"),
    ("AF", "非洲"),
    ("NA", "北美洲"),
    ("SA", "南美洲"),
    ("OC", "大洋洲"),
    ("AN", "南极洲"),
];

// 仅资源解码依赖七列顺序，须与 tools/birthplaces/catalog.ts 的 Place 一致。
type OverseasPlaceRow = (String, String, String, String, String, f64, u64);

#[derive(Clone, Debug, Deserialize)]
#[serde(from = "OverseasPlaceRow")]
pub(crate) struct OverseasPlace {
    id: String,
    name: String,
    english_name: String,
    region: String,
    country: String,
    longitude: f64,
    population: u64,
}

impl From<OverseasPlaceRow> for OverseasPlace {
    fn from(
        (id, name, english_name, region, country, longitude, population): OverseasPlaceRow,
    ) -> Self {
        Self {
            id,
            name,
            english_name,
            region,
            country,
            longitude,
            population,
        }
    }
}

impl OverseasPlace {
    /// 返回稳定地点标识。
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
    /// 返回主要展示名称。
    pub(crate) fn name(&self) -> &str {
        &self.name
    }
    /// 返回英文名称，供双语展示和搜索。
    fn english_name(&self) -> &str {
        &self.english_name
    }
    /// 返回一级地区名称，用于同名地点消歧。
    pub(crate) fn region(&self) -> &str {
        &self.region
    }
    /// 返回二字母国家或地区代码。
    pub(crate) fn country(&self) -> &str {
        &self.country
    }
    /// 返回东正西负的地点经度。
    pub(crate) fn longitude(&self) -> f64 {
        self.longitude
    }
    /// 组合主要名称和英文名，相同时只显示一次。
    pub(crate) fn display_name(&self) -> String {
        if self.name == self.english_name {
            self.name.clone()
        } else {
            format!("{} · {}", self.name, self.english_name)
        }
    }
}

#[derive(Debug, Deserialize)]
struct ChinaData {
    provinces: Vec<Province>,
}
#[derive(Debug, Deserialize)]
struct WorldData {
    places: Vec<OverseasPlace>,
}
#[derive(Debug, Deserialize)]
struct CountryData {
    countries: Vec<Country>,
}
#[derive(Debug, Deserialize)]
struct MajorCityData {
    ids: BTreeSet<String>,
}

/// 海外级联使用的未本地化选项，语言切换时由视图重新转换名称。
#[derive(Debug)]
pub(super) struct OverseasCityChoice {
    pub(super) id: String,
    pub(super) title: String,
}

/// 首次国内搜索时构建的平面索引，避免每次按键为数千县区重复拼接字符串。
#[derive(Debug)]
struct DomesticSearchEntry {
    province_index: usize,
    city_index: usize,
    county_index: Option<usize>,
    context: String,
    name_lower: String,
    search_text: String,
}

/// 检索键同时收录两套界面实际显示的用字，避免从简体反推原名。
#[derive(Debug)]
struct OverseasSearchEntry {
    place_index: usize,
    name: String,
    name_lower: String,
    context: String,
    search_text: String,
}

#[derive(Debug)]
struct TimezoneIndex {
    places: fst::Map<&'static [u8]>,
    groups: Vec<Vec<String>>,
}

impl TimezoneIndex {
    fn embedded() -> Result<Self, String> {
        let places =
            fst::Map::new(&include_bytes!(concat!(env!("OUT_DIR"), "/birthplace-zones.fst"))[..])
                .map_err(|error| format!("地区时区索引无效：{error}"))?;
        let groups: Vec<Vec<String>> = serde_json::from_slice(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/birthplace-zone-groups.json"
        )))
        .map_err(|error| format!("地区时区数据无效：{error}"))?;
        if groups.iter().any(|zones| {
            zones.is_empty()
                || zones
                    .iter()
                    .any(|zone| !zhiji_calendar::valid_time_zone(zone))
        }) {
            return Err("地区时区数据缺失或无法识别。".into());
        }
        Ok(Self { places, groups })
    }

    fn get(&self, id: &str) -> Option<&Vec<String>> {
        self.groups.get(self.places.get(id)? as usize)
    }
}

#[derive(Debug)]
pub(crate) struct PlaceCatalog {
    provinces: Vec<Province>,
    places: Vec<OverseasPlace>,
    all_countries: Vec<Country>,
    countries: Vec<Country>,
    overseas_choices: BTreeMap<String, OnceLock<Vec<OverseasCityChoice>>>,
    domestic_search: OnceLock<Vec<DomesticSearchEntry>>,
    overseas_search: OnceLock<Vec<OverseasSearchEntry>>,
    major_city_ids: Option<BTreeSet<String>>,
    timezones: Option<TimezoneIndex>,
}

static EMBEDDED: OnceLock<Result<PlaceCatalog, String>> = OnceLock::new();

/// 只加载一次内嵌目录，成功或失败结果均在编辑器和测试间共享。
pub(crate) fn ensure_catalog() -> &'static Result<PlaceCatalog, String> {
    EMBEDDED.get_or_init(PlaceCatalog::load_embedded)
}

/// 查询已经加载的目录，不触发新的加载。
pub(crate) fn loaded_catalog() -> Option<&'static Result<PlaceCatalog, String>> {
    EMBEDDED.get()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PlaceMode {
    #[default]
    Domestic,
    Overseas,
}

/// 判断是否使用国内区划入口的中国及港澳台代码。
fn is_domestic_code(code: &str) -> bool {
    matches!(code, "CN" | "HK" | "MO" | "TW")
}

impl PlaceCatalog {
    /// 加载内嵌地点、主要城市和时区映射，并检查所有可选地点的时区有效性。
    fn load_embedded() -> Result<Self, String> {
        let mut catalog = Self::from_json(
            include_str!("../../../assets/data/birthplace-china.json"),
            include_str!("../../../assets/data/birthplace-regions.json"),
            include_str!("../../../assets/data/birthplace-countries.json"),
        )?;
        let major: MajorCityData = serde_json::from_str(include_str!(
            "../../../assets/data/birthplace-major-cities.json"
        ))
        .map_err(|error| format!("海外城市目录无效：{error}"))?;
        let mut available = BTreeSet::new();
        let mut selectable_codes = BTreeSet::new();
        for place in &catalog.places {
            if !is_domestic_code(place.country()) && major.ids.contains(place.id()) {
                available.insert(place.id());
                selectable_codes.insert(place.country());
            }
        }
        if major.ids.is_empty() || available.len() != major.ids.len() {
            return Err("海外城市目录包含未知地点。".into());
        }
        catalog
            .countries
            .retain(|country| selectable_codes.contains(country.code.as_str()));
        catalog.major_city_ids = Some(major.ids);
        let timezones = TimezoneIndex::embedded()?;
        let ids = catalog
            .provinces
            .iter()
            .flat_map(|p| &p.cities)
            .flat_map(|c| {
                std::iter::once(c.id.as_str()).chain(c.counties.iter().map(|v| v.id.as_str()))
            })
            .chain(catalog.places.iter().map(|p| p.id()));
        if ids.into_iter().any(|id| timezones.get(id).is_none()) {
            return Err("地区时区数据缺失或无法识别。".into());
        }
        catalog.timezones = Some(timezones);
        Ok(catalog)
    }

    /// 解析基础目录并验证标识、名称、国家代码和经度，不读取外部文件。
    fn from_json(china: &str, world: &str, countries: &str) -> Result<Self, String> {
        let china: ChinaData =
            serde_json::from_str(china).map_err(|error| format!("国内地区数据无效：{error}"))?;
        let world: WorldData =
            serde_json::from_str(world).map_err(|error| format!("海外地区数据无效：{error}"))?;
        let countries: CountryData = serde_json::from_str(countries)
            .map_err(|error| format!("国家名称数据无效：{error}"))?;
        let valid_longitude =
            |longitude: f64| longitude.is_finite() && (-180.0..=180.0).contains(&longitude);
        if china.provinces.is_empty()
            || world.places.is_empty()
            || countries.countries.iter().any(|country| {
                country.code.len() != 2
                    || country.name.is_empty()
                    || !CONTINENTS
                        .iter()
                        .any(|(code, _)| *code == country.continent)
            })
            || china.provinces.iter().any(|province| {
                province.id.is_empty()
                    || province.name.is_empty()
                    || province.cities.iter().any(|city| {
                        city.id.is_empty()
                            || city.name.is_empty()
                            || !valid_longitude(city.longitude)
                            || city.counties.iter().any(|county| {
                                county.id.is_empty()
                                    || county.name.is_empty()
                                    || !valid_longitude(county.longitude)
                            })
                    })
            })
            || world.places.iter().any(|place| {
                place.id().is_empty()
                    || place.name().is_empty()
                    || place.country().len() != 2
                    || !valid_longitude(place.longitude())
            })
        {
            return Err("地区数据包含无效地点或经度。".into());
        }
        let country_codes: BTreeSet<_> = world
            .places
            .iter()
            .map(|place| place.country().to_owned())
            .collect();
        let mut all_countries = countries.countries;
        all_countries.retain(|country| {
            !is_domestic_code(&country.code) && country_codes.contains(&country.code)
        });
        Ok(Self {
            provinces: china.provinces,
            places: world.places,
            countries: all_countries.clone(),
            all_countries,
            overseas_choices: country_codes
                .into_iter()
                .filter(|code| !is_domestic_code(code))
                .map(|code| (code, OnceLock::new()))
                .collect(),
            domestic_search: OnceLock::new(),
            overseas_search: OnceLock::new(),
            major_city_ids: None,
            timezones: None,
        })
    }

    /// 借用国内省级区划列表。
    pub(crate) fn provinces(&self) -> &[Province] {
        &self.provinces
    }
    /// 借用当前有可选海外城市的国家列表。
    pub(crate) fn countries(&self) -> &[Country] {
        &self.countries
    }
    /// 从完整海外国家目录按代码查找记录。
    pub(crate) fn country(&self, code: &str) -> Option<&Country> {
        self.all_countries
            .iter()
            .find(|country| country.code == code)
    }
    /// 仅枚举含可选国家的洲，保留固定展示顺序。
    pub(crate) fn continents(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        CONTINENTS.into_iter().filter(|(code, _)| {
            self.countries
                .iter()
                .any(|country| country.continent == *code)
        })
    }
    /// 按稳定标识查找国内省级记录。
    pub(crate) fn province(&self, id: &str) -> Option<&Province> {
        self.provinces.iter().find(|province| province.id == id)
    }
    /// 在指定省份内查找城市，拒绝跨父级匹配。
    pub(crate) fn city(&self, province: &str, city: &str) -> Option<&City> {
        self.province(province)?
            .cities
            .iter()
            .find(|item| item.id == city)
    }
    /// 沿省、市路径查找县级记录。
    pub(crate) fn county(&self, province: &str, city: &str, county: &str) -> Option<&County> {
        self.city(province, city)?
            .counties
            .iter()
            .find(|item| item.id == county)
    }
    /// 返回国家名称，未知代码保留原文以避免空标签。
    fn country_name<'a>(&'a self, code: &'a str) -> &'a str {
        self.all_countries
            .iter()
            .find(|country| country.code == code)
            .map_or(code, |country| country.name.as_str())
    }
    /// 返回国家所属洲的中文名，缺失时为空。
    fn continent_name(&self, country: &str) -> &str {
        self.country(country)
            .and_then(|country| {
                CONTINENTS
                    .iter()
                    .find(|(code, _)| *code == country.continent)
            })
            .map_or("", |(_, name)| *name)
    }
    /// 按名称、地区、人口和标识稳定排序指定国家的可选城市。
    pub(crate) fn overseas_country_cities(&self, country: &str) -> Vec<&OverseasPlace> {
        if is_domestic_code(country) {
            return Vec::new();
        }
        let mut cities: Vec<_> = self
            .places
            .iter()
            .filter(|place| place.country() == country && self.is_selectable(place))
            .collect();
        cities.sort_by(|left, right| {
            left.name()
                .cmp(right.name())
                .then(left.region().cmp(right.region()))
                .then(right.population.cmp(&left.population))
                .then(left.id().cmp(right.id()))
        });
        cities
    }
    /// 首次展示时为该国排序并消歧，复用与此目录实例同寿命的列表。
    pub(super) fn overseas_city_choices(&self, country: &str) -> &[OverseasCityChoice] {
        let Some(choices) = self.overseas_choices.get(country) else {
            return &[];
        };
        choices.get_or_init(|| {
            let cities = self.overseas_country_cities(country);
            let mut name_counts = BTreeMap::new();
            let mut path_counts = BTreeMap::new();
            for city in &cities {
                *name_counts.entry(city.name()).or_insert(0_usize) += 1;
                *path_counts
                    .entry((city.name(), city.region()))
                    .or_insert(0_usize) += 1;
            }
            cities
                .into_iter()
                .map(|city| {
                    let mut title = city.display_name();
                    if name_counts[city.name()] > 1 {
                        title.push_str(&format!(" · {}", city.region()));
                        if path_counts[&(city.name(), city.region())] > 1 {
                            title.push_str(&format!(" · {:.5}°", city.longitude()));
                        }
                    }
                    OverseasCityChoice {
                        id: city.id().to_owned(),
                        title,
                    }
                })
                .collect()
        })
    }
    /// 已加载主要城市目录时按其筛选，基础测试目录未配置时允许全部地点。
    fn is_selectable(&self, place: &OverseasPlace) -> bool {
        self.major_city_ids
            .as_ref()
            .is_none_or(|ids| ids.contains(place.id()))
    }
    /// 按国家、一级地区和稳定标识精确查找海外地点。
    fn overseas_city(&self, country: &str, region: &str, city: &str) -> Option<&OverseasPlace> {
        if is_domestic_code(country) {
            return None;
        }
        self.places.iter().find(|place| {
            place.country() == country && place.region() == region && place.id() == city
        })
    }

    /// 将完整选择解析为可提交地点，组合消歧标签、经度及候选时区。
    pub(crate) fn resolve(&self, selection: &PlaceSelection) -> Option<CommittedPlace> {
        let (parts, longitude) = match selection {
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
                (parts, place.longitude())
            }
        };
        let mut display_parts: Vec<String> = Vec::new();
        for part in parts {
            if !part.is_empty() && display_parts.last() != Some(&part) {
                display_parts.push(part);
            }
        }
        let id = match selection {
            PlaceSelection::Domestic { city, county, .. } => {
                if county.is_empty() {
                    city
                } else {
                    county
                }
            }
            PlaceSelection::Overseas { city, .. } => city,
        };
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

    /// 首次国内搜索时构建缓存，扫描与排序阶段不再为未命中条目分配字符串。
    fn domestic_search_entries(&self) -> &[DomesticSearchEntry] {
        self.domestic_search.get_or_init(|| {
            let mut entries = Vec::new();
            for (province_index, province) in self.provinces.iter().enumerate() {
                for (city_index, city) in province.cities.iter().enumerate() {
                    entries.push(DomesticSearchEntry {
                        province_index,
                        city_index,
                        county_index: None,
                        context: province.name.clone(),
                        name_lower: city.name.to_lowercase(),
                        search_text: format!("{} {}", city.name, province.name).to_lowercase(),
                    });
                    let county_context = format!("{} / {}", province.name, city.name);
                    for (county_index, county) in city.counties.iter().enumerate() {
                        entries.push(DomesticSearchEntry {
                            province_index,
                            city_index,
                            county_index: Some(county_index),
                            context: county_context.clone(),
                            name_lower: county.name.to_lowercase(),
                            search_text: format!("{} {county_context}", county.name).to_lowercase(),
                        });
                    }
                }
            }
            entries
        })
    }

    /// 首次搜索时为可选城市生成检索键，对同国同地区的重名记录附加经度。
    fn overseas_search_entries(&self) -> &[OverseasSearchEntry] {
        self.overseas_search.get_or_init(|| {
            let selectable: Vec<_> = self
                .places
                .iter()
                .enumerate()
                .filter(|(_, p)| !is_domestic_code(p.country()) && self.is_selectable(p))
                .collect();
            let mut counts = BTreeMap::new();
            for (_, place) in &selectable {
                *counts
                    .entry((place.country(), place.region(), place.name()))
                    .or_insert(0usize) += 1;
            }
            selectable
                .into_iter()
                .map(|(place_index, place)| {
                    let context = format!(
                        "{} / {} / {}",
                        self.continent_name(place.country()),
                        self.country_name(place.country()),
                        place.region()
                    );
                    let name = if counts[&(place.country(), place.region(), place.name())] > 1 {
                        format!("{} · {:.5}°", place.name(), place.longitude())
                    } else {
                        place.name().to_owned()
                    };
                    let name_lower = name.to_lowercase();
                    let text = format!("{name} {} {context}", place.english_name());
                    let search_text = search_queries(&text).join("\n");
                    OverseasSearchEntry {
                        place_index,
                        name,
                        name_lower,
                        context,
                        search_text,
                    }
                })
                .collect()
        })
    }

    /// 搜索国内市县名称或海外双语地名及上下文，结果携带完整路径以区分同名。
    /// 名称命中优先，稳定排序后最多返回 50 项；仅对最终 Top-50 构造结果字符串。
    pub(crate) fn search(&self, mode: PlaceMode, query: &str) -> Vec<PlaceSearchResult> {
        const MAX_RESULTS: usize = 50;
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        // 目录来源同时含简体和繁体名称；查询也必须同时覆盖两种用字。
        let queries = search_queries(query);
        let compare = |left: &(bool, usize, &str, &str), right: &(bool, usize, &str, &str)| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.2.cmp(right.2))
                .then_with(|| left.3.cmp(right.3))
                .then_with(|| left.1.cmp(&right.1))
        };
        match mode {
            PlaceMode::Domestic => {
                let entries = self.domestic_search_entries();
                let mut candidates: Vec<(bool, usize, &str, &str)> = Vec::new();
                for (index, entry) in entries.iter().enumerate() {
                    if queries
                        .iter()
                        .any(|query| entry.search_text.contains(query))
                    {
                        let province = &self.provinces[entry.province_index];
                        let city = &province.cities[entry.city_index];
                        let name = match entry.county_index {
                            None => city.name.as_str(),
                            Some(county_index) => city.counties[county_index].name.as_str(),
                        };
                        let name_hit = queries
                            .iter()
                            .any(|query| entry.name_lower.contains(query));
                        candidates.push((name_hit, index, name, entry.context.as_str()));
                    }
                }
                if candidates.len() > MAX_RESULTS {
                    candidates.select_nth_unstable_by(MAX_RESULTS, compare);
                    candidates.truncate(MAX_RESULTS);
                }
                candidates.sort_unstable_by(compare);
                candidates
                    .into_iter()
                    .map(|(_, entry_index, name, _)| {
                        let entry = &entries[entry_index];
                        let province = &self.provinces[entry.province_index];
                        let city = &province.cities[entry.city_index];
                        match entry.county_index {
                            None => PlaceSearchResult {
                                name: name.to_owned(),
                                context: entry.context.clone(),
                                target: PlaceSearchTarget::City {
                                    province: province.id.clone(),
                                    city: city.id.clone(),
                                },
                            },
                            Some(county_index) => {
                                let county = &city.counties[county_index];
                                PlaceSearchResult {
                                    name: name.to_owned(),
                                    context: entry.context.clone(),
                                    target: PlaceSearchTarget::Selection(
                                        PlaceSelection::Domestic {
                                            province: province.id.clone(),
                                            city: city.id.clone(),
                                            county: county.id.clone(),
                                        },
                                    ),
                                }
                            }
                        }
                    })
                    .collect()
            }
            PlaceMode::Overseas => {
                let entries = self.overseas_search_entries();
                let mut candidates: Vec<(bool, usize, &str, &str)> = Vec::new();
                for (index, entry) in entries.iter().enumerate() {
                    if queries
                        .iter()
                        .any(|query| entry.search_text.contains(query))
                    {
                        let name_hit = queries
                            .iter()
                            .any(|query| entry.name_lower.contains(query));
                        candidates.push((
                            name_hit,
                            index,
                            entry.name.as_str(),
                            entry.context.as_str(),
                        ));
                    }
                }
                if candidates.len() > MAX_RESULTS {
                    candidates.select_nth_unstable_by(MAX_RESULTS, compare);
                    candidates.truncate(MAX_RESULTS);
                }
                candidates.sort_unstable_by(compare);
                candidates
                    .into_iter()
                    .map(|(_, entry_index, _, _)| {
                        let entry = &entries[entry_index];
                        let place = &self.places[entry.place_index];
                        PlaceSearchResult {
                            name: entry.name.clone(),
                            context: entry.context.clone(),
                            target: PlaceSearchTarget::Selection(PlaceSelection::Overseas {
                                country: place.country().to_owned(),
                                region: place.region().to_owned(),
                                city: place.id().to_owned(),
                            }),
                        }
                    })
                    .collect()
            }
        }
    }
}

/// 将查询扩展为原文、简体和繁体三种形式，并保持顺序去重。
fn search_queries(query: &str) -> Vec<String> {
    let mut queries = Vec::with_capacity(3);
    for value in [
        query.to_owned(),
        crate::i18n::to_simplified(query),
        crate::i18n::to_traditional(query),
    ] {
        let value = value.to_lowercase();
        if !queries.contains(&value) {
            queries.push(value);
        }
    }
    queries
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlaceSearchTarget {
    City { province: String, city: String },
    Selection(PlaceSelection),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlaceSearchResult {
    pub(crate) name: String,
    pub(crate) context: String,
    pub(crate) target: PlaceSearchTarget,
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

    /// 准备指定模式的暂存选择，仅在模式一致时恢复已提交路径。
    pub(crate) fn open(&mut self, mode: PlaceMode, catalog: &PlaceCatalog) {
        self.mode = mode;
        self.continent = None;
        self.country = None;
        self.region = None;
        self.city = None;
        self.county = None;
        if let Some(committed) = &self.committed
            && committed.selection.mode() == mode
        {
            match &committed.selection {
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
                }
            }
        }
    }
    /// 校验海外洲选择并清空全部下级暂存值。
    pub(crate) fn choose_continent(&mut self, catalog: &PlaceCatalog, continent: &str) -> bool {
        if self.mode != PlaceMode::Overseas
            || !catalog.continents().any(|(code, _)| code == continent)
        {
            return false;
        }
        self.continent = Some(continent.to_owned());
        self.country = None;
        self.region = None;
        self.city = None;
        self.county = None;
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
        let valid = match self.mode {
            PlaceMode::Domestic => catalog.province(region).is_some(),
            PlaceMode::Overseas => false,
        };
        if !valid {
            return false;
        }
        self.region = Some(region.to_owned());
        self.city = None;
        self.county = None;
        true
    }
    /// 校验城市父级后暂存选择，海外城市同时补齐其一级地区。
    pub(crate) fn choose_city(&mut self, catalog: &PlaceCatalog, city: &str) -> bool {
        let valid = match self.mode {
            PlaceMode::Domestic => self
                .region()
                .and_then(|region| catalog.city(region, city))
                .is_some(),
            PlaceMode::Overseas => self.country().is_some_and(|country| {
                catalog
                    .places
                    .iter()
                    .any(|place| place.country() == country && place.id() == city)
            }),
        };
        if !valid {
            return false;
        }
        if self.mode == PlaceMode::Overseas {
            self.region = self.country().and_then(|country| {
                catalog
                    .places
                    .iter()
                    .find(|place| place.country() == country && place.id() == city)
                    .map(|place| place.region().to_owned())
            });
        }
        self.city = Some(city.to_owned());
        self.county = None;
        true
    }
    /// 选择当前城市下的县级地区，空字符串表示使用城市本身。
    pub(crate) fn choose_county(&mut self, catalog: &PlaceCatalog, county: &str) -> bool {
        if county.is_empty()
            && self.mode == PlaceMode::Domestic
            && self
                .region()
                .zip(self.city())
                .and_then(|(province, city)| catalog.city(province, city))
                .is_some()
        {
            self.county = None;
            return true;
        }
        if self.mode != PlaceMode::Domestic
            || self
                .region()
                .zip(self.city())
                .and_then(|(province, city)| catalog.county(province, city, county))
                .is_none()
        {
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
                        self.continent =
                            catalog.country(country).map(|item| item.continent.clone());
                        self.country = Some(country.clone());
                        self.region = Some(region.clone());
                        self.city = Some(city.clone());
                        self.county = None;
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/workspace/input/places.rs"]
mod tests;
