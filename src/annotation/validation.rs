//! 校验持久化标注的数量、资源规模和几何有效性。

use super::{Mark, MarkKind, Point};

const MAX_MARKS: usize = 10_000;
const MAX_POINTS: usize = 1_000_000;
const MAX_TEXT: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValidationError {
    TooManyMarks,
    TooManyPoints,
    TextTooLong,
    InvalidStroke,
    InvalidMark,
}

impl ValidationError {
    /// 给编辑失败提供可操作的恢复提示。
    pub(crate) fn edit_message(self) -> &'static str {
        match self {
            Self::TooManyMarks => "标注已达上限，请移除其他标注后重试",
            Self::TooManyPoints => "笔画点数超出上限，请减少笔画后重试",
            Self::TextTooLong => "文字标注过长，请缩短后重试",
            Self::InvalidMark | Self::InvalidStroke => "标注数据无效，请调整后重试",
        }
    }
}

/// 草稿和运行时标注共用的只读字段视图，避免校验时复制路径。
pub(crate) trait StoredMark {
    /// 返回标注线宽，供统一的范围校验。
    fn stroke_width(&self) -> f32;

    /// 返回标注种类的只读视图，几何和文字都从原数据借出。
    fn kind(&self) -> StoredMarkKind<'_>;
}

/// 校验所需的标注种类视图，不取得运行时标注的所有权。
pub(crate) enum StoredMarkKind<'a> {
    Pen(&'a [Point]),
    Highlighter(&'a [Point]),
    Line(Point, Point),
    Arrow(Point, Point),
    Rectangle(Point, Point),
    Ellipse(Point, Point),
    Text {
        origin: Point,
        value: &'a str,
        size: f32,
    },
}

impl StoredMark for Mark {
    /// 读取运行时标注的线宽。
    fn stroke_width(&self) -> f32 {
        self.stroke_width
    }

    /// 把运行时标注转成校验视图，路径仍指向原数据。
    fn kind(&self) -> StoredMarkKind<'_> {
        match &self.kind {
            MarkKind::Pen(points) => StoredMarkKind::Pen(points),
            MarkKind::Highlighter(points) => StoredMarkKind::Highlighter(points),
            MarkKind::Line(start, end) => StoredMarkKind::Line(*start, *end),
            MarkKind::Arrow(start, end) => StoredMarkKind::Arrow(*start, *end),
            MarkKind::Rectangle(start, end) => StoredMarkKind::Rectangle(*start, *end),
            MarkKind::Ellipse(start, end) => StoredMarkKind::Ellipse(*start, *end),
            MarkKind::Text {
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

/// 已通过校验的通用标注及其资源用量，恢复时可继续检查批注标注。
pub(crate) struct ValidatedMarks {
    marks: Vec<Mark>,
    validation: MarkValidation,
}

impl TryFrom<Vec<Mark>> for ValidatedMarks {
    type Error = ValidationError;

    /// 校验通用标注并保留已用额度，后续校验沿用相同计数。
    fn try_from(marks: Vec<Mark>) -> Result<Self, Self::Error> {
        let validation = MarkValidation::default().check_layers([marks.as_slice()])?;
        Ok(Self { marks, validation })
    }
}

impl ValidatedMarks {
    /// 批注层沿用通用标注的额度，通用标注无需重新扫描。
    pub(crate) fn check_additional_layers<'a>(
        &self,
        layers: impl IntoIterator<Item = &'a [Mark]>,
    ) -> Result<(), ValidationError> {
        self.validation.check_layers(layers).map(|_| ())
    }

    /// 取出已校验的通用标注，供恢复事务安装。
    pub(crate) fn into_inner(self) -> Vec<Mark> {
        self.marks
    }
}

/// 在通用标注和各批注层之间累计整份草稿的资源用量。
#[derive(Clone, Copy, Default)]
pub(crate) struct MarkValidation {
    marks: usize,
    points: usize,
}

impl MarkValidation {
    /// 只累计已提交标注的用量，不重复检查旧笔画中的各个点。
    pub(crate) fn count_layer(mut self, marks: &[Mark]) -> Self {
        self.marks = self.marks.saturating_add(marks.len());
        for mark in marks {
            self.count_points(&mark.kind);
        }
        self
    }

    /// 按草稿的文字上限检查 UTF-8 字节数。
    pub(super) fn check_text(value: &str) -> Result<(), ValidationError> {
        if value.len() > MAX_TEXT {
            return Err(ValidationError::TextTooLong);
        }
        Ok(())
    }

    /// 检查新标注加入后剩余容量，已有标注的几何在草稿读写时校验。
    pub(super) fn check_addition(mut self, kind: &MarkKind) -> Result<(), ValidationError> {
        self.marks = self.marks.saturating_add(1);
        self.count_points(kind);
        self.check_budget()
    }

    /// 检查在编辑或撤销后整份草稿的标注总数和笔画点数。
    pub(super) fn check_budget(self) -> Result<(), ValidationError> {
        self.check_mark_count()?;
        self.check_point_count()
    }

    /// 检查再提交一条非空文字是否会超过文档标注数上限。
    pub(super) fn check_text_addition(mut self, value: &str) -> Result<(), ValidationError> {
        self.marks = self.marks.saturating_add(1);
        self.check_mark_count()?;
        Self::check_text(value)
    }

    /// 返回还能写入新笔画的点数，标注已满时也不能增加笔画。
    pub(crate) fn points_for_new_mark(self) -> usize {
        if self.marks >= MAX_MARKS {
            return 0;
        }
        MAX_POINTS.saturating_sub(self.points)
    }

    /// 只给自由笔和荧光笔累计采样点。
    fn count_points(&mut self, kind: &MarkKind) {
        if let MarkKind::Pen(points) | MarkKind::Highlighter(points) = kind {
            self.points = self.points.saturating_add(points.len());
        }
    }

    /// 等于上限的标注总数仍可持久化。
    fn check_mark_count(self) -> Result<(), ValidationError> {
        if self.marks > MAX_MARKS {
            return Err(ValidationError::TooManyMarks);
        }
        Ok(())
    }

    /// 等于上限的笔画点数仍可持久化。
    fn check_point_count(self) -> Result<(), ValidationError> {
        if self.points > MAX_POINTS {
            return Err(ValidationError::TooManyPoints);
        }
        Ok(())
    }

    /// 继续校验后续标注层的文字、数值和范围，沿用已校验标注的资源计数。
    pub(crate) fn check_layers<'a, M>(
        mut self,
        layers: impl IntoIterator<Item = &'a [M]>,
    ) -> Result<Self, ValidationError>
    where
        M: StoredMark + 'a,
    {
        let valid_point = |point: Point| {
            point
                .iter()
                .all(|p| p.is_finite() && (0.0..=crate::chart::SIZE).contains(p))
        };
        for mark in layers.into_iter().flatten() {
            self.marks = self.marks.saturating_add(1);
            self.check_mark_count()?;
            let stroke_width = mark.stroke_width();
            if !stroke_width.is_finite() || !(0.1..=128.0).contains(&stroke_width) {
                return Err(ValidationError::InvalidStroke);
            }
            let valid = match mark.kind() {
                StoredMarkKind::Pen(points) | StoredMarkKind::Highlighter(points) => {
                    self.points = self.points.saturating_add(points.len());
                    self.check_point_count()?;
                    !points.is_empty() && points.iter().copied().all(valid_point)
                }
                StoredMarkKind::Line(a, b)
                | StoredMarkKind::Arrow(a, b)
                | StoredMarkKind::Rectangle(a, b)
                | StoredMarkKind::Ellipse(a, b) => valid_point(a) && valid_point(b),
                StoredMarkKind::Text {
                    origin,
                    value,
                    size,
                } => {
                    if valid_point(origin) {
                        Self::check_text(value)?;
                    }
                    valid_point(origin) && size.is_finite() && (4.0..=256.0).contains(&size)
                }
            };
            if !valid {
                return Err(ValidationError::InvalidMark);
            }
        }
        Ok(self)
    }
}
