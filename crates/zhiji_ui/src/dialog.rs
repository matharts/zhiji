use rune::{Color, El, SpringPair, Transition, col, el, row};

use crate::{Button, ColorToken, color, hover_feedback, label, regular_label};

/// 确认弹窗的主标题，共用字号、字重和标题语义。
pub fn dialog_title(title: impl Into<String>, ink: ColorToken) -> El {
    label(title, 16.0, ink).role("heading")
}

/// 创建确认对话框按钮；具体动作由调用方绑定到返回元素。
pub fn dialog_button(key: impl Into<String>, title: impl Into<String>, primary: bool) -> El {
    let title = title.into();
    hover_feedback(
        el().key(key.into())
            .size(72.0, 32.0)
            .radius(6.0)
            .center()
            .fill(color(if primary {
                ColorToken::InkPrimary
            } else {
                ColorToken::Canvas
            }))
            .border(
                1.0,
                color(if primary {
                    ColorToken::InkPrimary
                } else {
                    ColorToken::Border
                }),
            )
            .role("button")
            .label(title.clone())
            .focusable(true)
            .hover(color(if primary {
                ColorToken::InkBody
            } else {
                ColorToken::SurfaceHover
            }))
            .press_scale(0.97)
            .child(regular_label(
                title,
                14.0,
                if primary {
                    ColorToken::InkOnPrimary
                } else {
                    ColorToken::InkBody
                },
            )),
    )
}

/// 更新面板的无描边操作按钮，沿用状态栏的强调色和键盘焦点。
pub fn update_dialog_button(key: &str, title: String, primary: bool) -> El {
    let button = Button::new(key, title)
        .primary(primary)
        .size(80.0, 34.0)
        .build()
        .radius(8.0);
    update_button_surface(button, primary)
}

/// 关于页的文字操作与同页设置控件共用紧凑字号和高度。
pub fn about_update_button(key: &str, title: String, disabled: bool) -> El {
    el().key(key)
        .role("button")
        .label(title.clone())
        .h(28.0)
        .px(6.0)
        .center()
        .radius(5.0)
        .focusable(!disabled)
        .disabled(disabled)
        .focus_ring(2.0, 1.0, color(ColorToken::Accent))
        .hover(color(ColorToken::SurfaceHoverSoft))
        .press(color(ColorToken::SurfacePressed))
        .child(
            regular_label(
                title,
                13.0,
                if disabled {
                    ColorToken::InkDisabled
                } else {
                    ColorToken::Accent
                },
            )
            .a11y_hidden(),
        )
}

fn update_button_surface(button: El, primary: bool) -> El {
    if primary {
        button
            .fill(color(ColorToken::Accent))
            .hover(color(ColorToken::Accent).alpha(0.90))
            .press(color(ColorToken::Accent).alpha(0.82))
    } else {
        button
            .hover(color(ColorToken::SurfaceHoverSoft))
            .press(color(ColorToken::SurfacePressed))
    }
}

/// 含默认动作的确认对话框；调用方提供按钮动作及关闭后接收焦点的控件键。
pub struct ConfirmationDialog {
    key: String,
    accessible_label: String,
    title: String,
    detail: El,
    path: Option<String>,
    dismiss_on_backdrop: bool,
    cancel: El,
    confirm: El,
    header: Option<El>,
    leading_action: Option<El>,
    update_width: f32,
}

impl ConfirmationDialog {
    /// 组合标题、详情及取消和确认按钮，尚不挂载模态层。
    pub fn new(
        key: impl Into<String>,
        accessible_label: impl Into<String>,
        title: impl Into<String>,
        detail: El,
        cancel: El,
        confirm: El,
    ) -> Self {
        Self {
            key: key.into(),
            accessible_label: accessible_label.into(),
            title: title.into(),
            detail,
            path: None,
            header: None,
            leading_action: None,
            update_width: 456.0,
            dismiss_on_backdrop: false,
            cancel,
            confirm,
        }
    }

    pub fn update_header(mut self, header: El) -> Self {
        self.header = Some(header);
        self
    }

    /// 按窗口宽度限定更新面板，给两侧工作区留出空间。
    pub fn update_width(mut self, width: f32) -> Self {
        self.update_width = width;
        self
    }

    pub fn leading_action(mut self, action: El) -> Self {
        self.leading_action = Some(action.pl(0.0).justify_start());
        self
    }

    /// 添加可选文件路径，过长时居中截断并保留完整提示。
    pub fn path(mut self, path: Option<String>) -> Self {
        self.path = path;
        self
    }

    pub fn dismiss_on_backdrop(mut self) -> Self {
        self.dismiss_on_backdrop = true;
        self
    }

    /// 挂载模态层；Escape 调用 `dismiss`，关闭后焦点返回 `trigger`。
    pub fn modal<S: 'static>(
        self,
        trigger: impl Into<String>,
        dismiss: impl Fn(&mut S) + 'static,
    ) -> El {
        let update_panel = self.header.is_some();
        let mut panel = if let Some(header) = self.header {
            col()
                .w(self.update_width)
                .padding(24.0)
                .gap(20.0)
                .fill(color(ColorToken::Canvas))
                .radius(16.0)
                .shadow(6.0, 28.0, Color::BLACK.alpha(0.15))
                .child(header)
                .child(self.detail)
        } else {
            col()
                .w(440.0)
                .padding(24.0)
                .gap(16.0)
                .items_start()
                .fill(color(ColorToken::Canvas))
                .radius(8.0)
                .shadow(4.0, 20.0, Color::BLACK.alpha(0.2))
                .child(dialog_title(self.title, ColorToken::InkPrimary))
                .child(self.detail)
        };
        if let Some(path) = self.path {
            panel = panel.child(
                regular_label(path.clone(), 13.0, ColorToken::InkHint)
                    .w(392.0)
                    .truncate_middle()
                    .help(path.clone())
                    .description(path),
            );
        }
        let mut actions = row()
            .w_full()
            .items_center()
            .gap(if update_panel { 8.0 } else { 12.0 })
            .justify_end();
        if let Some(leading) = self.leading_action {
            actions = actions.child(leading).child(el().grow(1.0));
        }
        panel = panel.child(
            actions
                .child(self.cancel)
                .child(self.confirm.default_button()),
        );
        let backdrop = el()
            .transition(Transition::opacity().springs(SpringPair::new(
                rune::tok::motion::SNAP,
                rune::tok::motion::SNAP_EXIT,
            )))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(Color::BLACK.alpha(0.32));
        if self.dismiss_on_backdrop {
            return backdrop.child(
                panel
                    .key(self.key)
                    .role("dialog")
                    .label(self.accessible_label)
                    .modal(true, dismiss)
                    .focus_return(trigger),
            );
        }
        backdrop
            .key(self.key)
            .role("dialog")
            .label(self.accessible_label)
            .child(panel)
            .modal(false, dismiss)
            .focus_return(trigger)
    }
}
