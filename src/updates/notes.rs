//! 发布说明的分组和应用内排版。

use crate::i18n::{LocalizedEl, label, t};
use rune::{El, col, el, row};
use zhiji_ui::{ColorToken, color};

pub(crate) const NOTES_TITLE: &str = "更新说明";

const ENTRY_LEADING: f32 = 1.4;
const ENTRY_TEXT_INSET: f32 = 20.0;
const BULLET_INSET: f32 = 6.0;
const BULLET_SIZE: f32 = 2.0;

pub(crate) struct ReleaseNotes<'a> {
    sections: Vec<Section<'a>>,
}

#[derive(Default)]
struct Section<'a> {
    title: Option<&'a str>,
    changes: Vec<Change<'a>>,
}

struct Change<'a> {
    title: &'a str,
    details: Vec<&'a str>,
}

impl<'a> ReleaseNotes<'a> {
    /// 从分组标题、改动条目和缩进说明读取正文，兼容逐行写的旧版说明。
    pub(crate) fn parse(text: &'a str) -> Option<Self> {
        let mut sections = Vec::new();
        let mut section = Section::default();
        for original in text.lines() {
            let line = original.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(title) = line.strip_prefix("## ") {
                if !section.changes.is_empty() {
                    sections.push(section);
                }
                section = Section {
                    title: Some(title.trim()),
                    changes: Vec::new(),
                };
                continue;
            }
            if (original.starts_with("  ") || original.starts_with('\t'))
                && let Some(change) = section.changes.last_mut()
            {
                change.details.push(line);
                continue;
            }
            let title = ["- ", "* ", "• ", "· "]
                .into_iter()
                .find_map(|marker| line.strip_prefix(marker))
                .unwrap_or(line)
                .trim();
            section.changes.push(Change {
                title,
                details: Vec::new(),
            });
        }
        if !section.changes.is_empty() {
            sections.push(section);
        }
        (!sections.is_empty()).then_some(Self { sections })
    }

    /// 按发布顺序排列分组和完整条目，说明文字随正文换行。
    pub(crate) fn full(&self, body_size: f32, group_size: f32) -> El {
        let mut content = col().w_full().gap(18.0);
        let body_line = zhiji_ui::font(body_size, 400.0).size * ENTRY_LEADING;
        let marker_top = (body_line - BULLET_SIZE) / 2.0;
        for section in &self.sections {
            let mut list = col().w_full().pl(BULLET_INSET).gap(3.0).role("list");
            for change in &section.changes {
                let mut text = col().grow(1.0).min_w(0.0).gap(3.0).child(wrapped(
                    change.title,
                    body_size,
                    ColorToken::InkBody,
                    ENTRY_LEADING,
                ));
                if !change.details.is_empty() {
                    text = text.child(wrapped(
                        &change.details.join("\n"),
                        body_size - 2.0,
                        ColorToken::InkSecondary,
                        1.5,
                    ));
                }
                list = list.child(
                    row()
                        .w_full()
                        .gap(ENTRY_TEXT_INSET - BULLET_INSET - BULLET_SIZE)
                        .items_start()
                        .role("listitem")
                        .child(
                            el().size(BULLET_SIZE, BULLET_SIZE)
                                .mt(marker_top)
                                .radius(BULLET_SIZE / 2.0)
                                .fill(color(ColorToken::InkMuted))
                                .a11y_hidden(),
                        )
                        .child(text),
                );
            }
            if let Some(title) = section.title {
                list = col()
                    .w_full()
                    .gap(5.0)
                    .child(section_heading(title, group_size))
                    .child(list);
            }
            content = content.child(list);
        }
        content
    }
}

/// 标题沿所在容器的内容边缘对齐，并保留标题语义。
pub(crate) fn heading(value: &str, size: f32) -> El {
    label(value, size, ColorToken::InkHeading)
        .w_full()
        .wrap()
        .role("heading")
        .local_label(value)
}

/// 分组标题与条目文字对齐，避开项目符号。
fn section_heading(value: &str, size: f32) -> El {
    col()
        .w_full()
        .pl(ENTRY_TEXT_INSET)
        .child(heading(value, size))
}

/// 创建随字号缩放、左对齐的说明文字。
fn wrapped(value: &str, size: f32, ink: ColorToken, leading: f32) -> El {
    let font = zhiji_ui::font(size, 400.0);
    rune::text(t(value))
        .font(font.lh(font.size * leading))
        .color(color(ink))
        .w_full()
        .wrap()
}
