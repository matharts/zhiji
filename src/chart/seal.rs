//! 来因印章的配色、资源和着色绘制。

use std::sync::OnceLock;

use rune::{El, Image, ImageCache, Waker, el};
use serde::{Deserialize, Serialize};
use zhiji_ui::ColorToken;

use crate::color::Rgb;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SealPreset {
    #[default]
    Ochre,
    Silk,
    Lotus,
    Celadon,
    Indigo,
    Ink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SealColors {
    pub(crate) surface: Rgb,
    pub(crate) ink: Rgb,
}

impl SealPreset {
    /// 显示顺序兼顾传统印色、暖色、紫色、青蓝与无彩色。
    pub(crate) const OPTIONS: [(Self, &'static str, &'static str, &'static str); 6] = [
        (Self::Ochre, "ochre", "赭红", "赭石的沉红"),
        (Self::Silk, "silk", "缃色", "浅黄色的缃绢"),
        (Self::Lotus, "lotus", "藕荷", "衣色中的淡紫"),
        (Self::Celadon, "celadon", "豆青", "瓷釉里的豆青"),
        (Self::Indigo, "indigo", "花青", "国画中的花青颜料"),
        (Self::Ink, "ink", "松烟", "松烟制成的墨色"),
    ];

    /// 按昼夜调配同一传统色的印面和篆文。
    pub(crate) fn colors(self, night: bool) -> SealColors {
        let (surface, ink) = match (self, night) {
            (Self::Ochre, _) => (
                Rgb::parse(ColorToken::SealSurface.hex(night)).expect("valid seal surface"),
                Rgb::parse(ColorToken::SealInk.hex(night)).expect("valid seal ink"),
            ),
            (Self::Silk, false) => (Rgb(230, 212, 181), Rgb(94, 66, 43)),
            (Self::Silk, true) => (Rgb(81, 67, 51), Rgb(234, 211, 175)),
            (Self::Lotus, false) => (Rgb(216, 190, 205), Rgb(88, 57, 78)),
            (Self::Lotus, true) => (Rgb(87, 62, 84), Rgb(236, 203, 220)),
            (Self::Celadon, false) => (Rgb(185, 206, 182), Rgb(40, 78, 63)),
            (Self::Celadon, true) => (Rgb(56, 84, 63), Rgb(201, 222, 196)),
            (Self::Indigo, false) => (Rgb(180, 199, 223), Rgb(45, 71, 108)),
            (Self::Indigo, true) => (Rgb(58, 80, 109), Rgb(208, 224, 244)),
            (Self::Ink, false) => (Rgb(196, 194, 191), Rgb(54, 55, 57)),
            (Self::Ink, true) => (Rgb(74, 75, 77), Rgb(221, 221, 222)),
        };
        SealColors { surface, ink }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SealAppearance {
    preset: Option<SealPreset>,
    custom: Option<Rgb>,
}

impl Default for SealAppearance {
    /// 未配置时继续使用原来的赭红印章。
    fn default() -> Self {
        Self {
            preset: Some(SealPreset::default()),
            custom: None,
        }
    }
}

impl SealAppearance {
    /// 返回选中的预设，缺失的自定义值回到赭红。
    pub(crate) fn preset(self) -> Option<SealPreset> {
        if self.custom.is_none() {
            Some(self.preset.unwrap_or_default())
        } else {
            self.preset
        }
    }

    /// 切换预设时记住上次配置的自定义色。
    pub(crate) fn select_preset(&mut self, preset: SealPreset) {
        self.preset = Some(preset);
    }

    /// 自定义编辑优先沿用历史色值，首次以当前印底为起点。
    pub(crate) fn custom_surface(self, night: bool) -> Rgb {
        self.custom.unwrap_or_else(|| self.colors(night).surface)
    }

    /// 自定义印底在两种外观下都使用用户指定的原色。
    pub(crate) fn select_custom(&mut self, surface: Rgb) {
        self.custom = Some(surface);
        self.preset = None;
    }

    /// 解析印色，自定义篆文取黑白中对比度较高的一种。
    pub(crate) fn colors(self, night: bool) -> SealColors {
        let (None, Some(surface)) = (self.preset, self.custom) else {
            return self.preset.unwrap_or_default().colors(night);
        };
        let color = rune::Color::from(surface);
        let luminance = 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
        let level = luminance + 0.05;
        let ink = if level / 0.05 >= 1.05 / level {
            Rgb(0, 0, 0)
        } else {
            Rgb(255, 255, 255)
        };
        SealColors { surface, ink }
    }
}

/// 来因印章的 SVG 画布尺寸，供解码和盘面布局共用。
const SEAL_SIZE: (f32, f32) = (26.0, 43.0);
const SEAL_SOURCE: &str = include_str!("../../assets/icons/laiyin.svg");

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

pub(super) struct SealGraphic<'a> {
    face: &'a Image,
    recolor: Option<(&'a Image, SealColors)>,
}

impl SealImages {
    /// 赭红沿用原图，其余配色复用原印面轮廓和单独的篆文图层。
    pub(super) fn graphic(&self, appearance: SealAppearance, night: bool) -> SealGraphic<'_> {
        SealGraphic {
            face: if night { &self.night } else { &self.day },
            recolor: (appearance.preset() != Some(SealPreset::Ochre))
                .then(|| (&self.ink, appearance.colors(night))),
        }
    }
}

impl SealGraphic<'_> {
    /// 以同尺寸叠合印底和篆文，保持原图的格线对齐和动画位置。
    pub(super) fn element(&self) -> El {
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
