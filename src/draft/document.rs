//! 版本化草稿数据、格式校验及工作区内容转换。

use serde::{Deserialize, Serialize};
use zhiji_core::{Branch, Gender, Input, Month, StarId, Stem};

#[cfg(test)]
use crate::annotation::Marking;
use crate::annotation::{MarkValidation, ValidatedMarks};
#[cfg(test)]
use crate::session::Session;
use crate::session::{CaseMeta, Flying};
use crate::workspace::comments;
use crate::workspace::{DraftSnapshot, RestoreError, ValidatedWorkspaceContent, WorkspaceContent};

use super::error::DraftError;
use super::format::{DraftComment, DraftDisplay, DraftMark, DraftMeta, DraftPalette};

pub(super) const V4_VERSION: u32 = 4;
pub(super) const VERSION: u32 = 5;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    pub(super) version: u32,
    #[serde(default, skip_serializing_if = "DraftMeta::is_empty")]
    pub(super) meta: DraftMeta,
    pub(super) input: DraftInput,
    pub(super) display: DraftDisplay,
    pub(super) palette: DraftPalette,
    pub(super) flying: Option<DraftFlying>,
    pub(super) marks: Vec<DraftMark>,
    pub(super) visible: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) comments: Vec<DraftComment>,
}

/// 严格匹配历史 v4 形状，确保旧文件读入时仍拒绝未知字段。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftV4 {
    pub(super) version: u32,
    pub(super) input: DraftInput,
    pub(super) display: DraftDisplay,
    pub(super) palette: DraftPalette,
    pub(super) flying: Option<DraftFlying>,
    pub(super) marks: Vec<DraftMark>,
    pub(super) visible: bool,
    #[serde(default)]
    pub(super) comments: Vec<DraftComment>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftFlying {
    pub(super) branch: u8,
    pub(super) stars: [String; 4],
}

/// v4 固定保存这 15 颗星的原拼写。界面用字在绘制时处理。
const V4_FLYING_NAMES: [(StarId, &str); 15] = [
    (StarId::Ziwei, "紫微"),
    (StarId::Tianji, "天機"),
    (StarId::Taiyang, "太陽"),
    (StarId::Wuqu, "武曲"),
    (StarId::Tiantong, "天同"),
    (StarId::Lianzhen, "廉貞"),
    (StarId::Taiyin, "太陰"),
    (StarId::Tanlang, "貪狼"),
    (StarId::Jumen, "巨門"),
    (StarId::Tianliang, "天梁"),
    (StarId::Pojun, "破軍"),
    (StarId::Zuofu, "左辅"),
    (StarId::Youbi, "右弼"),
    (StarId::Wenchang, "文昌"),
    (StarId::Wenqu, "文曲"),
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftInput {
    pub(super) female: bool,
    pub(super) stem: Option<u8>,
    pub(super) branch: Option<u8>,
    pub(super) ziwei: Option<u8>,
    pub(super) month: Option<u8>,
    pub(super) hour: Option<u8>,
    pub(super) main: Option<u8>,
    pub(super) decade: Option<u8>,
    pub(super) yearly: Option<u8>,
    pub(super) show_location_stars: bool,
}

impl DraftFlying {
    /// 校验飞宫地支和 v4 的四化星名，保留文件中的四化顺序。
    fn decode(&self) -> Result<Flying, DraftError> {
        let branch = Branch::from_index(self.branch).ok_or(DraftError::InvalidFlyingBranch)?;
        let [Some(lu), Some(quan), Some(ke), Some(ji)] = self.stars.each_ref().map(|name| {
            V4_FLYING_NAMES
                .iter()
                .find_map(|(star, stored)| (*stored == name).then_some(*star))
        }) else {
            return Err(DraftError::InvalidFlyingStars);
        };
        Ok(Flying {
            branch,
            stars: [lu, quan, ke, ji],
        })
    }
}

impl From<Flying> for DraftFlying {
    fn from(flying: Flying) -> Self {
        Self {
            branch: flying.branch.index(),
            stars: flying.stars.map(|id| {
                // 保存前校验会按 v4 星名表拒绝本格式未定义的星曜。
                V4_FLYING_NAMES
                    .iter()
                    .find_map(|(star, name)| (*star == id).then_some(*name))
                    .unwrap_or_else(|| id.reference_name())
                    .to_owned()
            }),
        }
    }
}

impl From<&Input> for DraftInput {
    /// 将类型化排盘输入转换为草稿稳定数值字段。
    fn from(input: &Input) -> Self {
        Self {
            female: input.gender == Gender::Female,
            stem: input.stem.map(Stem::index),
            branch: input.branch.map(Branch::index),
            ziwei: input.ziwei.map(Branch::index),
            month: input.month.map(Month::value),
            hour: input.hour.map(Branch::index),
            main: input.main.map(Branch::index),
            decade: input.decade.map(Branch::index),
            yearly: input.yearly.map(Branch::index),
            show_location_stars: input.show_location_stars,
        }
    }
}

/// 保留未选字段，对已选但无法解码的数值返回格式错误。
fn optional<T>(
    index: Option<u8>,
    decode: impl Fn(u8) -> Option<T>,
) -> Result<Option<T>, DraftError> {
    index
        .map(|index| decode(index).ok_or(DraftError::InvalidInput))
        .transpose()
}

impl TryFrom<DraftInput> for Input {
    type Error = DraftError;
    /// 将草稿各数值还原为有范围保证的领域类型。
    fn try_from(value: DraftInput) -> Result<Self, Self::Error> {
        Ok(Self {
            gender: if value.female {
                Gender::Female
            } else {
                Gender::Male
            },
            stem: optional(value.stem, Stem::from_index)?,
            branch: optional(value.branch, Branch::from_index)?,
            ziwei: optional(value.ziwei, Branch::from_index)?,
            month: optional(value.month, Month::new)?,
            hour: optional(value.hour, Branch::from_index)?,
            main: optional(value.main, Branch::from_index)?,
            decade: optional(value.decade, Branch::from_index)?,
            yearly: optional(value.yearly, Branch::from_index)?,
            show_location_stars: value.show_location_stars,
        })
    }
}

impl Draft {
    /// 消费已冻结工作区内容并附加当前命例格式版本。
    #[cfg(test)]
    pub(super) fn from_snapshot(snapshot: DraftSnapshot) -> Self {
        let WorkspaceContent {
            meta,
            input,
            display,
            palette,
            flying,
            marks,
            visible,
            comments,
        } = snapshot.into_content();
        Self {
            version: VERSION,
            meta: meta.into(),
            input: (&input).into(),
            display: display.into(),
            palette: palette.into(),
            flying: flying.map(Into::into),
            marks: marks.into_iter().map(Into::into).collect(),
            visible,
            comments: comments.into_iter().map(Into::into).collect(),
        }
    }

    /// 构造带编号与时间戳的 v5 磁盘文档，并返回应同步到基线与会话的元信息。
    /// `fork_identity` 为真时（另存为新路径）总是分配新的编号与创建时间。
    pub(super) fn from_snapshot_stamped(
        snapshot: DraftSnapshot,
        now_unix: u64,
        fork_identity: bool,
    ) -> (Self, CaseMeta) {
        let mut content = snapshot.into_content();
        if fork_identity {
            content.meta.stamp_for_fork(now_unix);
        } else {
            content.meta.stamp_for_save(now_unix);
        }
        let stamped_meta = content.meta.clone();
        let draft = Self {
            version: VERSION,
            meta: content.meta.into(),
            input: (&content.input).into(),
            display: content.display.into(),
            palette: content.palette.into(),
            flying: content.flying.map(Into::into),
            marks: content.marks.into_iter().map(Into::into).collect(),
            visible: content.visible,
            comments: content.comments.into_iter().map(Into::into).collect(),
        };
        (draft, stamped_meta)
    }

    #[cfg(test)]
    /// 从测试会话和标注捕获当前格式命例。
    pub(super) fn capture(session: &Session, marking: &Marking) -> Self {
        Self::from_snapshot(DraftSnapshot::for_test(session, marking))
    }

    /// 按原始字节中的版本号分别用 v4 或 v5 严格解析，返回校验后内容与原始版本号。
    pub(super) fn decode_bytes(
        bytes: &[u8],
    ) -> Result<(ValidatedWorkspaceContent, u32), DraftError> {
        let value: serde_json::Value = serde_json::from_slice(bytes).map_err(DraftError::Decode)?;
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .and_then(|v| u32::try_from(v).ok());
        match version {
            Some(V4_VERSION) => {
                let v4: DraftV4 = serde_json::from_value(value).map_err(DraftError::Decode)?;
                if v4.version != V4_VERSION {
                    return Err(DraftError::UnsupportedVersion(v4.version));
                }
                let draft = Self {
                    version: VERSION,
                    meta: DraftMeta::default(),
                    input: v4.input,
                    display: v4.display,
                    palette: v4.palette,
                    flying: v4.flying,
                    marks: v4.marks,
                    visible: v4.visible,
                    comments: v4.comments,
                };
                Ok((draft.decode_content()?, V4_VERSION))
            }
            Some(VERSION) => {
                let v5: Self = serde_json::from_value(value).map_err(DraftError::Decode)?;
                Ok((v5.decode_content()?, VERSION))
            }
            Some(other) => Err(DraftError::UnsupportedVersion(other)),
            None => Err(DraftError::Decode(
                serde_json::from_slice::<Self>(bytes).expect_err("missing or invalid version"),
            )),
        }
    }

    /// 保存前校验版本、元信息、标注、批注、年干支及飞宫，避免写出无法恢复的文件。
    pub(super) fn validate_for_save(&self) -> Result<(), DraftError> {
        self.check_version()?;
        let meta: CaseMeta = self.meta.clone().into();
        meta.validate().map_err(DraftError::Meta)?;
        comments::validate_fields(self.comments.iter().map(|comment| {
            (
                comment.position,
                comment.title.as_str(),
                comment.body.as_str(),
            )
        }))
        .map_err(DraftError::Comments)?;
        MarkValidation::default()
            .check_layers(
                std::iter::once(self.marks.as_slice())
                    .chain(self.comments.iter().map(|comment| comment.marks.as_slice())),
            )
            .map_err(DraftError::Annotations)?;
        let input: Input = self.input.try_into()?;
        if !crate::session::valid_birth_branch(&input) {
            return Err(DraftError::BirthPair);
        }
        Self::decode_flying(self.flying.as_ref())?;
        Ok(())
    }

    /// 解码并校验完整的文档内容，供工作区在用户确认后应用。
    pub(super) fn decode_content(self) -> Result<ValidatedWorkspaceContent, DraftError> {
        self.check_version()?;
        let marks =
            ValidatedMarks::try_from(self.marks.into_iter().map(Into::into).collect::<Vec<_>>())
                .map_err(DraftError::Annotations)?;
        let input = self.input.try_into()?;
        let flying = Self::decode_flying(self.flying.as_ref())?;
        ValidatedWorkspaceContent::try_from_content(WorkspaceContent {
            meta: self.meta.into(),
            input,
            display: self.display.into(),
            palette: self.palette.into(),
            flying,
            marks,
            visible: self.visible,
            comments: self.comments.into_iter().map(Into::into).collect(),
        })
        .map_err(|error| match error {
            RestoreError::Meta(message) => DraftError::Meta(message),
            RestoreError::InvalidBirthPair => DraftError::BirthPair,
            RestoreError::InvalidFlying => DraftError::InvalidFlyingStars,
            RestoreError::Comments(message) => DraftError::Comments(message),
            RestoreError::Annotations(error) => DraftError::Annotations(error),
        })
    }

    /// 写入只接受当前文件格式 v5。
    fn check_version(&self) -> Result<(), DraftError> {
        if self.version == VERSION {
            Ok(())
        } else {
            Err(DraftError::UnsupportedVersion(self.version))
        }
    }

    /// 保留未选飞宫，对已保存值按同一规则进行校验。
    fn decode_flying(flying: Option<&DraftFlying>) -> Result<Option<Flying>, DraftError> {
        flying.map(DraftFlying::decode).transpose()
    }
}
