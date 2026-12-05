use super::*;

#[test]
/// 复制反馈从待确认进入最终结果，并在到期后清除。
fn copy_feedback_waits_for_the_result_and_expires() {
    let mut state = TextCopyFeedback::default();
    assert!(state.feedback().is_none());
    let request = state.begin(TextCopyTarget::AppInfo);
    assert_eq!(
        state.feedback(),
        Some((TextCopyTarget::AppInfo, "正在复制…", false))
    );
    assert!(state.complete(request, true));
    assert_eq!(
        state.feedback(),
        Some((TextCopyTarget::AppInfo, "已复制", false))
    );
    assert!(!state.expire());
    state.make_due();
    assert!(state.expire());
    assert!(state.feedback().is_none());
}

#[test]
/// 失败结果保持错误语义，迟到回调不能覆盖更新的复制请求。
fn copy_feedback_reports_failure_and_ignores_stale_results() {
    let mut state = TextCopyFeedback::default();
    let stale = state.begin(TextCopyTarget::AppInfo);
    let current = state.begin(TextCopyTarget::DiagnosticsPath);
    assert!(!state.complete(stale, false));
    assert_eq!(
        state.feedback(),
        Some((TextCopyTarget::DiagnosticsPath, "正在复制…", false))
    );
    assert!(state.complete(current, false));
    assert_eq!(
        state.feedback(),
        Some((TextCopyTarget::DiagnosticsPath, "复制失败", true))
    );
    assert!(!state.complete(current, true));
    assert_eq!(
        state.feedback(),
        Some((TextCopyTarget::DiagnosticsPath, "复制失败", true))
    );
}
