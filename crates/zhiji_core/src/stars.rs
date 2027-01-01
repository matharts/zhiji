//! 排盘星曜身份、稳定键与简繁体名称。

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
    /// 全部 18 颗内置星曜，按主星与辅弼昌曲的固定顺序排列。
    pub const ALL: [Self; 18] = [
        Self::Ziwei,
        Self::Tianji,
        Self::Taiyang,
        Self::Wuqu,
        Self::Tiantong,
        Self::Lianzhen,
        Self::Tianfu,
        Self::Taiyin,
        Self::Tanlang,
        Self::Jumen,
        Self::Tianxiang,
        Self::Tianliang,
        Self::Qisha,
        Self::Pojun,
        Self::Zuofu,
        Self::Youbi,
        Self::Wenchang,
        Self::Wenqu,
    ];

    /// 返回与语言和简繁无关的稳定英文小写键，用于持久化与界面元素标识。
    pub const fn key(self) -> &'static str {
        match self {
            Self::Ziwei => "ziwei",
            Self::Tianji => "tianji",
            Self::Taiyang => "taiyang",
            Self::Wuqu => "wuqu",
            Self::Tiantong => "tiantong",
            Self::Lianzhen => "lianzhen",
            Self::Tianfu => "tianfu",
            Self::Taiyin => "taiyin",
            Self::Tanlang => "tanlang",
            Self::Jumen => "jumen",
            Self::Tianxiang => "tianxiang",
            Self::Tianliang => "tianliang",
            Self::Qisha => "qisha",
            Self::Pojun => "pojun",
            Self::Zuofu => "zuofu",
            Self::Youbi => "youbi",
            Self::Wenchang => "wenchang",
            Self::Wenqu => "wenqu",
        }
    }

    /// 按稳定英文小写键解析星曜身份；不接受中文别名或未知键。
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "ziwei" => Some(Self::Ziwei),
            "tianji" => Some(Self::Tianji),
            "taiyang" => Some(Self::Taiyang),
            "wuqu" => Some(Self::Wuqu),
            "tiantong" => Some(Self::Tiantong),
            "lianzhen" => Some(Self::Lianzhen),
            "tianfu" => Some(Self::Tianfu),
            "taiyin" => Some(Self::Taiyin),
            "tanlang" => Some(Self::Tanlang),
            "jumen" => Some(Self::Jumen),
            "tianxiang" => Some(Self::Tianxiang),
            "tianliang" => Some(Self::Tianliang),
            "qisha" => Some(Self::Qisha),
            "pojun" => Some(Self::Pojun),
            "zuofu" => Some(Self::Zuofu),
            "youbi" => Some(Self::Youbi),
            "wenchang" => Some(Self::Wenchang),
            "wenqu" => Some(Self::Wenqu),
            _ => None,
        }
    }

    /// 返回规范简体中文星名。
    pub const fn simplified_name(self) -> &'static str {
        match self {
            Self::Ziwei => "紫微",
            Self::Tianji => "天机",
            Self::Taiyang => "太阳",
            Self::Wuqu => "武曲",
            Self::Tiantong => "天同",
            Self::Lianzhen => "廉贞",
            Self::Tianfu => "天府",
            Self::Taiyin => "太阴",
            Self::Tanlang => "贪狼",
            Self::Jumen => "巨门",
            Self::Tianxiang => "天相",
            Self::Tianliang => "天梁",
            Self::Qisha => "七杀",
            Self::Pojun => "破军",
            Self::Zuofu => "左辅",
            Self::Youbi => "右弼",
            Self::Wenchang => "文昌",
            Self::Wenqu => "文曲",
        }
    }

    /// 返回规范繁体中文星名。
    pub const fn traditional_name(self) -> &'static str {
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
            Self::Zuofu => "左輔",
            Self::Youbi => "右弼",
            Self::Wenchang => "文昌",
            Self::Wenqu => "文曲",
        }
    }
}
