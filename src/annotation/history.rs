//! 在固定预算内保留撤销历史：最近记录驻留内存，较旧记录写入少量匿名临时文件；
//! 超出预算时丢弃最旧记录并保留当前文档状态。

use std::collections::VecDeque;
use std::fs::File;
use std::sync::{Arc, mpsc};

use rune::Waker;

use super::Undo;

// 正常转存后，撤销和重做各自驻留内存中的估算载荷目标。
const RESIDENT_LIMIT: usize = 16 * 1024 * 1024;
// 转存失败或滞后时的驻留硬上限；超过后丢弃最旧记录，避免无限占用内存。
const RESIDENT_HARD_LIMIT: usize = 32 * 1024 * 1024;
// 每个方向在匿名临时文件中保留的记录载荷上限。
const DISK_LIMIT: u64 = 64 * 1024 * 1024;
// 单个匿名临时文件的目标上限，控制同时打开的文件数和单次清理范围。
const SEGMENT_LIMIT: u64 = 16 * 1024 * 1024;
const MAX_SPILL_BATCH: usize = 128;
const DEGRADED_NOTICE: &str = "标注历史超出上限，较早的撤销/重做记录已清理；当前标注不受影响";
mod record;
#[cfg(test)]
#[path = "../../tests/unit/annotation/history.rs"]
mod tests;

use crate::task::Cancellation;
#[cfg(test)]
use record::read_record;
use record::{Spilled, read_record_cancellable, spill};

/// 驻留记录的稳定编号、共享载荷及内存估算。
struct Resident {
    id: u64,
    entry: Arc<Undo>,
    bytes: usize,
}

/// 同一匿名临时文件内连续追加的记录；按创建顺序保留旧段到新段。
struct Segment {
    file: Arc<File>,
    end: u64,
    count: usize,
    /// 物理文件长度的保守上界，可能包含未提交或已截断的尾部。
    bytes: u64,
}

/// 正在转存的历史前缀及追加目标，用于检查后台结果是否仍适用。
struct Pending {
    first_id: u64,
    target: Option<Arc<File>>,
    start: u64,
    receiver: mpsc::Receiver<Result<Spilled, String>>,
}

/// 待读取与空栈明确区分，调用方不能在读取完成前推进文档。
pub(super) enum Pop {
    Ready(Undo),
    Empty,
    Pending,
}

struct Reading {
    version: u64,
    receiver: mpsc::Receiver<Result<(Undo, u64), String>>,
    cancel: Cancellation,
}

impl Drop for Reading {
    /// 历史销毁或清空时停止尚未完成的读盘和解码。
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// 最近记录在内存、较旧记录在少量临时文件中的栈；后台转存完成后再释放内存副本。
pub(super) struct History {
    recent: VecDeque<Resident>,
    resident_bytes: usize,
    resident_limit: usize,
    resident_hard_limit: usize,
    next_id: u64,
    segments: VecDeque<Segment>,
    disk_bytes: u64,
    disk_limit: u64,
    segment_limit: u64,
    disk_count: usize,
    pending: Option<Pending>,
    version: u64,
    reading: Option<Reading>,
    read_result: Option<Result<(Undo, u64), String>>,
    error: Option<String>,
    degraded: bool,
    #[cfg(test)]
    fail_next_write: bool,
    #[cfg(test)]
    write_gate: Option<Arc<std::sync::Barrier>>,
    #[cfg(test)]
    read_gate: Option<mpsc::Receiver<()>>,
}

impl Default for History {
    /// 使用标准内存、磁盘预算创建空历史。
    fn default() -> Self {
        Self::with_limit(RESIDENT_LIMIT)
    }
}

impl History {
    /// 创建指定内存目标预算的空历史，硬上限和磁盘预算使用默认值；临时文件在首次转存时才创建。
    pub(super) fn with_limit(limit: usize) -> Self {
        Self::with_limits(limit, RESIDENT_HARD_LIMIT, DISK_LIMIT, SEGMENT_LIMIT)
    }

    /// 创建指定各项预算的空历史，供默认构造和测试复用。
    fn with_limits(
        resident_limit: usize,
        resident_hard_limit: usize,
        disk_limit: u64,
        segment_limit: u64,
    ) -> Self {
        Self {
            recent: VecDeque::new(),
            resident_bytes: 0,
            resident_limit,
            resident_hard_limit,
            next_id: 0,
            segments: VecDeque::new(),
            disk_bytes: 0,
            disk_limit,
            segment_limit,
            disk_count: 0,
            pending: None,
            version: 0,
            reading: None,
            read_result: None,
            error: None,
            degraded: false,
            #[cfg(test)]
            fail_next_write: false,
            #[cfg(test)]
            write_gate: None,
            #[cfg(test)]
            read_gate: None,
        }
    }

    /// 检查内存和磁盘两部分是否都没有记录。
    pub fn is_empty(&self) -> bool {
        self.recent.is_empty() && self.disk_count == 0
    }

    #[cfg(test)]
    /// 返回最近一次转存错误，供测试判断；出错记录仍按预算保留。
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// 返回需要展示给用户的转存错误或降级提示。
    pub fn notice(&self) -> Option<&str> {
        self.error
            .as_deref()
            .or_else(|| self.degraded.then_some(DEGRADED_NOTICE))
    }

    #[cfg(test)]
    /// 查看最新驻留记录，供测试检查而不弹出历史。
    pub fn last(&self) -> Option<&Undo> {
        self.recent.back().map(|resident| resident.entry.as_ref())
    }

    #[cfg(test)]
    /// 判断后台转存是否已完成。
    pub fn settled(&self) -> bool {
        self.pending.is_none()
    }

    #[cfg(test)]
    /// 返回已提交到磁盘的记录数量。
    pub fn spilled_count(&self) -> usize {
        self.disk_count
    }

    #[cfg(test)]
    /// 返回磁盘记录占用的保守上界。
    pub fn spilled_bytes(&self) -> u64 {
        self.disk_bytes
    }

    #[cfg(test)]
    /// 返回最新磁盘记录的结束偏移。
    pub fn disk_end(&self) -> u64 {
        self.segments.back().map_or(0, |segment| segment.end)
    }

    #[cfg(test)]
    /// 返回当前打开的匿名临时文件数量。
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    #[cfg(test)]
    /// 判断历史是否因预算清理过旧记录。
    pub fn degraded(&self) -> bool {
        self.degraded
    }

    #[cfg(test)]
    /// 让下次转存模拟写入失败，验证内存历史不会丢失。
    pub fn fail_next_spill(&mut self) {
        self.fail_next_write = true;
    }

    #[cfg(test)]
    /// 使用自定义硬上限和磁盘预算，验证淘汰与降级行为。
    pub fn with_budgets(limit: usize, hard_limit: usize, disk_limit: u64) -> Self {
        let segment_limit = (disk_limit / 2).clamp(1, SEGMENT_LIMIT);
        Self::with_limits(limit, hard_limit, disk_limit, segment_limit)
    }

    #[cfg(test)]
    /// 暂停下一次磁盘读取，用于验证 UI 返回及编辑作废，不依赖磁盘速度。
    pub(super) fn hold_read_for_test(&mut self) -> mpsc::Sender<()> {
        let (release, wait) = mpsc::channel();
        self.read_gate = Some(wait);
        release
    }

    /// 清空历史并保留预算；旧后台任务不再能提交到此历史。
    pub fn clear(&mut self) {
        *self = Self::with_limits(
            self.resident_limit,
            self.resident_hard_limit,
            self.disk_limit,
            self.segment_limit,
        );
    }

    /// 压入记录并按需后台转存；新编辑会允许重试此前的转存失败。
    pub fn push(&mut self, entry: Undo, wake: Option<Waker>) {
        self.poll(wake.clone());
        self.invalidate_read();
        let bytes = entry.resident_bytes();
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.resident_bytes = self.resident_bytes.saturating_add(bytes);
        self.recent.push_back(Resident {
            id,
            entry: Arc::new(entry),
            bytes,
        });
        // 后续编辑触发重试此前的临时文件失败。
        self.error = None;
        self.start_if_needed(wake);
        self.enforce_resident_limit();
    }

    /// 内存记录立即返回，磁盘记录按需后台读取；结果校验完成前不移动栈位置。
    pub fn pop(&mut self, wake: Option<Waker>) -> Result<Pop, String> {
        self.poll(wake.clone());
        if let Some(resident) = self.recent.pop_back() {
            self.invalidate_read();
            self.resident_bytes = self.resident_bytes.saturating_sub(resident.bytes);
            let entry = Arc::try_unwrap(resident.entry).unwrap_or_else(|entry| (*entry).clone());
            self.start_if_needed(wake);
            self.reset_notice_if_empty();
            return Ok(Pop::Ready(entry));
        }
        if self.disk_count == 0 {
            return Ok(Pop::Empty);
        }
        if let Some(result) = self.read_result.take() {
            let (entry, start) = result?;
            let segment = self.segments.back_mut().ok_or("撤销记录临时文件丢失")?;
            debug_assert!(segment.count > 0);
            segment.end = start;
            segment.count = segment.count.saturating_sub(1);
            self.disk_count = self.disk_count.saturating_sub(1);
            if segment.count == 0 {
                let segment = self.segments.pop_back().expect("count checked");
                self.disk_bytes = self.disk_bytes.saturating_sub(segment.bytes);
            }
            self.invalidate_read();
            self.reset_notice_if_empty();
            return Ok(Pop::Ready(entry));
        }
        if self.reading.is_none() {
            let segment = self.segments.back().ok_or("撤销记录临时文件丢失")?;
            let file = Arc::clone(&segment.file);
            let end = segment.end;
            let (sender, receiver) = mpsc::channel();
            let cancel = Cancellation::default();
            let worker_cancel = cancel.clone();
            #[cfg(test)]
            let gate = self.read_gate.take();
            std::thread::Builder::new()
                .name("marking-history-read".into())
                .spawn(move || {
                    let result = std::panic::catch_unwind(|| {
                        #[cfg(test)]
                        if let Some(gate) = gate {
                            gate.recv_timeout(std::time::Duration::from_secs(10))
                                .map_err(|error| error.to_string())?;
                        }
                        read_record_cancellable(&file, end, Some(&worker_cancel))
                    })
                    .unwrap_or_else(|_| Err("撤销记录读取任务异常".into()));
                    drop(file);
                    let _ = sender.send(result);
                    if let Some(wake) = wake {
                        wake();
                    }
                })
                .map_err(|error| format!("无法启动标注历史读取：{error}"))?;
            self.reading = Some(Reading {
                version: self.version,
                receiver,
                cancel,
            });
        }
        Ok(Pop::Pending)
    }

    /// 栈变化作废旧读取结果；保留在途接收端直到回收，避免反复编辑堆积线程。
    fn invalidate_read(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.read_result = None;
        if let Some(reading) = &self.reading {
            reading.cancel.cancel();
        }
    }

    /// 读取不提交文档，仅把仍属于当前栈的结果交给下一次 pop。
    fn poll_read(&mut self) -> bool {
        let Some(reading) = &self.reading else {
            return false;
        };
        let result = match reading.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Err("撤销记录读取任务已中断".into()),
        };
        if reading.version == self.version {
            self.read_result = Some(result);
        }
        self.reading = None;
        true
    }

    /// 读写均须轮询，不因其中一项完成而跳过另一项。
    pub fn poll(&mut self, wake: Option<Waker>) -> bool {
        self.poll_spill(wake) | self.poll_read()
    }

    /// 非阻塞接收转存结果；仅在处理了已完成或中断的任务时返回真。
    fn poll_spill(&mut self, wake: Option<Waker>) -> bool {
        let Some(pending) = self.pending.take() else {
            self.start_if_needed(wake);
            return false;
        };
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                self.pending = Some(pending);
                return false;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err("撤销记录转存任务已中断".into()),
        };
        match result {
            Ok(spilled) => self.commit_spill(spilled),
            Err(error) => {
                let still_applies = self
                    .recent
                    .front()
                    .is_some_and(|entry| entry.id == pending.first_id);
                self.cleanup_pending(&pending);
                // 后台任务已结束，立即把转存失败后的驻留量收回到硬上限。
                self.enforce_resident_limit();
                // 后台写入期间撤销、清空或清理可能改变历史，只为仍匹配的前缀报错。
                if still_applies {
                    self.error = Some(if self.degraded {
                        format!("标注历史暂存失败：{error}；较早的撤销/重做记录已清理")
                    } else {
                        format!("标注历史暂存失败，记录仍保留在内存中：{error}")
                    });
                }
            }
        }
        self.start_if_needed(wake);
        true
    }

    /// 提交仍位于栈最前面的转存前缀；追加目标已失效时整批结果作废。
    fn commit_spill(&mut self, spilled: Spilled) {
        let append = spilled.start > 0;
        if append {
            let matches = self.segments.back().is_some_and(|segment| {
                Arc::ptr_eq(&segment.file, &spilled.file) && segment.end == spilled.start
            });
            if !matches {
                return;
            }
        }
        let mut committed = 0usize;
        let mut end = spilled.start;
        for &(id, record_end) in &spilled.records {
            if self.recent.front().map(|entry| entry.id) != Some(id) {
                break;
            }
            let resident = self.recent.pop_front().expect("front checked");
            self.resident_bytes = self.resident_bytes.saturating_sub(resident.bytes);
            self.disk_count += 1;
            committed += 1;
            end = record_end;
        }
        if committed == 0 {
            if append {
                let _ = spilled.file.set_len(spilled.start);
            }
            return;
        }
        // 未提交的尾部不再可达；即使截断失败也只留下一个受批次大小限制的孤立尾部。
        let _ = spilled.file.set_len(end);
        if append {
            let segment = self.segments.back_mut().expect("target checked");
            segment.end = end;
            segment.count += committed;
            let previous = segment.bytes;
            segment.bytes = previous.max(spilled.len);
            self.disk_bytes = self
                .disk_bytes
                .saturating_add(segment.bytes.saturating_sub(previous));
        } else {
            self.segments.push_back(Segment {
                file: spilled.file,
                end,
                count: committed,
                bytes: spilled.len,
            });
            self.disk_bytes = self.disk_bytes.saturating_add(spilled.len);
        }
        self.invalidate_read();
        self.enforce_disk_limit();
    }

    /// 后台任务失败时截掉追加到现有分段末尾的不完整数据。
    fn cleanup_pending(&self, pending: &Pending) {
        let Some(target) = &pending.target else {
            return;
        };
        let matches = self.segments.back().is_some_and(|segment| {
            Arc::ptr_eq(&segment.file, target) && segment.end == pending.start
        });
        if matches {
            let _ = target.set_len(pending.start);
        }
    }

    /// 后台任务滞后或持续失败时按硬上限淘汰最旧记录，并保持历史前缀连续。
    fn enforce_resident_limit(&mut self) {
        let allowance = if self.pending.is_some() {
            self.resident_hard_limit
                .saturating_add(usize::try_from(self.segment_limit).unwrap_or(usize::MAX))
        } else {
            self.resident_hard_limit
        };
        if self.resident_bytes <= allowance {
            return;
        }
        // 磁盘记录比驻留记录更旧；保留它们再删驻留前缀会在历史链中间留下缺口。
        if self.disk_count != 0 {
            self.segments.clear();
            self.disk_bytes = 0;
            self.disk_count = 0;
            self.degraded = true;
            self.invalidate_read();
        }
        while self.resident_bytes > self.resident_hard_limit {
            let Some(resident) = self.recent.pop_front() else {
                break;
            };
            self.resident_bytes = self.resident_bytes.saturating_sub(resident.bytes);
            self.degraded = true;
        }
    }

    /// 按段淘汰最旧磁盘记录；至少保留最新分段，避免一次大编辑后完全没有历史。
    fn enforce_disk_limit(&mut self) {
        while self.disk_bytes > self.disk_limit && self.segments.len() > 1 {
            let oldest = self.segments.pop_front().expect("length checked");
            self.disk_bytes = self.disk_bytes.saturating_sub(oldest.bytes);
            self.disk_count = self.disk_count.saturating_sub(oldest.count);
            self.degraded = true;
        }
    }

    /// 所有记录消费完后清掉已经不再适用的失败或降级提示。
    fn reset_notice_if_empty(&mut self) {
        if self.is_empty() {
            self.error = None;
            self.degraded = false;
        }
    }

    /// 超出预算且无待处理任务或错误时，启动有界的旧记录转存任务。
    fn start_if_needed(&mut self, wake: Option<Waker>) {
        if self.pending.is_some()
            || self.error.is_some()
            || self.resident_bytes <= self.resident_limit
        {
            return;
        }
        let Some(front) = self.recent.front() else {
            return;
        };
        let first_id = front.id;
        // 优先追加到当前临时文件；写满后再创建新段，避免小记录产生大量打开的文件。
        let (file, start, room) = match self.segments.back() {
            Some(segment) if segment.bytes < self.segment_limit => (
                Some(Arc::clone(&segment.file)),
                segment.end,
                self.segment_limit - segment.bytes,
            ),
            _ => (None, 0, self.segment_limit),
        };
        let target = file.clone();
        let mut selected_bytes = 0usize;
        let mut entries = Vec::new();
        // 优先转存最旧记录，保留最新记录供立即撤销，并限制单次后台任务的工作量。
        for resident in self.recent.iter().take(MAX_SPILL_BATCH) {
            entries.push((resident.id, Arc::clone(&resident.entry)));
            selected_bytes = selected_bytes.saturating_add(resident.bytes);
            if selected_bytes as u64 >= room
                || self.resident_bytes.saturating_sub(selected_bytes) <= self.resident_limit
            {
                break;
            }
        }
        #[cfg(test)]
        let fail = std::mem::take(&mut self.fail_next_write);
        #[cfg(test)]
        let gate = self.write_gate.take();
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("marking-history".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| {
                    #[cfg(test)]
                    if fail {
                        return Err("模拟磁盘错误".into());
                    }
                    #[cfg(test)]
                    if let Some(gate) = gate {
                        gate.wait();
                    }
                    spill(file, start, &entries)
                })
                .unwrap_or_else(|_| Err("撤销记录转存任务异常".into()));
                let _ = sender.send(result);
                if let Some(wake) = wake {
                    wake();
                }
            });
        match spawned {
            Ok(_) => {
                self.pending = Some(Pending {
                    first_id,
                    target,
                    start,
                    receiver,
                })
            }
            Err(error) => self.error = Some(format!("无法启动标注历史暂存：{error}")),
        }
    }
}
