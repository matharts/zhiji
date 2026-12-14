//! 跨线程共享的下载进度采样与毒锁安全槽位。

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use super::DownloadActivity;

#[derive(Default)]
pub(super) struct DownloadSample {
    pub(super) percent: Option<u8>,
    pub(super) activity: DownloadActivity,
    failure_detail: Option<String>,
    marks: VecDeque<(Instant, u64)>,
    received: u64,
}

impl DownloadSample {
    pub(super) fn record(&mut self, now: Instant, received: u64, total: Option<u64>) {
        if received < self.received {
            self.marks.clear();
        }
        self.received = received;
        let percent = total.map(|total| (received * 100 / total) as u8);
        self.percent = percent;
        self.activity = DownloadActivity::Starting;
        if self
            .marks
            .back()
            .is_some_and(|(t, _)| now.duration_since(*t) < Duration::from_millis(250))
        {
            return;
        }
        while self
            .marks
            .get(1)
            .is_some_and(|(t, _)| now.duration_since(*t) >= Duration::from_secs(5))
        {
            self.marks.pop_front();
        }
        self.marks.push_back((now, received));
    }

    pub(super) fn activity_at(&self, now: Instant) -> DownloadActivity {
        if self.activity != DownloadActivity::Starting {
            return self.activity;
        }
        let Some((at, bytes)) = self
            .marks
            .iter()
            .find(|(at, _)| now.duration_since(*at) <= Duration::from_secs(6))
        else {
            return DownloadActivity::Starting;
        };
        let elapsed = now.duration_since(*at);
        if elapsed < Duration::from_secs(1) {
            return DownloadActivity::Starting;
        }
        DownloadActivity::Receiving(((self.received - bytes) as f64 / elapsed.as_secs_f64()) as u64)
    }
}

/// 跨线程共享的下载进度与失败详情槽位；即便工作线程异常退出也不触发主线程毒锁崩溃。
#[derive(Clone, Default)]
pub(super) struct ProgressSlot(Arc<Mutex<DownloadSample>>);

impl ProgressSlot {
    pub(super) fn new(percent: Option<u8>) -> Self {
        Self(Arc::new(Mutex::new(DownloadSample {
            percent,
            ..Default::default()
        })))
    }

    fn lock(&self) -> MutexGuard<'_, DownloadSample> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn set_activity(&self, activity: DownloadActivity) {
        self.lock().activity = activity;
    }

    pub(super) fn set_failure_detail(&self, detail: impl Into<String>) {
        self.lock().failure_detail = Some(detail.into());
    }

    pub(super) fn failure_detail(&self) -> Option<String> {
        self.lock().failure_detail.clone()
    }

    pub(super) fn record(&self, now: Instant, received: u64, total: Option<u64>) {
        self.lock().record(now, received, total);
    }

    pub(super) fn enter_reconnecting(&self, now: Instant, received: u64, total: Option<u64>) {
        let mut sample = self.lock();
        if received < sample.received {
            sample.record(now, received, total);
        }
        sample.activity = DownloadActivity::Reconnecting;
    }

    pub(super) fn fail_size_mismatch(&self) {
        let mut sample = self.lock();
        sample.activity = DownloadActivity::CheckingSize;
        sample.failure_detail = Some("下载内容不完整或与签名清单的长度不符".into());
    }

    pub(super) fn snapshot_at(&self, now: Instant) -> (Option<u8>, DownloadActivity) {
        let sample = self.lock();
        (sample.percent, sample.activity_at(now))
    }

    #[cfg(test)]
    pub(super) fn percent(&self) -> Option<u8> {
        self.lock().percent
    }
}
