use super::*;
use std::{sync::Mutex, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(5);

/// 唤醒发出后继续占用工作线程，明确区分发出唤醒和工作线程退出。
fn gated_wake() -> (rune::Waker, mpsc::Sender<()>, mpsc::Receiver<()>) {
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let (woke, wakeups) = mpsc::channel();
    let wake = Arc::new(move || {
        if woke.send(()).is_ok()
            && let Ok(wait) = wait.lock()
        {
            let _ = wait.recv_timeout(TIMEOUT);
        }
    });
    (wake, release, wakeups)
}

#[test]
/// 独立任务在第一次唤醒时就能取到结果，即使工作线程尚未退出。
fn detached_result_precedes_its_wake() {
    let (wake, release, wakeups) = gated_wake();
    let receiver = spawn_detached("ready", Some(wake), || Ok(42), |_| "panic").unwrap();
    wakeups.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(poll_detached(&receiver, || "disconnected"), Some(Ok(42)));
    release.send(()).unwrap();
}

#[test]
/// 即使错误处理被中断，发送端也先断开，空闲宿主可以在唤醒后立即结束任务。
fn broken_result_channel_disconnects_before_its_wake() {
    let (wake, release, wakeups) = gated_wake();
    let receiver = spawn_detached::<(), &str>(
        "disconnecting",
        Some(wake),
        || panic!("operation failed"),
        |_| panic!("panic handler failed"),
    )
    .unwrap();
    wakeups.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(
        poll_detached(&receiver, || "disconnected"),
        Some(Err("disconnected"))
    );
    release.send(()).unwrap();
}

#[test]
/// 回收型任务必须等到唤醒回调结束、线程退出，异常也在回收后交付。
fn join_task_waits_for_exit_after_wake() {
    let (wake, release, wakeups) = gated_wake();
    let mut task =
        JoinTask::<()>::spawn("joining", Some(wake), |_| panic!("worker failed")).unwrap();
    wakeups.recv_timeout(TIMEOUT).unwrap();
    assert!(task.try_join().is_none());
    release.send(()).unwrap();
    let deadline = std::time::Instant::now() + TIMEOUT;
    loop {
        if let Some(result) = task.try_join() {
            assert!(matches!(result, Err(TaskPanicked)));
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        thread::yield_now();
    }
}
