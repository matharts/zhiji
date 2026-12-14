//! 向心自化字母以实际箭尖为锚，屏幕与离屏输出共用安放规则。

use super::geometry::{self, ARROW_LENGTH, ARROW_WIDTH, ArrowKind, CENTER_MAX, CENTER_MIN};
use super::{Drawing, InwardLabelPosition, SELF_WEIGHT, TRANSFORM_INK, motion, text_style};
use crate::session::{ChartView, Display};

const FONT_SIZE: f32 = 14.0;
const CLEARANCE: f32 = 4.0;
const CENTER: f32 = (CENTER_MIN + CENTER_MAX) / 2.0;

/// 沿箭身从一端到标签中心的距离及需要留出的半段长度。
#[derive(Clone, Copy, Debug)]
pub(super) struct ShaftGap {
    distance: f32,
    radius: f32,
}

pub(super) struct Mark {
    points: [[f32; 2]; 2],
    codes: String,
    center: [f32; 2],
    gap: Option<ShaftGap>,
}

impl Mark {
    /// 对宫同时可见时由一端画共用箭身，并在相应两端留缺口。
    pub(super) fn draw(&self, out: &mut Drawing, index: usize, opposite: Option<&Self>) {
        out.arrow(
            format!("inward-{index}-{}", self.codes),
            &self.points,
            ArrowKind::Inward,
            opposite.map(|_| index < 6),
            [opposite.and_then(|mark| mark.gap), self.gap],
        );
        out.ink_centered_label(
            &self.codes,
            self.center,
            FONT_SIZE,
            SELF_WEIGHT,
            TRANSFORM_INK,
        )
        .identify(
            format!("inward-code-{index}-{}", self.codes),
            motion::LabelMotion::Mark,
        );
    }
}

#[derive(Clone, Copy)]
struct LabelBox {
    center: [f32; 2],
    half_width: f32,
}

impl LabelBox {
    /// 预留字框和宫界、邻近中轴及已安放的字框之间的空间。
    fn fits(self, index: usize, axes: &[[f32; 2]; 6], placed: &[Self]) -> bool {
        let [x, y] = self.center;
        let bounds = [self.half_width, FONT_SIZE / 2.0];
        self.center.iter().zip(bounds).all(|(value, span)| {
            (CENTER_MIN + span + CLEARANCE..=CENTER_MAX - span - CLEARANCE).contains(value)
        }) && axes.iter().enumerate().all(|(other, &[ux, uy])| {
            let distance = ((CENTER - x) * uy + (y - CENTER) * ux).abs();
            other == index % 6
                || distance >= project(bounds, [-uy, ux]) + CLEARANCE + ARROW_WIDTH / 2.0
        }) && placed.iter().all(|other| {
            (x - other.center[0]).abs() >= self.half_width + other.half_width + CLEARANCE
                || (y - other.center[1]).abs() >= FONT_SIZE + CLEARANCE
        })
    }
}

/// 将水平字框的半宽高投影到指定轴。
fn project([half_width, half_height]: [f32; 2], [ux, uy]: [f32; 2]) -> f32 {
    half_width * ux.abs() + half_height * uy.abs()
}

/// 取箭身的单位方向，向心中轴源自不同宫位，长度恒为正。
fn direction([[x0, y0], [x1, y1]]: [[f32; 2]; 2]) -> [f32; 2] {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let length = dx.hypot(dy);
    [dx / length, dy / length]
}

/// 先沿落宫边向中间取侧，四角取朝盘心的竖向侧；等距换边后才后退。
fn beside_tip(
    index: usize,
    tip: [f32; 2],
    [ux, uy]: [f32; 2],
    half_width: f32,
    axes: &[[f32; 2]; 6],
    placed: &[LabelBox],
) -> LabelBox {
    let bounds = [half_width, FONT_SIZE / 2.0];
    let back = ARROW_LENGTH + 2.0 + project(bounds, [ux, uy]);
    let toward_edge_center = (ux * uy).signum();
    let preferred = if uy.abs() > ux.abs() {
        toward_edge_center
    } else {
        -toward_edge_center
    };
    let side = preferred * (CLEARANCE + ARROW_WIDTH / 2.0 + project(bounds, [-uy, ux]));
    let candidate = |retreat, lateral| LabelBox {
        center: [
            tip[0] - ux * (back + retreat) - uy * lateral,
            tip[1] - uy * (back + retreat) + ux * lateral,
        ],
        half_width,
    };
    for step in 0..=8 {
        for lateral in [side, -side] {
            let label = candidate(step as f32 * 6.0, lateral);
            if label.fits(index, axes, placed) {
                return label;
            }
        }
    }
    // 字体回退使字框异常宽时也保留可读的标签，并将其约束在盘心。
    let mut label = candidate(0.0, side);
    for (value, span) in label.center.iter_mut().zip(bounds) {
        let clearance = (span + CLEARANCE).min((CENTER_MAX - CENTER_MIN) / 2.0);
        *value = value.clamp(CENTER_MIN + clearance, CENTER_MAX - clearance);
    }
    label
}

/// 沿中轴给完整的水平字框及两端留白预留缺口。
fn inline_radius(half_width: f32, axis: [f32; 2]) -> f32 {
    project([half_width, FONT_SIZE / 2.0], axis) + CLEARANCE
}

/// 宫角处按完整字框再退一点，保持字母横排且贴合原中轴。
fn inline_distance(tip: [f32; 2], axis: [f32; 2], half_width: f32) -> f32 {
    let mut distance = ARROW_LENGTH + 7.0 + inline_radius(half_width, axis);
    for ((coordinate, unit), span) in tip.into_iter().zip(axis).zip([half_width, FONT_SIZE / 2.0]) {
        let space = if unit > 0.0 {
            CENTER_MAX - coordinate
        } else {
            coordinate - CENTER_MIN
        };
        distance = distance.max((span + CLEARANCE - space) / unit.abs());
    }
    distance
}

/// 先给各宫完整的组合字母安放位置，再按显示开关决定绘制内容。
pub(super) fn marks(view: ChartView<'_>, position: InwardLabelPosition) -> [Option<Mark>; 12] {
    if !view.display.self_direction.inward() {
        return std::array::from_fn(|_| None);
    }
    let axes = std::array::from_fn(|index| direction(geometry::inward(index)));
    let mut placed = [LabelBox {
        center: [0.0; 2],
        half_width: 0.0,
    }; 12];
    let mut placed_len = 0usize;
    std::array::from_fn(|index| {
        let mut full = String::new();
        let mut visible = String::new();
        // 星曜从右往左落位，组合字母按落位顺序拼接，与参考模拟器一致。
        for value in view.chart.palaces[index]
            .stars
            .iter()
            .filter_map(|star| star.inward)
        {
            full.push_str(value.code());
            if Display::includes(&view.display.self_transform, value) {
                visible.push_str(value.code());
            }
        }
        if full.is_empty() {
            return None;
        }

        let points = geometry::inward(index);
        let tip = geometry::arrowhead(&points, ArrowKind::Inward)?.tip;
        let axis = direction(points);
        let style = text_style(FONT_SIZE, SELF_WEIGHT);
        let half_width = rune::text::advance(&full, style) / 2.0;
        let (center, gap) = match position {
            InwardLabelPosition::BesideTip => {
                let label = beside_tip(index, tip, axis, half_width, &axes, &placed[..placed_len]);
                placed[placed_len] = label;
                placed_len += 1;
                (label.center, None)
            }
            InwardLabelPosition::Inline => {
                let distance = inline_distance(tip, axis, half_width);
                let center = [tip[0] - axis[0] * distance, tip[1] - axis[1] * distance];
                let visible_half_width = if visible == full {
                    half_width
                } else {
                    rune::text::advance(&visible, style) / 2.0
                };
                let radius = inline_radius(visible_half_width, axis);
                (center, Some(ShaftGap { distance, radius }))
            }
        };
        (!visible.is_empty()).then_some(Mark {
            points,
            codes: visible,
            center,
            gap,
        })
    })
}

/// 把箭身拆成可见的连续线段，以免遮盖其他交叉箭线。
pub(super) fn shaft_segments(
    start: [f32; 2],
    end: [f32; 2],
    [from_start, from_end]: [Option<ShaftGap>; 2],
) -> impl Iterator<Item = [[f32; 2]; 2]> {
    let offset = [end[0] - start[0], end[1] - start[1]];
    let length = offset[0].hypot(offset[1]);
    let [left_start, left_end] = from_start.map_or([0.0; 2], |gap| {
        [gap.distance - gap.radius, gap.distance + gap.radius]
    });
    let [right_start, right_end] = from_end.map_or([length; 2], |gap| {
        [
            length - gap.distance - gap.radius,
            length - gap.distance + gap.radius,
        ]
    });
    let point = move |distance| {
        if distance == 0.0 {
            start
        } else if distance == length {
            end
        } else {
            let factor = distance / length;
            [start[0] + offset[0] * factor, start[1] + offset[1] * factor]
        }
    };
    [
        [0.0, left_start],
        [left_end, right_start],
        [right_end, length],
    ]
    .into_iter()
    .filter(|[a, b]| a < b)
    .map(move |[a, b]| [point(a), point(b)])
}

#[cfg(test)]
#[path = "../../tests/unit/chart/inward.rs"]
mod tests;
