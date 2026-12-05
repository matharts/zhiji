//! 原生窗口和离屏图片绘制共用的图像资源。

use std::sync::OnceLock;

use rune::{El, Image, ImageCache, Waker, el};
use zhiji_ui::ColorToken;

use crate::preferences::seal::{SealAppearance, SealColors, SealPreset};

/// 来因印章的 SVG 画布尺寸，供解码和盘面布局共用。
const SEAL_SIZE: (f32, f32) = (26.0, 43.0);
const SEAL_SOURCE: &str = include_str!("../assets/icons/laiyin.svg");

pub(crate) struct SealImages {
    day: Image,
    night: Image,
    ink: Image,
}

/// 跨窗口与后台导出共用已解码的印面和字形，拖动颜色时只更新着色值。
pub(crate) fn seal_images(wake: Waker) -> &'static SealImages {
    static IMAGES: OnceLock<SealImages> = OnceLock::new();
    IMAGES.get_or_init(|| {
        let cache = ImageCache::new(wake);
        let day = cache.svg(SEAL_SOURCE.as_bytes(), SEAL_SIZE.1, 2.0);
        let night = SEAL_SOURCE
            .replace(
                ColorToken::SealInk.hex(false),
                ColorToken::SealInk.hex(true),
            )
            .replace(
                ColorToken::SealSurface.hex(false),
                ColorToken::SealSurface.hex(true),
            );
        let night = cache.svg(night.into_bytes(), SEAL_SIZE.1, 2.0);
        let ink = SEAL_SOURCE.replace(ColorToken::SealSurface.hex(false), "none");
        let ink = cache.svg(ink.into_bytes(), SEAL_SIZE.1, 2.0);
        for image in [&day, &night, &ink] {
            image.wait().expect("reference seal SVG must decode");
        }
        SealImages { day, night, ink }
    })
}

pub(crate) struct SealGraphic<'a> {
    face: &'a Image,
    recolor: Option<(&'a Image, SealColors)>,
}

impl SealImages {
    /// 赭红沿用原图，其余配色复用原印面轮廓和单独的篆文图层。
    pub(crate) fn graphic(&self, appearance: SealAppearance, night: bool) -> SealGraphic<'_> {
        SealGraphic {
            face: if night { &self.night } else { &self.day },
            recolor: (appearance.preset() != Some(SealPreset::Ochre))
                .then(|| (&self.ink, appearance.colors(night))),
        }
    }
}

impl SealGraphic<'_> {
    /// 以同尺寸叠合印底和篆文，保持原图的格线对齐和动画位置。
    pub(crate) fn element(&self) -> El {
        let (width, height) = SEAL_SIZE;
        let face = el().size(width, height).pixels(self.face.pixels());
        let Some((ink, colors)) = self.recolor else {
            return face;
        };
        face.pixels_tint(colors.surface.into()).child(
            el().size(width, height)
                .absolute(0.0, 0.0)
                .pixels(ink.pixels())
                .pixels_tint(colors.ink.into()),
        )
    }
}

/// 加载内嵌应用 PNG 图标，供窗口身份展示使用。
pub(crate) fn app_icon(wake: Waker) -> Image {
    let cache = ImageCache::new(wake);
    let icon = cache.load(&include_bytes!("../assets/icons/app.png")[..]);
    icon.wait().expect("bundled app icon must decode");
    icon
}
