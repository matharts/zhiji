//! 参考模拟器十二宫命盘的 Rune 绘制组合。

mod coordinates;
mod geometry;
mod grid;
mod inward;
mod motion;
mod palace;
mod seal;

pub(crate) use coordinates::{ChartMenuAnchor, ChartPoint, RasterScale, SIZE};
pub(crate) use geometry::{Layout, palace_rect};
pub(crate) use seal::{SealAppearance, SealImages, SealPreset, seal_images};

use rune::{Color, El, LineCap, Shape, TextStyle, canvas, el, text};
#[cfg(test)]
use zhiji_core::Chart;
use zhiji_core::StarId;
use zhiji_ui::ColorToken;

#[cfg(test)]
use crate::color::Palette;
use crate::i18n::ChineseVariant;
use crate::session::ChartView;
#[cfg(test)]
use crate::session::{Display, Flying};

/// 用户选择的向心自化字母相对箭线的位置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum InwardLabelPosition {
    #[default]
    BesideTip,
    Inline,
}

/// 命盘绘制所需的有效外观，窗口与冻结图片使用同一组值。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChartAppearance {
    pub(crate) night: bool,
    pub(crate) chinese_variant: ChineseVariant,
    pub(crate) inward_label_position: InwardLabelPosition,
    pub(crate) seal: SealAppearance,
}

const FONT: f32 = 16.0;
const TRANSFORM_INK: ColorToken = ColorToken::ChartTransform;
const BIRTH_WEIGHT: f32 = 900.0;
const SELF_WEIGHT: f32 = 700.0;
const BLACK: ColorToken = ColorToken::ChartInk;
const WHITE: ColorToken = ColorToken::ChartOnStrong;
const PAPER: ColorToken = ColorToken::ChartPaper;
const GRID_INK: ColorToken = ColorToken::ChartGrid;
const DETAIL_INK: ColorToken = ColorToken::ChartInk;
struct Label {
    key: String,
    motion: motion::LabelMotion,
    value: String,
    x: f32,
    y: f32,
    size: f32,
    weight: f32,
    ink: Color,
    centered: bool,
}

#[derive(Default)]
struct Drawing {
    shape: Shape,
    labels: Vec<Label>,
    seals: Vec<[f32; 2]>,
    night: bool,
    animated: bool,
    vertical_ink_offset: f32,
    arrows: Vec<(String, Shape)>,
    highlights: Vec<(StarId, [f32; 4], Color)>,
}

/// 创建命盘固定字号的字体样式，与界面字号缩放分离。
fn text_style(size: f32, weight: f32) -> TextStyle {
    zhiji_ui::fixed_font(size, weight, size)
}

/// 返回可见笔画的边界，没有墨迹时使用排版尺寸兜底。
fn ink_bounds(value: &str, style: TextStyle) -> [f32; 4] {
    rune::text::ink(value, style).map_or_else(
        || {
            let (width, height) = rune::text::measure(value, &[], style, None);
            [0.0, 0.0, width, height]
        },
        |ink| ink.bounds,
    )
}

impl Label {
    /// 将横向居中的锚点转换为实际文字盒的左沿。
    fn left(&self) -> f32 {
        if self.centered {
            let [left, _, width, _] = ink_bounds(&self.value, text_style(self.size, self.weight));
            self.x - left - width / 2.0
        } else {
            self.x
        }
    }
}

impl Drawing {
    /// 静态绘制直接填色，动画绘制则保留独立飞宫高亮轨道。
    fn color_rect(&mut self, star: StarId, bounds: [f32; 4], fill: Color) {
        if self.animated {
            self.highlights.push((star, bounds, fill));
            return;
        }
        let [x, y, width, height] = bounds;
        self.shape = std::mem::take(&mut self.shape).fill(quad(x, y, x + width, y + height), fill);
    }

    /// 绘制可选填充和方角边框，使用色块保留参考矩形的方正连接。
    fn rect(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        fill: Option<ColorToken>,
        border: f32,
    ) {
        let mut shape = std::mem::take(&mut self.shape);
        if let Some(fill) = fill {
            shape = shape.fill(quad(x, y, x + width, y + height), fill.resolve(self.night));
        }
        if border > 0.0 {
            // Rune 闭合描边使用斜角连接，改用填充条以保持参考 SVG 的方角。
            let half = border / 2.0;
            let left = x - half;
            let right = x + width + half;
            let top = y - half;
            let bottom = y + height + half;
            for [x0, y0, x1, y1] in [
                [left, top, right, y + half],
                [left, y + height - half, right, bottom],
                [left, y + half, x + half, y + height - half],
                [x + width - half, y + half, right, y + height - half],
            ] {
                shape = shape.fill(quad(x0, y0, x1, y1), GRID_INK.resolve(self.night));
            }
        }
        self.shape = shape;
    }

    /// 将宫格规则转换为平端线段，并按显式命盘主题取色。
    fn rule(&mut self, rule: grid::Rule, origin: [f32; 2], width: f32, ink: ColorToken) {
        let [start, end] = rule.points(origin);
        self.shape = std::mem::take(&mut self.shape).line(
            start,
            end,
            width,
            LineCap::Butt,
            ink.resolve(self.night),
        );
    }

    /// 追加带固定位置和默认动画身份的标签，返回引用供调用方细化身份。
    fn label(
        &mut self,
        value: impl Into<String>,
        position: [f32; 2],
        size: f32,
        weight: f32,
        ink: ColorToken,
        centered: bool,
    ) -> &mut Label {
        let value = value.into();
        let index = self.labels.len();
        self.labels.push(Label {
            key: format!("slot-{}-{}", position[0], position[1]),
            motion: motion::LabelMotion::Slide,
            value,
            x: position[0],
            y: position[1],
            size,
            weight,
            ink: ink.resolve(self.night),
            centered,
        });
        &mut self.labels[index]
    }

    /// 将一行文字的可见笔画对齐到指定中心。
    fn ink_centered_label(
        &mut self,
        value: impl Into<String>,
        [x, y]: [f32; 2],
        size: f32,
        weight: f32,
        ink: ColorToken,
    ) -> &mut Label {
        let value = value.into();
        let [left, top, width, height] = ink_bounds(&value, text_style(size, weight));
        self.label(
            value,
            [x - left - width / 2.0, y - top - height / 2.0],
            size,
            weight,
            ink,
            false,
        )
    }

    /// 逐字水平居中并以整列笔画上下边缘垂直居中，保留原有字距。
    fn vertical_labels(
        &mut self,
        glyphs: impl IntoIterator<Item = impl Into<String>>,
        [x, y]: [f32; 2],
        spacing: f32,
        ink: ColorToken,
    ) -> &mut [Label] {
        let style = text_style(FONT, 600.0);
        let start = self.labels.len();
        let mut top = f32::INFINITY;
        let mut bottom = f32::NEG_INFINITY;
        for (index, value) in glyphs.into_iter().enumerate() {
            let value = value.into();
            let [left, ink_top, width, height] = ink_bounds(&value, style);
            let row = index as f32 * spacing;
            top = top.min(row + ink_top);
            bottom = bottom.max(row + ink_top + height);
            self.label(
                value,
                [x - left - width / 2.0, y + row],
                FONT,
                600.0,
                ink,
                false,
            );
        }
        for label in &mut self.labels[start..] {
            label.y += self.vertical_ink_offset - (top + bottom) / 2.0;
        }
        &mut self.labels[start..]
    }

    /// 按宫界绘制箭尖和箭身，线身标记只在对应路径上留缺口。
    fn arrow(
        &mut self,
        key: String,
        points: &[[f32; 2]],
        kind: geometry::ArrowKind,
        paired: Option<bool>,
        gaps: [Option<inward::ShaftGap>; 2],
    ) {
        let Some(head) = geometry::arrowhead(points, kind) else {
            return;
        };
        let mut shape = if self.animated {
            Shape::default()
        } else {
            std::mem::take(&mut self.shape)
        };
        let half = geometry::ARROW_WIDTH / 2.0;
        for (index, segment) in points.windows(2).enumerate() {
            if paired == Some(false) {
                break;
            }
            let last = index + 2 == points.len();
            let target = if last { head.tip } else { segment[1] };
            let aligned_tail =
                (index == 0 && kind == geometry::ArrowKind::Inward && paired.is_none())
                    .then(|| geometry::inward_tail(points))
                    .flatten();
            let paired_tip = paired.and_then(|_| geometry::opposite_inward_tip(points));
            let start = paired_tip.or(aligned_tail).unwrap_or(segment[0]);
            let dx = target[0] - start[0];
            let dy = target[1] - start[1];
            let length = dx.hypot(dy);
            if length > 0.0 {
                let [ux, uy] = [dx / length, dy / length];
                if aligned_tail.is_some()
                    && let Some(cover) = geometry::inward_tail_cover(points)
                {
                    shape = shape.fill(cover, TRANSFORM_INK.resolve(self.night));
                }
                // 在转折处延伸平端，避免相邻线段留下接缝。
                let extension = if last { 0.0 } else { half };
                let start_extension = if aligned_tail.is_some() || paired_tip.is_some() {
                    0.0
                } else {
                    half
                };
                let start = [
                    start[0] - ux * start_extension,
                    start[1] - uy * start_extension,
                ];
                let end = [target[0] + ux * extension, target[1] + uy * extension];
                for segment in inward::shaft_segments(start, end, gaps) {
                    shape = shape.stroke_with(
                        segment.to_vec(),
                        false,
                        geometry::ARROW_WIDTH,
                        LineCap::Butt,
                        TRANSFORM_INK.resolve(self.night),
                    );
                }
            }
        }
        shape = shape.stroke_with(
            vec![head.wings[0], head.tip, head.wings[1]],
            false,
            geometry::ARROW_WIDTH,
            LineCap::Round,
            TRANSFORM_INK.resolve(self.night),
        );
        if self.animated {
            self.arrows
                .push((format!("{key}-{points:?}-{paired:?}-{gaps:?}"), shape));
        } else {
            self.shape = shape;
        }
    }
}

#[cfg(test)]
/// 以日间静态模式构造测试绘制结果。
fn chart_drawing(
    chart: &Chart,
    flying: Option<Flying>,
    display: &Display,
    palette: &Palette,
) -> Drawing {
    chart_drawing_with_mode(chart, flying, display, palette, false)
}

#[cfg(test)]
/// 按显式主题构造无动画的测试绘制结果。
fn chart_drawing_with_mode(
    chart: &Chart,
    flying: Option<Flying>,
    display: &Display,
    palette: &Palette,
    night: bool,
) -> Drawing {
    chart_drawing_with_motion(
        ChartView {
            chart,
            display,
            palette,
            flying,
        },
        2.0,
        night,
        false,
        InwardLabelPosition::default(),
    )
}

/// 在基准盘面坐标中分层生成背景、宫格和内容。
fn chart_drawing_with_motion(
    view: ChartView<'_>,
    scale: f32,
    night: bool,
    animated: bool,
    inward_label_position: InwardLabelPosition,
) -> Drawing {
    let mut out = Drawing {
        labels: Vec::with_capacity(144),
        night,
        animated,
        // 低倍率文字栅格化时，逐字排版的笔画比高倍率测量结果向上取整。
        vertical_ink_offset: (2.0 - scale).clamp(0.0, 1.0),
        ..Drawing::default()
    };
    out.rect(0.0, 0.0, SIZE, SIZE, Some(PAPER), 0.0);
    let frame_side = geometry::FRAME_MAX - geometry::FRAME_MIN;
    out.rect(
        geometry::FRAME_MIN,
        geometry::FRAME_MIN,
        frame_side,
        frame_side,
        Some(PAPER),
        geometry::FRAME_WIDTH,
    );
    let marks = inward::marks(view, inward_label_position);
    let mut painter = palace::Painter::new(&mut out, view.display, view.palette, view.flying);
    for (index, palace) in view.chart.palaces.iter().enumerate() {
        painter.frame(index, palace, view.chart.decade);
    }
    painter.grid();
    for (index, palace) in view.chart.palaces.iter().enumerate() {
        painter.contents(
            index,
            palace,
            marks[index].as_ref(),
            marks[(index + 6) % 12].as_ref(),
        );
    }
    out
}

/// 绘制无动画命盘，供离屏输出等固定快照场景使用。
pub(crate) fn render(
    view: ChartView<'_>,
    seal_images: Option<&SealImages>,
    scale: f32,
    appearance: ChartAppearance,
) -> El {
    render_with_motion(view, seal_images, scale, appearance, false)
}

/// 将绘制数据组合为 Rune 元素，按参数选择静态标签或独立动画轨道。
pub(crate) fn render_with_motion(
    view: ChartView<'_>,
    seal_images: Option<&SealImages>,
    scale: f32,
    appearance: ChartAppearance,
    animated: bool,
) -> El {
    // 命盘用字只作用于盘内生成文字，调用方的标注与交互仍使用界面语言。
    let _locale = crate::i18n::scope(appearance.chinese_variant);
    let night = appearance.night;
    let drawing = chart_drawing_with_motion(
        view,
        scale,
        night,
        animated,
        appearance.inward_label_position,
    );
    let mut content = el()
        .key("chart-content")
        // 稳定后缓存绘制结果，子动画运行期间由 Rune 实时绘制。
        .cache()
        .size(SIZE, SIZE)
        .child(
            canvas(drawing.shape)
                .key("chart-lines")
                .instant_changes()
                .size(SIZE, SIZE)
                .absolute(0.0, 0.0),
        );
    for (key, shape) in drawing.arrows {
        content = content.child(
            canvas(shape)
                .key(key)
                .size(SIZE, SIZE)
                .absolute(0.0, 0.0)
                .transition(motion::arrow_transition()),
        );
    }
    if let Some(images) = seal_images {
        let seal = images.graphic(appearance.seal, night);
        for [x, y] in drawing.seals {
            content = content.child(
                seal.element()
                    .key(format!("seal-{x}-{y}"))
                    .absolute(x, y)
                    .transition(rune::Transition::scale(0.94).springs(motion::CHANGE)),
            );
        }
    }
    let mut labels = drawing.labels.into_iter().peekable();
    while let Some(label) = labels.next() {
        if animated {
            match label.motion {
                motion::LabelMotion::Star(star) => {
                    let group = take_label_group(
                        label,
                        &mut labels,
                        |next| matches!(next.motion, motion::LabelMotion::Star(other) if other == star),
                    );
                    let highlight = drawing
                        .highlights
                        .iter()
                        .find(|(other, _, _)| *other == star)
                        .map(|(_, bounds, fill)| (*bounds, *fill));
                    content = content.child(motion::star(star, group, highlight));
                }
                motion::LabelMotion::Palace(slot, role, name) => {
                    let group = take_label_group(label, &mut labels, |next| {
                        matches!(
                            next.motion,
                            motion::LabelMotion::Palace(other, other_role, _)
                                if other == slot && other_role == role
                        )
                    });
                    content = content.child(motion::palace(role, name, group));
                }
                _ => content = content.child(motion::label(label)),
            }
            continue;
        }
        let style = text_style(label.size, label.weight);
        let x = label.left();
        content = content.child(
            text(label.value)
                .font(style)
                .color(label.ink)
                .absolute(x, label.y),
        );
    }
    el().key("chart")
        .size(SIZE, SIZE)
        .fill(PAPER.resolve(night))
        .child(content)
}

fn quad(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<[f32; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn take_label_group<I: Iterator<Item = Label>>(
    first: Label,
    labels: &mut std::iter::Peekable<I>,
    same: impl Fn(&Label) -> bool,
) -> Vec<Label> {
    let mut group = vec![first];
    while labels.peek().is_some_and(&same) {
        group.push(labels.next().expect("peeked label"));
    }
    group
}

#[cfg(test)]
#[path = "../../tests/unit/chart/tests.rs"]
mod tests;
