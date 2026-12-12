//! 在统一 20 点网格上绘制的界面图标。
use crate::{ColorToken, color};
use rune::{El, LineCap, Shape, canvas, el};

#[derive(Clone, Copy)]
pub enum Icon {
    Calendar,
    Sparkles,
    Columns,
    List,
    Sidebar,
    Sun,
    Moon,
    Settings,
    Export,
    Copy,
    Close,
    Left,
    Right,
    Down,
    Up,
    Search,
    Globe,
    Check,
    Update,
    UpdateAvailable,
    UpdateDownloadStart,
    UpdateDownload,
    UpdateProgress(u8),
    UpdateCheckSize,
    UpdateUnpack,
    UpdateWaiting,
    UpdateRestart,
    UpdateReady,
    UpdateVerify,
    UpdateFailed,
    Select,
    Rectangle,
    Ellipse,
    Arrow,
    Line,
    Pen,
    Highlighter,
    Text,
    Undo,
    Redo,
    Delete,
    More,
}

const UPDATE_PROGRESS_RADIUS: f32 = 4.85;

const STATIC_ICONS: [Icon; 41] = [
    Icon::Calendar,
    Icon::Sparkles,
    Icon::Columns,
    Icon::List,
    Icon::Sidebar,
    Icon::Sun,
    Icon::Moon,
    Icon::Settings,
    Icon::Export,
    Icon::Copy,
    Icon::Close,
    Icon::Left,
    Icon::Right,
    Icon::Down,
    Icon::Up,
    Icon::Search,
    Icon::Globe,
    Icon::Check,
    Icon::Update,
    Icon::UpdateAvailable,
    Icon::UpdateDownloadStart,
    Icon::UpdateDownload,
    Icon::UpdateCheckSize,
    Icon::UpdateUnpack,
    Icon::UpdateWaiting,
    Icon::UpdateRestart,
    Icon::UpdateReady,
    Icon::UpdateVerify,
    Icon::UpdateFailed,
    Icon::Select,
    Icon::Rectangle,
    Icon::Ellipse,
    Icon::Arrow,
    Icon::Line,
    Icon::Pen,
    Icon::Highlighter,
    Icon::Text,
    Icon::Undo,
    Icon::Redo,
    Icon::Delete,
    Icon::More,
];

impl Icon {
    /// 返回静态图标在预计算路径表中的索引，动态进度环返回 None。
    const fn static_index(self) -> Option<usize> {
        match self {
            Self::Calendar => Some(0),
            Self::Sparkles => Some(1),
            Self::Columns => Some(2),
            Self::List => Some(3),
            Self::Sidebar => Some(4),
            Self::Sun => Some(5),
            Self::Moon => Some(6),
            Self::Settings => Some(7),
            Self::Export => Some(8),
            Self::Copy => Some(9),
            Self::Close => Some(10),
            Self::Left => Some(11),
            Self::Right => Some(12),
            Self::Down => Some(13),
            Self::Up => Some(14),
            Self::Search => Some(15),
            Self::Globe => Some(16),
            Self::Check => Some(17),
            Self::Update => Some(18),
            Self::UpdateAvailable => Some(19),
            Self::UpdateDownloadStart => Some(20),
            Self::UpdateDownload => Some(21),
            Self::UpdateProgress(_) => None,
            Self::UpdateCheckSize => Some(22),
            Self::UpdateUnpack => Some(23),
            Self::UpdateWaiting => Some(24),
            Self::UpdateRestart => Some(25),
            Self::UpdateReady => Some(26),
            Self::UpdateVerify => Some(27),
            Self::UpdateFailed => Some(28),
            Self::Select => Some(29),
            Self::Rectangle => Some(30),
            Self::Ellipse => Some(31),
            Self::Arrow => Some(32),
            Self::Line => Some(33),
            Self::Pen => Some(34),
            Self::Highlighter => Some(35),
            Self::Text => Some(36),
            Self::Undo => Some(37),
            Self::Redo => Some(38),
            Self::Delete => Some(39),
            Self::More => Some(40),
        }
    }
}

/// 预计算所有静态图标在 20×20 设计网格上的居中折线，避免每帧重复三角函数与路径分配。
static STATIC_PATHS: std::sync::LazyLock<[Vec<Vec<[f32; 2]>>; STATIC_ICONS.len()]> =
    std::sync::LazyLock::new(|| std::array::from_fn(|index| icon_paths(STATIC_ICONS[index])));

/// 下载进度从圆环顶部顺时针绘制。
fn update_arc(radius: f32, start_degrees: f32, sweep_degrees: f32) -> Vec<[f32; 2]> {
    let segments = (sweep_degrees / 9.0).ceil().max(1.0) as usize;
    (0..=segments)
        .map(|step| {
            let angle =
                (start_degrees + sweep_degrees * step as f32 / segments as f32).to_radians();
            [10.0 + radius * angle.cos(), 10.0 + radius * angle.sin()]
        })
        .collect()
}

/// 返回图标的折线路径，坐标使用统一设计网格。
fn icon_paths(kind: Icon) -> Vec<Vec<[f32; 2]>> {
    let mut paths: Vec<Vec<[f32; 2]>> = Vec::new();
    let circle = |cx: f32, cy: f32, rx: f32, ry: f32| -> Vec<[f32; 2]> {
        (0..=32)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 32.0;
                [cx + rx * a.cos(), cy + ry * a.sin()]
            })
            .collect()
    };
    let rounded_box = |left: f32, top: f32, right: f32, bottom: f32, radius: f32| {
        let mut points = Vec::new();
        for (cx, cy, start) in [
            (right - radius, top + radius, -std::f32::consts::FRAC_PI_2),
            (right - radius, bottom - radius, 0.0),
            (left + radius, bottom - radius, std::f32::consts::FRAC_PI_2),
            (left + radius, top + radius, std::f32::consts::PI),
        ] {
            for step in 0..=4 {
                let a = start + step as f32 * std::f32::consts::FRAC_PI_2 / 4.0;
                points.push([cx + radius * a.cos(), cy + radius * a.sin()]);
            }
        }
        points.push(points[0]);
        points
    };
    match kind {
        Icon::Calendar => paths.extend([
            rounded_box(3., 4.5, 17., 16.5, 1.5),
            vec![[3., 8.5], [17., 8.5]],
            vec![[6.5, 3.], [6.5, 6.]],
            vec![[13.5, 3.], [13.5, 6.]],
            vec![[6.5, 11.5], [7.5, 11.5]],
            vec![[12.5, 11.5], [13.5, 11.5]],
            vec![[6.5, 14.], [7.5, 14.]],
        ]),
        Icon::Sparkles => paths.extend([
            vec![
                [8., 4.],
                [9.6, 8.4],
                [14., 10.],
                [9.6, 11.6],
                [8., 16.],
                [6.4, 11.6],
                [2., 10.],
                [6.4, 8.4],
                [8., 4.],
            ],
            vec![[15.5, 2.5], [15.5, 7.5]],
            vec![[13., 5.], [18., 5.]],
            vec![[16., 13.5], [16., 17.5]],
            vec![[14., 15.5], [18., 15.5]],
        ]),
        Icon::Columns => paths.extend([
            rounded_box(3., 4., 17., 16., 1.5),
            vec![[10., 4.], [10., 16.]],
            vec![[5.5, 7.5], [7.5, 7.5]],
            vec![[12.5, 7.5], [14.5, 7.5]],
        ]),
        Icon::List => paths.extend([
            rounded_box(3., 4., 17., 16., 1.5),
            vec![[6., 7.], [14., 7.]],
            vec![[6., 10.], [14., 10.]],
            vec![[6., 13.], [11.5, 13.]],
        ]),
        Icon::Sidebar => paths.extend([
            rounded_box(2.75, 4., 17.25, 16., 1.5),
            vec![[11.5, 4.], [11.5, 16.]],
            vec![[13.75, 7.5], [15., 7.5]],
            vec![[13.75, 10.], [15., 10.]],
        ]),
        Icon::Sun => {
            paths.push(circle(10., 10., 3.6, 3.6));
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.;
                paths.push(vec![
                    [10. + 5.8 * a.cos(), 10. + 5.8 * a.sin()],
                    [10. + 7.3 * a.cos(), 10. + 7.3 * a.sin()],
                ]);
            }
        }
        Icon::Moon => {
            let mut moon = Vec::new();
            for i in 0..=24 {
                let a = (-65.0 - i as f32 * 235.0 / 24.0).to_radians();
                moon.push([10. + 6.5 * a.cos(), 10. + 6.5 * a.sin()]);
            }
            let start = moon[24];
            let end = moon[0];
            let control = [5.5, 11.0];
            for i in 1..=20 {
                let t = i as f32 / 20.0;
                moon.push([
                    (1.0 - t).powi(2) * start[0]
                        + 2.0 * (1.0 - t) * t * control[0]
                        + t * t * end[0],
                    (1.0 - t).powi(2) * start[1]
                        + 2.0 * (1.0 - t) * t * control[1]
                        + t * t * end[1],
                ]);
            }
            paths.push(moon);
        }
        Icon::Settings => paths.extend([
            vec![[3., 5.5], [6., 5.5]],
            circle(7.6, 5.5, 1.6, 1.6),
            vec![[9.2, 5.5], [17., 5.5]],
            vec![[3., 10.], [10.8, 10.]],
            circle(12.4, 10., 1.6, 1.6),
            vec![[14., 10.], [17., 10.]],
            vec![[3., 14.5], [6., 14.5]],
            circle(7.6, 14.5, 1.6, 1.6),
            vec![[9.2, 14.5], [17., 14.5]],
        ]),
        Icon::Export => paths.extend([
            vec![[10., 3.5], [10., 12.]],
            vec![[6.8, 8.8], [10., 12.], [13.2, 8.8]],
            vec![[4., 12.], [4., 16.5], [16., 16.5], [16., 12.]],
        ]),
        // Magpie 的 16 × 16 箭头以 11 点绘制，居中于知几的 16 点图标槽。
        Icon::UpdateAvailable | Icon::UpdateReady | Icon::UpdateDownloadStart => {
            let point = |x: f32, y: f32| {
                let scale = 20.0 / 16.0 * 11.0 / 16.0;
                let y = if matches!(kind, Icon::UpdateDownloadStart) {
                    16. - y
                } else {
                    y
                };
                [10.0 + (x - 8.0) * scale, 10.0 + (y - 8.0) * scale]
            };
            paths.push(vec![point(8., 13.), point(8., 3.5)]);
            paths.push(vec![point(3.75, 7.5), point(8., 3.25), point(12.25, 7.5)]);
        }
        // 下载、传输、就绪共用托盘基线，窄窗只显示图标时仍能辨认。
        Icon::Update => paths.extend([
            vec![
                [4., 12.5],
                [4., 15.5],
                [5., 16.5],
                [15., 16.5],
                [16., 15.5],
                [16., 12.5],
            ],
            vec![[6.5, 7.4], [10., 3.9], [13.5, 7.4]],
            vec![[10., 4.3], [10., 12.0]],
        ]),
        Icon::UpdateDownload => paths.extend([
            vec![
                [4., 14.],
                [4., 15.5],
                [5., 16.5],
                [15., 16.5],
                [16., 15.5],
                [16., 14.],
            ],
            vec![[10., 3.2], [10., 12.]],
            vec![[6.4, 8.7], [10., 12.3], [13.6, 8.7]],
        ]),
        Icon::UpdateProgress(percent) => {
            if percent > 0 {
                paths.push(update_arc(
                    UPDATE_PROGRESS_RADIUS,
                    -90.,
                    3.6 * f32::from(percent.min(100)),
                ));
            }
        }
        Icon::UpdateCheckSize => paths.push(vec![[5.9, 10.], [8.8, 12.9], [14.1, 7.6]]),
        Icon::UpdateUnpack => paths.extend([
            vec![
                [5.06, 7.93],
                [10., 5.4],
                [14.95, 7.93],
                [10., 10.46],
                [5.06, 7.93],
            ],
            vec![
                [5.06, 7.93],
                [5.06, 12.3],
                [10., 14.83],
                [14.95, 12.3],
                [14.95, 7.93],
            ],
        ]),
        Icon::UpdateVerify => paths.push(vec![
            [10., 5.07],
            [14.48, 6.64],
            [14.14, 10.56],
            [12.91, 12.69],
            [10., 15.15],
            [7.09, 12.69],
            [5.86, 10.56],
            [5.52, 6.64],
            [10., 5.07],
        ]),
        Icon::UpdateWaiting => paths.extend([
            circle(10., 10., 4.82, 4.82),
            vec![[10., 7.33], [10., 10.], [11.86, 11.16]],
        ]),
        Icon::UpdateRestart => paths.extend([
            update_arc(4.15, -45., 305.),
            vec![[7., 4.2], [9.28, 5.91], [7.65, 7.95]],
        ]),
        Icon::UpdateFailed => paths.extend([
            vec![[10., 4.2], [10., 10.7]],
            vec![[10., 15.2], [10., 15.5]],
        ]),
        Icon::Copy => paths.extend([
            rounded_box(7., 7., 17., 17., 1.5),
            vec![[5., 13.], [3., 13.], [3., 3.], [13., 3.], [13., 5.]],
        ]),
        Icon::Close => paths.extend([vec![[5., 5.], [15., 15.]], vec![[15., 5.], [5., 15.]]]),
        Icon::Left => paths.push(vec![[12.5, 4.5], [7., 10.], [12.5, 15.5]]),
        Icon::Right => paths.push(vec![[7.5, 4.5], [13., 10.], [7.5, 15.5]]),
        Icon::Down => paths.push(vec![[5., 7.5], [10., 12.5], [15., 7.5]]),
        Icon::Up => paths.push(vec![[5., 12.5], [10., 7.5], [15., 12.5]]),
        Icon::Search => {
            paths.extend([circle(8.5, 8.5, 5.3, 5.3), vec![[12.4, 12.4], [16.5, 16.5]]])
        }
        Icon::Globe => paths.extend([
            circle(10., 10., 7., 7.),
            vec![[3., 10.], [17., 10.]],
            vec![[10., 3.], [7.5, 5.5], [6.7, 10.], [7.5, 14.5], [10., 17.]],
            vec![
                [10., 3.],
                [12.5, 5.5],
                [13.3, 10.],
                [12.5, 14.5],
                [10., 17.],
            ],
        ]),
        Icon::Check => paths.push(vec![[3.5, 10.], [8., 14.2], [16.5, 5.5]]),
        Icon::Select => paths.push(vec![
            [4.5, 3.],
            [4.5, 15.],
            [7.8, 11.8],
            [10.3, 17.],
            [12.5, 16.],
            [10., 10.8],
            [14.5, 10.8],
            [4.5, 3.],
        ]),
        Icon::Rectangle => paths.push(vec![[3., 5.], [17., 5.], [17., 15.], [3., 15.], [3., 5.]]),
        Icon::Ellipse => paths.push(circle(10., 10., 7., 5.3)),
        Icon::Arrow => paths.extend([
            vec![[4., 16.], [16., 4.]],
            vec![[10.5, 4.], [16., 4.], [16., 9.5]],
        ]),
        Icon::Line => paths.push(vec![[4., 16.], [16., 4.]]),
        Icon::Pen => paths.extend([
            vec![
                [3.5, 16.5],
                [5., 12.5],
                [13.5, 4.],
                [16., 6.5],
                [7.5, 15.],
                [3.5, 16.5],
            ],
            vec![[11.8, 5.7], [14.3, 8.2]],
        ]),
        Icon::Highlighter => paths.extend([
            vec![
                [4., 15.5],
                [11.5, 5.],
                [16., 8.5],
                [8.5, 17.],
                [4., 17.],
                [4., 15.5],
            ],
            vec![[10., 7.], [14.5, 10.5]],
            vec![[3., 18.], [9., 18.]],
        ]),
        Icon::Text => paths.extend([
            vec![[4., 5.], [16., 5.]],
            vec![[10., 5.], [10., 16.]],
            vec![[7., 16.], [13., 16.]],
        ]),
        Icon::Undo | Icon::Redo => {
            let mirror = matches!(kind, Icon::Redo);
            for mut p in [
                vec![[7., 4.5], [3.5, 8.], [7., 11.5]],
                vec![
                    [4., 8.],
                    [11., 8.],
                    [14., 9.],
                    [15.5, 11.5],
                    [15., 14.],
                    [12.5, 15.5],
                    [8.5, 15.5],
                ],
            ] {
                if mirror {
                    for point in &mut p {
                        point[0] = 20. - point[0];
                    }
                }
                paths.push(p);
            }
        }
        Icon::Delete => paths.extend([
            vec![[4., 5.5], [16., 5.5]],
            vec![[7., 5.5], [7.8, 3.5], [12.2, 3.5], [13., 5.5]],
            vec![[5.5, 5.5], [6.5, 16.5], [13.5, 16.5], [14.5, 5.5]],
            vec![[8.5, 8.5], [8.5, 13.5]],
            vec![[11.5, 8.5], [11.5, 13.5]],
        ]),
        Icon::More => {
            for x in [5., 10., 15.] {
                paths.push(circle(x, 10., 0.4, 0.4));
            }
        }
    }
    // 按视觉重心修正：斜向工具和开放轮廓的感知中心与方形画布中心并不相同。
    let (dx, dy) = match kind {
        Icon::Moon => (0.0, 0.0),
        Icon::Export => (0.0, 0.0),
        Icon::Select => (0.5, 0.0),
        Icon::Pen => (0.25, -0.25),
        Icon::Highlighter => (0.5, -1.5),
        Icon::Text => (0.0, -0.5),
        Icon::Undo => (0.5, 0.0),
        Icon::Redo => (-0.5, 0.0),
        _ => (0.0, 0.0),
    };
    for path in &mut paths {
        for point in path {
            point[0] += dx;
            point[1] += dy;
        }
    }
    paths
}

/// 绘制装饰性图标；可访问名称由包含它的控件提供。
pub fn icon(kind: Icon, size: f32, ink: ColorToken) -> El {
    let scale = size / 20.;
    let stroke = scale
        * match kind {
            Icon::UpdateAvailable
            | Icon::UpdateReady
            | Icon::UpdateDownloadStart
            | Icon::UpdateCheckSize => 1.8 * (20.0 / 16.0) * (11.0 / 16.0),
            Icon::UpdateProgress(_) | Icon::UpdateRestart => 1.45,
            Icon::UpdateWaiting | Icon::UpdateVerify => 1.33,
            Icon::UpdateUnpack => 1.24,

            Icon::Update | Icon::UpdateDownload => 1.9,
            Icon::UpdateFailed => 2.0,
            _ => 1.45,
        };
    let ink_color = color(ink);
    let mut shape = Shape::default();
    if let Some(index) = kind.static_index() {
        for path in &STATIC_PATHS[index] {
            let points = path
                .iter()
                .map(|&[x, y]| [x * scale, y * scale])
                .collect::<Vec<_>>();
            shape = shape.stroke_with(points, false, stroke, LineCap::Round, ink_color);
        }
    } else {
        for mut path in icon_paths(kind) {
            for point in &mut path {
                point[0] *= scale;
                point[1] *= scale;
            }
            shape = shape.stroke_with(path, false, stroke, LineCap::Round, ink_color);
        }
    }
    let glyph = canvas(shape).size(size, size).a11y_hidden();
    if matches!(kind, Icon::UpdateProgress(_)) {
        let diameter = 2. * UPDATE_PROGRESS_RADIUS * scale + stroke;
        return el()
            .size(size, size)
            .center()
            .child(
                el().size(diameter, diameter)
                    .radius(diameter / 2.0)
                    .border(stroke, ink_color.alpha(0.32)),
            )
            .child(glyph.absolute(0.0, 0.0))
            .a11y_hidden();
    }
    glyph
}
