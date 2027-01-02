//! 命例 `.ziwei` 的磁盘映射结构；运行时类型只通过显式转换进入或离开这一层。
//!
//! 命名约定：`Case*`（`src/session/meta.rs`）表达领域与产品层的“命例”概念；
//! 本模块及 `Draft*` 类型专指 `.ziwei` 文件持久化、编辑基线与磁盘序列化映射层。

use serde::{Deserialize, Serialize};
use zhiji_core::{StarId, Transformation};

use crate::annotation::{Ink, Mark, MarkKind, Point, StoredMark, StoredMarkKind, Weight};
use crate::color::{Palette, Rgb};
use crate::session::{CaseMeta, CaseSource, Display, DivinationKind, SelfDirection};
use crate::workspace::comments::Comment;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) id: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) note: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) created_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) updated_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) source: Option<DraftCaseSource>,
}

impl DraftMeta {
    /// 当全部元信息均为空时省略整个 `meta` 字段，保持磁盘文件简洁。
    pub(super) fn is_empty(&self) -> bool {
        self.id.is_none()
            && self.title.is_empty()
            && self.note.is_empty()
            && self.tags.is_empty()
            && self.created_at.is_none()
            && self.updated_at.is_none()
            && self.source.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DraftDivinationKind {
    Random,
    Clock,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum DraftCaseSource {
    Manual,
    Solar {
        date_time: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timezone: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        longitude: Option<f64>,
        late_zi_next: bool,
    },
    Lunar {
        year: i32,
        month: u8,
        leap: bool,
        day: u8,
        hour_branch: u8,
    },
    Pillars {
        pillars: String,
        selected_time: String,
        late_zi_next: bool,
        pillar_day_start_zi: bool,
    },
    Divination {
        method: DraftDivinationKind,
        local_date_time: String,
        late_zi_next: bool,
    },
}

impl From<DivinationKind> for DraftDivinationKind {
    fn from(value: DivinationKind) -> Self {
        match value {
            DivinationKind::Random => Self::Random,
            DivinationKind::Clock => Self::Clock,
        }
    }
}

impl From<DraftDivinationKind> for DivinationKind {
    fn from(value: DraftDivinationKind) -> Self {
        match value {
            DraftDivinationKind::Random => Self::Random,
            DraftDivinationKind::Clock => Self::Clock,
        }
    }
}

impl From<CaseSource> for DraftCaseSource {
    fn from(value: CaseSource) -> Self {
        match value {
            CaseSource::Manual => Self::Manual,
            CaseSource::Solar {
                date_time,
                place,
                timezone,
                longitude,
                late_zi_next,
            } => Self::Solar {
                date_time,
                place,
                timezone,
                longitude,
                late_zi_next,
            },
            CaseSource::Lunar {
                year,
                month,
                leap,
                day,
                hour_branch,
            } => Self::Lunar {
                year,
                month,
                leap,
                day,
                hour_branch,
            },
            CaseSource::Pillars {
                pillars,
                selected_time,
                late_zi_next,
                pillar_day_start_zi,
            } => Self::Pillars {
                pillars,
                selected_time,
                late_zi_next,
                pillar_day_start_zi,
            },
            CaseSource::Divination {
                kind,
                local_date_time,
                late_zi_next,
            } => Self::Divination {
                method: kind.into(),
                local_date_time,
                late_zi_next,
            },
        }
    }
}

impl From<DraftCaseSource> for CaseSource {
    fn from(value: DraftCaseSource) -> Self {
        match value {
            DraftCaseSource::Manual => Self::Manual,
            DraftCaseSource::Solar {
                date_time,
                place,
                timezone,
                longitude,
                late_zi_next,
            } => Self::Solar {
                date_time,
                place,
                timezone,
                longitude,
                late_zi_next,
            },
            DraftCaseSource::Lunar {
                year,
                month,
                leap,
                day,
                hour_branch,
            } => Self::Lunar {
                year,
                month,
                leap,
                day,
                hour_branch,
            },
            DraftCaseSource::Pillars {
                pillars,
                selected_time,
                late_zi_next,
                pillar_day_start_zi,
            } => Self::Pillars {
                pillars,
                selected_time,
                late_zi_next,
                pillar_day_start_zi,
            },
            DraftCaseSource::Divination {
                method,
                local_date_time,
                late_zi_next,
            } => Self::Divination {
                kind: method.into(),
                local_date_time,
                late_zi_next,
            },
        }
    }
}

impl From<CaseMeta> for DraftMeta {
    fn from(value: CaseMeta) -> Self {
        Self {
            id: value.id,
            title: value.title,
            note: value.note,
            tags: value.tags,
            created_at: value.created_at,
            updated_at: value.updated_at,
            source: value.source.map(Into::into),
        }
    }
}

impl From<DraftMeta> for CaseMeta {
    fn from(value: DraftMeta) -> Self {
        Self {
            id: value.id,
            title: value.title,
            note: value.note,
            tags: value.tags,
            created_at: value.created_at,
            updated_at: value.updated_at,
            source: value.source.map(Into::into),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftDisplay {
    pub(super) laiyin: bool,
    pub(super) stem: bool,
    pub(super) branch: bool,
    pub(super) palace: bool,
    pub(super) yearly: bool,
    pub(super) birth: [bool; 4],
    pub(super) self_transform: [bool; 4],
    #[serde(default, skip_serializing_if = "DraftSelfDirection::is_all")]
    pub(super) self_direction: DraftSelfDirection,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DraftSelfDirection {
    #[default]
    All,
    None,
    Inward,
    Outward,
}

impl DraftSelfDirection {
    /// 判断是否为默认的全显示，用于省略缺省字段。
    fn is_all(&self) -> bool {
        *self == Self::All
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DraftStar {
    Ziwei,
    Tianji,
    Taiyang,
    Wuqu,
    Tiantong,
    Lianzhen,
    Tianfu,
    Taiyin,
    Tanlang,
    Jumen,
    Tianxiang,
    Tianliang,
    Qisha,
    Pojun,
    Zuofu,
    Youbi,
    Wenchang,
    Wenqu,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftFlying {
    pub(super) branch: u8,
    pub(super) stars: [DraftStar; 4],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftPalette {
    pub(super) colors: [[u8; 3]; 4],
    pub(super) opacity: [u8; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftMark {
    pub(super) ink: DraftInk,
    pub(super) weight: DraftWeight,
    pub(super) stroke_width: f32,
    pub(super) kind: DraftMarkKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum DraftInk {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Black,
    Indigo,
    Teal,
    Jade,
    Violet,
    Gold,
    Graphite,
    Custom(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum DraftWeight {
    Thin,
    Medium,
    Thick,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum DraftMarkKind {
    Pen(Vec<Point>),
    Highlighter(Vec<Point>),
    Line(Point, Point),
    Arrow(Point, Point),
    Rectangle(Point, Point),
    Ellipse(Point, Point),
    Text {
        origin: Point,
        value: String,
        size: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftComment {
    pub(super) position: [f32; 2],
    pub(super) title: String,
    pub(super) body: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) marks: Vec<DraftMark>,
    #[serde(default = "visible", skip_serializing_if = "is_visible")]
    pub(super) visible: bool,
}

/// 批注可见性缺省为显示。
fn visible() -> bool {
    true
}

/// 省略值为 true 的可见性字段，保持既有磁盘形状。
fn is_visible(value: &bool) -> bool {
    *value
}

impl StoredMark for DraftMark {
    /// 读取草稿标注的线宽，供恢复时复用统一校验。
    fn stroke_width(&self) -> f32 {
        self.stroke_width
    }

    /// 把草稿标注转成校验视图，路径仍指向原数据。
    fn kind(&self) -> StoredMarkKind<'_> {
        match &self.kind {
            DraftMarkKind::Pen(points) => StoredMarkKind::Pen(points),
            DraftMarkKind::Highlighter(points) => StoredMarkKind::Highlighter(points),
            DraftMarkKind::Line(start, end) => StoredMarkKind::Line(*start, *end),
            DraftMarkKind::Arrow(start, end) => StoredMarkKind::Arrow(*start, *end),
            DraftMarkKind::Rectangle(start, end) => StoredMarkKind::Rectangle(*start, *end),
            DraftMarkKind::Ellipse(start, end) => StoredMarkKind::Ellipse(*start, *end),
            DraftMarkKind::Text {
                origin,
                value,
                size,
            } => StoredMarkKind::Text {
                origin: *origin,
                value,
                size: *size,
            },
        }
    }
}

/// 为字段同构的运行时与草稿结构体生成双向 `From` 实现。
macro_rules! mirror_struct_from {
    (@impl $from:ident, $to:ident;
        direct: [$($d:ident),* $(,)?],
        into: [$($i:ident),* $(,)?],
        vec: [$($v:ident),* $(,)?]
    ) => {
        impl From<$from> for $to {
            fn from(value: $from) -> Self {
                Self {
                    $($d: value.$d,)*
                    $($i: value.$i.into(),)*
                    $($v: value.$v.into_iter().map(Into::into).collect(),)*
                }
            }
        }
    };
    ($a:ident, $b:ident {
        direct: [$($d:ident),* $(,)?],
        into: [$($i:ident),* $(,)?],
        vec: [$($v:ident),* $(,)?] $(,)?
    }) => {
        mirror_struct_from!(@impl $a, $b; direct: [$($d),*], into: [$($i),*], vec: [$($v),*]);
        mirror_struct_from!(@impl $b, $a; direct: [$($d),*], into: [$($i),*], vec: [$($v),*]);
    };
}

/// 为变体同构的运行时与草稿枚举生成双向 `From` 实现。
macro_rules! mirror_enum_from {
    (@impl $from:ident, $to:ident; $($body:tt)*) => {
        impl From<$from> for $to {
            fn from(value: $from) -> Self {
                mirror_enum_from!(@match $from, $to, value; [] $($body)*)
            }
        }
    };
    (@match $from:ident, $to:ident, $val:ident; [$($arms:tt)*]) => {
        match $val { $($arms)* }
    };
    (@match $from:ident, $to:ident, $val:ident; [$($arms:tt)*] $v:ident ($($f:ident),+) $(, $($rest:tt)*)?) => {
        mirror_enum_from!(@match $from, $to, $val;
            [$($arms)* $from::$v($($f),+) => $to::$v($($f),+), ]
            $($($rest)*)?
        )
    };
    (@match $from:ident, $to:ident, $val:ident; [$($arms:tt)*] $v:ident { $($f:ident),+ } $(, $($rest:tt)*)?) => {
        mirror_enum_from!(@match $from, $to, $val;
            [$($arms)* $from::$v { $($f),+ } => $to::$v { $($f),+ }, ]
            $($($rest)*)?
        )
    };
    (@match $from:ident, $to:ident, $val:ident; [$($arms:tt)*] $v:ident $(, $($rest:tt)*)?) => {
        mirror_enum_from!(@match $from, $to, $val;
            [$($arms)* $from::$v => $to::$v, ]
            $($($rest)*)?
        )
    };
    ($a:ident, $b:ident { $($body:tt)* }) => {
        mirror_enum_from!(@impl $a, $b; $($body)*);
        mirror_enum_from!(@impl $b, $a; $($body)*);
    };
}

mirror_enum_from!(
    StarId,
    DraftStar {
        Ziwei,
        Tianji,
        Taiyang,
        Wuqu,
        Tiantong,
        Lianzhen,
        Tianfu,
        Taiyin,
        Tanlang,
        Jumen,
        Tianxiang,
        Tianliang,
        Qisha,
        Pojun,
        Zuofu,
        Youbi,
        Wenchang,
        Wenqu,
    }
);

mirror_struct_from!(
    Display,
    DraftDisplay {
        direct: [laiyin, stem, branch, palace, yearly, birth, self_transform],
        into: [self_direction],
        vec: [],
    }
);

mirror_enum_from!(
    SelfDirection,
    DraftSelfDirection {
        All,
        None,
        Inward,
        Outward,
    }
);

impl From<Palette> for DraftPalette {
    /// 按四化顺序把调色板转换为磁盘数组。
    fn from(value: Palette) -> Self {
        Self {
            colors: Transformation::ALL.map(|kind| {
                let Rgb(red, green, blue) = value.color(kind);
                [red, green, blue]
            }),
            opacity: Transformation::ALL.map(|kind| value.opacity(kind)),
        }
    }
}

impl From<DraftPalette> for Palette {
    /// 按四化顺序把磁盘数组还原为调色板。
    fn from(value: DraftPalette) -> Self {
        let mut palette = Palette::default();
        for (index, kind) in Transformation::ALL.into_iter().enumerate() {
            let [red, green, blue] = value.colors[index];
            palette.set_color(kind, Rgb(red, green, blue));
            palette.set_opacity(kind, value.opacity[index]);
        }
        palette
    }
}

mirror_struct_from!(
    Mark,
    DraftMark {
        direct: [stroke_width],
        into: [ink, weight, kind],
        vec: [],
    }
);

mirror_enum_from!(Ink, DraftInk {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Black,
    Indigo,
    Teal,
    Jade,
    Violet,
    Gold,
    Graphite,
    Custom(red, green, blue),
});

mirror_enum_from!(
    Weight,
    DraftWeight {
        Thin,
        Medium,
        Thick,
    }
);

mirror_enum_from!(MarkKind, DraftMarkKind {
    Pen(points),
    Highlighter(points),
    Line(start, end),
    Arrow(start, end),
    Rectangle(start, end),
    Ellipse(start, end),
    Text { origin, value, size },
});

mirror_struct_from!(
    Comment,
    DraftComment {
        direct: [position, title, body, visible],
        into: [],
        vec: [marks],
    }
);

#[cfg(test)]
#[path = "../../tests/unit/draft/format.rs"]
mod tests;
