//! 文本复制请求的短暂反馈，等待 Rune 回报实际写入结果。

use std::time::{Duration, Instant};

use crate::i18n::{LocalizedEl, regular_label};
use rune::{Align, El, Side, el};
use zhiji_ui::{ColorToken, color};

use super::AppState;

/// 关于页中可复制文字的位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextCopyTarget {
    AppInfo,
    DiagnosticsPath,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CopyState {
    Pending,
    Copied,
    Failed,
}

struct ActiveCopy {
    target: TextCopyTarget,
    request: u64,
    state: CopyState,
    until: Option<Instant>,
}

/// 只保留最近一次复制请求，并忽略已被新请求取代的迟到结果。
#[derive(Default)]
pub(crate) struct TextCopyFeedback {
    active: Option<ActiveCopy>,
    next_request: u64,
}

impl TextCopyFeedback {
    /// 返回当前反馈位置、文案和是否为错误状态。
    pub(crate) fn feedback(&self) -> Option<(TextCopyTarget, &'static str, bool)> {
        self.active.as_ref().map(|active| {
            let (message, error) = match active.state {
                CopyState::Pending => ("正在复制…", false),
                CopyState::Copied => ("已复制", false),
                CopyState::Failed => ("复制失败", true),
            };
            (active.target, message, error)
        })
    }

    /// 记录一次待确认的复制请求，返回用于过滤迟到回调的身份。
    pub(crate) fn begin(&mut self, target: TextCopyTarget) -> u64 {
        self.next_request = self.next_request.wrapping_add(1);
        let request = self.next_request;
        self.active = Some(ActiveCopy {
            target,
            request,
            state: CopyState::Pending,
            until: None,
        });
        request
    }

    /// 应用当前请求的写入结果；已被新请求取代的老回调不改变界面。
    pub(crate) fn complete(&mut self, request: u64, succeeded: bool) -> bool {
        let Some(active) = &mut self.active else {
            return false;
        };
        if active.request != request || active.state != CopyState::Pending {
            return false;
        }
        active.state = if succeeded {
            CopyState::Copied
        } else {
            CopyState::Failed
        };
        active.until = Some(Instant::now() + Duration::from_secs(3));
        true
    }

    /// 到达反馈期限时清除提示，返回界面是否需要更新。
    pub(crate) fn expire(&mut self) -> bool {
        if self
            .active
            .as_ref()
            .and_then(|active| active.until)
            .is_some_and(|until| Instant::now() >= until)
        {
            self.active = None;
            true
        } else {
            false
        }
    }

    #[cfg(test)]
    /// 在 Runtime 测试中触发到期，无需实际等待。
    pub(crate) fn make_due(&mut self) {
        if let Some(active) = &mut self.active
            && active.until.is_some()
        {
            active.until = Some(Instant::now());
        }
    }
}

/// 贴近触发图标显示临时提示，不改变关于页布局或挡住点击区域。
pub(crate) fn overlay(state: &AppState) -> Option<El> {
    let (target, message, error) = state.text_copy.feedback()?;
    let (key, anchor, side) = match target {
        TextCopyTarget::AppInfo => (
            "settings-app-info-copy-status",
            "settings-copy-app-info",
            Side::Bottom,
        ),
        TextCopyTarget::DiagnosticsPath => (
            "settings-diagnostics-copy-status",
            "settings-copy-diagnostics",
            Side::Top,
        ),
    };
    Some(
        el().key(key)
            .px(8.0)
            .py(6.0)
            .radius(5.0)
            .fill(color(ColorToken::Canvas))
            .border(1.0, color(ColorToken::BorderSoft))
            .role(if error { "alert" } else { "status" })
            .local_label(message)
            .child(
                regular_label(
                    message,
                    12.0,
                    match state.text_copy.active.as_ref()?.state {
                        CopyState::Pending => ColorToken::InkMuted,
                        CopyState::Copied => ColorToken::StatusSuccess,
                        CopyState::Failed => ColorToken::StatusDanger,
                    },
                )
                .a11y_hidden(),
            )
            .anchored(anchor, side, Align::End, 4.0),
    )
}

#[cfg(test)]
#[path = "../../tests/unit/app/text_copy.rs"]
mod tests;
