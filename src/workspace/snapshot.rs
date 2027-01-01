//! 拥有独立数据的工作区快照及经过校验的恢复结果。
//!
//! 命名约定：`DraftSnapshot` 表示用于 `.ziwei` 持久化与脏状态比较的不可变快照边界，
//! 其携带的 `CaseMeta` 表达领域层“命例”元信息。

use std::sync::Arc;
use zhiji_core::Input;

use super::comments::{self, Comment, Entry};
use crate::annotation::{Mark, Marking, ValidatedMarks, ValidationError};
use crate::chart::ChartAppearance;
use crate::color::Palette;
use crate::preferences::settings::ChineseVariant;
use crate::session::{CaseMeta, ChartSnapshot, ChartView, Display, Flying, Session};

/// 草稿保存任务与修改基线共享的只读工作区快照。
#[derive(Clone)]
pub(crate) struct DraftSnapshot {
    content: Arc<WorkspaceContent<Vec<Mark>>>,
    // 单独持有标识，让标注层可以区分基线而无需保留已经过时的草稿内容。
    identity: Arc<()>,
}

/// 快照可持有普通标注，恢复入口则要求已校验的 `ValidatedMarks`。
#[derive(Clone)]
pub(crate) struct WorkspaceContent<Marks> {
    pub(crate) meta: CaseMeta,
    pub(crate) input: Input,
    pub(crate) display: Display,
    pub(crate) palette: Palette,
    pub(crate) flying: Option<Flying>,
    pub(crate) marks: Marks,
    pub(crate) visible: bool,
    pub(crate) comments: Vec<Comment>,
}

/// 已通过导入校验的文档内容，由工作区在确认后重建会话。
pub(crate) struct ValidatedWorkspaceContent(WorkspaceContent<ValidatedMarks>);

impl ValidatedWorkspaceContent {
    /// 仅接受已校验标注、有效年干支配对及已知飞宫星曜。
    pub(crate) fn try_from_content(
        content: WorkspaceContent<ValidatedMarks>,
    ) -> Result<Self, RestoreError> {
        content.meta.validate().map_err(RestoreError::Meta)?;
        if !crate::session::valid_birth_branch(&content.input) {
            return Err(RestoreError::InvalidBirthPair);
        }
        if content
            .flying
            .is_some_and(|flying| !flying.has_known_stars())
        {
            return Err(RestoreError::InvalidFlying);
        }
        comments::validate(&content.comments).map_err(RestoreError::Comments)?;
        content
            .marks
            .check_additional_layers(comments::mark_layers(&content.comments))
            .map_err(RestoreError::Annotations)?;
        Ok(Self(content))
    }

    /// 将已校验的数据交给工作区，排盘和编辑状态由工作区构建。
    pub(super) fn into_content(self) -> WorkspaceContent<ValidatedMarks> {
        self.0
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RestoreError {
    Meta(&'static str),
    InvalidBirthPair,
    InvalidFlying,
    Comments(&'static str),
    Annotations(ValidationError),
}

impl DraftSnapshot {
    /// 冻结会话、元信息、全部标注及批注，不包含窗口偏好。
    pub(super) fn capture(session: &Session, marking: &Marking, comments: &[Entry]) -> Self {
        Self {
            content: Arc::new(WorkspaceContent {
                meta: session.meta().clone(),
                input: session.input().clone(),
                display: session.display().clone(),
                palette: session.palette().clone(),
                flying: session.view().flying,
                marks: marking.marks().to_vec(),
                visible: marking.visible(),
                comments: comments.iter().map(Entry::snapshot).collect(),
            }),
            identity: Arc::new(()),
        }
    }

    /// 用磁盘保存时补齐的元信息派生新的干净基线快照，保持其余内容引用不变。
    pub(crate) fn with_meta(&self, meta: CaseMeta) -> Self {
        let mut content = (*self.content).clone();
        content.meta = meta;
        Self {
            content: Arc::new(content),
            identity: self.identity.clone(),
        }
    }

    /// 按文档内容比较保存基线，不因界面临时状态变化而变脏。
    pub(super) fn matches(&self, session: &Session, marking: &Marking, comments: &[Entry]) -> bool {
        self.content.meta == *session.meta()
            && self.content.input == *session.input()
            && self.content.display == *session.display()
            && self.content.palette == *session.palette()
            && self.content.flying == session.view().flying
            && self.content.visible == marking.visible()
            && marking.matches_saved_marks(&self.identity, 0, &self.content.marks)
            && self.content.comments.len() == comments.len()
            && comments
                .iter()
                .zip(&self.content.comments)
                .enumerate()
                .all(|(index, (entry, saved))| entry.matches(saved, &self.identity, index + 1))
    }

    /// 后台编码需要拥有文件模型；快照仍作为基线时只在后台复制内容。
    pub(crate) fn into_content(self) -> WorkspaceContent<Vec<Mark>> {
        Arc::unwrap_or_clone(self.content)
    }

    #[cfg(test)]
    /// 为测试提供与生产捕获相同的数据边界。
    pub(crate) fn for_test(session: &Session, marking: &Marking) -> Self {
        Self::capture(session, marking, &[])
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ImageSnapshot {
    chart: ChartSnapshot,
    annotations: Vec<Mark>,
    appearance: ChartAppearance,
    chinese_variant: ChineseVariant,
}

#[cfg(test)]
impl From<ChartSnapshot> for ImageSnapshot {
    /// 为测试将命盘包装为无标注的日间图片快照。
    fn from(chart: ChartSnapshot) -> Self {
        Self {
            chart,
            annotations: Vec::new(),
            appearance: ChartAppearance::default(),
            chinese_variant: ChineseVariant::default(),
        }
    }
}

impl ImageSnapshot {
    /// 冻结命盘、可见标注和图片使用的外观偏好。
    pub(super) fn new(
        chart: ChartSnapshot,
        annotations: Vec<Mark>,
        appearance: ChartAppearance,
        chinese_variant: ChineseVariant,
    ) -> Self {
        Self {
            chart,
            annotations,
            appearance,
            chinese_variant,
        }
    }

    /// 返回发起任务时冻结的盘面外观。
    pub(crate) fn appearance(&self) -> ChartAppearance {
        self.appearance
    }

    /// 返回发起任务时冻结的界面语言，保持窗口和图片的字体区域字形一致。
    pub(crate) fn chinese_variant(&self) -> ChineseVariant {
        self.chinese_variant
    }

    #[cfg(test)]
    /// 为图片测试替换快照中的标注集合。
    pub(crate) fn with_annotations(mut self, annotations: Vec<Mark>) -> Self {
        self.annotations = annotations;
        self
    }

    /// 借用图片中应绘制的标注。
    pub(crate) fn annotations(&self) -> &[Mark] {
        &self.annotations
    }

    /// 从冻结命盘借用只读绘制输入。
    pub(crate) fn view(&self) -> ChartView<'_> {
        self.chart.view()
    }
}
