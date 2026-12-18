use super::record::{read_exact_at, read_record, write_all_at};
use super::*;
use crate::annotation::{Ink, Mark, MarkKind, Weight};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Barrier, Mutex};
use std::time::{Duration, Instant};

/// 测试专用转存后端：在真实临时文件读写前按需注入单次失败、写屏障或读门控。
struct TestSpill {
    fail_next_write: AtomicBool,
    write_gate: Mutex<Option<Arc<Barrier>>>,
    read_gate: Mutex<Option<mpsc::Receiver<()>>>,
}

impl TestSpill {
    /// 构造下一次转存返回模拟磁盘错误的后端；消费一次后自动回退到正常磁盘读写。
    fn fail_next() -> Self {
        Self {
            fail_next_write: AtomicBool::new(true),
            write_gate: Mutex::new(None),
            read_gate: Mutex::new(None),
        }
    }

    /// 构造下一次转存在写入前等待屏障的后端。
    fn with_write_gate(gate: Arc<Barrier>) -> Self {
        Self {
            fail_next_write: AtomicBool::new(false),
            write_gate: Mutex::new(Some(gate)),
            read_gate: Mutex::new(None),
        }
    }

    /// 构造下一次磁盘读取在读盘前等待通道放行的后端。
    fn with_read_gate(gate: mpsc::Receiver<()>) -> Self {
        Self {
            fail_next_write: AtomicBool::new(false),
            write_gate: Mutex::new(None),
            read_gate: Mutex::new(Some(gate)),
        }
    }
}

impl SpillBackend for TestSpill {
    fn spill(
        &self,
        file: Option<Arc<File>>,
        start: u64,
        entries: &[(u64, Arc<Undo>)],
    ) -> Result<Spilled, String> {
        if self.fail_next_write.swap(false, Ordering::AcqRel) {
            return Err("模拟磁盘错误".into());
        }
        let gate = self
            .write_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(gate) = gate {
            gate.wait();
        }
        DiskSpill.spill(file, start, entries)
    }

    fn read_record(
        &self,
        file: &File,
        end: u64,
        cancel: Option<&Cancellation>,
    ) -> Result<(Undo, u64), String> {
        let gate = self
            .read_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(gate) = gate {
            gate.recv_timeout(Duration::from_secs(10))
                .map_err(|error| error.to_string())?;
        }
        DiskSpill.read_record(file, end, cancel)
    }
}

impl History {
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn last(&self) -> Option<&Undo> {
        self.recent.back().map(|resident| resident.entry.as_ref())
    }
    pub fn settled(&self) -> bool {
        self.pending.is_none()
    }
    pub fn spilled_count(&self) -> usize {
        self.disk_count
    }
    pub fn spilled_bytes(&self) -> u64 {
        self.disk_bytes
    }
    pub fn disk_end(&self) -> u64 {
        self.segments.back().map_or(0, |segment| segment.end)
    }
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }
    pub fn degraded(&self) -> bool {
        self.degraded
    }
    pub fn fail_next_spill(&mut self) {
        self.backend = Arc::new(TestSpill::fail_next());
    }
    pub fn with_budgets(limit: usize, hard_limit: usize, disk_limit: u64) -> Self {
        let segment_limit = (disk_limit / 2).clamp(1, SEGMENT_LIMIT);
        Self::with_limits(limit, hard_limit, disk_limit, segment_limit)
    }
    pub(in crate::annotation) fn hold_read_for_test(&mut self) -> mpsc::Sender<()> {
        let (release, wait) = mpsc::channel();
        self.backend = Arc::new(TestSpill::with_read_gate(wait));
        release
    }
    fn hold_write_for_test(&mut self, gate: Arc<Barrier>) {
        self.backend = Arc::new(TestSpill::with_write_gate(gate));
    }
}

/// 构造可按编号核对的历史记录。
fn entry(index: usize) -> Undo {
    Undo::Changed {
        index,
        before: Mark {
            ink: Ink::Blue,
            weight: Weight::Medium,
            stroke_width: 2.5,
            kind: MarkKind::Pen(
                (0..600)
                    .map(|i| [index as f32 + i as f32 * 0.125, 30.0 + i as f32 * 0.25])
                    .collect(),
            ),
        },
    }
}

/// 构造固定约 1 MiB 的独立历史载荷，用于观察资源增长。
fn megabyte_entry(index: usize) -> Undo {
    Undo::PathChanged {
        index,
        xor: vec![(index & 0xff) as u8; 1024 * 1024],
        stroke_xor: 0,
    }
}

/// 在有界等待中轮询历史，直到后台转存完成。
fn settle(history: &mut History) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        history.poll(None);
        assert!(Instant::now() < deadline, "history spill timed out");
        if history.pending.is_none()
            && (history.resident_bytes <= history.resident_limit
                || history.error.is_some()
                || history.degraded)
        {
            break;
        }
        std::thread::yield_now();
    }
}

/// 旧往返断言等待真实异步结果；非阻塞语义另由受控读取测试验证。
fn pop(history: &mut History) -> Result<Option<Undo>, String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match history.pop(None)? {
            Pop::Ready(entry) => return Ok(Some(entry)),
            Pop::Empty => return Ok(None),
            Pop::Pending => {
                assert!(Instant::now() < deadline, "历史读取未完成");
                std::thread::yield_now();
            }
        }
    }
}

#[test]
/// 被阻塞的读取立即返回 Pending，重复请求不前进历史也不创建新线程。
fn disk_read_does_not_block_or_advance_the_stack() {
    let mut history = History::with_limit(0);
    history.push(entry(1), None);
    settle(&mut history);
    let end = history.disk_end();
    let release = history.hold_read_for_test();
    for _ in 0..20 {
        assert!(matches!(history.pop(None).unwrap(), Pop::Pending));
        assert_eq!(history.disk_end(), end);
        assert_eq!(history.disk_count, 1);
    }
    release.send(()).unwrap();
    assert_eq!(pop(&mut history).unwrap(), Some(entry(1)));
    assert!(history.is_empty());
}

#[test]
/// 清空历史立即发出取消信号，旧读取不能影响新的空栈。
fn clearing_history_cancels_an_inflight_read() {
    let mut history = History::with_limit(0);
    history.push(entry(1), None);
    settle(&mut history);
    let release = history.hold_read_for_test();
    assert!(matches!(history.pop(None).unwrap(), Pop::Pending));
    let cancel = history.reading.as_ref().unwrap().cancel.clone();
    history.clear();
    assert!(cancel.is_cancelled());
    assert!(history.is_empty());
    release.send(()).unwrap();
}
#[test]
/// 读取期间的新记录优先出栈，旧读取结果不能重复消费或覆盖新栈顶。
fn edits_during_disk_read_invalidate_the_old_result() {
    let mut history = History::with_limit(0);
    history.push(entry(1), None);
    settle(&mut history);
    let release = history.hold_read_for_test();
    assert!(matches!(history.pop(None).unwrap(), Pop::Pending));
    history.resident_limit = usize::MAX;
    history.push(entry(2), None);
    assert_eq!(pop(&mut history).unwrap(), Some(entry(2)));
    release.send(()).unwrap();
    assert_eq!(pop(&mut history).unwrap(), Some(entry(1)));
    assert!(history.is_empty());
}

#[test]
/// 验证转存不丢记录，并按栈顺序逆向读取。
fn spill_preserves_every_entry_and_reverse_order() {
    let mut history = History::with_limit(2_000);
    let expected: Vec<_> = (0..24).map(entry).collect();
    for item in &expected {
        history.push(item.clone(), None);
    }
    settle(&mut history);
    assert!(history.disk_count > 0);
    assert!(history.resident_bytes <= history.resident_limit);
    for item in expected.into_iter().rev() {
        assert_eq!(pop(&mut history).unwrap(), Some(item));
    }
    assert!(history.is_empty());
}

#[test]
/// 验证所有撤销记录变体可通过磁盘转存往返。
fn all_undo_variants_round_trip_through_spill() {
    let mark = |kind| Mark {
        ink: Ink::Blue,
        weight: Weight::Thick,
        stroke_width: 4.0,
        kind,
    };
    let a = [10.25, 25.5];
    let b = [30.75, 45.125];
    let variants = vec![
        Undo::Added(1),
        Undo::Changed {
            index: 1,
            before: mark(MarkKind::Pen(vec![a, b])),
        },
        Undo::PathChanged {
            index: 1,
            xor: vec![0, 127, 128, 255],
            stroke_xor: 0x89abcdef,
        },
        Undo::Removed {
            index: 1,
            mark: mark(MarkKind::Text {
                origin: a,
                value: "紫微 ✨ A".repeat(400),
                size: 18.0,
            }),
        },
        Undo::Cleared(vec![
            mark(MarkKind::Highlighter(vec![a, b])),
            mark(MarkKind::Line(a, b)),
            mark(MarkKind::Arrow(a, b)),
            mark(MarkKind::Rectangle(a, b)),
            mark(MarkKind::Ellipse(a, b)),
        ]),
        Undo::Reordered { from: 2, to: 0 },
    ];
    let mut history = History::with_limit(0);
    for value in &variants {
        history.push(value.clone(), None);
    }
    settle(&mut history);
    assert_eq!(history.disk_count, variants.len());
    for expected in variants.into_iter().rev() {
        assert_eq!(pop(&mut history).unwrap(), Some(expected));
    }
}

#[test]
/// 验证超出默认内存预算的大载荷会被转存。
fn default_budget_spills_large_history_payloads() {
    let mut history = History::default();
    for index in 0..5 {
        history.push(
            Undo::PathChanged {
                index,
                xor: vec![index as u8; 5 * 1024 * 1024],
                stroke_xor: 0,
            },
            None,
        );
    }
    settle(&mut history);
    assert!(history.disk_count > 0);
    assert!(history.resident_bytes <= RESIDENT_LIMIT);
    for index in (0..5).rev() {
        let Undo::PathChanged {
            index: actual, xor, ..
        } = pop(&mut history).unwrap().unwrap()
        else {
            panic!("wrong undo variant")
        };
        assert_eq!(actual, index);
        assert_eq!(xor.len(), 5 * 1024 * 1024);
        assert!(xor.iter().all(|value| *value == index as u8));
    }
    assert!(history.is_empty());
}

#[test]
/// 验证快速压栈弹栈与纯内存参考栈一致。
fn rapid_push_and_pop_matches_an_in_memory_stack() {
    let mut history = History::with_limit(256);
    let mut reference = Vec::new();
    let mut random = 0x4312_9876u32;
    for index in 0..500 {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        if random.is_multiple_of(4) && !reference.is_empty() {
            assert_eq!(pop(&mut history).unwrap(), reference.pop());
        } else {
            let value = entry(index);
            history.push(value.clone(), None);
            reference.push(value);
        }
    }
    settle(&mut history);
    while let Some(expected) = reference.pop() {
        assert_eq!(pop(&mut history).unwrap(), Some(expected));
    }
    assert!(history.is_empty());
}

#[test]
/// 验证转存期间撤销不会使晚到结果重新引入旧记录。
fn undo_during_spill_cannot_reintroduce_an_old_entry() {
    let mut history = History::with_limit(0);
    let gate = Arc::new(Barrier::new(2));
    history.hold_write_for_test(Arc::clone(&gate));
    let first = entry(1);
    let second = entry(2);
    history.push(first.clone(), None);
    assert_eq!(pop(&mut history).unwrap(), Some(first));
    history.push(second.clone(), None);
    gate.wait();
    settle(&mut history);
    assert_eq!(pop(&mut history).unwrap(), Some(second));
    assert!(history.is_empty());
}

#[test]
/// 验证读取已转存历史与新转存交错时栈仍一致。
fn undoing_spilled_entries_while_a_new_spill_runs_keeps_the_stack_consistent() {
    let mut history = History::with_limit(0);
    let first = entry(1);
    let second = entry(2);
    let third = entry(3);
    history.push(first.clone(), None);
    settle(&mut history);
    let gate = Arc::new(Barrier::new(2));
    history.hold_write_for_test(Arc::clone(&gate));
    history.push(second.clone(), None);
    assert_eq!(pop(&mut history).unwrap(), Some(second));
    assert_eq!(pop(&mut history).unwrap(), Some(first));
    history.push(third.clone(), None);
    gate.wait();
    settle(&mut history);
    assert_eq!(pop(&mut history).unwrap(), Some(third));
    assert!(history.is_empty());
}

#[test]
/// 验证磁盘写入失败后内存副本仍可撤销。
fn failed_write_keeps_the_memory_copy_undoable() {
    let mut history = History::with_limit(0);
    history.fail_next_spill();
    let expected = entry(3);
    history.push(expected.clone(), None);
    settle(&mut history);
    assert!(history.error().is_some());
    assert_eq!(pop(&mut history).unwrap(), Some(expected));
    assert!(history.is_empty());
}

#[test]
/// 验证转存损坏会报告错误而不推进或丢弃历史。
fn damaged_spill_is_reported_without_discarding_the_history() {
    let mut history = History::with_limit(0);
    let expected = entry(4);
    history.push(expected.clone(), None);
    settle(&mut history);
    let file = history.segments.back().unwrap().file.clone();
    let mut original = [0u8; 1];
    read_exact_at(&file, &mut original, 0).unwrap();
    write_all_at(&file, &[original[0] ^ 1], 0).unwrap();
    assert!(pop(&mut history).is_err());
    assert!(!history.is_empty());
    write_all_at(&history.segments.back().unwrap().file, &original, 0).unwrap();
    assert_eq!(pop(&mut history).unwrap(), Some(expected));
    assert!(history.is_empty());
}

#[test]
/// 验证转存保留浮点位模式，并释放匿名临时文件。
fn spill_preserves_float_bits_and_releases_its_temporary_file() {
    let mut bits = 0x1234_5678u32;
    let points: Vec<_> = (0..2_000)
        .map(|_| {
            bits = bits.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = f32::from_bits(bits);
            bits = bits.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            [x, f32::from_bits(bits)]
        })
        .collect();
    let expected: Vec<_> = points.iter().map(|point| point.map(f32::to_bits)).collect();
    let mark = Mark {
        ink: Ink::Red,
        weight: Weight::Medium,
        stroke_width: -0.0,
        kind: MarkKind::Pen(points),
    };
    let mut history = History::with_limit(0);
    history.push(
        Undo::Changed {
            index: 0,
            before: mark,
        },
        None,
    );
    settle(&mut history);
    let file = Arc::downgrade(&history.segments.back().unwrap().file);
    let Undo::Changed { before, .. } = pop(&mut history).unwrap().unwrap() else {
        panic!("wrong undo variant")
    };
    assert_eq!(before.stroke_width.to_bits(), (-0.0f32).to_bits());
    let MarkKind::Pen(points) = before.kind else {
        panic!("wrong mark variant")
    };
    assert_eq!(
        points
            .iter()
            .map(|point| point.map(f32::to_bits))
            .collect::<Vec<_>>(),
        expected
    );
    // 最后一条记录读完后，分段文件立即释放。
    assert!(file.upgrade().is_none());
    history.clear();
    assert!(history.is_empty());
}

#[test]
/// 持续写入失败达到硬上限后丢弃最旧记录，但仍保留最近撤销能力。
fn persistent_write_failure_drops_oldest_records_at_the_memory_limit() {
    let hard_limit = 3 * 1024 * 1024;
    let mut history = History::with_budgets(0, hard_limit, 64 * 1024 * 1024);
    for index in 0..8 {
        history.fail_next_spill();
        history.push(megabyte_entry(index), None);
        settle(&mut history);
    }
    assert!(history.resident_bytes <= hard_limit);
    assert_eq!(history.recent.len(), 2);
    assert!(history.degraded());
    assert!(history.error().is_some());
    assert!(history.notice().is_some());
    for index in (6..8).rev() {
        assert_eq!(pop(&mut history).unwrap(), Some(megabyte_entry(index)));
    }
    assert!(history.is_empty());
    assert!(history.notice().is_none());
}

#[test]
/// 磁盘预算按段淘汰最旧记录并释放对应临时文件，保留最新历史。
fn disk_budget_evicts_oldest_segments_and_releases_their_files() {
    let disk_limit = 3 * 1024 * 1024;
    let mut history = History::with_budgets(0, usize::MAX, disk_limit);
    history.push(megabyte_entry(0), None);
    settle(&mut history);
    let released = Arc::downgrade(&history.segments.back().unwrap().file);
    for index in 1..6 {
        history.push(megabyte_entry(index), None);
        settle(&mut history);
    }
    assert!(history.degraded());
    assert!(history.notice().is_some());
    assert!(history.spilled_bytes() <= disk_limit + history.segment_limit);
    assert_eq!(history.spilled_count(), 2);
    assert_eq!(history.segment_count(), 1);
    assert!(released.upgrade().is_none());
    assert_eq!(pop(&mut history).unwrap(), Some(megabyte_entry(5)));
    assert_eq!(pop(&mut history).unwrap(), Some(megabyte_entry(4)));
    assert!(history.is_empty());
}

#[test]
/// 后台转存迟到时只能提交仍在栈最前面的前缀，不能恢复已按预算清理的记录。
fn late_spill_cannot_restore_records_pruned_at_the_memory_limit() {
    let mut history = History::with_limits(0, 2 * 1024 * 1024, 64 * 1024 * 1024, 1024 * 1024);
    let gate = Arc::new(Barrier::new(2));
    history.hold_write_for_test(Arc::clone(&gate));
    for index in 0..4 {
        history.push(megabyte_entry(index), None);
    }
    assert!(history.recent.len() < 4);
    assert!(history.degraded());
    gate.wait();
    settle(&mut history);
    assert_eq!(pop(&mut history).unwrap(), Some(megabyte_entry(3)));
    assert_eq!(pop(&mut history).unwrap(), Some(megabyte_entry(2)));
    assert!(history.is_empty());
}

#[test]
/// 内存淘汰必须先移除更旧的磁盘记录，避免撤销链在中间留下无法撤销的缺口。
fn memory_pruning_removes_older_disk_records_first() {
    let mut history = History::with_limits(0, 4 * 1024 * 1024, 64 * 1024 * 1024, 1024 * 1024);
    for index in 0..2 {
        history.push(entry(index), None);
        settle(&mut history);
    }
    assert_eq!(history.spilled_count(), 2);
    for index in 0..6 {
        history.fail_next_spill();
        history.push(megabyte_entry(index), None);
        settle(&mut history);
    }
    assert!(history.degraded());
    assert_eq!(history.spilled_count(), 0);
    let mut retained = 0;
    while let Some(entry) = pop(&mut history).unwrap() {
        let Undo::PathChanged { xor, .. } = entry else {
            panic!("older disk record survived memory pruning")
        };
        assert_eq!(xor.len(), 1024 * 1024);
        retained += 1;
    }
    assert!(retained > 0);
    assert!(history.is_empty());
}

#[test]
/// 小记录复用同一分段，避免长期编辑打开大量匿名临时文件。
fn small_records_share_a_bounded_number_of_segments() {
    let mut history = History::with_limit(0);
    for index in 0..64 {
        history.push(entry(index), None);
        settle(&mut history);
    }
    assert_eq!(history.spilled_count(), 64);
    assert_eq!(history.segment_count(), 1);
}

#[test]
/// 清空历史释放全部当前与旧分段文件。
fn clearing_history_releases_every_segment() {
    let mut history = History::with_limits(0, usize::MAX, 64 * 1024 * 1024, 1);
    for index in 0..3 {
        history.push(megabyte_entry(index), None);
        settle(&mut history);
    }
    assert_eq!(history.segment_count(), 3);
    let files: Vec<_> = history
        .segments
        .iter()
        .map(|segment| Arc::downgrade(&segment.file))
        .collect();
    history.clear();
    assert!(history.is_empty());
    assert!(files.iter().all(|file| file.upgrade().is_none()));
}

#[test]
/// 历史销毁时释放全部匿名临时文件。
fn dropping_history_releases_every_segment() {
    let mut history = History::with_limits(0, usize::MAX, 64 * 1024 * 1024, 1);
    for index in 0..3 {
        history.push(megabyte_entry(index), None);
        settle(&mut history);
    }
    let files: Vec<_> = history
        .segments
        .iter()
        .map(|segment| Arc::downgrade(&segment.file))
        .collect();
    drop(history);
    assert!(files.iter().all(|file| file.upgrade().is_none()));
}

#[test]
#[ignore = "manual history spill performance measurement"]
/// 固定载荷、热缓存及单测试线程，比较同步读取成本、异步提交和完整完成耗时。
fn measure_spilled_history() {
    for count in [50_000usize, 1_000_000] {
        let source = Undo::Changed {
            index: 0,
            before: Mark {
                ink: Ink::Red,
                weight: Weight::Medium,
                stroke_width: 2.5,
                kind: MarkKind::Pen(
                    (0..count)
                        .map(|i| {
                            [
                                100.0 + (i % 300) as f32 * 0.25,
                                150.0 + (i % 170) as f32 * 0.25,
                            ]
                        })
                        .collect(),
                ),
            },
        };
        let mut reads = Vec::new();
        let mut writes = Vec::new();
        let mut blocking = Vec::new();
        let mut dispatch = Vec::new();
        for run in 0..23 {
            let mut history = History::with_limit(0);
            let start = Instant::now();
            history.push(source.clone(), None);
            settle(&mut history);
            let write = start.elapsed();
            let file = history.segments.back().unwrap().file.clone();
            let end = history.disk_end();
            let baseline = || {
                let start = Instant::now();
                let (restored, _) = read_record(&file, end).unwrap();
                let elapsed = start.elapsed();
                assert_eq!(restored, source);
                elapsed
            };
            let before = run % 2 == 0;
            let mut synchronous = before.then(baseline);
            let start = Instant::now();
            assert!(matches!(history.pop(None).unwrap(), Pop::Pending));
            let submitted = start.elapsed();
            let recovered = pop(&mut history).unwrap().unwrap();
            let read = start.elapsed();
            if !before {
                synchronous = Some(baseline());
            }
            assert_eq!(recovered, source);
            if run >= 3 {
                reads.push(read);
                writes.push(write);
                blocking.push(synchronous.unwrap());
                dispatch.push(submitted);
            }
        }
        reads.sort_unstable();
        writes.sort_unstable();
        blocking.sort_unstable();
        dispatch.sort_unstable();
        println!(
            "{count} points, warmup=3 n=20 alternating order: spill p50 {:?}; sync read p50 {:?} p95 {:?}; async dispatch p50 {:?} p95 {:?}; async completion p50 {:?} p95 {:?}",
            writes[writes.len() / 2],
            blocking[10],
            blocking[18],
            dispatch[10],
            dispatch[18],
            reads[10],
            reads[18]
        );
    }
}

#[test]
#[ignore = "manual history resource growth measurement"]
/// 分别记录正常长会话和持续写入失败时，驻留内存与磁盘的上界。
fn measure_history_resource_growth() {
    for (label, failures) in [("normal", false), ("persistent-write-failure", true)] {
        let mut history = History::default();
        let mut peak_resident = 0;
        let mut peak_disk = 0u64;
        let mut first_failure = None;
        for index in 0..96 {
            if failures {
                history.fail_next_spill();
            }
            history.push(megabyte_entry(index), None);
            settle(&mut history);
            if first_failure.is_none() && history.error().is_some() {
                first_failure = Some(history.resident_bytes);
            }
            peak_resident = peak_resident.max(history.resident_bytes);
            peak_disk = peak_disk.max(history.spilled_bytes());
        }
        println!(
            "{label}: first-failure resident={} MiB, peak resident={} MiB, peak disk={} MiB, final resident={} MiB, final disk={} MiB, retained records={}+{}, dropped={}, degraded={}",
            first_failure.unwrap_or(0) / (1024 * 1024),
            peak_resident / (1024 * 1024),
            peak_disk / (1024 * 1024),
            history.resident_bytes / (1024 * 1024),
            history.spilled_bytes() / (1024 * 1024),
            history.disk_count,
            history.recent.len(),
            history.next_id as usize - history.disk_count - history.recent.len(),
            history.degraded(),
        );
        if failures {
            assert!(peak_resident <= RESIDENT_HARD_LIMIT + 1024 * 1024);
            assert_eq!(peak_disk, 0);
            assert!(history.degraded());
        } else {
            assert!(peak_resident <= RESIDENT_LIMIT + 1024 * 1024);
            assert!(peak_disk <= DISK_LIMIT + SEGMENT_LIMIT);
            assert!(history.segment_count() <= 6);
        }
    }
}
