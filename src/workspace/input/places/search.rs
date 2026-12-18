//! 地点检索索引构建、简繁双语匹配排序与搜索结果构造。

use std::collections::BTreeMap;

use super::catalog::{PlaceCatalog, PlaceMode, is_domestic_code};
use super::draft::PlaceSelection;

/// 首次国内搜索时构建的平面索引，避免每次按键为数千县区重复拼接字符串。
#[derive(Debug)]
pub(super) struct DomesticSearchEntry {
    province_index: usize,
    city_index: usize,
    county_index: Option<usize>,
    context: String,
    name_lower: String,
    search_text: String,
}

/// 检索键同时收录两套界面实际显示的用字，避免从简体反推原名。
#[derive(Debug)]
pub(super) struct OverseasSearchEntry {
    place_index: usize,
    name: String,
    name_lower: String,
    context: String,
    search_text: String,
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

impl PlaceCatalog {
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
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        // 目录来源同时含简体和繁体名称；查询也必须同时覆盖两种用字。
        let queries = search_queries(query);
        match mode {
            PlaceMode::Domestic => {
                let entries = self.domestic_search_entries();
                search_top(entries, &queries, |entry| {
                    let city = &self.provinces[entry.province_index].cities[entry.city_index];
                    let name = match entry.county_index {
                        None => city.name.as_str(),
                        Some(county_index) => city.counties[county_index].name.as_str(),
                    };
                    (
                        entry.search_text.as_str(),
                        entry.name_lower.as_str(),
                        name,
                        entry.context.as_str(),
                    )
                })
                .into_iter()
                .map(|(entry_index, name)| {
                    let entry = &entries[entry_index];
                    let province = &self.provinces[entry.province_index];
                    let city = &province.cities[entry.city_index];
                    let target = match entry.county_index {
                        None => PlaceSearchTarget::City {
                            province: province.id.clone(),
                            city: city.id.clone(),
                        },
                        Some(county_index) => {
                            PlaceSearchTarget::Selection(PlaceSelection::Domestic {
                                province: province.id.clone(),
                                city: city.id.clone(),
                                county: city.counties[county_index].id.clone(),
                            })
                        }
                    };
                    PlaceSearchResult {
                        name: name.to_owned(),
                        context: entry.context.clone(),
                        target,
                    }
                })
                .collect()
            }
            PlaceMode::Overseas => {
                let entries = self.overseas_search_entries();
                search_top(entries, &queries, |entry| {
                    (
                        entry.search_text.as_str(),
                        entry.name_lower.as_str(),
                        entry.name.as_str(),
                        entry.context.as_str(),
                    )
                })
                .into_iter()
                .map(|(entry_index, _)| {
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

/// 过滤匹配项并按名称命中优先与字典序返回前 50 项的 `(下标, 显示名)`。
fn search_top<'a, T>(
    entries: &'a [T],
    queries: &[String],
    extract: impl Fn(&'a T) -> (&'a str, &'a str, &'a str, &'a str),
) -> Vec<(usize, &'a str)> {
    let matches = |text: &str| queries.iter().any(|q| text.contains(q));
    let candidates = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let (search_text, name_lower, name, context) = extract(entry);
            matches(search_text).then(|| (matches(name_lower), index, name, context))
        })
        .collect();
    top_candidates(candidates)
        .into_iter()
        .map(|(_, index, name, _)| (index, name))
        .collect()
}

/// 按名称命中优先与字典序稳定选取前 50 项候选。
fn top_candidates<'a>(
    mut candidates: Vec<(bool, usize, &'a str, &'a str)>,
) -> Vec<(bool, usize, &'a str, &'a str)> {
    const MAX_RESULTS: usize = 50;
    let compare = |left: &(bool, usize, &str, &str), right: &(bool, usize, &str, &str)| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.2.cmp(right.2))
            .then_with(|| left.3.cmp(right.3))
            .then_with(|| left.1.cmp(&right.1))
    };
    if candidates.len() > MAX_RESULTS {
        candidates.select_nth_unstable_by(MAX_RESULTS, compare);
        candidates.truncate(MAX_RESULTS);
    }
    candidates.sort_unstable_by(compare);
    candidates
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
