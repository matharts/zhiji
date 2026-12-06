use super::*;
use crate::annotation::{Ink, Mark, MarkKind, Tool, ValidationError, Weight};
use crate::preferences::color_editor::{ColorField, EditPhase};
use crate::workspace::comments::Comment;
use rune::Phase;
use zhiji_core::Transformation;

#[test]
/// 分组编辑占满笔画额度时，拒绝跨组恢复仍保留撤销和重做历史。
fn cross_layer_point_limit_keeps_rejected_history_available() {
    let mut workspace = Workspace::with_input(Default::default());
    let pen = Mark {
        ink: Ink::Indigo,
        weight: Weight::Medium,
        stroke_width: 2.5,
        kind: MarkKind::Pen(vec![[1.0, 1.0]; 999_998]),
    };
    workspace.marking.restore(vec![pen], false);
    workspace.comments.restore(vec![
        Comment {
            position: [10.0, 20.0],
            title: "批注一".into(),
            body: String::new(),
            marks: Vec::new(),
            visible: true,
        },
        Comment {
            position: [30.0, 40.0],
            title: "批注二".into(),
            body: String::new(),
            marks: Vec::new(),
            visible: true,
        },
    ]);
    assert!(workspace.select_comment(Some(0)));
    let marking = workspace.marking_edit();
    marking.select(Tool::Pen);
    marking.gesture(Phase::Down, false, [200.0, 210.0]);
    marking.gesture(Phase::Up, false, [220.0, 210.0]);
    assert_eq!(marking.marks().len(), 1);
    marking.undo();
    assert!(marking.marks().is_empty());

    assert!(workspace.select_comment(Some(1)));
    let marking = workspace.marking_edit();
    marking.select(Tool::Highlighter);
    marking.gesture(Phase::Down, false, [300.0, 310.0]);
    marking.gesture(Phase::Up, false, [320.0, 310.0]);
    assert_eq!(marking.marks().len(), 1);

    assert!(workspace.select_comment(Some(0)));
    let marking = workspace.marking_edit();
    marking.redo();
    assert_eq!(marking.edit_error(), Some(ValidationError::TooManyPoints));
    assert!(marking.marks().is_empty());
    assert!(marking.can_redo());

    marking.select(Tool::Pen);
    marking.gesture(Phase::Down, false, [200.0, 210.0]);
    marking.gesture(Phase::Up, false, [220.0, 210.0]);
    assert!(marking.has_rejected_draw());
    assert_eq!(marking.edit_error(), Some(ValidationError::TooManyPoints));
    assert!(!workspace.has_annotation_point_room());
    assert!(workspace.discard_annotation_draw());
    assert!(workspace.select_comment(Some(1)));
    assert!(workspace.marking_edit().delete_selected());
    assert!(workspace.select_comment(Some(0)));
    let marking = workspace.marking_edit();
    marking.redo();
    assert!(matches!(
        &marking.marks()[0].kind,
        MarkKind::Pen(points) if points == &[[200.0, 210.0], [220.0, 210.0]]
    ));
    marking.clear();
    marking.gesture(Phase::Down, false, [250.0, 250.0]);
    marking.gesture(Phase::Move, false, [255.0, 255.0]);
    marking.gesture(Phase::Up, false, [260.0, 260.0]);
    assert!(marking.has_rejected_draw());
    assert!(marking.marks().is_empty());
    assert!(workspace.has_annotation_point_room());
    workspace.shorten_annotation_draw();
    let marking = workspace.marking();
    assert!(!marking.has_rejected_draw());
    assert!(matches!(
        &marking.marks()[0].kind,
        MarkKind::Pen(points) if points == &[[250.0, 250.0], [255.0, 255.0]]
    ));
}

#[test]
/// 验证标注菜单互斥，重复关闭无副作用。
fn marking_menus_are_exclusive_and_dismiss_idempotently() {
    let mut workspace = Workspace::with_input(Default::default());
    let anchor = crate::chart::ChartMenuAnchor {
        window: rune::PointerPress { x: 20.0, y: 30.0 },
        chart: crate::chart::ChartPoint::new([10.0, 20.0]),
    };
    workspace.toggle_marking_menu();
    assert!(workspace.marking_menu_open());
    workspace.open_marking_context_menu(anchor);
    assert!(!workspace.marking_menu_open());
    assert_eq!(workspace.marking_context_menu(), Some(anchor));
    workspace.toggle_marking_menu();
    assert!(workspace.marking_menu_open());
    assert!(workspace.marking_context_menu().is_none());
    assert!(workspace.dismiss_menus());
    assert!(!workspace.dismiss_menus());
}

#[test]
/// 验证收起侧栏前先提交工作区临时编辑。
fn collapsing_sidebar_commits_workspace_edits_before_hiding_it() {
    let mut workspace = Workspace::with_input(Default::default());
    workspace.marking.select(Tool::Text);
    workspace
        .marking
        .gesture(Phase::Down, false, [200.0, 200.0]);
    workspace.marking.gesture(Phase::Up, false, [200.0, 200.0]);
    workspace.marking.text_edit().replace_text("侧栏切换");
    workspace.edit_colors().open_color(Transformation::A);
    workspace
        .edit_colors()
        .edit(ColorField::Opacity)
        .replace_text("-1");
    workspace
        .edit_colors()
        .input_changed(ColorField::Opacity, EditPhase::Change);

    workspace.toggle_sidebar();
    assert!(workspace.layout.sidebar_collapsed);
    assert!(workspace.marking.text().is_none());
    assert!(matches!(
        &workspace.marking.marks()[0].kind,
        MarkKind::Text { value, .. } if value == "侧栏切换"
    ));
    assert!(workspace.color_editor.active_color().is_none());
    assert_eq!(workspace.session().palette().opacity(Transformation::A), 0);
}
