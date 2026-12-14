//! 草稿 v4 的磁盘结构；运行时类型只通过显式转换进入或离开这一层。

use serde::{Deserialize, Serialize};
use zhiji_core::Transformation;

use crate::annotation::{Ink, Mark, MarkKind, Point, StoredMark, StoredMarkKind, Weight};
use crate::color::{Palette, Rgb};
use crate::session::{Display, SelfDirection};
use crate::workspace::comments::Comment;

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

/// 批注可见性缺省为显示，兼容旧草稿。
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
