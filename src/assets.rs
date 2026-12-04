//! 原生窗口和离屏图片绘制共用的图像资源。

use rune::{Image, ImageCache, Waker};

/// 来因印章的 SVG 画布尺寸，供解码和盘面布局共用。
pub(crate) const SEAL_SIZE: (f32, f32) = (26.0, 43.0);

/// 解码日间来因印章，内嵌资源无效属于构建资源不变量被破坏。
pub(crate) fn seal(wake: Waker) -> Image {
    let cache = ImageCache::new(wake);
    let seal = cache.svg(
        &include_bytes!("../assets/icons/laiyin.svg")[..],
        SEAL_SIZE.1,
        2.0,
    );
    seal.wait().expect("reference seal SVG must decode");
    seal
}

/// 使用夜间印文和朱底的颜色，同步解码同一枚印章。
pub(crate) fn night_seal(wake: Waker) -> Image {
    let cache = ImageCache::new(wake);
    let source = include_str!("../assets/icons/laiyin.svg")
        .replace(
            zhiji_ui::ColorToken::SealInk.hex(false),
            zhiji_ui::ColorToken::SealInk.hex(true),
        )
        .replace(
            zhiji_ui::ColorToken::SealSurface.hex(false),
            zhiji_ui::ColorToken::SealSurface.hex(true),
        );
    let seal = cache.svg(source.into_bytes(), SEAL_SIZE.1, 2.0);
    seal.wait().expect("reference seal SVG must decode");
    seal
}

/// 加载内嵌应用 PNG 图标，供窗口身份展示使用。
pub(crate) fn app_icon(wake: Waker) -> Image {
    let cache = ImageCache::new(wake);
    let icon = cache.load(&include_bytes!("../assets/icons/app.png")[..]);
    icon.wait().expect("bundled app icon must decode");
    icon
}
