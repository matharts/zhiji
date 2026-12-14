//! 更新说明展示归档与标题栏提醒的隐藏/恢复策略。

use std::time::{Duration, Instant};

use super::{ReleaseDetails, UpdateStatus, Updates, notes};

impl Updates {
    pub(crate) fn present_installed_notes(&mut self) -> bool {
        let Some(dir) = self.pending_notes_dir.take() else {
            return false;
        };
        self.quiet_notes_day =
            std::fs::read_to_string(dir.join("update-notes-quiet-day")).unwrap_or_default();
        self.notes_profile = Some(dir.clone());
        let version = env!("CARGO_PKG_VERSION");
        let Some(release) = notes::read_installed(&dir, version) else {
            self.last_install = notes::read_version(dir.join("last-update-notes.json"), version);
            return self.last_install.is_some();
        };
        self.last_install = Some(release.clone());
        self.drawn_notes_dir.set(Some(dir));
        if !self.show_changes
            || self.notes_quiet_today()
            || release
                .notes
                .as_deref()
                .and_then(notes::ReleaseNotes::parse)
                .is_none()
        {
            self.acknowledge_installed_notes(&release);
            return true;
        }
        self.reopened_notes = false;
        self.installed_notes = Some(release);
        true
    }

    fn notes_today() -> String {
        let date = crate::workspace::input::clock::today();
        format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
    }

    pub(crate) fn notes_quiet_today(&self) -> bool {
        self.quiet_notes_day == Self::notes_today()
    }

    pub(crate) fn toggle_quiet_notes_today(&mut self) {
        let new_day = if self.notes_quiet_today() {
            String::new()
        } else {
            Self::notes_today()
        };
        if let Some(dir) = &self.notes_profile {
            let saved = (|| -> std::io::Result<()> {
                use std::io::Write;
                let mut file = tempfile::NamedTempFile::new_in(dir)?;
                file.write_all(new_day.as_bytes())?;
                file.persist(dir.join("update-notes-quiet-day"))?;
                Ok(())
            })();
            if let Err(error) = saved {
                crate::diagnostics::record(
                    crate::diagnostics::DiagnosticEvent::UpdateNotesFailed {
                        operation: crate::diagnostics::UpdateNotesOperation::SaveQuietDay,
                        kind: error.kind(),
                    },
                );
                return;
            }
        }
        self.quiet_notes_day = new_day;
    }

    pub(crate) fn acknowledge_installed_notes(&self, shown: &ReleaseDetails) {
        let Some(dir) = self.drawn_notes_dir.take() else {
            return;
        };
        // 归档已展示的版本，供关于页再次打开；后来准备的另一版本仍留待展示。
        if notes::read_installed(&dir, &shown.version).as_ref() == Some(shown)
            && let Err(error) = std::fs::rename(
                dir.join("update-notes.json"),
                dir.join("last-update-notes.json"),
            )
        {
            crate::diagnostics::record(crate::diagnostics::DiagnosticEvent::UpdateNotesFailed {
                operation: crate::diagnostics::UpdateNotesOperation::ArchiveInstalled,
                kind: error.kind(),
            });
        }
    }

    pub(crate) fn snooze(&mut self) {
        self.hidden_version = self.version_key();
        self.hidden_until = Self::now_seconds() + 3 * 86400;
        self.snooze_feedback = None;
    }

    pub(crate) fn confirm_snooze(&mut self) {
        self.snooze_feedback = Some(Instant::now() + Duration::from_secs(3));
    }

    pub(crate) fn snooze_confirmation(&self) -> bool {
        self.snooze_feedback.is_some()
    }

    fn version_key(&self) -> [u64; 3] {
        if let Some(version) = self
            .status
            .release()
            .map(|r| r.version.as_str())
            .or_else(|| {
                self.offer
                    .as_ref()
                    .or_else(|| self.prepared.as_ref().map(|p| &p.offer))
                    .map(|o| o.update.version.as_str())
            })
        {
            return semver::Version::parse(version).map_or([0; 3], |v| [v.major, v.minor, v.patch]);
        }
        [0; 3]
    }

    pub(crate) fn restore_notice(&mut self) {
        self.hidden_version = [0; 3];
        self.hidden_until = 0;
        self.snooze_feedback = None;
    }

    pub(crate) fn notice_dismissed(&self) -> bool {
        if self.hidden_version != [0; 3] && self.hidden_version == self.version_key() {
            return true;
        }
        if self.known_urgent.is_some()
            || self.hidden_until == 0
            || self.hidden_until <= Self::now_seconds()
        {
            return false;
        }
        match &self.status {
            UpdateStatus::ManualDownload { latest_urgent, .. } => latest_urgent.is_none(),
            UpdateStatus::Available(_) | UpdateStatus::Ready(_) => self
                .offer
                .as_ref()
                .or_else(|| self.prepared.as_ref().map(|p| &p.offer))
                .is_none_or(|o| o.latest_urgent.is_none()),
            _ => false,
        }
    }

    pub(crate) fn quiet(&self) -> bool {
        !self.show_badge || self.notice_dismissed()
    }

    /// 更新说明只在关于页内展开，不创建阻断工作的弹窗。
    pub(crate) fn notes_open(&self) -> bool {
        self.notes_open
    }

    pub(crate) fn toggle_notes(&mut self) {
        self.notes_open = !self.notes_open;
    }
}
