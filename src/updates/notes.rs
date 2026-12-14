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
    version: Option<&'a str>,
    title: &'a str,
    details: Vec<&'a str>,
}

fn heading_parts(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|&b| b == b'#').count();
    let rest = line.get(level..)?;
    ((1..=6).contains(&level) && rest.starts_with(char::is_whitespace))
        .then(|| (level, rest.trim().trim_end_matches('#').trim_end()))
}

fn install_heading(title: &str) -> bool {
    title.eq_ignore_ascii_case("Install") || matches!(title, "安装" | "安裝" | "インストール")
}

impl<'a> ReleaseNotes<'a> {
    /// 从分组标题、改动条目和缩进说明读取正文，兼容逐行写的旧版说明。
    pub(crate) fn parse(text: &'a str) -> Option<Self> {
        let mut sections = Vec::new();
        let mut section = Section::default();
        let mut skip_level = None;
        let mut version = None;
        for original in text.lines() {
            let line = original.trim();
            if line.is_empty() {
                continue;
            }
            if let Some((level, title)) = heading_parts(line) {
                let starts_release = level == 2 && semver::Version::parse(title).is_ok();
                if !starts_release && skip_level.is_some_and(|skip| level > skip) {
                    continue;
                }
                // Older manifests store a release and heading on the same line.
                let category = if starts_release {
                    version = Some(title);
                    "变更"
                } else if let Some((v, name)) = title
                    .split_once(" · ")
                    .filter(|(v, _)| semver::Version::parse(v).is_ok())
                {
                    version = Some(v);
                    name
                } else {
                    title
                };
                skip_level = install_heading(category).then_some(level);
                if skip_level.is_some() {
                    continue;
                }
                if !section.changes.is_empty() {
                    sections.push(section);
                }
                section = Section {
                    title: Some(category),
                    changes: Vec::new(),
                };
                continue;
            }
            if skip_level.is_some() {
                continue;
            }
            if (original.starts_with("  ") || original.starts_with('\t'))
                && let Some(change) = section.changes.last_mut()
            {
                change.details.push(line);
                continue;
            }
            let title = ["- ", "* ", "+ ", "• ", "· "]
                .into_iter()
                .find_map(|marker| line.strip_prefix(marker))
                .unwrap_or(line)
                .trim();
            section.changes.push(Change {
                version,
                title,
                details: Vec::new(),
            });
        }
        if !section.changes.is_empty() {
            sections.push(section);
        }
        if version.is_some() {
            let mut grouped: Vec<Section> = Vec::new();
            for section in sections {
                if let Some(group) = grouped
                    .iter_mut()
                    .find(|group| group.title == section.title)
                {
                    for change in section.changes {
                        if !group
                            .changes
                            .iter()
                            .any(|c| c.title == change.title && c.details == change.details)
                        {
                            group.changes.push(change);
                        }
                    }
                } else {
                    grouped.push(section);
                }
            }
            sections = grouped;
        }
        (!sections.is_empty()).then_some(Self { sections })
    }

    /// 按发布顺序排列分组和完整条目，说明文字随正文换行。
    pub(crate) fn full<S: 'static>(&self, body_size: f32, group_size: f32) -> El {
        self.grouped::<S>(body_size, group_size, false)
    }

    pub(crate) fn restart_summary<S: 'static>(&self) -> El {
        self.grouped::<S>(14.0, 15.0, true)
    }

    fn grouped<S: 'static>(&self, body_size: f32, group_size: f32, flush_headings: bool) -> El {
        let mut content = col().w_full().gap(if flush_headings { 20.0 } else { 18.0 });
        let body_line = zhiji_ui::font(body_size, 400.0).size * ENTRY_LEADING;
        let marker_top = (body_line - BULLET_SIZE) / 2.0;
        for section in &self.sections {
            let mut list = col()
                .w_full()
                .pl(BULLET_INSET)
                .gap(if flush_headings { 5.0 } else { 3.0 })
                .role("list");
            for change in &section.changes {
                let mut text = col().grow(1.0).min_w(0.0).gap(3.0).child(wrapped::<S>(
                    change.title,
                    body_size,
                    ColorToken::InkBody,
                    ENTRY_LEADING,
                ));
                if !change.details.is_empty() {
                    text = text.child(wrapped::<S>(
                        &change.details.join("\n"),
                        body_size - 2.0,
                        ColorToken::InkSecondary,
                        1.5,
                    ));
                }
                if let Some(version) = change.version {
                    text = text.child(label(
                        format!("v{version}"),
                        body_size - 2.0,
                        ColorToken::InkMuted,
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
                    .child(if flush_headings {
                        heading(title, group_size)
                    } else {
                        section_heading(title, group_size)
                    })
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
fn wrapped<S: 'static>(value: &str, size: f32, ink: ColorToken, leading: f32) -> El {
    static INLINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"`([^`]+)`|\[([^\]]+)\]\((https?://[^\s)]+)\)|(https?://[^\s<>()]+)|(^|[\s(\[])#([0-9]+)\b|\*\*([^*]+)\*\*")
            .expect("inline release note pattern is valid")
    });
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut links = Vec::new();
    let mut offset = 0;
    for capture in INLINE.captures_iter(value) {
        let Some(token) = capture.get(0) else {
            continue;
        };
        text.push_str(&t(&value[offset..token.start()]));
        offset = token.end();
        if let Some(prefix) = capture.get(5) {
            text.push_str(prefix.as_str());
        }
        let start = text.len();
        if let Some(code) = capture.get(1) {
            text.push_str(code.as_str());
            spans.push(rune::Span::new(start, text.len()).mono());
        } else if let Some(bold) = capture.get(7) {
            text.push_str(&t(bold.as_str()));
            spans.push(rune::Span::new(start, text.len()).bold());
        } else {
            let url = if let Some(issue) = capture.get(6) {
                text.push('#');
                text.push_str(issue.as_str());
                format!(
                    "https://github.com/matharts/zhiji/issues/{}",
                    issue.as_str()
                )
            } else if let Some(label) = capture.get(2) {
                text.push_str(&t(label.as_str()));
                capture[3].to_owned()
            } else {
                text.push_str(&capture[4]);
                capture[4].to_owned()
            };
            spans.push(rune::Span::new(start, text.len()).color(color(ColorToken::Accent)));
            links.push(rune::Link::new(start..text.len(), url));
        }
    }
    text.push_str(&t(&value[offset..]));
    let font = zhiji_ui::font(size, 400.0);
    let mut body = rune::rich(text, spans)
        .font(font.lh(font.size * leading))
        .color(color(ink))
        .w_full()
        .wrap();
    if !links.is_empty() {
        for link in links {
            body = body.link(link);
        }
        body = body.on_link(|_: &mut S, url, tx| {
            let _ = tx.open_url(url);
        });
    }
    body
}

// 安装完成时原子写入新版本的说明，后台重启期间继续保留。
pub(super) fn remember_install(
    dir: &std::path::Path,
    release: &super::ReleaseDetails,
    mode: crate::platform::update_restart::InstallMode,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, release)?;
    let name = if mode == crate::platform::update_restart::InstallMode::User {
        "last-update-notes.json"
    } else {
        "update-notes.json"
    };
    file.persist(dir.join(name))?;
    Ok(())
}

/// 只读取当前版本的记录，实际展示或明确关闭提醒后再确认。
pub(super) fn read_installed(
    dir: &std::path::Path,
    current: &str,
) -> Option<super::ReleaseDetails> {
    read_version(dir.join("update-notes.json"), current)
}

pub(super) fn read_version(
    path: std::path::PathBuf,
    current: &str,
) -> Option<super::ReleaseDetails> {
    use std::io::Read;
    let file = std::fs::File::open(&path).ok()?;
    let release: super::ReleaseDetails = serde_json::from_reader(file.take(128 * 1024)).ok()?;
    if release.version != current {
        return None;
    }
    Some(release)
}

#[cfg(test)]
mod tests {
    use super::ReleaseNotes;

    #[test]
    fn combined_history_groups_changes_and_filters_nested_install_instructions() {
        let notes = ReleaseNotes::parse(
            "## 2.2.0\n## 2.2.0 · 修复\n- 新条目\n- 共同条目\n## 2.2.0 · 安装\n### macOS\n- 下载\n## 2.1.0\n### 修复\n- 共同条目\n- 旧条目\n  补充说明",
        ).unwrap();
        assert_eq!(notes.sections.len(), 1);
        let section = &notes.sections[0];
        assert_eq!(section.title, Some("修复"));
        let entries: Vec<_> = section
            .changes
            .iter()
            .map(|c| (c.version, c.title))
            .collect();
        assert_eq!(
            entries,
            [
                (Some("2.2.0"), "新条目"),
                (Some("2.2.0"), "共同条目"),
                (Some("2.1.0"), "旧条目")
            ]
        );
        assert_eq!(section.changes[2].details, ["补充说明"]);
        for title in ["Install", "安装", "安裝", "インストール"] {
            assert!(ReleaseNotes::parse(&format!("## {title}\n### Windows\n- 下载")).is_none());
        }
    }
}
