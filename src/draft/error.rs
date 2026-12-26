//! 草稿错误保留类别，界面提示和脱敏诊断分别从同一错误生成。

use std::io::ErrorKind;

use super::WorkKind;
use crate::annotation::ValidationError;
use crate::diagnostics::{AnnotationFailure, DraftFailure, SerializationFailure};

#[derive(Debug)]
pub(super) enum DraftError {
    UnsupportedVersion(u32),
    TooLarge,
    InvalidInput,
    BirthPair,
    InvalidFlyingBranch,
    InvalidFlyingStars,
    Meta(&'static str),
    Comments(&'static str),
    Annotations(ValidationError),
    Path(ErrorKind),
    UnavailableLink,
    UnverifiedSaveTarget,
    Read(ErrorKind),
    Write(ErrorKind),
    Decode(serde_json::Error),
    Encode(serde_json::Error),
    Start(ErrorKind),
    Panicked,
    Disconnected,
    Dialog(rune::FileDialogError),
}

impl DraftError {
    pub(super) fn can_choose_another_location(&self) -> bool {
        matches!(
            self,
            Self::Path(_)
                | Self::UnavailableLink
                | Self::UnverifiedSaveTarget
                | Self::Read(_)
                | Self::Write(_)
        )
    }

    /// 在操作反馈处说明失败原因，保留读写场景各自的处理提示。
    pub(super) fn message(&self, operation: WorkKind) -> String {
        let detail = match self {
            Self::UnsupportedVersion(_) => "不支持此命例版本",
            Self::TooLarge if operation == WorkKind::Save => {
                return format!(
                    "命例超过 {} MiB。请删减文字或笔画后重试，隐藏批注也计入。",
                    super::file::MAX_MIB,
                );
            }
            Self::TooLarge => "命例过大",
            Self::InvalidInput => "命例中的排盘参数无效",
            Self::BirthPair if operation == WorkKind::Save => "请选择匹配的天干和地支后重试",
            Self::BirthPair => "命例中的排盘参数无效",
            Self::InvalidFlyingBranch => "命例中的飞宫无效",
            Self::InvalidFlyingStars => "命例中的飞宫星曜无效",
            Self::Meta(message) => message,
            Self::Comments(message) => message,
            Self::Annotations(error) => annotation_message(error, operation),
            Self::Path(_) => "无法解析命例路径，请重新选择文件。",
            Self::UnavailableLink => "命例链接的目标不可用，请使用另存为保存。",
            Self::UnverifiedSaveTarget => "无法核对目标文件内容，请使用另存为保存。",
            Self::Read(ErrorKind::NotFound) => "找不到命例，请检查文件位置后重试。",
            Self::Read(ErrorKind::PermissionDenied) => "没有读取权限，请检查命例的访问权限。",
            Self::Read(_) => "无法读取命例，请检查文件是否可访问。",
            Self::Write(ErrorKind::PermissionDenied) => "没有写入权限，请选择可写的位置。",
            Self::Write(ErrorKind::StorageFull) => "存储空间不足，请释放空间或另存到其他位置。",
            Self::Write(_) => "无法写入命例，请检查目标位置或使用另存为。",
            Self::Decode(error) => {
                return format!(
                    "命例处理失败。无效的命例（第 {} 行，第 {} 列）",
                    error.line(),
                    error.column()
                );
            }
            Self::Encode(_) => "无法生成命例",
            Self::Start(_) => return "无法启动命例处理，请重试。".into(),
            Self::Panicked => "命例处理任务异常",
            Self::Disconnected => "命例处理任务已中断",
            Self::Dialog(error) => {
                let action = match operation {
                    WorkKind::Open => "打开命例失败",
                    WorkKind::Save => "保存命例失败",
                };
                return format!("{action}：{error}");
            }
        };
        format!("命例处理失败。{detail}")
    }

    /// 只交付失败阶段和可枚举类别，避免路径、文件内容或异常载荷进入默认日志。
    pub(super) fn diagnostic(&self) -> DraftFailure {
        match self {
            Self::UnsupportedVersion(version) => DraftFailure::UnsupportedVersion(*version),
            Self::Path(kind) => DraftFailure::Path(*kind),
            Self::Read(kind) => DraftFailure::Read(*kind),
            Self::Write(kind) => DraftFailure::Write(*kind),
            Self::Decode(error) => DraftFailure::Decode(serialization_failure(error)),
            Self::Encode(error) => DraftFailure::Encode(serialization_failure(error)),
            Self::Start(kind) => DraftFailure::Start(*kind),
            Self::Meta(_) => DraftFailure::InvalidMeta,
            Self::Comments(_) => DraftFailure::InvalidComments,
            Self::Annotations(error) => {
                DraftFailure::InvalidAnnotations(annotation_failure(*error))
            }
            Self::TooLarge => DraftFailure::TooLarge,
            Self::InvalidInput => DraftFailure::InvalidInput,
            Self::BirthPair => DraftFailure::BirthPair,
            Self::InvalidFlyingBranch => DraftFailure::InvalidFlyingBranch,
            Self::InvalidFlyingStars => DraftFailure::InvalidFlyingStars,
            Self::UnavailableLink => DraftFailure::UnavailableLink,
            Self::UnverifiedSaveTarget => DraftFailure::UnverifiedSaveTarget,
            Self::Panicked => DraftFailure::WorkerPanicked,
            Self::Disconnected => DraftFailure::WorkerDisconnected,
            Self::Dialog(_) => DraftFailure::FileDialog,
        }
    }
}

/// serde_json 的分类枚举不含原始输入，可安全进入默认日志。
fn serialization_failure(error: &serde_json::Error) -> SerializationFailure {
    match error.classify() {
        serde_json::error::Category::Io => SerializationFailure::Io,
        serde_json::error::Category::Syntax => SerializationFailure::Syntax,
        serde_json::error::Category::Data => SerializationFailure::Data,
        serde_json::error::Category::Eof => SerializationFailure::Eof,
    }
}

/// 标注校验错误只保留固定类别，不携带文字或几何内容。
fn annotation_failure(error: ValidationError) -> AnnotationFailure {
    match error {
        ValidationError::TooManyMarks => AnnotationFailure::TooManyMarks,
        ValidationError::TooManyPoints => AnnotationFailure::TooManyPoints,
        ValidationError::TextTooLong => AnnotationFailure::TextTooLong,
        ValidationError::InvalidStroke => AnnotationFailure::InvalidStroke,
        ValidationError::InvalidMark => AnnotationFailure::InvalidMark,
    }
}

/// 保存侧提供修正建议，读取侧指出无法恢复的数据类别。
fn annotation_message(error: &ValidationError, operation: WorkKind) -> &'static str {
    use ValidationError::*;
    match (operation, error) {
        (WorkKind::Save, TooManyMarks) => "标注数量过多，请减少标注后重试",
        (WorkKind::Save, TooManyPoints) => "标注笔画点数过多，请减少标注后重试",
        (WorkKind::Save, TextTooLong) => "单条文字标注过长，请缩短后重试",
        (WorkKind::Save, InvalidStroke | InvalidMark) => "标注数据无效，请调整标注后重试",
        (WorkKind::Open, TooManyMarks) => "命例标注过多",
        (WorkKind::Open, InvalidStroke) => "命例中的标注粗细无效",
        (WorkKind::Open, TooManyPoints | TextTooLong | InvalidMark) => "命例中的标注数据无效",
    }
}
