//! 限制草稿读写大小，并保留文件冲突确认所需的临时结果。

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use super::{document::Draft, error::DraftError};
use crate::workspace::ValidatedWorkspaceContent;

pub(super) const MAX_MIB: u64 = 16;
const MAX_BYTES: u64 = MAX_MIB * 1024 * 1024;

// 单个合法标注累积后仍可能超过文件上限，因此编码时也要限制总大小。
struct BoundedBuffer {
    bytes: Vec<u8>,
    limit: usize,
    exceeded: bool,
}

impl Write for BoundedBuffer {
    /// 整块写入或拒绝，记录是否因超限失败以区分编码错误。
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(io::Error::other("draft size limit exceeded"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    /// 内存缓冲无需刷新到外部设备。
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 后台保存结果；冲突时临时文件仍由结果持有，等待确认或自动清理。
pub(super) enum SaveResult {
    Saved {
        path: PathBuf,
        fingerprint: blake3::Hash,
        version: u32,
        meta: Option<crate::session::CaseMeta>,
    },
    Conflict(Overwrite),
}

/// 已完整写入并同步的命例，尚未替换用户选择的目标。
struct StagedDraft {
    file: tempfile::NamedTempFile,
    path: PathBuf,
    fingerprint: blake3::Hash,
    version: u32,
    meta: Option<crate::session::CaseMeta>,
    backup_v4: bool,
}

/// 确认所对应的真实路径与内容；指纹为空表示目标尚不存在。
#[derive(PartialEq, Eq)]
struct TargetVersion {
    path: PathBuf,
    fingerprint: Option<blake3::Hash>,
}

/// 覆盖授权只适用于本次观察的目标，重新询问时沿用原有草稿快照。
pub(super) struct Overwrite {
    draft: StagedDraft,
    observed: TargetVersion,
    pub(super) external: bool,
}

impl Overwrite {
    /// 返回用户选择的文档路径，界面继续显示符号链接本身的路径。
    pub(super) fn path(&self) -> &Path {
        &self.draft.path
    }

    /// 授权后重新核对目标，再将原有临时文件提交。
    pub(super) fn confirm(self) -> Result<SaveResult, DraftError> {
        let current = observe_target(&self.draft.path)?;
        if current != self.observed {
            return Ok(self.draft.conflict(current, true));
        }
        if current.fingerprint.is_none() {
            return self.draft.create(current.path, true);
        }
        self.draft.replace(&current.path)
    }
}

/// 已校验的命例内容、文档路径、原始文件指纹及文件格式版本。
pub(crate) struct OpenedDraft {
    content: ValidatedWorkspaceContent,
    path: PathBuf,
    fingerprint: blake3::Hash,
    version: u32,
}

impl OpenedDraft {
    /// 移交已校验内容、磁盘身份和版本号，由应用层协调工作区及文件状态的提交。
    pub(crate) fn into_parts(self) -> (ValidatedWorkspaceContent, PathBuf, blake3::Hash, u32) {
        (self.content, self.path, self.fingerprint, self.version)
    }
}

/// 校验并编码命例；提供预期指纹时检查外部修改，否则禁止覆盖已有文件。
#[cfg(test)]
pub(super) fn save_checked(
    draft: Draft,
    document_path: PathBuf,
    expected: Option<blake3::Hash>,
) -> Result<SaveResult, DraftError> {
    save_checked_with_options(draft, document_path, expected, None, false)
}

/// 保存时可附带待同步元信息，并在升级 v4 前按需写入同目录 `.v4.bak` 备份。
pub(super) fn save_checked_with_options(
    draft: Draft,
    document_path: PathBuf,
    expected: Option<blake3::Hash>,
    meta: Option<crate::session::CaseMeta>,
    backup_v4: bool,
) -> Result<SaveResult, DraftError> {
    stage_draft(draft, document_path, meta, backup_v4)?.submit(expected)
}

/// 在目标所在文件系统写出命例；完成同步后才检查磁盘版本。
fn stage_draft(
    draft: Draft,
    document_path: PathBuf,
    meta: Option<crate::session::CaseMeta>,
    backup_v4: bool,
) -> Result<StagedDraft, DraftError> {
    let version = draft.version;
    let document_path =
        std::path::absolute(document_path).map_err(|error| DraftError::Path(error.kind()))?;
    let path = write_target(&document_path)?;
    draft.validate_for_save()?;
    let mut output = BoundedBuffer {
        bytes: Vec::new(),
        limit: MAX_BYTES as usize,
        exceeded: false,
    };
    let encoded = serde_json::to_writer_pretty(&mut output, &draft);
    if output.exceeded {
        return Err(DraftError::TooLarge);
    }
    encoded.map_err(DraftError::Encode)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // 临时文件与目标放在同一文件系统，发生冲突时也无需重新序列化。
    let mut file =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| DraftError::Write(error.kind()))?;
    file.write_all(&output.bytes)
        .and_then(|_| file.flush())
        .and_then(|_| file.as_file().sync_all())
        .map_err(|error| DraftError::Write(error.kind()))?;
    Ok(StagedDraft {
        file,
        path: document_path,
        fingerprint: blake3::hash(&output.bytes),
        version,
        meta,
        backup_v4,
    })
}

/// 在原文件所在目录创建不覆盖现有文件的 `.v4.bak` 备份（重名时追加序号）。
fn backup_v4_file(target: &Path) -> Result<(), DraftError> {
    let bytes = read_bytes(target)?;
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "case.ziwei".into());
    for index in 0..1000u32 {
        let candidate_name = if index == 0 {
            format!("{file_name}.v4.bak")
        } else {
            format!("{file_name}.v4.{index}.bak")
        };
        let candidate = parent.join(candidate_name);
        let mut temp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|error| DraftError::Write(error.kind()))?;
        temp.write_all(&bytes)
            .and_then(|_| temp.flush())
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|error| DraftError::Write(error.kind()))?;
        match temp.persist_noclobber(&candidate) {
            Ok(_) => return Ok(()),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(DraftError::Write(error.error.kind())),
        }
    }
    Err(DraftError::Write(io::ErrorKind::AlreadyExists))
}

impl StagedDraft {
    /// 新建时保留现有文件；当前草稿则在提交前检查上次保存的版本。
    fn submit(self, expected: Option<blake3::Hash>) -> Result<SaveResult, DraftError> {
        let Some(expected) = expected else {
            let path = write_target(&self.path)?;
            return self.create(path, false);
        };
        let current = observe_target(&self.path)?;
        if current.fingerprint != Some(expected) {
            return Ok(self.conflict(current, true));
        }
        self.replace(&current.path)
    }

    /// 只创建新文件；目标已经出现时保留暂存内容并请求覆盖授权。
    fn create(self, target: PathBuf, external: bool) -> Result<SaveResult, DraftError> {
        let Self {
            file,
            path,
            fingerprint,
            version,
            meta,
            backup_v4,
        } = self;
        match file.persist_noclobber(target) {
            Ok(_) => Ok(SaveResult::Saved {
                path,
                fingerprint,
                version,
                meta,
            }),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                let observed = observe_target(&path)?;
                Ok(Self {
                    file: error.file,
                    path,
                    fingerprint,
                    version,
                    meta,
                    backup_v4,
                }
                .conflict(observed, external))
            }
            Err(error) => Err(DraftError::Write(error.error.kind())),
        }
    }

    /// 原子替换解析后的目标以保留链接；按需先留 `.v4.bak` 备份。
    fn replace(self, target: &Path) -> Result<SaveResult, DraftError> {
        if self.backup_v4 {
            backup_v4_file(target)?;
        }
        #[cfg(unix)]
        {
            let existing =
                std::fs::metadata(target).map_err(|error| DraftError::Read(error.kind()))?;
            crate::platform::preserve_file_access(self.file.as_file(), &existing)
                .map_err(|error| DraftError::Write(error.kind()))?;
        }
        self.file
            .persist(target)
            .map_err(|error| DraftError::Write(error.error.kind()))?;
        Ok(SaveResult::Saved {
            path: self.path,
            fingerprint: self.fingerprint,
            version: self.version,
            meta: self.meta,
        })
    }

    /// 将同一临时文件和当前磁盘版本交给覆盖对话框。
    fn conflict(self, observed: TargetVersion, external: bool) -> SaveResult {
        SaveResult::Conflict(Overwrite {
            draft: self,
            observed,
            external,
        })
    }
}

/// 在解析实际路径后读取内容；无法核对时只允许用户另选位置。
fn observe_target(document_path: &Path) -> Result<TargetVersion, DraftError> {
    let path = write_target(document_path)?;
    let fingerprint = match read_bytes(&path) {
        Ok(bytes) => Some(blake3::hash(&bytes)),
        Err(DraftError::Read(io::ErrorKind::NotFound)) => None,
        Err(_) => return Err(DraftError::UnverifiedSaveTarget),
    };
    Ok(TargetVersion { path, fingerprint })
}

/// 将有效符号链接解析为写入目标，拒绝目标不可用的链接。
fn write_target(path: &Path) -> Result<PathBuf, DraftError> {
    // 替换符号链接的目标以保留链接本身；目标不可用时拒绝保存。
    match std::fs::canonicalize(path) {
        Ok(target) => Ok(target),
        Err(_)
            if std::fs::symlink_metadata(path)
                .is_ok_and(|entry| entry.file_type().is_symlink()) =>
        {
            Err(DraftError::UnavailableLink)
        }
        Err(_) => Ok(path.to_path_buf()),
    }
}

/// 最多读取上限加一字节，以识别超大文件且避免无限制分配内存。
fn read_bytes(path: &Path) -> Result<Vec<u8>, DraftError> {
    let file = std::fs::File::open(path).map_err(|error| DraftError::Read(error.kind()))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| DraftError::Read(error.kind()))?;
    if bytes.len() > MAX_BYTES as usize {
        return Err(DraftError::TooLarge);
    }
    Ok(bytes)
}

/// 有界读取、解析并校验命例（兼容 v4 和 v5）；后台任务只返回文档内容、磁盘身份与版本号。
pub(super) fn open_file(path: PathBuf) -> Result<Box<OpenedDraft>, DraftError> {
    let path = std::path::absolute(path).map_err(|error| DraftError::Path(error.kind()))?;
    let bytes = read_bytes(&path)?;
    let (content, version) = Draft::decode_bytes(&bytes)?;
    Ok(Box::new(OpenedDraft {
        content,
        path,
        fingerprint: blake3::hash(&bytes),
        version,
    }))
}

#[cfg(test)]
#[path = "../../tests/unit/draft/file.rs"]
mod tests;
