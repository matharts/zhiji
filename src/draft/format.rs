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

impl From<Display> for DraftDisplay {
    /// 把运行时显示设置转换成分版本的磁盘字段。
    fn from(value: Display) -> Self {
        Self {
            laiyin: value.laiyin,
            stem: value.stem,
            branch: value.branch,
            palace: value.palace,
            yearly: value.yearly,
            birth: value.birth,
            self_transform: value.self_transform,
            self_direction: value.self_direction.into(),
        }
    }
}

impl From<DraftDisplay> for Display {
    /// 把磁盘显示设置还原成运行时类型。
    fn from(value: DraftDisplay) -> Self {
        Self {
            laiyin: value.laiyin,
            stem: value.stem,
            branch: value.branch,
            palace: value.palace,
            yearly: value.yearly,
            birth: value.birth,
            self_transform: value.self_transform,
            self_direction: value.self_direction.into(),
        }
    }
}

impl From<SelfDirection> for DraftSelfDirection {
    /// 把运行时自化方向映射为磁盘枚举。
    fn from(value: SelfDirection) -> Self {
        match value {
            SelfDirection::All => Self::All,
            SelfDirection::None => Self::None,
            SelfDirection::Inward => Self::Inward,
            SelfDirection::Outward => Self::Outward,
        }
    }
}

impl From<DraftSelfDirection> for SelfDirection {
    /// 把磁盘自化方向还原为运行时枚举。
    fn from(value: DraftSelfDirection) -> Self {
        match value {
            DraftSelfDirection::All => Self::All,
            DraftSelfDirection::None => Self::None,
            DraftSelfDirection::Inward => Self::Inward,
            DraftSelfDirection::Outward => Self::Outward,
        }
    }
}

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

impl From<Mark> for DraftMark {
    /// 把运行时标注拆成不依赖运行时类型的磁盘字段。
    fn from(value: Mark) -> Self {
        Self {
            ink: value.ink.into(),
            weight: value.weight.into(),
            stroke_width: value.stroke_width,
            kind: value.kind.into(),
        }
    }
}

impl From<DraftMark> for Mark {
    /// 把磁盘标注还原成运行时标注。
    fn from(value: DraftMark) -> Self {
        Self {
            ink: value.ink.into(),
            weight: value.weight.into(),
            stroke_width: value.stroke_width,
            kind: value.kind.into(),
        }
    }
}

impl From<Ink> for DraftInk {
    /// 保持既有墨色名称，把运行时墨色映射到磁盘枚举。
    fn from(value: Ink) -> Self {
        match value {
            Ink::Red => Self::Red,
            Ink::Orange => Self::Orange,
            Ink::Yellow => Self::Yellow,
            Ink::Green => Self::Green,
            Ink::Blue => Self::Blue,
            Ink::Black => Self::Black,
            Ink::Indigo => Self::Indigo,
            Ink::Teal => Self::Teal,
            Ink::Jade => Self::Jade,
            Ink::Violet => Self::Violet,
            Ink::Gold => Self::Gold,
            Ink::Graphite => Self::Graphite,
            Ink::Custom(red, green, blue) => Self::Custom(red, green, blue),
        }
    }
}

impl From<DraftInk> for Ink {
    /// 把磁盘墨色还原为运行时墨色。
    fn from(value: DraftInk) -> Self {
        match value {
            DraftInk::Red => Self::Red,
            DraftInk::Orange => Self::Orange,
            DraftInk::Yellow => Self::Yellow,
            DraftInk::Green => Self::Green,
            DraftInk::Blue => Self::Blue,
            DraftInk::Black => Self::Black,
            DraftInk::Indigo => Self::Indigo,
            DraftInk::Teal => Self::Teal,
            DraftInk::Jade => Self::Jade,
            DraftInk::Violet => Self::Violet,
            DraftInk::Gold => Self::Gold,
            DraftInk::Graphite => Self::Graphite,
            DraftInk::Custom(red, green, blue) => Self::Custom(red, green, blue),
        }
    }
}

impl From<Weight> for DraftWeight {
    /// 把运行时线宽档位映射到磁盘枚举。
    fn from(value: Weight) -> Self {
        match value {
            Weight::Thin => Self::Thin,
            Weight::Medium => Self::Medium,
            Weight::Thick => Self::Thick,
        }
    }
}

impl From<DraftWeight> for Weight {
    /// 把磁盘线宽档位还原为运行时枚举。
    fn from(value: DraftWeight) -> Self {
        match value {
            DraftWeight::Thin => Self::Thin,
            DraftWeight::Medium => Self::Medium,
            DraftWeight::Thick => Self::Thick,
        }
    }
}

impl From<MarkKind> for DraftMarkKind {
    /// 把运行时几何和文字标注映射到磁盘枚举。
    fn from(value: MarkKind) -> Self {
        match value {
            MarkKind::Pen(points) => Self::Pen(points),
            MarkKind::Highlighter(points) => Self::Highlighter(points),
            MarkKind::Line(start, end) => Self::Line(start, end),
            MarkKind::Arrow(start, end) => Self::Arrow(start, end),
            MarkKind::Rectangle(start, end) => Self::Rectangle(start, end),
            MarkKind::Ellipse(start, end) => Self::Ellipse(start, end),
            MarkKind::Text {
                origin,
                value,
                size,
            } => Self::Text {
                origin,
                value,
                size,
            },
        }
    }
}

impl From<DraftMarkKind> for MarkKind {
    /// 把磁盘几何和文字标注还原为运行时枚举。
    fn from(value: DraftMarkKind) -> Self {
        match value {
            DraftMarkKind::Pen(points) => Self::Pen(points),
            DraftMarkKind::Highlighter(points) => Self::Highlighter(points),
            DraftMarkKind::Line(start, end) => Self::Line(start, end),
            DraftMarkKind::Arrow(start, end) => Self::Arrow(start, end),
            DraftMarkKind::Rectangle(start, end) => Self::Rectangle(start, end),
            DraftMarkKind::Ellipse(start, end) => Self::Ellipse(start, end),
            DraftMarkKind::Text {
                origin,
                value,
                size,
            } => Self::Text {
                origin,
                value,
                size,
            },
        }
    }
}

impl From<Comment> for DraftComment {
    /// 把运行时批注转换成磁盘字段，路径标注逐条转换。
    fn from(value: Comment) -> Self {
        Self {
            position: value.position,
            title: value.title,
            body: value.body,
            marks: value.marks.into_iter().map(Into::into).collect(),
            visible: value.visible,
        }
    }
}

impl From<DraftComment> for Comment {
    /// 把磁盘批注还原成运行时批注。
    fn from(value: DraftComment) -> Self {
        Self {
            position: value.position,
            title: value.title,
            body: value.body,
            marks: value.marks.into_iter().map(Into::into).collect(),
            visible: value.visible,
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/draft/format.rs"]
mod tests;
