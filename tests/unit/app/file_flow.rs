use super::*;
use crate::workspace::Workspace;

#[test]
/// 更新等安装结果后才退出，失败时恢复原会话。
fn an_update_waits_for_the_installation_result() {
    let workspace = Workspace::with_input(zhiji_core::Input::default());
    for (intent, succeeded) in [
        (ExitIntent::Update, false),
        (ExitIntent::Update, true),
        (ExitIntent::AutomaticUpdate, true),
    ] {
        let mut flow = FileFlow::default();
        assert!(flow.request_exit(intent));
        let Some(FileDecision::Apply(Intent::Exit(attempt))) =
            flow.advance_file(None, false, || false)
        else {
            panic!("未修改的草稿应允许更新");
        };
        let now = Instant::now();
        flow.start_close(attempt, workspace.draft_snapshot(), now);
        let work = CloseWork {
            saving: false,
            export_or_read_busy: false,
            copy_busy: false,
            preferences_error: false,
        };
        let progress = flow
            .advance_close(now, work, |snapshot| workspace.matches_draft(snapshot))
            .unwrap();
        assert!(
            matches!(progress.decision, CloseDecision::Install { automatic } if automatic == (intent == ExitIntent::AutomaticUpdate))
        );
        assert!(flow.installation_started(true).is_none());

        let events = CloseEvents {
            draft_failed: false,
            copy_completed: false,
        };
        assert!(matches!(
            flow.prepare_close(events, None),
            CloseStep::CheckInstallation
        ));
        assert!(matches!(
            flow.installation_result(None),
            CloseDecision::Wait(_)
        ));
        let finished = flow.installation_result(Some(succeeded));
        assert!(matches!(
            (succeeded, finished),
            (true, CloseDecision::Quit) | (false, CloseDecision::Reopen)
        ));
        assert_eq!(flow.is_closing(), succeeded);
    }
}
