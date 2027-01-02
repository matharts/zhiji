//! 命例元信息（名称、标签、备注）模态编辑状态、标签规范化与校验。

use rune::TextEdit;

use crate::session::{CaseMeta, MAX_NOTE_CHARS, MAX_TAG_CHARS, MAX_TAGS, MAX_TITLE_CHARS};

/// 限定回调有效期，防止关闭或重开后的旧控件事件改写新对话框。
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CaseInfoRevision(u64);

/// 通过校验后的命例信息修改结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValidatedCaseInfo {
    pub(crate) title: String,
    pub(crate) tags: Vec<String>,
    pub(crate) note: String,
}

/// 单次打开弹窗时的临时编辑缓冲与原始基线。
pub(super) struct CaseInfoEditor {
    pub(super) title: TextEdit,
    pub(super) tags: TextEdit,
    pub(super) note: TextEdit,
    original_title: String,
    original_tags: Vec<String>,
    original_note: String,
    pub(super) return_focus: String,
}

impl CaseInfoEditor {
    fn from_meta(meta: &CaseMeta, return_focus: String) -> Self {
        let tags_text = meta.tags.join("、");
        Self {
            title: TextEdit::new(meta.title.clone()),
            tags: TextEdit::new(tags_text),
            note: TextEdit::new(meta.note.clone()),
            original_title: meta.title.clone(),
            original_tags: meta.tags.clone(),
            original_note: meta.note.clone(),
            return_focus,
        }
    }

    /// 校验名称、标签和备注是否满足 `.ziwei` 存储上限与格式要求。
    pub(super) fn validate(&self) -> Result<ValidatedCaseInfo, &'static str> {
        let title = self.title.text.trim();
        if title.contains(['\n', '\r']) {
            return Err("名称不能换行");
        }
        if title.chars().count() > MAX_TITLE_CHARS {
            return Err("名称最多 128 字");
        }
        let tags = parse_tags(&self.tags.text);
        if tags.len() > MAX_TAGS {
            return Err("标签最多 32 个");
        }
        if tags.iter().any(|tag| tag.chars().count() > MAX_TAG_CHARS) {
            return Err("单个标签最多 32 字");
        }
        if self.note.text.chars().count() > MAX_NOTE_CHARS {
            return Err("备注最多 16384 字");
        }
        Ok(ValidatedCaseInfo {
            title: title.to_owned(),
            tags,
            note: self.note.text.clone(),
        })
    }

    /// 判断缓冲是否相对打开弹窗时产生未提交修改。
    fn has_pending_edits(&self) -> bool {
        self.title.text.trim() != self.original_title.trim()
            || parse_tags(&self.tags.text) != self.original_tags
            || self.note.text != self.original_note
    }
}

/// 按逗号、顿号、分号或换行拆解输入并交给 `CaseMeta::normalize_tags` 去空白去重。
pub(crate) fn parse_tags(raw: &str) -> Vec<String> {
    CaseMeta::normalize_tags(
        raw.split([',', '，', '、', ';', '；', '\n', '\r'])
            .map(str::to_owned),
    )
}

#[derive(Default)]
pub(super) struct CaseInfo {
    editor: Option<CaseInfoEditor>,
    revision: CaseInfoRevision,
    detached_input: Option<Box<TextEdit>>,
}

impl CaseInfo {
    /// 打开命例信息弹窗，从当前会话元信息初始化独立草稿缓冲。
    pub(super) fn open(&mut self, meta: &CaseMeta, return_focus: String) -> bool {
        if self.editor.is_some() {
            return false;
        }
        self.revision.0 += 1;
        self.editor = Some(CaseInfoEditor::from_meta(meta, return_focus));
        true
    }

    /// 直接关闭弹窗并使旧版本回调失效（用于新建、打开或覆盖恢复文档）。
    pub(super) fn close(&mut self) {
        if self.editor.is_some() {
            self.revision.0 += 1;
            self.editor = None;
        }
    }

    /// 取消对应版本的弹窗编辑，放弃未提交变更。
    pub(super) fn cancel(&mut self, revision: CaseInfoRevision) {
        if self.revision == revision && self.editor.is_some() {
            self.close();
        }
    }

    /// 判断命例信息弹窗是否打开。
    pub(super) fn is_open(&self) -> bool {
        self.editor.is_some()
    }

    /// 判断弹窗内是否有尚未写入会话的修改。
    pub(super) fn has_pending_edits(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(CaseInfoEditor::has_pending_edits)
    }

    /// 只读借用当前弹窗状态与版本供视图渲染。
    pub(super) fn dialog(&self) -> Option<(&CaseInfoEditor, CaseInfoRevision)> {
        self.editor.as_ref().map(|editor| (editor, self.revision))
    }

    /// 将输入事件路由给当前有效版本的文本缓冲；过期节点回退到空白缓冲。
    pub(super) fn edit_field(
        &mut self,
        revision: CaseInfoRevision,
        pick: impl FnOnce(&mut CaseInfoEditor) -> &mut TextEdit,
    ) -> &mut TextEdit {
        match self.editor.as_mut() {
            Some(editor) if self.revision == revision => pick(editor),
            _ => self.detached_input.insert(Box::default()),
        }
    }

    /// 校验并提交修改，保留原有编号、时间戳与起盘来源记录。
    pub(super) fn commit(
        &mut self,
        revision: CaseInfoRevision,
        current: &CaseMeta,
    ) -> Option<CaseMeta> {
        if self.revision != revision {
            return None;
        }
        let validated = self.editor.as_ref()?.validate().ok()?;
        let mut next = current.clone();
        next.title = validated.title;
        next.tags = validated.tags;
        next.note = validated.note;
        self.close();
        Some(next)
    }
}
