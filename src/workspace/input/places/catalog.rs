//! 国内区划与海外地点数据结构、内嵌资源加载、静态目录缓存及基础查询。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;

use super::search::{DomesticSearchEntry, OverseasSearchEntry};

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
    pub(super) population: u64,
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
    pub(super) fn english_name(&self) -> &str {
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
pub(in crate::workspace::input) struct OverseasCityChoice {
    pub(in crate::workspace::input) id: String,
    pub(in crate::workspace::input) title: String,
}

#[derive(Debug)]
pub(super) struct TimezoneIndex {
    pub(super) places: fst::Map<&'static [u8]>,
    groups: Vec<Vec<String>>,
}

impl TimezoneIndex {
    pub(super) fn embedded() -> Result<Self, String> {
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

    pub(super) fn get(&self, id: &str) -> Option<&Vec<String>> {
        self.groups.get(self.places.get(id)? as usize)
    }
}

#[derive(Debug)]
pub(crate) struct PlaceCatalog {
    pub(super) provinces: Vec<Province>,
    pub(super) places: Vec<OverseasPlace>,
    all_countries: Vec<Country>,
    countries: Vec<Country>,
    overseas_choices: BTreeMap<String, OnceLock<Vec<OverseasCityChoice>>>,
    pub(super) domestic_search: OnceLock<Vec<DomesticSearchEntry>>,
    pub(super) overseas_search: OnceLock<Vec<OverseasSearchEntry>>,
    pub(super) major_city_ids: Option<BTreeSet<String>>,
    pub(super) timezones: Option<TimezoneIndex>,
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
pub(super) fn is_domestic_code(code: &str) -> bool {
    matches!(code, "CN" | "HK" | "MO" | "TW")
}

impl PlaceCatalog {
    /// 加载内嵌地点、主要城市和时区映射，并检查所有可选地点的时区有效性。
    fn load_embedded() -> Result<Self, String> {
        let mut catalog = Self::from_json(
            include_str!("../../../../assets/data/birthplace-china.json"),
            include_str!("../../../../assets/data/birthplace-regions.json"),
            include_str!("../../../../assets/data/birthplace-countries.json"),
        )?;
        let major: MajorCityData = serde_json::from_str(include_str!(
            "../../../../assets/data/birthplace-major-cities.json"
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
    pub(super) fn from_json(china: &str, world: &str, countries: &str) -> Result<Self, String> {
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
    pub(super) fn country_name<'a>(&'a self, code: &'a str) -> &'a str {
        self.country(code)
            .map_or(code, |country| country.name.as_str())
    }
    /// 返回国家所属洲的中文名，缺失时为空。
    pub(super) fn continent_name(&self, country: &str) -> &str {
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
    pub(in crate::workspace::input) fn overseas_city_choices(
        &self,
        country: &str,
    ) -> &[OverseasCityChoice] {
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
    pub(super) fn is_selectable(&self, place: &OverseasPlace) -> bool {
        self.major_city_ids
            .as_ref()
            .is_none_or(|ids| ids.contains(place.id()))
    }
    /// 按国家、一级地区和稳定标识精确查找海外地点。
    pub(super) fn overseas_city(
        &self,
        country: &str,
        region: &str,
        city: &str,
    ) -> Option<&OverseasPlace> {
        if is_domestic_code(country) {
            return None;
        }
        self.places.iter().find(|place| {
            place.country() == country && place.region() == region && place.id() == city
        })
    }
}
