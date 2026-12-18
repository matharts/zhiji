//! 自动检查、后台下载和空闲重启使用不同的时钟。
use super::{Duration, Instant, Offer, UpdateStatus, Updates};

const DAY: u64 = 24 * 60 * 60;
const IDLE_SETTLE: Duration = Duration::from_secs(10);
const RETRY_WAIT: Duration = Duration::from_secs(60);

pub(crate) struct Schedule {
    interval_minutes: u16,
    last_check: Option<Instant>,
    pub(crate) last_download: u64,
    work_busy: bool,
    work_ended: Option<Instant>,
    pub(super) skipped_restart: Option<String>,
    gave_up_version: Option<String>,
    pub(super) restart_recheck: Option<Instant>,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            interval_minutes: 360,
            last_check: None,
            last_download: 0,
            work_busy: false,
            work_ended: None,
            skipped_restart: None,
            gave_up_version: None,
            restart_recheck: None,
        }
    }
}

impl Schedule {
    pub(crate) fn interval_minutes(&self) -> u16 {
        self.interval_minutes
    }

    pub(super) fn interval(&self) -> Duration {
        Duration::from_secs(u64::from(self.interval_minutes) * 60)
    }

    pub(super) fn download_delay(&self, now: u64, urgent: bool) -> Duration {
        if urgent || self.last_download == 0 || now < self.last_download {
            return Duration::ZERO;
        }
        Duration::from_secs(DAY.saturating_sub(now - self.last_download))
    }

    fn observe_work(&mut self, now: Instant, busy: bool) {
        if self.work_busy && !busy {
            self.work_ended = Some(now);
        }
        self.work_busy = busy;
    }

    fn settling_at(&self, now: Instant) -> bool {
        self.work_ended
            .is_some_and(|end| now.duration_since(end) < IDLE_SETTLE)
    }
}

impl Updates {
    pub(crate) fn set_check_interval(&mut self, minutes: u16) {
        self.schedule.interval_minutes = match minutes {
            30 | 60 | 360 | 1440 => minutes,
            _ => 360,
        };
        if let Some(last) = self.schedule.last_check {
            self.next_check = Some(last + self.schedule.interval());
            if let Some(wake) = &self.wake {
                wake();
            }
        }
    }

    pub(super) fn note_check_started(&mut self) {
        let now = Instant::now();
        self.schedule.last_check = Some(now);
        self.next_check = Some(now + self.schedule.interval());
    }

    pub(crate) fn set_auto_download(&mut self, enabled: bool) {
        if std::mem::replace(&mut self.auto_download, enabled) != enabled
            && let Some(wake) = &self.wake
        {
            wake();
        }
    }

    pub(super) fn background_download_allowed_at(&self, offer: &Offer, now_secs: u64) -> bool {
        self.automatic
            && self.auto_download
            && self
                .schedule
                .download_delay(now_secs, offer.latest_urgent.is_some())
                .is_zero()
    }

    #[cfg(test)]
    pub(super) fn background_download_allowed(&self, offer: &Offer) -> bool {
        self.background_download_allowed_at(offer, Self::now_seconds())
    }

    pub(super) fn record_download_at(&mut self, now_secs: u64) {
        self.schedule.last_download = now_secs;
    }

    #[cfg(test)]
    pub(super) fn record_download(&mut self) {
        self.record_download_at(Self::now_seconds());
    }

    pub(crate) fn observe_work(&mut self, busy: bool) {
        self.schedule.observe_work(Instant::now(), busy);
    }

    pub(crate) fn work_settling(&self) -> bool {
        self.schedule.settling_at(Instant::now())
    }

    pub(crate) fn restart_wait_expired(&self) -> bool {
        matches!(&self.status, UpdateStatus::Ready(r) if self.schedule.gave_up_version.as_ref() == Some(&r.version))
            && !self.waiting()
    }

    pub(crate) fn cancel_restart_wait(&mut self) {
        if self.waiting() {
            self.skip_ready_restart();
        }
    }

    pub(super) fn skip_ready_restart(&mut self) {
        if let UpdateStatus::Ready(r) = &self.status {
            self.schedule.skipped_restart = Some(r.version.clone());
            self.schedule.gave_up_version = None;
            self.schedule.restart_recheck = None;
            self.disarm_restart();
        }
    }

    pub(super) fn poll_restart_clock(&mut self, now: Instant) -> bool {
        if self
            .restart_wait
            .is_some_and(|w| now.duration_since(w.since) >= Duration::from_secs(3600))
        {
            self.disarm_restart();
            self.schedule.gave_up_version = self.status.release().map(|r| r.version.clone());
            if self.automatic && self.auto_restart {
                self.schedule.restart_recheck = Some(now + RETRY_WAIT);
            }
            return true;
        }
        if self.schedule.restart_recheck.is_some_and(|due| due <= now) {
            self.schedule.restart_recheck = None;
            self.sync_auto_restart();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::ReleaseDetails;

    #[test]
    fn background_download_day_survives_interval_changes_and_clock_reversal() {
        let mut u = Updates::default();
        u.schedule.last_download = 1000;
        for minutes in [30, 60, 360, 1440] {
            u.set_check_interval(minutes);
            assert_eq!(u.schedule.interval().as_secs(), u64::from(minutes) * 60);
            assert_eq!(u.schedule.download_delay(1001, false).as_secs(), DAY - 1);
        }
        assert!(u.schedule.download_delay(1001, true).is_zero());
        assert!(u.schedule.download_delay(1000 + DAY, false).is_zero());
        assert!(u.schedule.download_delay(999, false).is_zero());
    }

    #[test]
    fn enabling_download_rechecks_a_found_version_as_soon_as_the_gate_opens() {
        let mut u = Updates::default();
        let mut offer = crate::updates::tests::signed_offer("2.0.0", None);
        u.status = UpdateStatus::Available(offer.details());
        u.offer = Some(offer.clone());
        u.note_check_started();
        u.set_auto_download(false);
        assert_eq!(u.next_automatic_check(), u.next_check);
        u.set_auto_download(true);
        assert!(u.next_automatic_check().unwrap() <= Instant::now());
        u.record_download();
        assert_eq!(u.next_automatic_check(), u.next_check);
        assert!(!u.background_download_allowed(&offer));
        offer.latest_urgent = Some([2, 0, 0]);
        assert!(u.background_download_allowed(&offer));
        u.set_automatic(false);
        assert!(!u.background_download_allowed(&offer) && u.next_automatic_check().is_none());
    }

    #[test]
    fn a_shorter_check_interval_counts_from_the_last_check() {
        let mut u = Updates::default();
        u.note_check_started();
        let start = u.schedule.last_check.unwrap();
        u.set_check_interval(30);
        assert_eq!(u.next_check, Some(start + Duration::from_secs(30 * 60)));
        u.set_check_interval(1440);
        assert_eq!(u.next_check, Some(start + Duration::from_secs(DAY)));
    }

    #[test]
    fn idle_time_starts_when_the_last_task_finishes() {
        let mut s = Schedule::default();
        let now = Instant::now();
        s.observe_work(now, false);
        assert!(!s.settling_at(now));
        s.observe_work(now, true);
        let end = now + Duration::from_secs(52);
        s.observe_work(end, false);
        assert!(s.settling_at(end + IDLE_SETTLE - Duration::from_millis(1)));
        s.observe_work(end + IDLE_SETTLE, false);
        assert!(!s.settling_at(end + IDLE_SETTLE));
    }

    #[test]
    fn timeout_rearms_and_explicit_cancel_skips_only_this_version() {
        let ready = |v: &str| {
            UpdateStatus::Ready(ReleaseDetails {
                version: v.into(),
                notes: None,
            })
        };
        let mut u = Updates::with_status(ready("2.0.0"));
        u.set_auto_restart(true);
        let expired = u.restart_wait.unwrap().since + Duration::from_secs(3600);
        assert!(u.poll_restart_clock(expired));
        assert!(u.restart_wait_expired() && !u.waiting());
        assert!(!u.poll_restart_clock(expired + RETRY_WAIT - Duration::from_millis(1)));
        assert!(u.poll_restart_clock(expired + RETRY_WAIT));
        assert!(u.waiting());
        u.cancel_restart_wait();
        u.sync_auto_restart();
        assert!(!u.waiting());
        u.status = ready("2.0.1");
        u.sync_auto_restart();
        assert!(u.waiting());
    }
}
