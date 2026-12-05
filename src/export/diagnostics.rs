//! 默认日志只写失败类别；终端及显式配置保留详细导出诊断。

use std::io::Write;

use super::{ExportError, FileOperation, WorkerOperation};
use crate::diagnostics::{
    DiagnosticEvent, ExportFailure, ExportFileOperation, ExportWorkerOperation,
};

/// 将失败阶段和底层原因组合为诊断行，不记录命盘内容。
fn message(error: &ExportError) -> String {
    match error {
        ExportError::Write { operation, source } => {
            format!("zhiji export: file operation={operation:?}: {source:?}")
        }
        ExportError::Start { operation, source } => {
            format!("zhiji export: starting worker={operation:?}: {source:?}")
        }
        ExportError::Panicked { operation, detail } => {
            format!("zhiji export: worker={operation:?} panicked: {detail}")
        }
        _ => format!("zhiji export: {error:?}"),
    }
}

/// 默认记录只交付阶段和错误类别，不携带路径、渲染输入或异常载荷。
fn event(error: &ExportError) -> DiagnosticEvent {
    DiagnosticEvent::ExportFailed(match error {
        ExportError::Write { operation, source } => ExportFailure::File {
            operation: file_operation(*operation),
            kind: source.kind(),
        },
        ExportError::Start { operation, source } => ExportFailure::Start {
            operation: worker_operation(*operation),
            kind: source.kind(),
        },
        ExportError::Panicked { operation, .. } => ExportFailure::WorkerPanic {
            operation: worker_operation(*operation),
        },
        ExportError::Dialog(_) => ExportFailure::Dialog,
        ExportError::Render(_) => ExportFailure::Render,
        ExportError::Disconnected => ExportFailure::Disconnected,
        ExportError::Cancelled => ExportFailure::Cancelled,
        ExportError::IdExhausted => ExportFailure::IdExhausted,
    })
}

/// 将运行时文件阶段映射为默认日志允许的固定类别。
fn file_operation(operation: FileOperation) -> ExportFileOperation {
    match operation {
        FileOperation::CreateTemporary => ExportFileOperation::CreateTemporary,
        FileOperation::EncodePng => ExportFileOperation::EncodePng,
        FileOperation::SaveNew => ExportFileOperation::SaveNew,
        FileOperation::Replace => ExportFileOperation::Replace,
        FileOperation::RemoveTemporary => ExportFileOperation::RemoveTemporary,
    }
}

/// 将后台任务阶段映射为默认日志允许的固定类别。
fn worker_operation(operation: WorkerOperation) -> ExportWorkerOperation {
    match operation {
        WorkerOperation::RenderAndSave => ExportWorkerOperation::RenderAndSave,
        WorkerOperation::Replace => ExportWorkerOperation::Replace,
        WorkerOperation::Discard => ExportWorkerOperation::Discard,
    }
}

/// 追加单行诊断，文件不存在时创建。
fn append(path: &std::path::Path, message: &str) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{message}")
}

/// 在独立线程尽力报告错误，诊断失败不影响导出状态机。
pub(super) fn report(error: &ExportError) {
    let message = message(error);
    let event = event(error);
    // 缓慢的诊断目标不得阻塞窗口交互或退出。
    let _ = std::thread::Builder::new()
        .name("export-diagnostics".into())
        .spawn(move || {
            crate::diagnostics::write_default(event);
            eprintln!("{message}");
            if let Some(path) = std::env::var_os("ZHIJI_DIAGNOSTICS")
                && !crate::diagnostics::is_reserved_log_path(std::path::Path::new(&path))
                && let Err(error) = append(std::path::Path::new(&path), &message)
            {
                eprintln!("zhiji: cannot write diagnostic log: {error}");
            }
        });
}

#[cfg(test)]
#[path = "../../tests/unit/export/diagnostics.rs"]
mod tests;
