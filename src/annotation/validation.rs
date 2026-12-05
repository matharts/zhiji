//! 校验持久化标注的数量、资源规模和几何有效性。

use super::{Mark, MarkKind, Point};

const MAX_MARKS: usize = 10_000;
const MAX_POINTS: usize = 1_000_000;
const MAX_TEXT: usize = 100_000;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ValidationError {
    TooManyMarks,
    TooManyPoints,
    TextTooLong,
    InvalidStroke,
    InvalidMark,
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
    /// 继续校验后续标注层的文字、数值和范围，沿用已校验标注的资源计数。
    pub(crate) fn check_layers<'a>(
        mut self,
        layers: impl IntoIterator<Item = &'a [Mark]>,
    ) -> Result<Self, ValidationError> {
        let valid_point = |point: Point| {
            point
                .iter()
                .all(|p| p.is_finite() && (0.0..=crate::chart::SIZE).contains(p))
        };
        for mark in layers.into_iter().flatten() {
            if self.marks == MAX_MARKS {
                return Err(ValidationError::TooManyMarks);
            }
            if !mark.stroke_width.is_finite() || !(0.1..=128.0).contains(&mark.stroke_width) {
                return Err(ValidationError::InvalidStroke);
            }
            let valid = match &mark.kind {
                MarkKind::Pen(points) | MarkKind::Highlighter(points) => {
                    self.points = self.points.saturating_add(points.len());
                    if !points.is_empty() && self.points > MAX_POINTS {
                        return Err(ValidationError::TooManyPoints);
                    }
                    !points.is_empty() && points.iter().copied().all(valid_point)
                }
                MarkKind::Line(a, b)
                | MarkKind::Arrow(a, b)
                | MarkKind::Rectangle(a, b)
                | MarkKind::Ellipse(a, b) => valid_point(*a) && valid_point(*b),
                MarkKind::Text {
                    origin,
                    value,
                    size,
                } => {
                    if valid_point(*origin) && value.len() > MAX_TEXT {
                        return Err(ValidationError::TextTooLong);
                    }
                    valid_point(*origin) && size.is_finite() && (4.0..=256.0).contains(size)
                }
            };
            if !valid {
                return Err(ValidationError::InvalidMark);
            }
            self.marks += 1;
        }
        Ok(self)
    }
}
