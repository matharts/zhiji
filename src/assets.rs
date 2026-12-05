//! 加载应用身份展示所用的内嵌图标。

use rune::{Image, ImageCache, Waker};

/// 加载内嵌应用 PNG 图标，供窗口身份展示使用。
pub(crate) fn app_icon(wake: Waker) -> Image {
    let cache = ImageCache::new(wake);
    let icon = cache.load(&include_bytes!("../assets/icons/app.png")[..]);
    icon.wait().expect("bundled app icon must decode");
    icon
}
