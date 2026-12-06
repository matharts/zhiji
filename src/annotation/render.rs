//! 交互命盘和图片输出共用的标注绘制。

use rune::{El, LineCap, Shape, TextStyle, canvas, el, text};
use zhiji_ui::ColorToken;

use super::geometry::{self, Rect, TextLayout, arrow_wings};
use crate::annotation::{Mark, MarkKind, Marking, Point};
use crate::chart::SIZE;
use crate::i18n::ChineseVariant;

/// 按标注下标缓存未变化的绘制子树与几何边界。
#[derive(Default)]
pub(crate) struct Cache {
    night: bool,
    entries: Vec<Option<CachedMark>>,
    #[cfg(test)]
    node_builds: usize,
    #[cfg(test)]
    bounds_builds: usize,
}

#[derive(Default)]
struct CachedMark {
    nodes: Option<Vec<El>>,
    bounds: Option<Rect>,
    text_context: Option<TextContext>,
}

/// 缓存的文字边界只在同一字体环境和界面语言下可复用。
#[derive(Clone, Copy, PartialEq, Eq)]
struct TextContext {
    font_epoch: u64,
    language: ChineseVariant,
}

impl Cache {
    /// 内容增删或主题切换后丢弃全部派生结果。
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// 仅丢弃一个标注的绘制子树与边界。
    pub(crate) fn invalidate(&mut self, index: usize) {
        if let Some(entry) = self.entries.get_mut(index) {
            *entry = None;
        }
    }

    /// 按当前标注数量与主题准备缓存槽位。
    fn prepare(&mut self, len: usize, night: bool) {
        if self.night != night || self.entries.len() != len {
            self.entries.clear();
            self.entries.resize_with(len, || None);
            self.night = night;
        }
    }

    /// 边界缓存不依赖主题，只按标注数量调整槽位。
    fn prepare_len(&mut self, len: usize) {
        if self.entries.len() != len {
            self.entries.clear();
            self.entries.resize_with(len, || None);
        }
    }

    /// 返回一个标注的绘制节点，首次请求时构造并由后续帧共享。
    fn nodes(&mut self, index: usize, mark: &Mark, night: bool) -> Vec<El> {
        if self.entries[index]
            .as_ref()
            .is_none_or(|entry| entry.nodes.is_none())
        {
            let nodes = mark_nodes(mark, night);
            self.entries[index].get_or_insert_default().nodes = Some(nodes);
            #[cfg(test)]
            {
                self.node_builds += 1;
            }
        }
        self.entries[index]
            .as_ref()
            .and_then(|entry| entry.nodes.clone())
            .expect("cached annotation nodes")
    }

    /// 窗口帧固定 Rune 的排版语言，界面语言或字体环境变化时重新度量文字。
    /// 文字、字号和位置随标注本身失效，位置也决定可换行宽度。
    fn bounds(&mut self, index: usize, mark: &Mark) -> Rect {
        let text_context = matches!(mark.kind, MarkKind::Text { .. }).then(|| TextContext {
            font_epoch: rune::text::font_epoch(),
            language: crate::i18n::variant(),
        });
        if let Some(entry) = &self.entries[index]
            && entry.text_context == text_context
            && let Some(bounds) = entry.bounds
        {
            return bounds;
        }
        let bounds = measure_bounds(mark);
        let entry = self.entries[index].get_or_insert_default();
        entry.bounds = Some(bounds);
        entry.text_context = text_context;
        #[cfg(test)]
        {
            self.bounds_builds += 1;
        }
        bounds
    }

    /// 返回测试期间累计的绘制子树和边界构造次数。
    #[cfg(test)]
    pub(crate) fn test_build_counts(&self) -> (usize, usize) {
        (self.node_builds, self.bounds_builds)
    }

    /// 清零构造计数，供缓存失效回归分段断言。
    #[cfg(test)]
    pub(crate) fn test_reset_build_counts(&mut self) {
        self.node_builds = 0;
        self.bounds_builds = 0;
    }
}

/// 创建不受界面字号偏好缩放的标注文字样式。
pub(crate) fn text_style(size: f32) -> TextStyle {
    zhiji_ui::fixed_font(size, 500.0, size + 4.0)
}

/// 与窗口的标注文字共用字体样式，由当前 Rune 字体和语言环境负责真实排版。
pub(super) fn measure_text(layout: TextLayout<'_>) -> [f32; 2] {
    let (width, height) = rune::text::measure(
        layout.text,
        &[],
        text_style(layout.size),
        Some(layout.max_width),
    );
    [width, height]
}

pub(crate) fn measure_bounds(mark: &Mark) -> Rect {
    geometry::bounds(mark, measure_text)
}

/// 用固定采样数生成任意端点方向下的椭圆轮廓。
fn ellipse(a: Point, b: Point) -> Vec<Point> {
    let center = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let radii = [(a[0] - b[0]).abs() / 2.0, (a[1] - b[1]).abs() / 2.0];
    (0..64)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 64.0;
            [
                center[0] + radii[0] * angle.cos(),
                center[1] + radii[1] * angle.sin(),
            ]
        })
        .collect()
}

/// 夜间盘面对低亮度墨色添加浅色描边，不改原始墨色。
fn needs_outline(mark: &Mark, night: bool) -> bool {
    let crate::color::Rgb(r, g, b) = mark.ink.rgb();
    night && (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) < 120.0
}

/// 将几何标注转换为轮廓或主体图形，文字由独立文本路径绘制。
fn shape(mark: &Mark, outline: bool) -> Option<Shape> {
    let mut color = if outline {
        ColorToken::AnnotationHalo.resolve(false)
    } else {
        mark.ink.rgb().into()
    };
    if matches!(mark.kind, MarkKind::Highlighter(_)) {
        color = color.alpha(0.32);
    }
    let stroke = mark.stroke_width + if outline { 2.0 } else { 0.0 };
    let shape = Shape::default();
    Some(match &mark.kind {
        MarkKind::Pen(points) | MarkKind::Highlighter(points) if points.len() == 1 => {
            let [x, y] = points[0];
            shape.fill(
                ellipse(
                    [x - stroke / 2.0, y - stroke / 2.0],
                    [x + stroke / 2.0, y + stroke / 2.0],
                ),
                color,
            )
        }
        MarkKind::Pen(points) | MarkKind::Highlighter(points) => {
            shape.stroke_with(points.clone(), false, stroke, LineCap::Round, color)
        }
        MarkKind::Line(a, b) => {
            shape.stroke_with(vec![*a, *b], false, stroke, LineCap::Round, color)
        }
        MarkKind::Arrow(a, b) => {
            let wings = arrow_wings(*a, *b)?;
            shape
                .stroke_with(vec![*a, *b], false, stroke, LineCap::Round, color)
                .stroke_with(
                    vec![wings[0], *b, wings[1]],
                    false,
                    stroke,
                    LineCap::Round,
                    color,
                )
        }
        MarkKind::Rectangle(a, b) => shape.stroke_with(
            vec![[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]],
            true,
            stroke,
            LineCap::Round,
            color,
        ),
        MarkKind::Ellipse(a, b) => {
            shape.stroke_with(ellipse(*a, *b), true, stroke, LineCap::Round, color)
        }
        MarkKind::Text { .. } => return None,
    })
}

/// 构造一个标注在当前主题下的全部绘制节点，保持原有层叠顺序。
fn mark_nodes(mark: &Mark, night: bool) -> Vec<El> {
    let mut nodes = Vec::with_capacity(5);
    let color: rune::Color = mark.ink.rgb().into();
    match &mark.kind {
        MarkKind::Text {
            origin,
            value,
            size,
        } => {
            if needs_outline(mark, night) {
                let halo = ColorToken::AnnotationHalo.resolve(false);
                for [dx, dy] in [[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0]] {
                    nodes.push(
                        text(value.clone())
                            .font(text_style(*size))
                            .color(halo)
                            .w(SIZE - origin[0])
                            .absolute(origin[0] + dx, origin[1] + dy)
                            .a11y_hidden(),
                    );
                }
            }
            nodes.push(
                text(value.clone())
                    .font(text_style(*size))
                    .color(color)
                    .w(SIZE - origin[0])
                    .absolute(origin[0], origin[1]),
            );
        }
        _ => {
            if needs_outline(mark, night)
                && let Some(halo) = shape(mark, true)
            {
                nodes.push(
                    canvas(halo)
                        .size(SIZE, SIZE)
                        .absolute(0.0, 0.0)
                        .a11y_hidden(),
                );
            }
            if let Some(shape) = shape(mark, false) {
                nodes.push(
                    canvas(shape)
                        .size(SIZE, SIZE)
                        .absolute(0.0, 0.0)
                        .a11y_hidden(),
                );
            }
        }
    }
    nodes
}

/// 按层叠顺序向命盘追加标注，必要时先绘制夜间可读性描边。
pub(crate) fn annotate<'a>(
    mut board: El,
    marks: impl IntoIterator<Item = &'a Mark>,
    night: bool,
) -> El {
    let mut marks = marks.into_iter().peekable();
    if marks.peek().is_none() {
        return board;
    }
    let mut layer = el()
        .key("annotation-layer")
        .size(SIZE, SIZE)
        .absolute(0.0, 0.0)
        .clip_rounded(0.0);
    for mark in marks {
        for node in mark_nodes(mark, night) {
            layer = layer.child(node);
        }
    }
    board = board.child(layer);
    board
}

/// 屏幕交互使用的标注层，只重建新增或被修改的标注。
pub(crate) fn annotate_cached(board: El, marking: &Marking, night: bool) -> El {
    let visible = marking.visible_marks();
    let has_visible = visible
        .iter()
        .enumerate()
        .any(|(index, _)| marking.editing_index() != Some(index));
    if !has_visible && marking.preview().is_none() {
        return board;
    }
    let mut layer = el()
        .key("annotation-layer")
        .size(SIZE, SIZE)
        .absolute(0.0, 0.0)
        .clip_rounded(0.0);
    let mut cache = marking.annotation_cache.borrow_mut();
    cache.prepare(marking.marks().len(), night);
    for (index, mark) in visible.iter().enumerate() {
        if marking.editing_index() == Some(index) {
            continue;
        }
        for node in cache.nodes(index, mark, night) {
            layer = layer.child(node);
        }
    }
    if let Some(mark) = marking.preview() {
        for node in mark_nodes(mark, night) {
            layer = layer.child(node);
        }
    }
    board.child(layer)
}

/// 返回交互标注的缓存边界，供选择框与无障碍对象复用。
pub(crate) fn cached_bounds(marking: &Marking, index: usize, mark: &Mark) -> Rect {
    let mut cache = marking.annotation_cache.borrow_mut();
    cache.prepare_len(marking.marks().len());
    cache.bounds(index, mark)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{Ink, Weight};

    #[test]
    /// 验证暗色墨迹仅在夜间盘面获得描边，浅色墨迹无需描边。
    fn dark_ink_receives_an_outline_only_on_the_night_chart() {
        let mut mark = Mark {
            ink: Ink::Black,
            weight: Weight::Medium,
            stroke_width: 2.5,
            kind: MarkKind::Line([1.0, 1.0], [10.0, 10.0]),
        };
        assert!(!needs_outline(&mark, false));
        assert!(needs_outline(&mark, true));
        mark.ink = Ink::Custom(255, 255, 255);
        assert!(!needs_outline(&mark, true));
    }
}
