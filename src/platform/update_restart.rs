//! 更新后的首次启动携带原窗口状态，后续从 Dock 或启动器打开仍按普通启动处理。
use std::{ffi::OsString, process::Command};

const WINDOW_ENV: &str = "ZHIJI_UPDATE_WINDOW";
const WINDOW_ARG: &str = "--zhiji-update-window=";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstallMode {
    Quit,
    User,
    Automatic(WindowState),
}

impl InstallMode {
    pub(crate) fn relaunch(self) -> bool {
        self != Self::Quit
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn user_requested(self) -> bool {
        self == Self::User
    }

    pub(crate) fn configure(self, command: &mut Command) {
        if let Self::Automatic(state) = self {
            command.env(WINDOW_ENV, state.name());
        } else {
            command.env_remove(WINDOW_ENV);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowState {
    Hidden,
    Visible,
    Maximized,
    Minimized,
}

impl WindowState {
    fn name(self) -> &'static str {
        match self {
            Self::Hidden => "hidden",
            Self::Visible => "visible",
            Self::Maximized => "maximized",
            Self::Minimized => "minimized",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        match name {
            "hidden" => Some(Self::Hidden),
            "visible" => Some(Self::Visible),
            "maximized" => Some(Self::Maximized),
            "minimized" => Some(Self::Minimized),
            _ => None,
        }
    }

    pub(crate) fn capture() -> Self {
        #[cfg(any(target_os = "macos", windows))]
        {
            MAIN_WINDOW.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .and_then(|window| window.with_raw_handle(native_state).ok())
                    .unwrap_or(Self::Hidden)
            })
        }
        #[cfg(target_os = "linux")]
        {
            Self::Hidden
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
thread_local! {
    static MAIN_WINDOW: std::cell::RefCell<Option<rune::WindowHandle>> = const { std::cell::RefCell::new(None) };
}

#[cfg(any(target_os = "macos", windows))]
pub(crate) fn window_created(window: &rune::WindowHandle) {
    MAIN_WINDOW.with(|cell| *cell.borrow_mut() = Some(window.clone()));
}

#[cfg(target_os = "macos")]
fn native_state(handle: raw_window_handle::WindowHandle<'_>) -> WindowState {
    use objc2_app_kit::{NSApplication, NSView};
    use objc2_foundation::MainThreadMarker;
    let raw_window_handle::RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return WindowState::Hidden;
    };
    let Some(main) = MainThreadMarker::new() else {
        return WindowState::Hidden;
    };
    // SAFETY: Rune 保证本回调中的 NSView 有效，且仅在 AppKit 主线程读取状态。
    unsafe {
        let Some(window) = raw.ns_view.cast::<NSView>().as_ref().window() else {
            return WindowState::Hidden;
        };
        if NSApplication::sharedApplication(main).isHidden()
            || !window.isVisible()
            || window.isMiniaturized()
        {
            WindowState::Hidden
        } else if window.isZoomed() {
            WindowState::Maximized
        } else {
            WindowState::Visible
        }
    }
}

#[cfg(windows)]
fn native_state(handle: raw_window_handle::WindowHandle<'_>) -> WindowState {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible, IsZoomed};
    let raw_window_handle::RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return WindowState::Hidden;
    };
    let hwnd = raw.hwnd.get() as _;
    // SAFETY: HWND 来自 Rune 的同步回调，查询不会保存句柄。
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            WindowState::Hidden
        } else if IsIconic(hwnd) != 0 {
            WindowState::Minimized
        } else if IsZoomed(hwnd) != 0 {
            WindowState::Maximized
        } else {
            WindowState::Visible
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn restore_window(window: &rune::WindowHandle, state: WindowState) {
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy as Policy, NSView,
        NSWindowCollectionBehavior as Behavior,
    };
    use objc2_foundation::MainThreadMarker;
    if !matches!(state, WindowState::Visible | WindowState::Maximized) {
        return;
    }
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let _ = window.with_raw_handle(|handle| {
        if let raw_window_handle::RawWindowHandle::AppKit(raw) = handle.as_raw() {
            // SAFETY: Rune 已创建窗口；在主线程将它排到其他窗口之后，保留前台应用键盘焦点。
            unsafe {
                if let Some(window) = raw.ns_view.cast::<NSView>().as_ref().window() {
                    let app = NSApplication::sharedApplication(main);
                    if app.isHidden() {
                        app.unhideWithoutActivation();
                    }
                    let behavior = window.collectionBehavior();
                    let off_desktop = !app.isActive() && !window.isOnActiveSpace();
                    let move_here = !behavior
                        .intersects(Behavior::CanJoinAllSpaces | Behavior::MoveToActiveSpace);
                    let mut place = behavior;
                    if move_here {
                        place |= Behavior::MoveToActiveSpace;
                    }
                    // 在 macOS 13+，当前桌面也可能有多个台前调度组。临时允许
                    // 普通窗口加入正在使用的应用组，窗口排好后恢复原来的分组规则。
                    if off_desktop
                        && objc2_foundation::NSProcessInfo::processInfo()
                            .operatingSystemVersion()
                            .majorVersion
                            >= 13
                    {
                        place.remove(Behavior::Primary | Behavior::Auxiliary);
                        place.insert(Behavior::CanJoinAllApplications);
                    }
                    window.setCollectionBehavior(place);
                    // 台前调度会把后台启动的普通应用留在另一组。以辅助应用身份排好窗口，
                    // 再还原 Dock 身份，可以加入当前桌面而不激活应用。
                    let adopt_stage = off_desktop
                        && app.activationPolicy() == Policy::Regular
                        && app.setActivationPolicy(Policy::Accessory);
                    let alpha = window.alphaValue();
                    window.setAlphaValue(0.0);
                    window.orderFrontRegardless();
                    window.orderBack(None);
                    window.setAlphaValue(alpha);
                    if place != behavior || adopt_stage {
                        let number = window.windowNumber();
                        dispatch::Queue::main().exec_after(
                            std::time::Duration::from_millis(500),
                            move || {
                                let Some(main) = MainThreadMarker::new() else {
                                    return;
                                };
                                let app = NSApplication::sharedApplication(main);
                                if adopt_stage && app.activationPolicy() == Policy::Accessory {
                                    app.setActivationPolicy(Policy::Regular);
                                }
                                if place != behavior
                                    && let Some(window) = app.windowWithWindowNumber(number)
                                {
                                    window.setCollectionBehavior(
                                        (window.collectionBehavior() - (place - behavior))
                                            | (behavior - place),
                                    );
                                }
                            },
                        );
                    }
                }
            }
        }
    });
}

#[cfg(windows)]
pub(crate) fn restore_window(window: &rune::WindowHandle, state: WindowState) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, SW_SHOWMINNOACTIVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SetWindowPos, ShowWindow,
    };
    let _ = window.with_raw_handle(|handle| {
        if let raw_window_handle::RawWindowHandle::Win32(raw) = handle.as_raw() {
            // SAFETY: 只改变当前回调窗口的层级或最小化状态，不移动前台窗口。
            unsafe {
                let hwnd = raw.hwnd.get() as _;
                if state == WindowState::Minimized {
                    ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
                } else if state != WindowState::Hidden {
                    let front = GetForegroundWindow();
                    if !front.is_null() && front != hwnd {
                        SetWindowPos(
                            hwnd,
                            front,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                        );
                    }
                }
            }
        }
    });
}

/// 只接受单独出现的内部参数，以保留普通文件和 Rune 工具参数的解析。
pub(crate) fn take_window_arg(args: &mut Vec<OsString>) -> Option<WindowState> {
    let [only] = args.as_slice() else {
        return None;
    };
    let state = WindowState::parse(only.to_str()?.strip_prefix(WINDOW_ARG)?)?;
    args.clear();
    Some(state)
}

pub(crate) fn app_command(executable: &std::path::Path) -> Command {
    let state = std::env::var(WINDOW_ENV)
        .ok()
        .as_deref()
        .and_then(WindowState::parse);
    #[cfg(target_os = "macos")]
    if let Some(state) = state
        && let Some(bundle) = executable.ancestors().nth(3)
        && bundle.extension().is_some_and(|ext| ext == "app")
    {
        // Launch Services 将后台重启关联到正确的桌面会话，同时避免激活应用。
        let mut command = Command::new("/usr/bin/open");
        command.args(["-g", "-n", "--env", "RUNE_OPEN_INACTIVE=1"]);
        if let Some(dir) = std::env::var_os("ZHIJI_CONFIG_DIR") {
            let mut setting = OsString::from("ZHIJI_CONFIG_DIR=");
            setting.push(dir);
            command.arg("--env").arg(setting);
        }
        command
            .arg(bundle)
            .arg("--args")
            .arg(format!("{WINDOW_ARG}{}", state.name()));
        return command;
    }
    let mut command = Command::new(executable);
    command.env_remove(WINDOW_ENV);
    if let Some(state) = state {
        command.arg(format!("{WINDOW_ARG}{}", state.name()));
        #[cfg(target_os = "macos")]
        command.env("RUNE_OPEN_INACTIVE", "1");
    } else {
        #[cfg(target_os = "macos")]
        command.env_remove("RUNE_OPEN_INACTIVE");
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_launch_is_one_shot_and_does_not_consume_documents() {
        for state in [
            WindowState::Hidden,
            WindowState::Visible,
            WindowState::Maximized,
            WindowState::Minimized,
        ] {
            let mut args = vec![OsString::from(format!("{WINDOW_ARG}{}", state.name()))];
            assert_eq!(take_window_arg(&mut args), Some(state));
            assert!(args.is_empty());
        }
        let mut mixed = vec!["chart.zhiji".into(), "--zhiji-update-window=hidden".into()];
        assert!(take_window_arg(&mut mixed).is_none());
        assert_eq!(mixed.len(), 2);
    }
}
