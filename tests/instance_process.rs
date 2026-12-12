//! 跨进程转发在目标操作系统上独立运行，不依赖图形窗口。
#[path = "../src/platform/instance.rs"]
mod instance;

// The focused harness only exercises request forwarding, so it records no
// diagnostics. Keep the minimal interface used by the platform module here.
mod diagnostics {
    #[derive(Clone, Copy)]
    pub(crate) enum DiagnosticEvent {
        PlatformFailed(PlatformFailure),
    }

    #[derive(Clone, Copy)]
    pub(crate) enum PlatformFailure {
        InstanceListen(std::io::ErrorKind),
    }

    pub(crate) fn record(event: DiagnosticEvent) {
        match event {
            DiagnosticEvent::PlatformFailed(PlatformFailure::InstanceListen(kind)) => {
                let _ = kind;
            }
        }
    }
}
