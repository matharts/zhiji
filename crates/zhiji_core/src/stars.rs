//! 排盘星曜身份与参考模拟器的星名。

/// 排盘与四化匹配使用的星曜身份。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StarId {
    Ziwei,
    Tianji,
    Taiyang,
    Wuqu,
    Tiantong,
    Lianzhen,
    Tianfu,
    Taiyin,
    Tanlang,
    Jumen,
    Tianxiang,
    Tianliang,
    Qisha,
    Pojun,
    Zuofu,
    Youbi,
    Wenchang,
    Wenqu,
}

impl StarId {
    /// 使用固定参考样例中的拼写，包括其中简繁混用的星名。
    pub const fn reference_name(self) -> &'static str {
        match self {
            Self::Ziwei => "紫微",
            Self::Tianji => "天機",
            Self::Taiyang => "太陽",
            Self::Wuqu => "武曲",
            Self::Tiantong => "天同",
            Self::Lianzhen => "廉貞",
            Self::Tianfu => "天府",
            Self::Taiyin => "太陰",
            Self::Tanlang => "貪狼",
            Self::Jumen => "巨門",
            Self::Tianxiang => "天相",
            Self::Tianliang => "天梁",
            Self::Qisha => "七殺",
            Self::Pojun => "破軍",
            Self::Zuofu => "左辅",
            Self::Youbi => "右弼",
            Self::Wenchang => "文昌",
            Self::Wenqu => "文曲",
        }
    }

    /// 是否至少在一组天干四化中出现。
    pub fn participates_in_transformations(self) -> bool {
        TRANSFORMED_STARS.iter().any(|stars| stars.contains(&self))
    }
}

use StarId::*;

/// 每行按禄、权、科、忌排列，行号对应天干。
pub(super) const TRANSFORMED_STARS: [[StarId; 4]; 10] = [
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
