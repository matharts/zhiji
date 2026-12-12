//! 单宫背景、文字、星曜及四化标记的绘制。

use zhiji_core::{Branch, Palace, StarId};
use zhiji_ui::ColorToken;

use super::motion::LabelMotion;
use super::{
    BIRTH_WEIGHT, BLACK, DETAIL_INK, Drawing, FONT, PAPER, SELF_WEIGHT, TRANSFORM_INK, WHITE,
    geometry, grid, inward,
};
use crate::color::Palette;
use crate::session::{Display, Flying};

/// 按盘面用字标准直接返回星曜双字静态切片，避免每帧触发 i18n 缓存查询与拆字分配。
fn star_glyphs(star: StarId) -> [&'static str; 2] {
    match crate::i18n::variant() {
        crate::i18n::ChineseVariant::Simplified => match star {
            StarId::Ziwei => ["紫", "微"],
            StarId::Tianji => ["天", "机"],
            StarId::Taiyang => ["太", "阳"],
            StarId::Wuqu => ["武", "曲"],
            StarId::Tiantong => ["天", "同"],
            StarId::Lianzhen => ["廉", "贞"],
            StarId::Tianfu => ["天", "府"],
            StarId::Taiyin => ["太", "阴"],
            StarId::Tanlang => ["贪", "狼"],
            StarId::Jumen => ["巨", "门"],
            StarId::Tianxiang => ["天", "相"],
            StarId::Tianliang => ["天", "梁"],
            StarId::Qisha => ["七", "杀"],
            StarId::Pojun => ["破", "军"],
            StarId::Zuofu => ["左", "辅"],
            StarId::Youbi => ["右", "弼"],
            StarId::Wenchang => ["文", "昌"],
            StarId::Wenqu => ["文", "曲"],
        },
        crate::i18n::ChineseVariant::Traditional => match star {
            StarId::Ziwei => ["紫", "微"],
            StarId::Tianji => ["天", "機"],
            StarId::Taiyang => ["太", "陽"],
            StarId::Wuqu => ["武", "曲"],
            StarId::Tiantong => ["天", "同"],
            StarId::Lianzhen => ["廉", "貞"],
            StarId::Tianfu => ["天", "府"],
            StarId::Taiyin => ["太", "陰"],
            StarId::Tanlang => ["貪", "狼"],
            StarId::Jumen => ["巨", "門"],
            StarId::Tianxiang => ["天", "相"],
            StarId::Tianliang => ["天", "梁"],
            StarId::Qisha => ["七", "殺"],
            StarId::Pojun => ["破", "軍"],
            StarId::Zuofu => ["左", "輔"],
            StarId::Youbi => ["右", "弼"],
            StarId::Wenchang => ["文", "昌"],
            StarId::Wenqu => ["文", "曲"],
        },
    }
}

pub(super) struct Painter<'a> {
    out: &'a mut Drawing,
    display: &'a Display,
    palette: &'a Palette,
    flying: Option<Flying>,
}

impl<'a> Painter<'a> {
    /// 绑定本次绘制的显示选项、配色和飞宫。
    pub(super) fn new(
        out: &'a mut Drawing,
        display: &'a Display,
        palette: &'a Palette,
        flying: Option<Flying>,
    ) -> Self {
        Self {
            out,
            display,
            palette,
            flying,
        }
    }

    /// 在指定宫位绘制背景及框内信息。
    pub(super) fn frame(&mut self, index: usize, palace: &Palace, decade: Option<Branch>) {
        let bounds = geometry::palace_rect(index);
        self.frame_and_labels(palace, decade, bounds);
    }

    /// 绘制全盘共享主格线，避免相邻宫重复描边。
    pub(super) fn grid(&mut self) {
        grid::main(|rule| {
            self.out
                .rule(rule, [0.0, 0.0], geometry::GRID_WIDTH, super::GRID_INK)
        });
    }

    /// 组合单宫星曜、流年和预先安放的向心标记。
    pub(super) fn contents(
        &mut self,
        index: usize,
        palace: &Palace,
        mark: Option<&inward::Mark>,
        opposite: Option<&inward::Mark>,
    ) {
        let bounds = geometry::palace_rect(index);
        self.stars(index, palace, [bounds[0], bounds[1]]);
        self.period(palace, [bounds[0], bounds[1]]);
        if let Some(mark) = mark {
            mark.draw(self.out, index, opposite);
        }
    }

    /// 按显示开关绘制宫干支、宫名、来因印及必要的内部细分线。
    fn frame_and_labels(&mut self, palace: &Palace, decade: Option<Branch>, bounds: [f32; 4]) {
        let [x, y, width, height] = bounds;
        let Self {
            out,
            display,
            flying,
            ..
        } = self;
        let flying = *flying;
        let fill = if flying.is_some_and(|flying| flying.branch == palace.branch) {
            ColorToken::ChartFlyingSurface
        } else if decade == Some(palace.branch) {
            ColorToken::ChartDecadeSurface
        } else {
            PAPER
        };
        out.rect(x, y, width, height, Some(fill), 0.0);
        if display.laiyin && palace.is_laiyin {
            // 抵消 SVG 左上留白，使印面贴齐宫格内沿。
            out.seals.push([x - 2.0, y - 2.0]);
        }
        let stem = palace.stem.filter(|_| display.stem);
        let branch = display.branch.then_some(palace.branch);
        let [stem_x, stem_y] = grid::STEM_BRANCH_CENTER;
        let stem_y = if stem.is_some() && branch.is_some() {
            stem_y
        } else {
            // 单字留在下半格，与隐藏前的地支位置对应。
            grid::DECADE_RANGE_CENTER[1]
        };
        // 天干地支在简繁两套用字中字形一致，直接复用静态名称，跳过 i18n 缓存查找。
        out.vertical_labels(
            stem.map(zhiji_core::Stem::name)
                .into_iter()
                .chain(branch.map(Branch::name)),
            [x + stem_x, y + stem_y],
            18.0,
            BLACK,
        );
        if let Some(name) = palace.name.filter(|_| display.palace) {
            let localized = crate::i18n::chart_t(name);
            let [center_x, center_y] = grid::NATAL_LABEL_CENTER;
            let labels = out.vertical_labels(
                localized.chars().map(|character| character.to_string()),
                [x + center_x, y + center_y],
                18.0,
                BLACK,
            );
            for (i, label) in labels.iter_mut().enumerate() {
                label.identify(
                    format!("palace-name-{}-{i}", palace.branch.index()),
                    LabelMotion::Palace(palace.branch, "natal", name),
                );
            }
        }
        if let Some(name) = palace.decade_name.filter(|_| display.palace) {
            let [center_x, center_y] = grid::DECADE_LABEL_CENTER;
            out.ink_centered_label(
                crate::i18n::chart_t(name),
                [x + center_x, y + center_y],
                FONT,
                600.0,
                BLACK,
            )
            .identify(
                format!("decade-name-{}", palace.branch.index()),
                LabelMotion::Palace(palace.branch, "decade", name),
            );
        }
        if let Some((start, end)) = palace.decade_range.filter(|_| display.palace)
            && palace.name.is_some()
        {
            let [center_x, center_y] = grid::DECADE_RANGE_CENTER;
            out.ink_centered_label(
                format!("{start}~{end}"),
                [x + center_x, y + center_y],
                12.0,
                600.0,
                BLACK,
            )
            .identify(format!("decade-range-{start}-{end}"), LabelMotion::Travel);
        }
        let sections = grid::Sections {
            left: display.stem
                && display.branch
                && display.palace
                && palace.stem.is_some()
                && palace.name.is_some(),
            upper: display.palace && palace.decade_name.is_some(),
            lower: display.palace && palace.decade_range.is_some() && palace.name.is_some(),
            right: display.palace && palace.name.is_some(),
        };
        grid::internal(sections, |rule| {
            out.rule(rule, [x, y], geometry::DETAIL_WIDTH, DETAIL_INK)
        });
    }

    /// 按参考顺序安放星名、生年四化、飞宫底色及离心箭头。
    fn stars(&mut self, index: usize, palace: &Palace, origin: [f32; 2]) {
        let [x, y] = origin;
        let Self {
            out,
            display,
            palette,
            flying,
        } = self;
        let flying = *flying;
        use geometry::{ArrowKind, OutwardSpacing, outward};
        let outward_total = palace
            .stars
            .iter()
            .filter(|star| star.outward.is_some())
            .count();
        let mut remaining_outward = outward_total;
        for (star_index, star) in palace.stars.iter().enumerate() {
            let local_x = 127.0 - 19.0 * star_index as f32;
            let star_origin = [x + local_x, y + 4.0];
            // Rune 元素沿用参考星名作为稳定键，盘面文本单独按用字标准解析。
            let key = star.id.reference_name();
            let fly_transformation =
                flying.and_then(|selection| selection.transformation_for(star.id));
            let highlight = [star_origin[0] - 1.6, star_origin[1] - 0.4, 19.2, 35.2];
            if let Some(value) = fly_transformation {
                let fill = palette.color(value);
                let fill = rune::Color::from(fill).alpha(f32::from(palette.opacity(value)) / 255.0);
                out.color_rect(star.id, highlight, fill);
            }
            let ink = if fly_transformation.is_some() {
                WHITE
            } else {
                match star.id {
                    StarId::Ziwei => ColorToken::ChartZiwei,
                    StarId::Tianfu | StarId::Tianxiang | StarId::Qisha => {
                        ColorToken::ChartNeutralStar
                    }
                    StarId::Zuofu | StarId::Youbi | StarId::Wenchang | StarId::Wenqu => {
                        ColorToken::ChartLiteraryStar
                    }
                    _ => BLACK,
                }
            };
            // 选中飞化前后使用同一个星名中心，避免色块出现时文字跳动。
            let [left, top, width, height] = highlight;
            let labels = out.vertical_labels(
                star_glyphs(star.id),
                [left + width / 2.0, top + height / 2.0],
                16.0,
                ink,
            );
            for (i, label) in labels.iter_mut().enumerate() {
                label.identify(format!("star-{key}-{i}"), LabelMotion::Star(star.id));
            }
            if let Some(birth) = star
                .birth
                .filter(|birth| Display::includes(&display.birth, *birth))
            {
                out.label(
                    birth.code(),
                    [star_origin[0] + 8.0, y + 37.40625],
                    FONT,
                    BIRTH_WEIGHT,
                    TRANSFORM_INK,
                    true,
                )
                .identify(format!("birth-{key}-{}", birth.code()), LabelMotion::Mark);
            }
            if let Some(outward_transform) = star.outward {
                // 星曜从右往左绘制，侧边箭头的占位从左侧星曜开始计数。
                remaining_outward -= 1;
                if display.self_direction.outward()
                    && Display::includes(&display.self_transform, outward_transform)
                {
                    let spacing = OutwardSpacing {
                        ordinal: remaining_outward,
                        total: outward_total,
                        has_birth: star.birth.is_some(),
                    };
                    let (points, label) = outward(index, star_origin, local_x, spacing);
                    out.arrow(
                        format!("outward-{key}-{}", outward_transform.code()),
                        &points,
                        ArrowKind::Outward,
                        None,
                        [None, None],
                    );
                    out.ink_centered_label(
                        outward_transform.code(),
                        label,
                        14.0,
                        SELF_WEIGHT,
                        TRANSFORM_INK,
                    )
                    .identify(
                        format!("outward-code-{key}-{}", outward_transform.code()),
                        LabelMotion::Mark,
                    );
                }
            }
        }
    }

    /// 绘制流年宫职或年龄，单独标记流命。
    fn period(&mut self, palace: &Palace, [x, y]: [f32; 2]) {
        let Self { out, display, .. } = self;
        let yearly = palace.yearly_name.map(crate::i18n::chart_t).or_else(|| {
            palace.yearly_age.map(|age| match crate::i18n::variant() {
                crate::i18n::ChineseVariant::Simplified => format!("{age} 岁"),
                crate::i18n::ChineseVariant::Traditional => format!("{age} 歲"),
            })
        });
        if let Some(yearly) = yearly.filter(|_| display.yearly && display.palace) {
            // 流命只在选中流年时生成，并复用自化颜色。
            let ink = if palace.yearly_name == Some("流命") {
                TRANSFORM_INK
            } else {
                BLACK
            };
            let label = out.label(yearly, [x + 75.0, y + 86.0], 10.0, 600.0, ink, true);
            if let Some(name) = palace.yearly_name {
                label.identify(
                    format!("yearly-name-{}", palace.branch.index()),
                    LabelMotion::Palace(palace.branch, "yearly", name),
                );
            } else if let Some(age) = palace.yearly_age {
                label.identify(format!("yearly-age-{age}"), LabelMotion::Travel);
            }
        }
    }
}
