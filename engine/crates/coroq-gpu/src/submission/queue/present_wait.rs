use super::{HOLDING_QUEUES, Held, Releaser, This, lock, lost_waits, queue, release_held, value_met};
use crate::memory::fed_heap::{self, JobStage, LateJob};
use crate::submission::list::ValueWait;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub(super) fn ready(this: This) -> bool {
    ready_within(this, Duration::from_secs(10))
}

fn ready_within(this: This, limit: Duration) -> bool {
    if HOLDING_QUEUES.is_empty() {
        return true;
    }
    let start = Instant::now();
    loop {
        release_held(None, Releaser::Present);
        if this.is_null() || lost_waits::any() || lock(&queue(this).held).is_empty() {
            return true;
        }
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn behind_a_value(held: &[Held], met: impl Fn(&ValueWait) -> bool) -> bool {
    held.iter().any(|h| matches!(h, Held::Value(wait) if !met(wait)))
}

pub(super) fn seal_late_heaps(this: This) -> bool {
    if this.is_null() || HOLDING_QUEUES.is_empty() || !behind_a_value(&lock(&queue(this).held), |w| value_met(w).is_some()) {
        return false;
    }
    let start = Instant::now();
    let Some(job) = fed_heap::seal_late() else { return false };
    static TIMES: LateTimes = LateTimes([const { AtomicU64::new(0) }; 4]);
    let [not_begun, midway, heaps_done, next_frame_open] = TIMES.count(job);
    let times = not_begun + midway + heaps_done;
    if times <= 4 || times.is_power_of_two() {
        tracing::info!(
            times,
            not_begun,
            midway,
            heaps_done,
            next_frame_open,
            took_us = start.elapsed().as_micros() as u64,
            "queues: a present came before the title's job that writes the frame's heaps back; they were sent to the card \
             as they stand (said four times, then at each power of two; since the start: the job not begun, midway or its \
             heaps done, read at the flip when the next frame's heaps were already open)"
        );
    }
    true
}

struct LateTimes([AtomicU64; 4]);

impl LateTimes {
    fn count(&self, job: LateJob) -> [u64; 4] {
        let stage = match job.stage {
            JobStage::NotBegun => 0,
            JobStage::Midway => 1,
            JobStage::HeapsDone => 2,
        };
        self.0[stage].fetch_add(1, Ordering::Relaxed);
        self.0[3].fetch_add(u64::from(job.next_frame_open), Ordering::Relaxed);
        self.0.each_ref().map(|n| n.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queue_is_behind_a_value_until_every_value_it_holds_is_stored() {
        let label = AtomicU64::new(4);
        let held = |reference| Held::Value(ValueWait::for_test(label.as_ptr() as u64, 7, reference, true));
        let behind = |held: &[Held]| behind_a_value(held, ValueWait::met);
        assert!(!behind(&[]));
        assert!(!behind(&[held(4)]));
        assert!(behind(&[held(5)]));
        assert!(behind(&[held(4), held(5)]));
        label.store(5, Ordering::Release);
        assert!(!behind(&[held(4), held(5)]));
    }

    #[test]
    fn late_jobs_are_counted_by_how_far_they_were() {
        let times = LateTimes([const { AtomicU64::new(0) }; 4]);
        let late = |stage, next_frame_open| LateJob { stage, next_frame_open };
        assert_eq!(times.count(late(JobStage::NotBegun, false)), [1, 0, 0, 0]);
        assert_eq!(times.count(late(JobStage::Midway, true)), [1, 1, 0, 1]);
        assert_eq!(times.count(late(JobStage::HeapsDone, false)), [1, 1, 1, 1]);
        assert_eq!(times.count(late(JobStage::NotBegun, true)), [2, 1, 1, 2]);
    }
}
