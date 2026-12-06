//! 草稿批注及本次查看、编辑的状态。

use crate::annotation::{Mark, MarkValidation, Marking};
use crate::chart::SIZE;
use rune::{TextEdit, Waker};
use std::sync::Arc;

const MAX_COMMENTS: usize = 256;
const MAX_TITLE: usize = 80;
const MAX_BODY: usize = 4000;

/// 批注绑定基准命盘的局部坐标，窗口缩放不改变保存的位置。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Comment {
    pub(crate) position: [f32; 2],
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) marks: Vec<Mark>,
    pub(crate) visible: bool,
}

/// 校验批注位置及文字字段，编辑和读盘共用。
fn valid_note(position: [f32; 2], title: &str, body: &str) -> bool {
    position.iter().all(|axis| (0.0..=SIZE).contains(axis))
        && !title.trim().is_empty()
        && !title.contains(['\n', '\r'])
        && title.chars().count() <= MAX_TITLE
        && body.chars().count() <= MAX_BODY
}

/// 在接收外部草稿或写盘前验证全部批注。
pub(crate) fn validate(comments: &[Comment]) -> Result<(), &'static str> {
    validate_fields(comments.iter().map(|comment| {
        (
            comment.position,
            comment.title.as_str(),
            comment.body.as_str(),
        )
    }))
}

/// 只验证批注元数据；标注层由统一额度校验单独扫描。
pub(crate) fn validate_fields<'a>(
    fields: impl ExactSizeIterator<Item = ([f32; 2], &'a str, &'a str)>,
) -> Result<(), &'static str> {
    if fields.len() > MAX_COMMENTS {
        return Err("草稿批注过多");
    }
    if !fields
        .into_iter()
        .all(|(position, title, body)| valid_note(position, title, body))
    {
        return Err("草稿中的批注数据无效");
    }
    Ok(())
}

/// 按草稿顺序借用每条批注的标注层，供整份文档累计资源用量。
pub(crate) fn mark_layers(comments: &[Comment]) -> impl Iterator<Item = &[Mark]> {
    comments.iter().map(|comment| comment.marks.as_slice())
}

pub(super) struct Editor {
    position: [f32; 2],
    pub(super) title: TextEdit,
    pub(super) body: TextEdit,
    pub(super) return_focus: String,
}

impl Editor {
    /// 校验输入是否可提交，错误可直接显示在对话框中。
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        let title = self.title.text.trim();
        if title.is_empty() {
            return Err("");
        }
        if title.chars().count() > MAX_TITLE {
            return Err("主题最多 80 字");
        }
        if self.body.text.chars().count() > MAX_BODY {
            return Err("正文最多 4000 字");
        }
        valid_note(self.position, title, &self.body.text)
            .then_some(())
            .ok_or("批注内容无效")
    }
}

/// 批注及其独立的盘面标注编辑器，包含当前会话的撤销历史。
pub(super) struct Entry {
    pub(super) position: [f32; 2],
    pub(super) title: String,
    pub(super) body: String,
    pub(super) marking: Marking,
}

impl Entry {
    /// 从已校验草稿恢复文字和标注，历史从空白开始。
    fn restore(comment: Comment, waker: Option<&Waker>) -> Self {
        let mut marking = Marking::default();
        marking.restore(comment.marks, comment.visible);
        if let Some(waker) = waker {
            marking.set_waker(waker.clone());
        }
        Self {
            position: comment.position,
            title: comment.title,
            body: comment.body,
            marking,
        }
    }

    /// 收集可持久化字段，跳过工具、选区及撤销历史。
    pub(super) fn snapshot(&self) -> Comment {
        Comment {
            position: self.position,
            title: self.title.clone(),
            body: self.body.clone(),
            marks: self.marking.marks().to_vec(),
            visible: self.marking.visible(),
        }
    }

    /// 比较已提交内容和未处理的笔画，切换主题时不复制标注。
    pub(super) fn matches(&self, comment: &Comment, snapshot: &Arc<()>, layer: usize) -> bool {
        !self.marking.has_rejected_draw()
            && self.position == comment.position
            && self.title == comment.title
            && self.body == comment.body
            && self.marking.visible() == comment.visible
            && self
                .marking
                .matches_saved_marks(snapshot, layer, &comment.marks)
    }
}

/// 记录控制预览生命周期的入口，操作菜单打开时保持卡片可见。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preview {
    Bookmark(usize),
    Card(usize),
    Menu(usize),
}

impl Preview {
    /// 返回正在预览的草稿批注下标。
    pub(super) fn index(self) -> usize {
        match self {
            Self::Bookmark(index) | Self::Card(index) | Self::Menu(index) => index,
        }
    }
}

/// 限定回调的有效期，防止旧下标命中删除或重载后占用同一位置的批注。
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct DialogRevision(u64);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct MenuTarget {
    pub(super) index: usize,
    revision: DialogRevision,
}

pub(super) enum MenuAction {
    Edit { return_focus: String },
    Delete,
}

#[derive(Default)]
pub(super) enum Dialog {
    #[default]
    Idle,
    Adding(Editor),
    Editing {
        index: usize,
        editor: Editor,
    },
    Deleting(usize),
}

#[derive(Default)]
pub(super) struct Comments {
    entries: Vec<Entry>,
    waker: Option<Waker>,
    pub(super) visible: bool,
    pub(super) selected: Option<usize>,
    pub(super) preview: Option<Preview>,
    dialog: Dialog,
    revision: DialogRevision,
    detached_input: Option<Box<TextEdit>>,
}

impl Comments {
    /// 打开有批注的草稿时显示索引，选择和编辑状态重新开始。
    pub(super) fn restore(&mut self, entries: Vec<Comment>) {
        let waker = self.waker.take();
        *self = Self {
            visible: !entries.is_empty(),
            entries: entries
                .into_iter()
                .map(|entry| Entry::restore(entry, waker.as_ref()))
                .collect(),
            waker,
            revision: DialogRevision(self.revision.0 + 1),
            ..Self::default()
        };
    }

    /// 借用已提交的内容供展示和快照使用。
    pub(super) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// 返回保有未提交笔画的首个批注层，含索引隐藏时的批注。
    pub(super) fn rejected_draw_index(&self) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.marking.has_rejected_draw())
    }

    /// 用户允许丢弃文档修改时释放所有批注层待处理的笔画。
    pub(super) fn discard_draws(&mut self) {
        for entry in &mut self.entries {
            entry.marking.discard_draw();
        }
    }

    /// 当前编辑组只来自展开的索引及有效的条目。
    pub(super) fn active_index(&self) -> Option<usize> {
        self.selected
            .filter(|&index| self.visible && index < self.entries.len())
    }

    /// 借用索引可见时选中的批注。
    pub(super) fn active(&self) -> Option<&Entry> {
        self.active_index().map(|index| &self.entries[index])
    }

    /// 可变借用当前主题的标注，用于原有编辑工具。
    pub(super) fn active_mut(&mut self) -> Option<&mut Entry> {
        self.active_index().map(|index| &mut self.entries[index])
    }

    /// 累计指定编辑组以外的批注标注，隐藏的层也占用文档额度。
    pub(super) fn mark_usage(
        &self,
        mut usage: MarkValidation,
        except: Option<usize>,
    ) -> MarkValidation {
        for (index, entry) in self.entries.iter().enumerate() {
            if except != Some(index) {
                usage = usage.count_layer(entry.marking.marks());
            }
        }
        usage
    }

    /// 将窗口唤醒器分发给已有批注，并保留给后续新建批注。
    pub(super) fn set_waker(&mut self, waker: Waker) {
        for entry in &mut self.entries {
            entry.marking.set_waker(waker.clone());
        }
        self.waker = Some(waker);
    }

    /// 完成各组待处理的撤销或重做，切换后也能落入原组。
    pub(super) fn poll_history(&mut self, common: &Marking) -> bool {
        let mut changed = false;
        for index in 0..self.entries.len() {
            if self.entries[index].marking.history_pending() {
                let usage = self.mark_usage(
                    MarkValidation::default().count_layer(common.marks()),
                    Some(index),
                );
                self.entries[index].marking.set_other_usage(usage);
            }
            changed |= self.entries[index].marking.poll_history();
        }
        changed
    }

    /// 判断是否到达单个草稿的批注数上限。
    pub(super) fn can_add(&self) -> bool {
        self.entries.len() < MAX_COMMENTS
    }

    /// 查询文件操作和快捷键是否需要等待批注对话框结束。
    pub(super) fn dialog_open(&self) -> bool {
        !matches!(self.dialog, Dialog::Idle)
    }

    /// 借用当前对话框，回调携带版本以识别已关闭的对话框。
    pub(super) fn dialog(&self) -> (&Dialog, DialogRevision) {
        (&self.dialog, self.revision)
    }

    /// 操作菜单只为当前可用的条目生成操作目标。
    pub(super) fn menu_target(&self) -> Option<MenuTarget> {
        let Preview::Menu(index) = self.preview? else {
            return None;
        };
        (!self.dialog_open() && index < self.entries.len()).then_some(MenuTarget {
            index,
            revision: self.revision,
        })
    }

    /// 在指定位置开始编辑，确认前不增加文档内容。
    pub(super) fn begin(&mut self, position: [f32; 2], return_focus: String) -> bool {
        if self.dialog_open() || !self.can_add() {
            return false;
        }
        self.set_dialog(Dialog::Adding(Editor {
            position: position.map(|axis| axis.clamp(0.0, SIZE)),
            title: TextEdit::default(),
            body: TextEdit::default(),
            return_focus,
        }));
        true
    }

    /// 从仍然有效的菜单进入编辑或删除确认，保留编辑条目的位置和主题。
    pub(super) fn open_menu_dialog(&mut self, target: MenuTarget, action: MenuAction) -> bool {
        if self.menu_target() != Some(target) {
            return false;
        }
        let index = target.index;
        let dialog = match action {
            MenuAction::Edit { return_focus } => {
                let comment = &self.entries[index];
                Dialog::Editing {
                    index,
                    editor: Editor {
                        position: comment.position,
                        title: TextEdit::new(comment.title.clone()),
                        body: TextEdit::new(comment.body.clone()),
                        return_focus,
                    },
                }
            }
            MenuAction::Delete => Dialog::Deleting(index),
        };
        self.preview = None;
        self.set_dialog(dialog);
        true
    }

    /// 切换对话框时使前一界面的操作失效。
    fn set_dialog(&mut self, dialog: Dialog) -> Dialog {
        self.revision.0 += 1;
        std::mem::replace(&mut self.dialog, dialog)
    }

    /// 取消同一个对话框，放弃表单填写或删除确认。
    pub(super) fn cancel_dialog(&mut self, revision: DialogRevision) {
        if self.revision == revision && self.dialog_open() {
            self.set_dialog(Dialog::Idle);
        }
    }

    /// Rune 的旧输入节点在同一帧还可能处理指针焦点，给它一个空白文本缓冲。
    pub(super) fn edit_field(
        &mut self,
        revision: DialogRevision,
        field: impl FnOnce(&mut Editor) -> &mut TextEdit,
    ) -> &mut TextEdit {
        match &mut self.dialog {
            Dialog::Adding(editor) | Dialog::Editing { editor, .. }
                if self.revision == revision =>
            {
                field(editor)
            }
            _ => self.detached_input.insert(Box::default()),
        }
    }

    /// 提交增改并定位到该条批注，返回索引中应接收焦点的下标。
    pub(super) fn commit(&mut self, revision: DialogRevision) -> Option<usize> {
        if self.revision != revision {
            return None;
        }
        match &self.dialog {
            Dialog::Adding(editor) | Dialog::Editing { editor, .. } => editor.validate().ok()?,
            Dialog::Idle | Dialog::Deleting(_) => return None,
        }
        let (index, mut editor) = match self.set_dialog(Dialog::Idle) {
            Dialog::Editing { index, editor } => (Some(index), editor),
            Dialog::Adding(editor) => (None, editor),
            _ => return None,
        };
        let title = editor.title.text.trim().to_owned();
        let body = std::mem::take(&mut editor.body.text);
        let index = if let Some(index) = index {
            let entry = self.entries.get_mut(index)?;
            entry.title = title;
            entry.body = body;
            index
        } else if self.can_add() {
            self.entries.push(Entry::restore(
                Comment {
                    position: editor.position,
                    title,
                    body,
                    marks: Vec::new(),
                    visible: true,
                },
                self.waker.as_ref(),
            ));
            self.entries.len() - 1
        } else {
            return None;
        };
        self.visible = true;
        self.selected = Some(index);
        Some(index)
    }

    /// 删除同一个对话框确认的条目，返回是否删除成功及剩余选中项。
    pub(super) fn confirm_delete(&mut self, revision: DialogRevision) -> Option<Option<usize>> {
        let Dialog::Deleting(index) = self.dialog else {
            return None;
        };
        if self.revision != revision || index >= self.entries.len() {
            return None;
        }
        self.set_dialog(Dialog::Idle);
        self.entries.remove(index);
        self.selected = self
            .selected
            .and_then(|selected| match selected.cmp(&index) {
                std::cmp::Ordering::Less => Some(selected),
                std::cmp::Ordering::Equal => self
                    .entries
                    .len()
                    .checked_sub(1)
                    .map(|last| index.min(last)),
                std::cmp::Ordering::Greater => Some(selected - 1),
            });
        self.visible = !self.entries.is_empty();
        Some(self.selected)
    }
}
