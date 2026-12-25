// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::platform::ram::Emulated;

pub(crate) const SMALL_PC_MB: u64 = 16 * 1024 + 512;
pub(crate) const SMALL_MARGIN_MB: u64 = 4096;
pub(crate) const SMALL_JOB_MB: u64 = 24 * 1024;
pub(crate) const PRESSED_AVAILABLE_MB: u64 = 2048;
pub(crate) const PRESSED_FLOOR_MB: u64 = 512;
pub(crate) const PRESSED_PERCENT: u64 = 90;
pub(crate) const THRESHOLD_LEAST_MB: u64 = 1536;
pub(crate) const THRESHOLD_HYSTERESIS_MB: u64 = 512;
pub(crate) const MB_PER_WORKER: u64 = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Job {
    pub(crate) process_limit_mb: u64,
    pub(crate) job_limit_mb: u64,
}

impl Job {
    pub(crate) fn limit_mb(&self) -> u64 {
        match (self.process_limit_mb, self.job_limit_mb) {
            (0, j) => j,
            (p, 0) => p,
            (p, j) => p.min(j),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Judge {
    Commit,
    Physical,
}

impl Judge {
    pub(crate) fn of(value: Option<&str>) -> Judge {
        if value.is_some_and(|v| v.trim() == "physical") {
            Judge::Physical
        } else {
            Judge::Commit
        }
    }

    pub(crate) fn least_available_mb(self) -> u64 {
        match self {
            Judge::Commit => PRESSED_FLOOR_MB,
            Judge::Physical => PRESSED_AVAILABLE_MB,
        }
    }
}

pub(crate) fn judge() -> Judge {
    static JUDGE: std::sync::OnceLock<Judge> = std::sync::OnceLock::new();
    *JUDGE.get_or_init(|| {
        let judge = Judge::of(std::env::var("COROQ_RAM_PRESSURE").ok().as_deref());
        tracing::info!(
            "memory pressure: called under a tenth of Windows' commit limit left, or under {} MB of free RAM \
             (COROQ_RAM_PRESSURE=physical: under {PRESSED_AVAILABLE_MB} MB)",
            judge.least_available_mb(),
        );
        judge
    })
}

pub(crate) fn pressed_most_mb() -> Option<u64> {
    static MOST: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *MOST.get_or_init(|| {
        let most = threshold_most_of(std::env::var("COROQ_PRESSURE_MOST_MB").ok().as_deref());
        tracing::info!(
            most_mb = ?most,
            "memory pressure: a tenth of a large commit limit left is no pressure while this much is left \
             (COROQ_PRESSURE_MOST_MB: unset {THRESHOLD_MOST_MB} MB, 0 a tenth whatever the limit, as before)"
        );
        most
    })
}

pub(crate) fn nearly_full(committed: u64, limit: u64, percent: u64, most: Option<u64>) -> bool {
    limit > 0
        && committed.saturating_mul(100) >= limit.saturating_mul(percent)
        && most.is_none_or(|most| limit.saturating_sub(committed) < most)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Instead {
    Nothing,
    CardWithRoom,
    FullCard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Room {
    pub(crate) margin_mb: u64,
    pub(crate) available_mb: u64,
    pub(crate) total_mb: u64,
    pub(crate) committed_mb: u64,
    pub(crate) limit_mb: u64,
    pub(crate) job_limit_mb: u64,
}

impl Room {
    pub(crate) const UNKNOWN: Room = Room {
        margin_mb: u64::MAX >> 20,
        available_mb: u64::MAX >> 20,
        total_mb: 0,
        committed_mb: 0,
        limit_mb: 0,
        job_limit_mb: 0,
    };

    pub(crate) fn budget_mb(&self, physical: bool, keep_mb: u64) -> u64 {
        if physical {
            self.available_mb
                .saturating_sub(keep_mb)
                .min(self.margin_mb)
        } else {
            self.margin_mb
        }
    }

    pub(crate) fn pool_recovery_mb(&self, current: u64, used: u64, next: u64) -> u64 {
        let spare = self.available_mb.saturating_sub(PRESSED_AVAILABLE_MB);
        next.min(current.max(used.saturating_add(spare)))
    }

    pub(crate) fn small(&self, physical: bool) -> bool {
        (self.total_mb > 0 && self.total_mb <= SMALL_PC_MB)
            || self.budget_mb(physical, 0) < SMALL_MARGIN_MB
            || (self.job_limit_mb > 0 && self.job_limit_mb <= SMALL_JOB_MB)
    }

    pub(crate) fn pressed(&self) -> bool {
        self.pressed_by(judge())
    }

    pub(crate) fn ram_used_up(&self, judge: Judge) -> bool {
        self.available_mb < judge.least_available_mb()
    }

    pub(crate) fn pressed_by(&self, judge: Judge) -> bool {
        self.ram_used_up(judge) || nearly_full(self.committed_mb, self.limit_mb, PRESSED_PERCENT, pressed_most_mb())
    }

    pub(crate) fn eighth(&self, least: u64, most: u64) -> u64 {
        ((self.available_mb.min(self.margin_mb) << 20) / 8).clamp(least, most)
    }

    pub(crate) fn pc_block(&self, wanted: u64, least: u64, instead: Instead) -> Option<u64> {
        let fits = |bytes: u64, margin_left_mb: u64, ram_left_mb: u64| {
            let mb = bytes.div_ceil(1 << 20);
            self.available_mb >= mb + ram_left_mb && self.margin_mb >= mb + margin_left_mb
        };
        let least = least.max(1);
        let margin_floor = threshold_mb(self.limit_mb).max(THRESHOLD_LEAST_MB);
        let mut block = wanted;
        while block >= least {
            if fits(block, margin_floor, PRESSED_AVAILABLE_MB) {
                return Some(block);
            }
            block /= 2;
        }
        let ram_left_mb = match instead {
            Instead::Nothing => return None,
            Instead::CardWithRoom => PRESSED_AVAILABLE_MB,
            Instead::FullCard => PRESSED_FLOOR_MB,
        };
        fits(least, 0, ram_left_mb).then_some(least)
    }
}

pub(crate) fn room_of(
    [total, available, limit, margin]: [u64; 4],
    emulated: Option<Emulated>,
    job: Job,
    private_mb: u64,
) -> Room {
    let (total, available) = match emulated {
        Some(pc) => (pc.total_mb, pc.free_mb(available, private_mb)),
        None => (total, available),
    };
    let mut tightest = (margin, limit.saturating_sub(margin), limit);
    for job_limit in [job.process_limit_mb, job.job_limit_mb] {
        let left = job_limit.saturating_sub(private_mb);
        if job_limit > 0 && left < tightest.0 {
            tightest = (left, private_mb.min(job_limit), job_limit);
        }
    }
    Room {
        margin_mb: tightest.0,
        available_mb: available,
        total_mb: total,
        committed_mb: tightest.1,
        limit_mb: tightest.2,
        job_limit_mb: job.limit_mb(),
    }
}

pub(crate) const THRESHOLD_MOST_MB: u64 = 4096;

pub(crate) fn threshold_most_of(value: Option<&str>) -> Option<u64> {
    match value.map(str::trim) {
        Some("0") => None,
        Some(v) => Some(
            v.parse::<u64>()
                .ok()
                .filter(|&mb| mb >= THRESHOLD_LEAST_MB)
                .unwrap_or(THRESHOLD_MOST_MB),
        ),
        None => Some(THRESHOLD_MOST_MB),
    }
}

fn threshold_most_mb() -> Option<u64> {
    static MOST: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *MOST.get_or_init(|| {
        let most = threshold_most_of(std::env::var("COROQ_MARGIN_THRESHOLD_MOST_MB").ok().as_deref());
        tracing::info!(
            most_mb = ?most,
            "commit margin: the threshold is a tenth of the commit limit, at most this on a large one \
             (COROQ_MARGIN_THRESHOLD_MOST_MB: unset {THRESHOLD_MOST_MB} MB, 0 a tenth whatever the limit)"
        );
        most
    })
}

pub(crate) fn threshold_bounded(limit_mb: u64, most: Option<u64>) -> u64 {
    if limit_mb == 0 {
        0
    } else {
        let tenth = limit_mb / 10;
        THRESHOLD_LEAST_MB.max(most.map_or(tenth, |most| tenth.min(most)))
    }
}

pub(crate) fn threshold_mb(limit_mb: u64) -> u64 {
    threshold_bounded(limit_mb, threshold_most_mb())
}

pub(super) fn saving_mb(limit_mb: u64) -> u64 {
    threshold_mb(limit_mb).max(limit_mb - limit_mb * PRESSED_PERCENT / 100)
}

pub(crate) fn margin_pressed(margin_mb: u64, limit_mb: u64, was: bool) -> bool {
    let threshold = threshold_mb(limit_mb);
    if threshold == 0 {
        return false;
    }
    if was {
        margin_mb < threshold + THRESHOLD_HYSTERESIS_MB
    } else {
        margin_mb < threshold
    }
}

pub(crate) fn arena_emergency(margin_mb: u64, limit_mb: u64, bytes: u64) -> bool {
    let threshold = threshold_mb(limit_mb);
    threshold != 0 && margin_mb.saturating_sub(bytes.div_ceil(1 << 20)) < threshold / 4
}

pub(crate) const COMFORT_MB: u64 = 1024;
pub(crate) const POOL_DOWN_MB: u64 = 256;
pub(crate) const POOL_UP_MB: u64 = 128;
pub(crate) const CARD_DOWN_MB: u64 = 512;
pub(crate) const CARD_UP_MB: u64 = 128;

pub(crate) fn pool_budget_step(
    own_mb: u64,
    current_mb: u64,
    used_mb: u64,
    margin_mb: u64,
    limit_mb: u64,
) -> u64 {
    pool_budget_step_over(own_mb, current_mb, used_mb, margin_mb, limit_mb, 0)
}

fn pool_budget_step_over(
    own_mb: u64,
    current_mb: u64,
    used_mb: u64,
    margin_mb: u64,
    limit_mb: u64,
    floor_mb: u64,
) -> u64 {
    let threshold = threshold_mb(limit_mb);
    if threshold == 0 || own_mb == 0 {
        return current_mb;
    }
    let floor = (own_mb / 2).max(floor_mb).min(own_mb);
    if margin_mb < threshold {
        let goal = used_mb
            .saturating_sub(threshold - margin_mb)
            .max(floor)
            .min(current_mb);
        goal.max(current_mb.saturating_sub(POOL_DOWN_MB))
    } else if margin_mb >= threshold + COMFORT_MB {
        (current_mb + POOL_UP_MB).min(own_mb)
    } else {
        current_mb
    }
}

pub(crate) const STARVED_REFUSALS: u64 = 1000;
pub(crate) const STARVED_SECONDS: u32 = 2;
pub(crate) const POOL_YIELD_MB: u64 = 256;
pub(crate) const OWN_SPENT_MB: u64 = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PoolWatch {
    pub(crate) starved_s: u32,
    pub(crate) floor_mb: u64,
    pub(crate) fit_mb: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Watched {
    Rule,
    Yielded,
    Held,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PoolStep {
    pub(crate) pool_mb: u64,
    pub(crate) fit_mb: u64,
    pub(crate) watched: Watched,
}

impl PoolWatch {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step(
        &mut self,
        own_mb: u64,
        pool_mb: u64,
        used_mb: u64,
        margin_mb: u64,
        limit_mb: u64,
        refused: u64,
        own_spent: bool,
    ) -> PoolStep {
        let fit_now = if self.fit_mb == 0 {
            pool_mb
        } else {
            self.fit_mb.min(own_mb)
        };
        let starved = refused >= STARVED_REFUSALS && pool_mb < own_mb;
        self.starved_s = if starved {
            self.starved_s.saturating_add(1)
        } else {
            0
        };
        if self.starved_s >= STARVED_SECONDS && threshold_mb(limit_mb) != 0 {
            let (next, watched) = if arena_emergency(margin_mb, limit_mb, POOL_YIELD_MB << 20) {
                (pool_mb, Watched::Held)
            } else {
                ((pool_mb + POOL_YIELD_MB).min(own_mb), Watched::Yielded)
            };
            self.floor_mb = self.floor_mb.max(next);
            self.fit_mb = if watched == Watched::Yielded {
                fit_now.max(next)
            } else {
                fit_now
            };
            return PoolStep {
                pool_mb: next,
                fit_mb: self.fit_mb,
                watched,
            };
        }
        let fit =
            pool_budget_step_over(own_mb, fit_now, used_mb, margin_mb, limit_mb, self.floor_mb);
        let fit = if own_spent { fit } else { fit.max(fit_now) };
        self.fit_mb = fit;
        PoolStep {
            pool_mb: fit.max(used_mb.min(pool_mb)),
            fit_mb: fit,
            watched: Watched::Rule,
        }
    }
}

pub(crate) fn card_cut_step(cut_mb: u64, margin_mb: u64, limit_mb: u64, budget_mb: u64) -> u64 {
    let threshold = threshold_mb(limit_mb);
    if threshold == 0 {
        return 0;
    }
    if margin_mb < threshold {
        (cut_mb + (threshold - margin_mb).min(CARD_DOWN_MB)).min(budget_mb / 2)
    } else if margin_mb >= threshold + COMFORT_MB {
        cut_mb.saturating_sub(CARD_UP_MB)
    } else {
        cut_mb
    }
}

pub(crate) fn card_cap(budget_mb: u64, used_mb: u64, margin_mb: u64, limit_mb: u64) -> Option<u64> {
    let threshold = threshold_mb(limit_mb);
    if threshold == 0 || margin_mb >= threshold {
        return None;
    }
    Some(used_mb.saturating_sub(threshold - margin_mb).clamp(budget_mb / 2, budget_mb))
}

pub(crate) const CARD_GIVE_LEAST_MB: u64 = 64;

pub(crate) fn card_cap_given(
    budget_mb: u64,
    used_mb: u64,
    margin_mb: u64,
    limit_mb: u64,
    givable_mb: u64,
) -> Option<u64> {
    card_cap_given_by(budget_mb, used_mb, margin_mb, limit_mb, givable_mb, budget_for_target_mb)
}

pub(crate) fn budget_for_target_mb(target_mb: u64) -> u64 {
    crate::memory::card_budget::physical::budget_for(target_mb << 20).div_ceil(1 << 20)
}

pub(crate) fn card_cap_given_by(
    budget_mb: u64,
    used_mb: u64,
    margin_mb: u64,
    limit_mb: u64,
    givable_mb: u64,
    budget_for_target_mb: impl FnOnce(u64) -> u64,
) -> Option<u64> {
    let threshold = threshold_mb(limit_mb);
    if threshold == 0 || margin_mb >= threshold {
        return None;
    }
    let give = (threshold - margin_mb).min(givable_mb);
    if give < CARD_GIVE_LEAST_MB {
        return None;
    }
    Some(budget_for_target_mb(used_mb.saturating_sub(give)).clamp(budget_mb / 2, budget_mb))
}

pub(crate) const CAP_LARGE_PC_MB: u64 = 24 * 1024;

pub(crate) fn card_cap_binds(
    large_pc_rule: bool,
    total_mb: u64,
    job_limit_mb: u64,
    margin_mb: u64,
    limit_mb: u64,
) -> bool {
    !large_pc_rule || !large_pc(total_mb, job_limit_mb) || arena_emergency(margin_mb, limit_mb, 0)
}

pub(crate) fn large_pc(total_mb: u64, job_limit_mb: u64) -> bool {
    total_mb > CAP_LARGE_PC_MB && (job_limit_mb == 0 || job_limit_mb > CAP_LARGE_PC_MB)
}

pub(crate) const CAP_STILL_S: u64 = 20;
pub(crate) const CAP_REST_S: u64 = 60;
pub(crate) const CAP_FALL_MB: u64 = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CapWatch {
    since_s: Option<u64>,
    used_at_mb: u64,
    lifted_until_s: u64,
}

impl CapWatch {
    pub(crate) fn step(&mut self, now_s: u64, used_mb: u64, cap: Option<u64>) -> (Option<u64>, bool) {
        if now_s < self.lifted_until_s {
            return (None, false);
        }
        let Some(cap) = cap else {
            self.since_s = None;
            return (None, false);
        };
        match self.since_s {
            Some(since) if used_mb + CAP_FALL_MB > self.used_at_mb => {
                if now_s.saturating_sub(since) >= CAP_STILL_S {
                    self.since_s = None;
                    self.lifted_until_s = now_s + CAP_REST_S;
                    return (None, true);
                }
                (Some(cap), false)
            }
            _ => {
                self.since_s = Some(now_s);
                self.used_at_mb = used_mb;
                (Some(cap), false)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Caps {
    pub(crate) room: Room,
    physical: bool,
    pub(crate) snapshot_pool: u64,
    pub(crate) read_ahead: u64,
    pub(crate) pieces_waiting: u64,
    pub(crate) idle_scratch: u64,
}

impl Caps {
    pub(crate) fn of(room: Room, physical: bool) -> Caps {
        Caps {
            room,
            physical,
            snapshot_pool: room.eighth(32 << 20, 256 << 20),
            read_ahead: room.eighth(16 << 20, 256 << 20),
            pieces_waiting: if room.small(physical) {
                96 << 20
            } else {
                256 << 20
            },
            idle_scratch: if room.pressed() { 64 << 20 } else { 128 << 20 },
        }
    }

    pub(crate) fn worker_bound(&self, keep_mb: u64) -> (usize, u64) {
        self.worker_bound_over(keep_mb, 0)
    }

    pub(crate) fn worker_bound_over(&self, keep_mb: u64, least_mb: u64) -> (usize, u64) {
        let mb = self
            .room
            .budget_mb(self.physical, keep_mb)
            .max(least_mb.min(self.room.margin_mb));
        ((mb / MB_PER_WORKER).clamp(1, 64) as usize, mb)
    }
}

#[test]
fn the_threshold_is_bounded_on_a_large_commit_limit() {
    assert_eq!(threshold_bounded(0, Some(THRESHOLD_MOST_MB)), 0);
    assert_eq!(threshold_bounded(12_000, Some(THRESHOLD_MOST_MB)), THRESHOLD_LEAST_MB);
    assert_eq!(threshold_bounded(32_000, Some(THRESHOLD_MOST_MB)), 3_200);
    assert_eq!(threshold_bounded(90_532, Some(THRESHOLD_MOST_MB)), THRESHOLD_MOST_MB);
    assert_eq!(threshold_bounded(90_532, None), 9_053);
    assert_eq!(threshold_most_of(None), Some(THRESHOLD_MOST_MB));
    assert_eq!(threshold_most_of(Some("0")), None);
    assert_eq!(threshold_most_of(Some("6144")), Some(6144));
    assert_eq!(threshold_most_of(Some("12")), Some(THRESHOLD_MOST_MB));
}
