//! 跨进程转发在目标操作系统上独立运行，不依赖图形窗口。
#[path = "../src/platform/instance.rs"]
mod instance;

// `instance.rs` records platform failures in the app. This focused harness
// does not include the app module tree, so provide the real diagnostics module
// while allowing its unrelated events to remain unused here.
#[allow(dead_code)]
#[path = "../src/diagnostics.rs"]
mod diagnostics;
