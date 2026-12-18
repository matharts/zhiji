//! 官方国内区划与独立来源的海外地点目录、查询和暂存选择。

mod catalog;
mod draft;
mod search;

pub(crate) use catalog::{PlaceCatalog, PlaceMode, ensure_catalog, loaded_catalog};
pub(crate) use draft::{CommittedPlace, PlaceDraft, PlaceSelection};
pub(crate) use search::PlaceSearchResult;

#[cfg(test)]
use std::collections::BTreeMap;

#[cfg(test)]
use catalog::{CONTINENTS, OverseasPlace, TimezoneIndex, is_domestic_code};
#[cfg(test)]
use search::PlaceSearchTarget;

#[cfg(test)]
#[path = "../../../../tests/unit/workspace/input/places.rs"]
mod tests;
