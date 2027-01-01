//! 十干四化规则集抽象；默认规则保持现有飞星四化口径。

use crate::{StarId, Stem, Transformation};

use StarId::*;

/// 默认十干四化表：每行按禄、权、科、忌排列，行号对应天干下标。
const DEFAULT_TRANSFORMED_STARS: [[StarId; 4]; 10] = [
    [Lianzhen, Pojun, Wuqu, Taiyang],
    [Tianji, Tianliang, Ziwei, Taiyin],
    [Tiantong, Tianji, Wenchang, Lianzhen],
    [Taiyin, Tiantong, Tianji, Jumen],
    [Tanlang, Taiyin, Youbi, Tianji],
    [Wuqu, Tanlang, Tianliang, Wenqu],
    [Taiyang, Wuqu, Taiyin, Tiantong],
    [Jumen, Taiyang, Wenqu, Wenchang],
    [Tianliang, Ziwei, Zuofu, Wuqu],
    [Pojun, Jumen, Taiyin, Tanlang],
];

/// 四化计算规则集，按十天干映射到禄、权、科、忌四颗星曜。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleSet {
    transformations: [[StarId; 4]; 10],
}

impl RuleSet {
    /// 内置默认四化规则集，与现有回归基准一致。
    pub const DEFAULT: Self = Self {
        transformations: DEFAULT_TRANSFORMED_STARS,
    };

    /// 使用指定的十干四化表构造规则集；每行依次对应禄、权、科、忌。
    pub const fn from_transformations(transformations: [[StarId; 4]; 10]) -> Self {
        Self { transformations }
    }

    /// 按禄、权、科、忌顺序返回指定天干对应的四颗星曜身份。
    pub const fn transformed_stars(self, stem: Stem) -> [StarId; 4] {
        self.transformations[stem.index() as usize]
    }

    /// 查找指定天干赋予该星的四化；该星未参与本干四化时返回空。
    pub fn transformation_for(self, stem: Stem, star: StarId) -> Option<Transformation> {
        self.transformed_stars(stem)
            .iter()
            .position(|id| *id == star)
            .map(|index| Transformation::ALL[index])
    }

    /// 判断星曜是否至少在本规则集的一组天干四化中出现。
    pub fn participates_in_transformations(self, star: StarId) -> bool {
        self.transformations
            .iter()
            .any(|stars| stars.contains(&star))
    }
}

impl Default for RuleSet {
    /// 默认返回内置飞星四化规则集。
    fn default() -> Self {
        Self::DEFAULT
    }
}
