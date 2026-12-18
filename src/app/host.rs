//! 窗口几何恢复、标题去重与平台宿主绑定。

use rune::{Image, Tx, Waker};

use super::AppState;
use crate::preferences::settings::WindowLayout;

const MIN_RESTORED_WIDTH: f32 = 600.0;
const MIN_RESTORED_HEIGHT: f32 = 400.0;
const RESIZE_EPSILON: f32 = 0.5;

/// 收口窗口当前尺寸、坐标、一次性恢复尺寸与已提交标题缓存。
/// 保证非有限数值和过小恢复尺寸不会污染原生窗口状态。
#[derive(Default)]
pub(super) struct WindowGeometry {
    size: Option<(f32, f32)>,
    position: Option<(f32, f32)>,
    pending_size: Option<(f32, f32)>,
    title: Option<String>,
}

impl WindowGeometry {
    /// 校验并装载偏好中的窗口恢复值；关闭布局恢复时清空旧值。
    pub(super) fn restore(&mut self, layout: WindowLayout, restore_layout: bool) {
        if restore_layout {
            self.pending_size = layout.size.and_then(|[width, height]| {
                (width.is_finite()
                    && height.is_finite()
                    && width >= MIN_RESTORED_WIDTH
                    && height >= MIN_RESTORED_HEIGHT)
                    .then_some((width, height))
            });
            self.position = layout
                .position
                .and_then(|[x, y]| (x.is_finite() && y.is_finite()).then_some((x, y)));
        } else {
            self.pending_size = None;
            self.position = None;
        }
    }

    /// 读取最近观测到的窗口逻辑尺寸。
    pub(super) fn size(&self) -> Option<(f32, f32)> {
        self.size
    }

    #[cfg(test)]
    /// 为测试直接设定当前窗口逻辑尺寸。
    pub(super) fn set_size(&mut self, size: (f32, f32)) {
        self.size = Some(size);
    }

    /// 登记一次待执行的窗口尺寸重置，由布局回调消费一次后自动清空。
    pub(super) fn queue_reset_size(&mut self, size: (f32, f32)) {
        self.size = Some(size);
        self.pending_size = Some(size);
    }

    /// 取走尚未应用的窗口尺寸，确保同一恢复请求只消费一次。
    pub(super) fn take_pending_size(&mut self) -> Option<(f32, f32)> {
        self.pending_size.take()
    }

    /// 读取最近记录的窗口屏幕坐标。
    pub(super) fn position(&self) -> Option<(f32, f32)> {
        self.position
    }

    /// 记录原生窗口最新屏幕坐标。
    pub(super) fn set_position(&mut self, position: (f32, f32)) {
        self.position = Some(position);
    }

    /// 仅在标题实际变化时通知原生窗口，避免每帧重复下发标题。
    pub(super) fn sync_title(&mut self, title: String, tx: &mut Tx) -> bool {
        if self.title.as_ref() != Some(&title) {
            tx.set_title(title.clone());
            self.title = Some(title);
            true
        } else {
            false
        }
    }

    /// 判断本帧观测到的窗口尺寸相对上次记录是否发生有效缩放。
    pub(super) fn is_resizing(&self, [width, height]: [f32; 2]) -> bool {
        self.size.is_some_and(|old| {
            (old.0 - width).abs() > RESIZE_EPSILON || (old.1 - height).abs() > RESIZE_EPSILON
        })
    }

    /// 记录本帧布局观测到的窗口尺寸，并返回相对上次记录是否发生有效缩放。
    pub(super) fn observe_size(&mut self, size: [f32; 2]) -> bool {
        let resized = self.is_resizing(size);
        self.size = Some((size[0], size[1]));
        resized
    }
}

/// 收口平台句柄、后台唤醒器、原生菜单缓存与应用图标等运行时宿主资源。
#[derive(Default)]
pub(super) struct RuntimeHost {
    waker: Option<Waker>,
    app_handle: Option<rune::AppHandle<AppState>>,
    menu_state: Option<super::menu::MenuState>,
    app_icon: Option<Image>,
}

impl RuntimeHost {
    /// 用原生应用句柄构造宿主绑定。
    pub(super) fn with_handle(handle: rune::AppHandle<AppState>) -> Self {
        Self {
            app_handle: Some(handle),
            ..Self::default()
        }
    }

    /// 安装平台退出回调、应用图标和后台唤醒器，不触碰业务文档。
    pub(super) fn install_platform(&mut self, wake: Waker) {
        #[cfg(target_os = "macos")]
        if let Some(handle) = self.app_handle.clone()
            && crate::platform::macos::install_quit_handler(move || {
                handle.update(AppState::request_quit);
            })
            .is_err()
        {
            crate::diagnostics::record(crate::diagnostics::DiagnosticEvent::PlatformFailed(
                crate::diagnostics::PlatformFailure::QuitHandlerInstall,
            ));
        }
        self.app_icon = Some(crate::assets::app_icon(wake.clone()));
        self.waker = Some(wake);
    }

    /// 克隆后台任务唤醒器。
    pub(super) fn waker(&self) -> Option<Waker> {
        self.waker.clone()
    }

    /// 若已安装唤醒器则立即请求一轮主循环调度。
    pub(super) fn wake(&self) {
        if let Some(wake) = &self.waker {
            wake();
        }
    }

    /// 返回当前是否运行在拥有原生句柄的桌面窗口宿主中。
    pub(super) fn has_handle(&self) -> bool {
        self.app_handle.is_some()
    }

    /// 打开或激活主窗口（如已有平台句柄）。
    pub(super) fn open_window(&self) {
        if let Some(handle) = &self.app_handle {
            handle.open();
        }
    }

    /// 隐藏主窗口（如已有平台句柄）。
    pub(super) fn hide_window(&self) {
        if let Some(handle) = &self.app_handle {
            handle.hide();
        }
    }

    /// 仅在菜单快照发生变化时同步 macOS 原生菜单，并收集异步安装错误。
    /// 调用方须先建立对应的语言作用域，确保菜单文案与当前语言一致。
    pub(super) fn sync_menu(&mut self, snapshot: super::menu::MenuState) {
        let Some(handle) = &self.app_handle else {
            return;
        };
        use crate::diagnostics::{DiagnosticEvent, PlatformFailure};
        if self.menu_state != Some(snapshot) {
            match handle.set_menu(snapshot.items()) {
                Ok(()) => self.menu_state = Some(snapshot),
                Err(_) => {
                    crate::diagnostics::record(DiagnosticEvent::PlatformFailed(
                        PlatformFailure::MenuUpdate,
                    ));
                }
            }
        }
        if !handle.take_menu_errors().is_empty() {
            crate::diagnostics::record(DiagnosticEvent::PlatformFailed(
                PlatformFailure::MenuInstall,
            ));
        }
        #[cfg(target_os = "macos")]
        crate::platform::macos::complete_menus();
    }

    /// 借用窗口身份与关于页共用的内嵌应用图标。
    pub(super) fn app_icon(&self) -> Option<&Image> {
        self.app_icon.as_ref()
    }

    #[cfg(test)]
    /// 为后台任务测试注入可控唤醒器。
    pub(super) fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    #[cfg(test)]
    /// 为视图测试注入应用图标资源。
    pub(super) fn set_app_icon(&mut self, icon: Image) {
        self.app_icon = Some(icon);
    }
}
