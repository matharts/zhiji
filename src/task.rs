//! 后台任务的线程启动、异常处理和结果交付。
//! 草稿、导出、开场、复制、标注历史和设置保存等工作在副作用完成后交付结果。
//! 反推和更新还需要回收线程，才能将执行槽交给下一项任务。

use std::{
    any::Any,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};

/// 工作线程仅观察取消，不持有界面或文档状态。
#[derive(Clone, Default)]
pub(crate) struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    /// 取消仅是协作信号，调用方仍须等待任务退出才能复用执行槽。
    pub(crate) fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// 在有界计算片段之间检查取消，不承担数据同步。
    pub(crate) fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// 区分线程异常和业务结果，避免将中断解释为空结果。
#[derive(Debug)]
pub(crate) struct TaskPanicked;

struct WakeOnExit(Option<rune::Waker>);

impl Drop for WakeOnExit {
    /// 即使任务异常退出，也在工作闭包及其发送端释放后唤醒界面。
    fn drop(&mut self) {
        if let Some(wake) = &self.0 {
            wake();
        }
    }
}

/// 运行带结束唤醒的具名线程；创建失败保留系统错误。
fn spawn_worker<R: Send + 'static>(
    name: &str,
    wake: Option<rune::Waker>,
    work: impl FnOnce() -> R + Send + 'static,
) -> io::Result<JoinHandle<R>> {
    thread::Builder::new().name(name.into()).spawn(move || {
        let _wake = WakeOnExit(wake);
        work()
    })
}

/// 业务工作结束后先发结果再唤醒；接收方可继续操作，无需回收工作线程。
pub(crate) fn spawn_detached<T: Send + 'static, E: Send + 'static>(
    name: &str,
    wake: Option<rune::Waker>,
    operation: impl FnOnce() -> Result<T, E> + Send + 'static,
    on_panic: impl FnOnce(Box<dyn Any + Send>) -> E + Send + 'static,
) -> io::Result<mpsc::Receiver<Result<T, E>>> {
    let (sender, receiver) = mpsc::channel();
    drop(spawn_worker(name, wake, move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation))
            .unwrap_or_else(|payload| Err(on_panic(payload)));
        let _ = sender.send(result);
    })?);
    Ok(receiver)
}

/// 非阻塞取得独立任务的结果；通道断开由调用方解释为任务故障。
pub(crate) fn poll_detached<T, E>(
    receiver: &mpsc::Receiver<Result<T, E>>,
    on_disconnect: impl FnOnce() -> E,
) -> Option<Result<T, E>> {
    match receiver.try_recv() {
        Ok(result) => Some(result),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => Some(Err(on_disconnect())),
    }
}

/// 反推和更新在回收旧线程后才允许启动下一项工作。
pub(crate) struct JoinTask<T> {
    worker: Option<JoinHandle<T>>,
    cancellation: Cancellation,
}

impl<T: Send + 'static> JoinTask<T> {
    /// 启动具名任务，异常也会唤醒界面；创建失败保留系统错误。
    pub(crate) fn spawn(
        name: &str,
        wake: Option<rune::Waker>,
        operation: impl FnOnce(Cancellation) -> T + Send + 'static,
    ) -> io::Result<Self> {
        let cancellation = Cancellation::default();
        let token = cancellation.clone();
        let worker = spawn_worker(name, wake, move || operation(token))?;
        Ok(Self {
            worker: Some(worker),
            cancellation,
        })
    }

    /// 仅回收已经退出的线程。线程内发出的唤醒可能早于退出，宿主仍持有任务时须安排后续轮询。
    pub(crate) fn try_join(&mut self) -> Option<Result<T, TaskPanicked>> {
        if !self.worker.as_ref()?.is_finished() {
            return None;
        }
        Some(self.worker.take()?.join().map_err(|_| TaskPanicked))
    }

    /// 保留任务所有权并发出协作取消，不在 UI 线程等待。
    pub(crate) fn cancel(&self) {
        self.cancellation.cancel();
    }
}

impl<T> Drop for JoinTask<T> {
    /// 宿主销毁时通知可取消任务停止，不阻塞界面线程。
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

#[cfg(test)]
#[path = "../tests/unit/task.rs"]
mod tests;
