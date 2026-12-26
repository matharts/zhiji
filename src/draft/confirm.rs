//! 替换磁盘草稿或当前命盘前的确认界面。

use rune::{El, Tx, row};

use crate::draft::Confirmation;
use crate::i18n::{regular_label, t};
use zhiji_ui::{ConfirmationDialog, dialog_button};

/// 按冲突类型展示覆盖、替换或格式升级后果；外部修改冲突另提供另存为，格式升级支持可选备份。
pub(crate) fn render<S: 'static>(
    confirmation: Option<Confirmation<'_>>,
    updating: bool,
    confirm: fn(&mut S, bool, &mut Tx),
    cancel: fn(&mut S),
    save_as: fn(&mut S, &mut Tx),
    upgrade: fn(&mut S, bool, &mut Tx),
) -> Option<El> {
    let confirmation = confirmation?;
    if updating
        && let Confirmation::ReplaceFile(path) | Confirmation::ExternalChange(path) = confirmation
    {
        use zhiji_ui::{ColorToken, dialog_title, update_dialog_button as button};
        let path_text = path.to_string_lossy();
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&path_text);
        let external = matches!(confirmation, Confirmation::ExternalChange(_));
        let (heading, action_title) = if external {
            ("命例在磁盘上有变动", "覆盖")
        } else {
            ("已有同名命例", "替换")
        };
        let body = rune::col()
            .w_full()
            .gap(10.0)
            .child(
                rune::col()
                    .w_full()
                    .gap(4.0)
                    .padding(12.0)
                    .radius(8.0)
                    .fill(zhiji_ui::color(ColorToken::SurfaceCool))
                    .child(
                        rune::text(name)
                            .font(zhiji_ui::font(15.0, 600.0))
                            .w_full()
                            .truncate_middle()
                            .color(zhiji_ui::color(ColorToken::InkHeading)),
                    )
                    .child(
                        rune::text(&*path_text)
                            .font(zhiji_ui::font(12.0, 400.0))
                            .w_full()
                            .truncate_middle()
                            .help(&*path_text)
                            .color(zhiji_ui::color(ColorToken::InkSecondary)),
                    ),
            )
            .child(
                regular_label(
                    if external {
                        "另存为可保留当前修改。覆盖会用当前命例替换磁盘上的内容。"
                    } else {
                        "替换会用当前命例覆盖该文件。"
                    },
                    14.0,
                    ColorToken::InkBody,
                )
                .w_full()
                .wrap(),
            );
        let overwrite = button("draft-confirm", t(action_title), false)
            .on_press(move |s: &mut S, tx: &mut Tx| confirm(s, true, tx));
        let cancel_button = button("draft-cancel", t("取消"), !external)
            .on_press(move |s: &mut S, tx: &mut Tx| confirm(s, false, tx));
        let (secondary, default) = if external {
            (
                cancel_button,
                button("draft-save-as", t("另存为…"), true).on_press(save_as),
            )
        } else {
            (rune::el(), cancel_button)
        };
        return Some(
            ConfirmationDialog::new(
                "draft-confirmation",
                t(heading),
                t(heading),
                body,
                secondary,
                default.autofocus(),
            )
            .update_header(dialog_title(t(heading), ColorToken::InkHeading))
            .leading_action(overwrite)
            .modal("mark-more", cancel),
        );
    }
    if let Confirmation::UpgradeFormat(path) = confirmation {
        let cancel_button = dialog_button("draft-cancel", t("取消"), false)
            .on_press(move |s: &mut S, tx: &mut Tx| confirm(s, false, tx));
        let direct_upgrade = dialog_button("draft-upgrade-direct", t("直接升级"), false)
            .on_press(move |s: &mut S, tx: &mut Tx| upgrade(s, false, tx));
        let backup_and_upgrade = dialog_button("draft-confirm", t("备份并升级"), true)
            .on_press(move |s: &mut S, tx: &mut Tx| upgrade(s, true, tx));
        let secondary = row().gap(12.0).child(direct_upgrade).child(cancel_button);
        return Some(
            ConfirmationDialog::new(
                "draft-confirmation",
                t("升级命例格式？"),
                t("升级命例格式？"),
                regular_label(
                    "此命例为旧版（v4）格式。保存后将升级为新版（v5）格式，旧版知几无法再打开。",
                    14.0,
                    zhiji_ui::ColorToken::InkBody,
                )
                .w(392.0)
                .wrap(),
                secondary,
                backup_and_upgrade,
            )
            .path(Some(path.to_string_lossy().into_owned()))
            .modal("mark-more", cancel),
        );
    }
    let (title, detail, path, action_title) = match confirmation {
        Confirmation::ReplaceFile(path) => (
            "替换已有命例？",
            "目标文件已存在，是否替换？",
            Some(path.to_string_lossy().into_owned()),
            "替换",
        ),
        Confirmation::ExternalChange(path) => (
            "文件已被外部更改",
            "原文件已被修改或删除。覆盖将替换当前磁盘内容。",
            Some(path.to_string_lossy().into_owned()),
            "覆盖",
        ),
        Confirmation::ReplaceSession => (
            "打开命例？",
            "当前盘面和标注将被替换，请先保存需要保留的内容。",
            None,
            "打开",
        ),
        Confirmation::UpgradeFormat(_) => unreachable!("handled above"),
    };
    let cancel_button = dialog_button("draft-cancel", t("取消"), false)
        .on_press(move |s: &mut S, tx: &mut Tx| confirm(s, false, tx));
    let secondary = if matches!(confirmation, Confirmation::ExternalChange(_)) {
        row()
            .gap(12.0)
            .child(dialog_button("draft-save-as", t("另存为…"), false).on_press(save_as))
            .child(cancel_button)
    } else {
        cancel_button
    };
    Some(
        ConfirmationDialog::new(
            "draft-confirmation",
            t(title),
            t(title),
            regular_label(detail, 14.0, zhiji_ui::ColorToken::InkBody).w(392.0),
            secondary,
            dialog_button("draft-confirm", t(action_title), true)
                .on_press(move |s: &mut S, tx: &mut Tx| confirm(s, true, tx)),
        )
        .path(path)
        .modal("mark-more", cancel),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn enter_preserves_the_disk_file_in_both_update_conflicts() {
        for (external, default_key) in [(false, "draft-cancel"), (true, "draft-save-as")] {
            let mut rt = Runtime::new(
                (external, ""),
                |s, _| {
                    let path = std::path::Path::new("草稿.zhiji");
                    let kind = if s.0 {
                        Confirmation::ExternalChange(path)
                    } else {
                        Confirmation::ReplaceFile(path)
                    };
                    render(
                        Some(kind),
                        true,
                        |s: &mut (bool, &'static str), yes, _| {
                            s.1 = if yes { "overwrite" } else { "cancel" }
                        },
                        |s| s.1 = "cancel",
                        |s, _| s.1 = "save-as",
                        |s, _, _| s.1 = "upgrade",
                    )
                    .unwrap()
                },
                (650.0, 600.0),
                Env::new(false, 1.0),
            );
            rt.frame(0.0);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some(default_key) && e.focused)
            );
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            rt.frame(0.0);
            assert_eq!(rt.state.1, if external { "save-as" } else { "cancel" });
        }
    }

    #[test]
    fn upgrade_format_dialog_offers_backup_direct_and_cancel() {
        for (button_key, expected) in [
            ("draft-confirm", "backup"),
            ("draft-upgrade-direct", "direct"),
            ("draft-cancel", "cancel"),
        ] {
            let mut rt = Runtime::new(
                "",
                |_s, _| {
                    let path = std::path::Path::new("legacy.ziwei");
                    render(
                        Some(Confirmation::UpgradeFormat(path)),
                        false,
                        |s: &mut &str, yes, _| *s = if yes { "confirm" } else { "cancel" },
                        |s| *s = "dismiss",
                        |s, _| *s = "save-as",
                        |s, backup, _| *s = if backup { "backup" } else { "direct" },
                    )
                    .unwrap()
                },
                (650.0, 600.0),
                Env::new(false, 1.0),
            );
            rt.frame(0.0);
            let elements = rt.elements();
            assert!(
                elements
                    .iter()
                    .any(|e| { e.text.as_deref() == Some("升级命例格式？") })
            );
            for (key, label) in [
                ("draft-confirm", "备份并升级"),
                ("draft-upgrade-direct", "直接升级"),
                ("draft-cancel", "取消"),
            ] {
                assert!(
                    elements.iter().any(|e| e.key.as_deref() == Some(key)
                        && e.label.as_deref() == Some(label)),
                    "missing button {key} ({label})"
                );
            }
            let (x, y) = rt
                .find(button_key)
                .unwrap_or_else(|| panic!("missing button {button_key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.0);
            assert_eq!(rt.state, expected);
        }
    }
}
