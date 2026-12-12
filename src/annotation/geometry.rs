//! 未缩放命盘坐标中的命中测试、边界和几何变换。

use crate::annotation::{Mark, MarkKind, Point};
use crate::chart::SIZE;

const HANDLE_RADIUS: f32 = 7.0;
const MIN_SIDE: f32 = 8.0;
const MIN_TEXT: f32 = 8.0;
const MAX_TEXT: f32 = 96.0;

/// 返回绘制与命中测试共用的箭翼端点；零长度箭头不生成箭翼。
pub(crate) fn arrow_wings(a: Point, b: Point) -> Option<[Point; 2]> {
    let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    let length = dx.hypot(dy);
    if length < f32::EPSILON {
        return None;
    }
    let [ux, uy] = [dx / length, dy / length];
    let head = 11.0_f32.min(length * 0.5);
    let back = [b[0] - ux * head, b[1] - uy * head];
    let span = head * 0.5;
    Some([
        [back[0] - uy * span, back[1] + ux * span],
        [back[0] + uy * span, back[1] - ux * span],
    ])
}

/// 绘制与命中共用同一闭合折线；单位圆采样只计算一次。
pub(super) fn ellipse(a: Point, b: Point) -> [Point; 64] {
    static UNIT: std::sync::LazyLock<[Point; 64]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 64.0;
            [angle.cos(), angle.sin()]
        })
    });
    let center = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let radii = [(a[0] - b[0]).abs() / 2.0, (a[1] - b[1]).abs() / 2.0];
    UNIT.map(|[x, y]| [center[0] + radii[0] * x, center[1] + radii[1] * y])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub min: Point,
    pub max: Point,
}

impl Rect {
    /// 从任意方向的两个端点构造规范化边界。
    fn from_points(a: Point, b: Point) -> Self {
        Self {
            min: [a[0].min(b[0]), a[1].min(b[1])],
            max: [a[0].max(b[0]), a[1].max(b[1])],
        }
    }

    /// 返回边界宽度。
    pub fn width(self) -> f32 {
        self.max[0] - self.min[0]
    }
    /// 返回边界高度。
    pub fn height(self) -> f32 {
        self.max[1] - self.min[1]
    }

    /// 判断点是否落在按容差扩展后的闭合边界内。
    pub fn contains(self, p: Point, padding: f32) -> bool {
        p[0] >= self.min[0] - padding
            && p[0] <= self.max[0] + padding
            && p[1] >= self.min[1] - padding
            && p[1] <= self.max[1] + padding
    }

    /// 只扩展过短的轴，保留其他轴的原始端点。
    fn with_minimum_size(mut self) -> Self {
        for (min, max) in self.min.iter_mut().zip(&mut self.max) {
            let length = *max - *min;
            if length < MIN_SIDE {
                let margin = (MIN_SIDE - length) / 2.0;
                *min -= margin;
                *max += margin;
            }
        }
        self
    }

    /// 将点映射到目标边界，并约束插值后的坐标以消除盘边的浮点越界。
    fn map_point_to(self, target: Self, point: Point) -> Point {
        std::array::from_fn(|axis| {
            let source_size = self.max[axis] - self.min[axis];
            let fraction = (point[axis] - self.min[axis]) / source_size;
            let target_size = target.max[axis] - target.min[axis];
            (target.min[axis] + fraction * target_size).clamp(0.0, SIZE)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    Start,
    End,
    NorthWest,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
}

impl Handle {
    /// 返回构建控件稳定键所用的方位代码。
    pub fn key(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::End => "end",
            Self::NorthWest => "nw",
            Self::North => "n",
            Self::NorthEast => "ne",
            Self::East => "e",
            Self::SouthEast => "se",
            Self::South => "s",
            Self::SouthWest => "sw",
            Self::West => "w",
        }
    }

    /// 判断缩放柄是否控制左边界。
    fn left(self) -> bool {
        matches!(self, Self::NorthWest | Self::West | Self::SouthWest)
    }
    /// 判断缩放柄是否控制右边界。
    fn right(self) -> bool {
        matches!(self, Self::NorthEast | Self::East | Self::SouthEast)
    }
    /// 判断缩放柄是否控制上边界。
    fn top(self) -> bool {
        matches!(self, Self::NorthWest | Self::North | Self::NorthEast)
    }
    /// 判断缩放柄是否控制下边界。
    fn bottom(self) -> bool {
        matches!(self, Self::SouthWest | Self::South | Self::SouthEast)
    }
}

/// 度量请求携带原文，以及用未缩放命盘点表示的字号和换行宽度。
pub(super) struct TextLayout<'a> {
    pub text: &'a str,
    pub size: f32,
    pub max_width: f32,
}

/// 计算标注边界，按调用方提供的度量约束文字范围。
pub(super) fn bounds(mark: &Mark, measure: impl FnOnce(TextLayout<'_>) -> [f32; 2]) -> Rect {
    match &mark.kind {
        MarkKind::Pen(points) | MarkKind::Highlighter(points) if points.len() == 1 => {
            let [x, y] = points[0];
            let radius = mark.stroke_width / 2.0;
            Rect::from_points([x - radius, y - radius], [x + radius, y + radius])
        }
        MarkKind::Pen(points) | MarkKind::Highlighter(points) => {
            let Some(first) = points.first().copied() else {
                return Rect::from_points([0.0; 2], [0.0; 2]);
            };
            points
                .iter()
                .skip(1)
                .fold(Rect::from_points(first, first), |mut rect, p| {
                    for (axis, value) in p.iter().enumerate() {
                        rect.min[axis] = rect.min[axis].min(*value);
                        rect.max[axis] = rect.max[axis].max(*value);
                    }
                    rect
                })
        }
        MarkKind::Line(a, b)
        | MarkKind::Arrow(a, b)
        | MarkKind::Rectangle(a, b)
        | MarkKind::Ellipse(a, b) => Rect::from_points(*a, *b),
        MarkKind::Text {
            origin,
            value,
            size,
        } => {
            let max_width = (SIZE - origin[0]).max(1.0);
            let [width, height] = measure(TextLayout {
                text: value,
                size: *size,
                max_width,
            });
            Rect {
                min: *origin,
                max: [
                    origin[0] + width.max(4.0).min(max_width),
                    origin[1] + height.max(*size),
                ],
            }
        }
    }
}

/// 栈上缩放柄缓冲，供悬停检测和缩放热路径零堆分配复用。
struct HandleList {
    items: [(Handle, Point); 8],
    len: usize,
}

impl HandleList {
    fn as_slice(&self) -> &[(Handle, Point)] {
        &self.items[..self.len]
    }
}

/// 在栈上生成缩放柄列表，避免悬停检测和拖动缩放时重复分配 Vec。
fn stack_handles(mark: &Mark, bounds: Rect) -> HandleList {
    match &mark.kind {
        MarkKind::Line(a, b) | MarkKind::Arrow(a, b) => {
            let mut items = [(Handle::Start, [0.0; 2]); 8];
            items[0] = (Handle::Start, *a);
            items[1] = (Handle::End, *b);
            HandleList { items, len: 2 }
        }
        _ => {
            let rect = bounds.with_minimum_size();
            let [l, t] = rect.min;
            let [r, b] = rect.max;
            let [x, y] = [(l + r) / 2.0, (t + b) / 2.0];
            HandleList {
                items: [
                    (Handle::NorthWest, [l, t]),
                    (Handle::North, [x, t]),
                    (Handle::NorthEast, [r, t]),
                    (Handle::East, [r, y]),
                    (Handle::SouthEast, [r, b]),
                    (Handle::South, [x, b]),
                    (Handle::SouthWest, [l, b]),
                    (Handle::West, [l, y]),
                ],
                len: 8,
            }
        }
    }
}

/// 使用已计算的边界返回缩放柄，避免重复扫描长路径。
pub(crate) fn handles_with_bounds(mark: &Mark, bounds: Rect) -> Vec<(Handle, Point)> {
    stack_handles(mark, bounds).as_slice().to_vec()
}

/// 找到容差内最近的缩放柄，为小对象中心保留可拖动区域。
pub(super) fn handle_at(mark: &Mark, rect: Rect, p: Point) -> Option<Handle> {
    let center = [
        (rect.min[0] + rect.max[0]) / 2.0,
        (rect.min[1] + rect.max[1]) / 2.0,
    ];
    // 小文字和点的缩放柄可能重叠，中心仍须能启动平移。
    if (rect.width() < HANDLE_RADIUS * 2.0 || rect.height() < HANDLE_RADIUS * 2.0)
        && rect.contains(p, 0.0)
        && distance_squared(center, p) < 2.5 * 2.5
    {
        return None;
    }
    let radius_sq = HANDLE_RADIUS * HANDLE_RADIUS;
    stack_handles(mark, rect)
        .as_slice()
        .iter()
        .map(|&(handle, point)| (handle, distance_squared(point, p)))
        .filter(|(_, dist_sq)| *dist_sq <= radius_sq)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(handle, _)| handle)
}

/// 计算两点的欧氏距离平方，避免在命中热路径中反复求平方根。
fn distance_squared(a: Point, b: Point) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

/// 求点到有限线段的最短距离平方，退化线段按单点处理。
fn distance_to_segment_squared(p: Point, a: Point, b: Point) -> f32 {
    let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    let length_squared = dx * dx + dy * dy;
    if length_squared < f32::EPSILON {
        return distance_squared(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length_squared).clamp(0.0, 1.0);
    distance_squared(p, [a[0] + t * dx, a[1] + t * dy])
}

/// 描边半径和点击留量共同决定命中距离。
fn hit_tolerance(mark: &Mark) -> f32 {
    5.0 + mark.stroke_width / 2.0
}

/// 远离路径边界时跳过逐段检测，边界留量覆盖有界坐标的浮点投影舍入。
pub(super) fn path_may_hit(mark: &Mark, bounds: Rect, position: Point) -> bool {
    bounds.contains(position, hit_tolerance(mark) + SIZE * f32::EPSILON * 4.0)
}

/// 按实际描边与容差命中对象，矩形和椭圆空心内部不视为描边命中。
pub(super) fn hit(mark: &Mark, p: Point, measure: impl FnOnce(TextLayout<'_>) -> [f32; 2]) -> bool {
    let tolerance = hit_tolerance(mark);
    let tolerance_sq = tolerance * tolerance;
    match &mark.kind {
        MarkKind::Pen(points) | MarkKind::Highlighter(points) if points.len() == 1 => {
            distance_squared(p, points[0]) <= tolerance_sq
        }
        MarkKind::Pen(points) | MarkKind::Highlighter(points) => points
            .windows(2)
            .any(|pair| distance_to_segment_squared(p, pair[0], pair[1]) <= tolerance_sq),
        MarkKind::Line(a, b) => distance_to_segment_squared(p, *a, *b) <= tolerance_sq,
        MarkKind::Arrow(a, b) => {
            distance_to_segment_squared(p, *a, *b) <= tolerance_sq
                || arrow_wings(*a, *b).is_some_and(|w| {
                    distance_to_segment_squared(p, w[0], *b) <= tolerance_sq
                        || distance_to_segment_squared(p, w[1], *b) <= tolerance_sq
                })
        }
        MarkKind::Rectangle(a, b) => {
            let r = Rect::from_points(*a, *b);
            r.contains(p, tolerance)
                && ((p[0] - r.min[0]).abs().min((p[0] - r.max[0]).abs()) <= tolerance
                    || (p[1] - r.min[1]).abs().min((p[1] - r.max[1]).abs()) <= tolerance)
        }
        MarkKind::Ellipse(a, b) => {
            let r = Rect::from_points(*a, *b);
            if !r.contains(p, tolerance) {
                return false;
            }
            let rx = r.width() / 2.0;
            let ry = r.height() / 2.0;
            if rx < 0.5 || ry < 0.5 {
                return distance_to_segment_squared(p, *a, *b) <= tolerance_sq;
            }
            let dx = (p[0] - (r.min[0] + r.max[0]) / 2.0) / rx;
            let dy = (p[1] - (r.min[1] + r.max[1]) / 2.0) / ry;
            let radius = dx.hypot(dy);
            if radius < f32::EPSILON {
                return rx.min(ry) <= tolerance;
            }
            let gradient = (dx / rx).hypot(dy / ry) / radius;
            if (radius - 1.0).abs() / gradient <= tolerance {
                return true;
            }
            // 在扁椭圆内部，梯度近似可能漏掉可见描边；只补上实际描边覆盖的部分。
            let stroke_half = mark.stroke_width / 2.0;
            let stroke_half_sq = stroke_half * stroke_half;
            let points = ellipse(*a, *b);
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .any(|(&a, &b)| distance_to_segment_squared(p, a, b) <= stroke_half_sq)
        }
        MarkKind::Text { .. } => bounds(mark, measure).contains(p, 3.0),
    }
}

/// 将位移限制在有效区间，约束相互冲突时保持不动。
fn clamp_delta(delta: f32, min: f32, max: f32) -> f32 {
    if min <= max {
        delta.clamp(min, max)
    } else {
        0.0
    }
}

/// 生成受盘面边界约束的平移副本，不改变原对象。
pub(super) fn translate(
    original: &Mark,
    delta: Point,
    measure: impl FnOnce(TextLayout<'_>) -> [f32; 2],
) -> Mark {
    let b = bounds(original, measure);
    let delta = [
        clamp_delta(delta[0], (-b.min[0]).min(0.0), (SIZE - b.max[0]).max(0.0)),
        clamp_delta(delta[1], (-b.min[1]).min(0.0), (SIZE - b.max[1]).max(0.0)),
    ];
    let shift = |p: &mut Point| {
        p[0] += delta[0];
        p[1] += delta[1];
    };
    let mut result = original.clone();
    match &mut result.kind {
        MarkKind::Pen(points) | MarkKind::Highlighter(points) => points.iter_mut().for_each(shift),
        MarkKind::Line(a, b)
        | MarkKind::Arrow(a, b)
        | MarkKind::Rectangle(a, b)
        | MarkKind::Ellipse(a, b) => {
            shift(a);
            shift(b);
        }
        MarkKind::Text { origin, .. } => shift(origin),
    }
    result
}

/// 拖动期间复用等长路径缓冲，始终以原始坐标作为基线。
pub(super) fn translate_into(
    original: &Mark,
    result: &mut Mark,
    b: Rect,
    delta: Point,
    measure: impl FnOnce(TextLayout<'_>) -> [f32; 2],
) {
    match (&original.kind, &mut result.kind) {
        (MarkKind::Pen(source), MarkKind::Pen(target))
        | (MarkKind::Highlighter(source), MarkKind::Highlighter(target))
            if source.len() == target.len() =>
        {
            let delta = [
                clamp_delta(delta[0], (-b.min[0]).min(0.0), (SIZE - b.max[0]).max(0.0)),
                clamp_delta(delta[1], (-b.min[1]).min(0.0), (SIZE - b.max[1]).max(0.0)),
            ];
            for (source, target) in source.iter().zip(target.iter_mut()) {
                *target = [source[0] + delta[0], source[1] + delta[1]];
            }
        }
        _ => *result = translate(original, delta, measure),
    }
}

/// 仅移动缩放柄对应边界，限制到盘面并保持最小边长。
fn resized_rect(mut rect: Rect, handle: Handle, position: Point) -> Rect {
    if handle.left() {
        rect.min[0] = position[0].clamp(0.0, (rect.max[0] - MIN_SIDE).max(0.0));
    }
    if handle.right() {
        rect.max[0] = position[0].clamp((rect.min[0] + MIN_SIDE).min(SIZE), SIZE);
    }
    if handle.top() {
        rect.min[1] = position[1].clamp(0.0, (rect.max[1] - MIN_SIDE).max(0.0));
    }
    if handle.bottom() {
        rect.max[1] = position[1].clamp((rect.min[1] + MIN_SIDE).min(SIZE), SIZE);
    }
    rect
}

/// 单点笔画保持圆形，拖动侧边时只取该边控制的轴。
fn dot_scale(old: Rect, new: Rect, handle: Handle) -> f32 {
    let x = new.width() / old.width();
    let y = new.height() / old.height();
    match handle {
        Handle::West | Handle::East => x,
        Handle::North | Handle::South => y,
        _ => x.max(y),
    }
}

/// 从原始对象生成缩放结果，按类型维护端点、路径和文字锚定语义。
pub(super) fn resize(
    original: &Mark,
    handle: Handle,
    delta: Point,
    measure: impl Fn(TextLayout<'_>) -> [f32; 2],
) -> Mark {
    let mut result = original.clone();
    if delta[0].abs() < f32::EPSILON && delta[1].abs() < f32::EPSILON {
        return result;
    }
    if matches!(handle, Handle::Start | Handle::End) {
        match &mut result.kind {
            MarkKind::Line(a, b) | MarkKind::Arrow(a, b) => {
                let p = if handle == Handle::Start { a } else { b };
                p[0] = (p[0] + delta[0]).clamp(0.0, SIZE);
                p[1] = (p[1] + delta[1]).clamp(0.0, SIZE);
            }
            _ => {}
        }
        return result;
    }
    let original_bounds = bounds(original, &measure);
    let old = original_bounds.with_minimum_size();
    let Some(&(_, point)) = stack_handles(original, original_bounds)
        .as_slice()
        .iter()
        .find(|(kind, _)| *kind == handle)
    else {
        return result;
    };
    let new = resized_rect(old, handle, [point[0] + delta[0], point[1] + delta[1]]);
    let map = |point: &mut Point| *point = old.map_point_to(new, *point);
    match &mut result.kind {
        MarkKind::Pen(points) | MarkKind::Highlighter(points) if points.len() == 1 => {
            map(&mut points[0]);
            let factor = dot_scale(old, new, handle);
            result.stroke_width = (original.stroke_width * factor).clamp(1.5, MAX_TEXT);
        }
        MarkKind::Pen(points) | MarkKind::Highlighter(points) => points.iter_mut().for_each(map),
        MarkKind::Rectangle(a, b) | MarkKind::Ellipse(a, b) => {
            map(a);
            map(b);
        }
        MarkKind::Text {
            origin,
            value,
            size,
        } => {
            let fx = new.width() / old.width();
            let fy = new.height() / old.height();
            let factor = if handle.left() || handle.right() {
                if handle.top() || handle.bottom() {
                    if (fx - 1.0).abs() >= (fy - 1.0).abs() {
                        fx
                    } else {
                        fy
                    }
                } else {
                    fx
                }
            } else {
                fy
            };
            *size = (*size * factor).clamp(MIN_TEXT, MAX_TEXT);
            // 先从原位置测量新字号，再保持被拖动边的对侧固定。
            let max_width = (SIZE - origin[0]).max(1.0);
            let [measured_w, measured_h] = measure(TextLayout {
                text: value,
                size: *size,
                max_width,
            });
            let width = measured_w.max(4.0).min(max_width);
            let height = measured_h.max(*size);
            if handle.left() {
                origin[0] = old.max[0] - width;
            }
            if handle.top() {
                origin[1] = old.max[1] - height;
            }
            origin[0] = origin[0].clamp(0.0, (SIZE - width).max(0.0));
            origin[1] = origin[1].clamp(0.0, (SIZE - height).max(0.0));
        }
        MarkKind::Line(..) | MarkKind::Arrow(..) => {}
    }
    result
}

/// 返回外框 8 方向缩放柄在矩形上的锚点，端点型缩放柄返回 None。
fn box_handle_point(rect: Rect, handle: Handle) -> Option<Point> {
    let [l, t] = rect.min;
    let [r, b] = rect.max;
    let [x, y] = [(l + r) / 2.0, (t + b) / 2.0];
    match handle {
        Handle::NorthWest => Some([l, t]),
        Handle::North => Some([x, t]),
        Handle::NorthEast => Some([r, t]),
        Handle::East => Some([r, y]),
        Handle::SouthEast => Some([r, b]),
        Handle::South => Some([x, b]),
        Handle::SouthWest => Some([l, b]),
        Handle::West => Some([l, y]),
        Handle::Start | Handle::End => None,
    }
}

/// 对等长画笔路径复用缓冲执行缩放，其余对象回退到通用缩放。
pub(super) fn resize_into(
    original: &Mark,
    result: &mut Mark,
    bounds: Rect,
    handle: Handle,
    delta: Point,
    measure: impl Fn(TextLayout<'_>) -> [f32; 2],
) {
    let old = bounds.with_minimum_size();
    let Some(p) = box_handle_point(old, handle) else {
        *result = resize(original, handle, delta, measure);
        return;
    };
    let (source, target) = match (&original.kind, &mut result.kind) {
        (MarkKind::Pen(source), MarkKind::Pen(target))
        | (MarkKind::Highlighter(source), MarkKind::Highlighter(target))
            if source.len() == target.len() =>
        {
            (source, target)
        }
        _ => {
            *result = resize(original, handle, delta, measure);
            return;
        }
    };
    if delta[0].abs() < f32::EPSILON && delta[1].abs() < f32::EPSILON {
        target.clone_from(source);
        result.stroke_width = original.stroke_width;
        return;
    }
    let new = resized_rect(old, handle, [p[0] + delta[0], p[1] + delta[1]]);
    for (source, target) in source.iter().zip(target.iter_mut()) {
        *target = old.map_point_to(new, *source);
    }
    result.stroke_width = if source.len() == 1 {
        let factor = dot_scale(old, new, handle);
        (original.stroke_width * factor).clamp(1.5, MAX_TEXT)
    } else {
        original.stroke_width
    };
}

#[cfg(test)]
#[path = "../../tests/unit/annotation/geometry.rs"]
mod tests;
