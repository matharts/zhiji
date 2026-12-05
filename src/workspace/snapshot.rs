//! 拥有独立数据的工作区快照及经过校验的恢复结果。

use std::sync::Arc;
use zhiji_core::Input;

use super::comments::{self, Comment, Entry};
use crate::annotation::{Mark, Marking, ValidatedMarks, ValidationError};
use crate::chart::InwardLabelPosition;
use crate::color::Palette;
use crate::preferences::seal::SealAppearance;
use crate::preferences::settings::ChineseVariant;
use crate::session::{ChartSnapshot, ChartView, Display, Flying, Session};

/// 草稿保存任务与修改基线共享的只读工作区快照。
#[derive(Clone)]
pub(crate) struct DraftSnapshot {
    content: Arc<WorkspaceContent<Vec<Mark>>>,
}

/// 快照可持有普通标注，恢复入口则要求已校验的 `ValidatedMarks`。
#[derive(Clone)]
pub(crate) struct WorkspaceContent<Marks> {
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
    InvalidBirthPair,
    InvalidFlying,
    Comments(&'static str),
    Annotations(ValidationError),
}

impl DraftSnapshot {
    /// 冻结会话、全部标注及批注，不包含窗口偏好。
    pub(super) fn capture(session: &Session, marking: &Marking, comments: &[Entry]) -> Self {
        Self {
            content: Arc::new(WorkspaceContent {
                input: session.input().clone(),
                display: session.display().clone(),
                palette: session.palette().clone(),
                flying: session.view().flying,
                marks: marking.marks().to_vec(),
                visible: marking.visible(),
                comments: comments.iter().map(Entry::snapshot).collect(),
            }),
        }
    }

    /// 按文档内容比较保存基线，不因界面临时状态变化而变脏。
    pub(super) fn matches(&self, session: &Session, marking: &Marking, comments: &[Entry]) -> bool {
        self.content.input == *session.input()
            && self.content.display == *session.display()
            && self.content.palette == *session.palette()
            && self.content.flying == session.view().flying
            && self.content.visible == marking.visible()
            && self.content.marks == marking.marks()
            && self.content.comments.len() == comments.len()
            && comments
                .iter()
                .zip(&self.content.comments)
                .all(|(entry, saved)| entry.matches(saved))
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
    night: bool,
    chinese_variant: ChineseVariant,
    chart_chinese_variant: ChineseVariant,
    inward_label_position: InwardLabelPosition,
    seal_appearance: SealAppearance,
}

#[cfg(test)]
impl From<ChartSnapshot> for ImageSnapshot {
    /// 为测试将命盘包装为无标注的日间图片快照。
    fn from(chart: ChartSnapshot) -> Self {
        Self {
            chart,
            annotations: Vec::new(),
            night: false,
            chinese_variant: ChineseVariant::default(),
            chart_chinese_variant: ChineseVariant::default(),
            inward_label_position: InwardLabelPosition::default(),
            seal_appearance: SealAppearance::default(),
        }
    }
}

impl ImageSnapshot {
    /// 冻结命盘、可见标注和图片使用的外观偏好。
    pub(super) fn new(
        chart: ChartSnapshot,
        annotations: Vec<Mark>,
        night: bool,
        chinese_variant: ChineseVariant,
        chart_chinese_variant: ChineseVariant,
        inward_label_position: InwardLabelPosition,
        seal_appearance: SealAppearance,
    ) -> Self {
        Self {
            chart,
            annotations,
            night,
            chinese_variant,
            chart_chinese_variant,
            inward_label_position,
            seal_appearance,
        }
    }

    /// 返回发起任务时冻结的实际主题。
    pub(crate) fn night_mode(&self) -> bool {
        self.night
    }

    /// 返回发起任务时冻结的界面语言，保持窗口和图片的字体区域字形一致。
    pub(crate) fn chinese_variant(&self) -> ChineseVariant {
        self.chinese_variant
    }

    /// 返回发起任务时冻结的命盘用字标准。
    pub(crate) fn chart_chinese_variant(&self) -> ChineseVariant {
        self.chart_chinese_variant
    }

    /// 返回图片任务开始时选定的向心标记位置。
    pub(crate) fn inward_label_position(&self) -> InwardLabelPosition {
        self.inward_label_position
    }

    /// 返回图片任务开始时生效的来因印章配色。
    pub(crate) fn seal_appearance(&self) -> SealAppearance {
        self.seal_appearance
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
