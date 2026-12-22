// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

const FIRST_MS: u64 = 500;
const DOUBLINGS: u32 = 5;
const MOST_MS: u64 = FIRST_MS << DOUBLINGS;
const APART_MS: u64 = 4;
const REFUSED_APART_MS: u64 = 100;
const ROOM_BYTES: u64 = 64 << 20;
const FINAL: u64 = u64::MAX;

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_TEXTURE_ASK_AGAIN").ok().as_deref());
        tracing::info!(
            on,
            first_ms = FIRST_MS,
            most_ms = MOST_MS,
            "textures: one refused for want of memory, or the reading of its levels, {} (COROQ_TEXTURE_ASK_AGAIN)",
            if on {
                "is asked for again by itself once the commit has room, one at a time, after a wait that doubles at \
                 each refusal; what was shown before stays meanwhile"
            } else {
                "is never asked for again (=0)"
            }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) fn short_code(code: windows::core::HRESULT) -> bool {
    const FROM_WIN32: u32 = 0x8007_0000;
    let code = code.0 as u32;
    code & 0xFFFF_0000 == FROM_WIN32 && crate::memory::commit::read_refused_code((code & 0xFFFF) as i32)
}

fn commit_has_room() -> bool {
    !crate::memory::commit::margin::arena_emergency_for(ROOM_BYTES)
}

fn rest_ms(times: u32) -> u64 {
    FIRST_MS << times.saturating_sub(1).min(DOUBLINGS)
}

struct Turns(AtomicU64);

static TURNS: Turns = Turns(AtomicU64::new(0));

impl Turns {
    fn take(&self, now: u64) -> bool {
        let next = self.0.load(Relaxed);
        now >= next && self.0.compare_exchange(next, now + APART_MS, Relaxed, Relaxed).is_ok()
    }

    fn refused(&self, now: u64) {
        self.0.fetch_max(now + REFUSED_APART_MS, Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Of {
    Title,
    Streamed,
    Contents,
}

const KINDS: usize = 3;
const NAMES: [&str; KINDS] = ["the title's own textures", "streamed textures", "the contents of streamed textures"];

const REFUSED: usize = 0;
const ASKED: usize = 1;
const MET: usize = 2;
const LEFT: usize = 3;

static COUNTS: [[AtomicU64; 4]; KINDS] = [const { [const { AtomicU64::new(0) }; 4] }; KINDS];

pub(crate) struct Refusal {
    of: Of,
    at: AtomicU64,
    times: AtomicU32,
}

impl Refusal {
    pub(crate) const fn none(of: Of) -> Self {
        Self { of, at: AtomicU64::new(0), times: AtomicU32::new(0) }
    }

    fn count(&self, what: usize) {
        COUNTS[self.of as usize][what].fetch_add(1, Relaxed);
    }

    fn asks_at(&self, now: u64, turns: &Turns, room: impl FnOnce() -> bool) -> bool {
        let at = self.at.load(Relaxed);
        if at == 0 {
            return true;
        }
        let since = now.saturating_sub(at);
        let due = at != FINAL && since >= rest_ms(self.times.load(Relaxed)) && (since >= MOST_MS || room());
        let asks = due && turns.take(now);
        if asks {
            self.count(ASKED);
        }
        asks
    }

    pub(crate) fn asks(&self) -> bool {
        self.asks_at(crate::host::now_ms(), &TURNS, commit_has_room)
    }

    fn refused_at(&self, short: bool, now: u64, turns: &Turns) {
        if !short {
            self.at.store(FINAL, Relaxed);
            return;
        }
        if self.times.fetch_add(1, Relaxed) == 0 {
            self.count(REFUSED);
        }
        self.at.store(now.max(1), Relaxed);
        turns.refused(now);
    }

    pub(crate) fn refused(&self, short: bool) {
        let short = short && on();
        self.refused_at(short, crate::host::now_ms(), &TURNS);
        if short {
            say(self.of);
            crate::memory::commit::wake();
        }
    }

    pub(crate) fn met(&self) {
        self.at.store(0, Relaxed);
        if self.times.swap(0, Relaxed) != 0 {
            self.count(MET);
        }
    }

    pub(crate) fn stands(&self) -> bool {
        self.at.load(Relaxed) == FINAL
    }

    pub(crate) fn waits(&self) -> bool {
        !matches!(self.at.load(Relaxed), 0 | FINAL)
    }

    pub(crate) fn overdue(&self) -> bool {
        self.waits() && crate::host::now_ms().saturating_sub(self.at.load(Relaxed)) >= MOST_MS
    }
}

impl Drop for Refusal {
    fn drop(&mut self) {
        if *self.times.get_mut() != 0 {
            self.count(LEFT);
        }
    }
}

#[cold]
fn say(of: Of) {
    static SAID: [std::sync::Once; KINDS] = [const { std::sync::Once::new() }; KINDS];
    SAID[of as usize].call_once(|| {
        let r = crate::memory::commit::room();
        tracing::warn!(
            margin_mb = r.margin_mb,
            limit_mb = r.limit_mb,
            "textures: {}: one was refused for want of memory and will be asked for again by itself (said once)",
            NAMES[of as usize]
        );
    });
}

fn told([refused, asked, met, left]: [u64; 4], name: &str) -> String {
    format!(
        "{name}: {refused} refused, asked for again {asked} times, {met} made since, {left} no longer wanted, {} waiting",
        refused.saturating_sub(met + left)
    )
}

pub(crate) fn report() {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let counts = COUNTS.each_ref().map(|of| of.each_ref().map(|c| c.load(Relaxed)));
    let sum = counts.iter().flatten().sum();
    if LAST.swap(sum, Relaxed) == sum {
        return;
    }
    let told: Vec<String> =
        counts.iter().zip(NAMES).filter(|(c, _)| c[REFUSED] != 0).map(|(&c, name)| told(c, name)).collect();
    tracing::info!("textures refused for want of memory since the start: {} (COROQ_TEXTURE_ASK_AGAIN)", told.join("; "));
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HRESULT;

    fn turns() -> Turns {
        Turns(AtomicU64::new(0))
    }

    #[test]
    fn only_a_want_of_memory_is_asked_again() {
        for code in [0x8007_000Eu32, 0x8007_0008, 0x8007_05AF, 0x8007_05AA] {
            assert!(short_code(HRESULT(code as i32)), "{code:#x}");
        }
        for code in [0x8007_0057u32, 0x887A_0005, 0x887A_0001, 0x8000_4005, 0x0000_000E] {
            assert!(!short_code(HRESULT(code as i32)), "{code:#x}");
        }
        let (refusal, turns) = (Refusal::none(Of::Title), turns());
        assert!(refusal.asks_at(1, &turns, || false));
        refusal.refused_at(false, 1, &turns);
        assert!(refusal.stands() && !refusal.waits());
        assert!(!refusal.asks_at(u64::MAX - 1, &turns, || true));
    }

    #[test]
    fn room_brings_the_demand_back_and_its_want_holds_it_to_the_longest_wait() {
        let (refusal, turns) = (Refusal::none(Of::Title), turns());
        refusal.refused_at(true, 1_000, &turns);
        assert!(refusal.waits() && !refusal.stands());
        assert!(!refusal.asks_at(1_499, &turns, || true));
        assert!(!refusal.asks_at(1_500, &turns, || false));
        assert!(!refusal.asks_at(16_999, &turns, || false));
        assert!(refusal.asks_at(1_500, &turns, || true));
        assert!(refusal.asks_at(17_000, &turns, || false));
        refusal.met();
        assert!(!refusal.waits() && refusal.asks_at(17_000, &turns, || false));
    }

    #[test]
    fn the_waits_double_up_to_sixteen_seconds() {
        let (refusal, turns) = (Refusal::none(Of::Streamed), turns());
        let (mut now, mut waits) = (10_000, Vec::new());
        for _ in 0..8 {
            refusal.refused_at(true, now, &turns);
            let from = now;
            while !refusal.asks_at(now, &turns, || true) {
                now += 1;
            }
            waits.push(now - from);
        }
        assert_eq!(waits, [500, 1_000, 2_000, 4_000, 8_000, 16_000, 16_000, 16_000]);
    }

    #[test]
    fn a_crowd_asks_one_at_a_time_and_rests_after_a_refusal() {
        let (crowd, turns) = (std::array::from_fn::<_, 300, _>(|_| Refusal::none(Of::Streamed)), turns());
        for refusal in &crowd {
            refusal.refused_at(true, 1_000, &turns);
        }
        let asked = |now| crowd.iter().filter(|r| r.asks_at(now, &turns, || true)).count();
        assert_eq!((asked(1_500), asked(1_503), asked(1_504)), (1, 0, 1));
        crowd[0].refused_at(true, 1_504, &turns);
        assert_eq!((asked(1_510), asked(1_603), asked(1_604)), (0, 0, 1));
        let tries: usize = (2_000..3_000).map(asked).sum();
        assert_eq!(tries, 250);
    }

    #[test]
    fn a_commit_that_never_comes_back_is_asked_ten_times_a_second_at_most() {
        let (crowd, turns) = (std::array::from_fn::<_, 300, _>(|_| Refusal::none(Of::Streamed)), turns());
        for refusal in &crowd {
            refusal.refused_at(true, 1, &turns);
        }
        let mut tries = 0;
        for now in 1..60_000 {
            for refusal in &crowd {
                if refusal.asks_at(now, &turns, || false) {
                    refusal.refused_at(true, now, &turns);
                    tries += 1;
                }
            }
        }
        assert!((400..=440).contains(&tries), "{tries}");
    }

    #[test]
    fn the_line_tells_what_still_waits() {
        assert_eq!(
            told([9, 12, 5, 1], "streamed textures"),
            "streamed textures: 9 refused, asked for again 12 times, 5 made since, 1 no longer wanted, 3 waiting"
        );
        assert!(on_of(None) && on_of(Some("1")) && !on_of(Some(" 0 ")));
    }
}
