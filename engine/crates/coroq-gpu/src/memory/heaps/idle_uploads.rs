// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock, PoisonError};

use super::{Kind, ahead, later, pools, retire};

const SWITCH: &str = "COROQ_UPLOAD_HEAPS_IDLE_BACK";
const IDLE_MS: u64 = 60_000;
const IDLE_MOST_MS: u64 = 16 * IDLE_MS;
const APART_MS: u64 = 10_000;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var(SWITCH).ok().as_deref(), later::apart_asked());
        tracing::info!(
            on,
            idle_s = IDLE_MS / 1000,
            "upload heaps on the card: those left empty while the world is drawn {} ({SWITCH}: 0 or 1; unless set, on \
             where the memory of a new heap is asked for apart)",
            if on {
                "go back one at a time, all but what is kept ready, and those made then are small; each time one is made \
                 again in play, the next ones stay twice as long"
            } else {
                "stay for the whole run"
            }
        );
        on
    })
}

fn asked(value: Option<&str>, apart: bool) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => apart,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Wait,
    Look,
    Longer,
}

struct Rule {
    world_ms: Option<u64>,
    gone_ms: Option<u64>,
    given: usize,
    idle_ms: u64,
}

impl Rule {
    const NEW: Self = Self { world_ms: None, gone_ms: None, given: 0, idle_ms: IDLE_MS };

    fn step(&mut self, now: u64, drawn_for: Option<u64>, grew: Option<u64>) -> Step {
        let Some(drawn_for) = drawn_for else { return Step::Wait };
        let world = *self.world_ms.get_or_insert(now);
        let in_play = |at: u64| now.saturating_sub(at) <= drawn_for;
        if self.gone_ms.zip(grew).is_some_and(|(gone, grew)| grew > gone && in_play(grew)) {
            self.gone_ms = None;
            self.idle_ms = (2 * self.idle_ms).min(IDLE_MOST_MS);
            return Step::Longer;
        }
        let apart = self.gone_ms.is_none_or(|gone| now.saturating_sub(gone) >= APART_MS);
        if apart && now.saturating_sub(world) >= IDLE_MS { Step::Look } else { Step::Wait }
    }
}

static RULE: Mutex<Rule> = Mutex::new(Rule::NEW);

pub(super) fn second() {
    if !Kind::Upload.in_card_upload() || !on() {
        return;
    }
    let drawn_for = crate::diag::capture::world_drawn_for().map(|drawn| drawn.as_millis() as u64);
    at(crate::host::now_ms(), drawn_for);
}

fn at(now: u64, drawn_for: Option<u64>) {
    let mut rule = RULE.lock().unwrap_or_else(PoisonError::into_inner);
    match rule.step(now, drawn_for, ahead::last_grown(Kind::Upload)) {
        Step::Wait => {}
        Step::Longer => tracing::info!(
            given = rule.given,
            "upload heaps on the card: one was made again in play after some went back; the next ones go back once empty \
             for {} s ({SWITCH})",
            rule.idle_ms / 1000
        ),
        Step::Look => {
            let keep = ahead::wanted(Kind::Upload);
            let (gone, held) = {
                let mut pools = pools();
                let pool = &mut pools[Kind::Upload as usize];
                (pool.longest_idle_past(now, rule.idle_ms, keep), pool.held())
            };
            let Some(heap) = gone else { return };
            rule.gone_ms = Some(now);
            rule.given += 1;
            tracing::info!(
                given = rule.given,
                "upload heaps on the card: one of {} MB goes back, empty for {} s; {} held now, {} MB, {} of them empty \
                 ({SWITCH})",
                heap.size >> 20,
                heap.empty_ms.map_or(0, |since| now.saturating_sub(since)) / 1000,
                held.0,
                held.1 >> 20,
                held.2,
            );
            retire(Kind::Upload as usize, heap);
        }
    }
}

pub(super) fn line() {
    static SAID: Mutex<Option<[u64; 5]>> = Mutex::new(None);
    if !Kind::Upload.in_card_upload() {
        return;
    }
    let (given, idle_ms) = {
        let rule = RULE.lock().unwrap_or_else(PoisonError::into_inner);
        (rule.given, rule.idle_ms)
    };
    let now = crate::host::now_ms();
    let figures = {
        let pools = pools();
        let pool = &pools[Kind::Upload as usize];
        let (held, bytes, empty, _) = pool.held();
        [held as u64, bytes >> 20, empty as u64, pool.idle(now, idle_ms).count() as u64, given as u64]
    };
    if SAID.lock().unwrap_or_else(PoisonError::into_inner).replace(figures) == Some(figures) {
        return;
    }
    let [held, mb, empty, idle, given] = figures;
    tracing::info!(
        "upload heaps on the card: {held} held, {mb} MB, {empty} of them empty, {idle} for {} s or more; {given} given \
         back since the start ({SWITCH})",
        idle_ms / 1000,
    );
}

#[cfg(test)]
mod tests {
    use super::super::pool::{Keep, Pool};
    use super::super::{HEAP, MOST, stock};
    use super::*;

    #[test]
    fn unless_set_it_follows_the_heaps_asked_for_apart() {
        for apart in [false, true] {
            assert_eq!([None, Some(""), Some("2")].map(|value| asked(value, apart)), [apart; 3]);
            assert_eq!([Some(" 0 "), Some(" 1 ")].map(|value| asked(value, apart)), [false, true]);
        }
    }

    #[test]
    fn nothing_goes_back_before_a_minute_of_the_game_nor_out_of_its_world() {
        let mut rule = Rule::NEW;
        assert_eq!(rule.step(1_000, None, None), Step::Wait);
        assert_eq!(rule.step(500_000, Some(0), None), Step::Wait, "the world has just come");
        assert_eq!(rule.step(500_000 + IDLE_MS - 1, Some(IDLE_MS - 1), None), Step::Wait);
        assert_eq!(rule.step(500_000 + IDLE_MS, None, None), Step::Wait, "a loading screen or a menu");
        assert_eq!(rule.step(500_000 + IDLE_MS, Some(10), None), Step::Look, "a menu does not start the count again");
        rule.gone_ms = Some(700_000);
        assert_eq!(rule.step(700_000 + APART_MS - 1, Some(20_000), None), Step::Wait, "one at a time");
        assert_eq!(rule.step(700_000 + APART_MS, Some(20_000), None), Step::Look);
    }

    #[test]
    fn a_heap_made_again_in_play_makes_the_next_ones_stay_twice_as_long_and_one_made_while_it_loads_does_not() {
        let mut rule = Rule { world_ms: Some(0), gone_ms: Some(400_000), ..Rule::NEW };
        assert_eq!(rule.step(450_000, Some(300_000), Some(390_000)), Step::Look, "made before the last one went");
        assert_eq!(rule.step(450_000, Some(10_000), Some(430_000)), Step::Look, "made while it loaded");
        assert_eq!(rule.idle_ms, IDLE_MS);
        assert_eq!(rule.step(450_000, Some(300_000), Some(430_000)), Step::Longer);
        assert_eq!((rule.idle_ms, rule.step(451_000, Some(301_000), Some(430_000))), (2 * IDLE_MS, Step::Look), "told once");
        for again in 1..8 {
            let now = 500_000 * again;
            rule.gone_ms = Some(now);
            assert_eq!(rule.step(now + 2_000, Some(now), Some(now + 1_000)), Step::Longer);
        }
        assert_eq!(rule.idle_ms, IDLE_MOST_MS);
    }

    #[test]
    fn what_is_kept_ready_stays_and_the_heap_empty_the_longest_goes_first() {
        let mut pool = Pool::<u32>::EMPTY;
        for heap in 0..7 {
            pool.install_empty(0, heap, HEAP, u64::from(heap));
        }
        let used: Vec<_> = (0..3).map(|_| pool.cut(HEAP, true).expect("a heap")).collect();
        let (_, number, at) = used[2];
        assert!(pool.put_keeping(number, at, HEAP, || 100_000, usize::MAX).is_none());
        let keep = Keep { heaps: 4, bytes: HEAP };
        let now = IDLE_MS + 50_000;
        let gone: Vec<_> = std::iter::from_fn(|| pool.longest_idle_past(now, IDLE_MS, keep)).map(|h| *h.made()).collect();
        assert_eq!(gone.len(), 4, "the one in use a while ago is the one that is kept");
        assert_eq!((pool.held().0, pool.held().2), (3, 1));
        assert!(pool.longest_idle_past(u64::MAX, IDLE_MS, keep).is_none());

        for heap in 10..16 {
            pool.install_empty(0, heap, MOST, now);
        }
        assert!(pool.longest_idle_past(now + IDLE_MS - 1, IDLE_MS, keep).is_some_and(|h| h.size == HEAP));
        assert!(pool.longest_idle_past(now + IDLE_MS - 1, IDLE_MS, keep).is_none(), "the small ones are too recent");
        let gone: Vec<_> = std::iter::from_fn(|| pool.longest_idle_past(now + IDLE_MS, IDLE_MS, keep)).collect();
        assert_eq!((gone.len(), pool.held().2 as u64 * MOST), (2, HEAP), "as many bytes as one large heap");
    }

    #[test]
    fn a_heap_of_the_other_side_is_not_counted() {
        let mut pool = Pool::<u32>::EMPTY;
        for heap in 0..4 {
            let number = pool.install_empty(0, heap, HEAP, 0);
            pool.belongs(number, heap % 2 == 0);
        }
        assert_eq!(pool.idle(IDLE_MS, IDLE_MS).count(), 2);
        assert!(pool.longest_idle_past(IDLE_MS, IDLE_MS, Keep::heaps(2)).is_none());
    }

    #[test]
    fn a_card_of_16_gb_gives_back_what_the_game_never_filled() {
        use crate::host::card_as::tests::{is_the_child, of_cards, that_are};
        use crate::memory::host_pools::Pool as Bytes;
        const NAME: &str = "a_card_of_16_gb_gives_back_what_the_game_never_filled";
        const MB: u64 = 1 << 20;
        if !is_the_child() {
            for given in [&[][..], &[(SWITCH, "0")], &[(later::APART_SWITCH, "0")]] {
                of_cards(&that_are(|card| card.word == "rtx5080"), module_path!(), NAME, given);
            }
            return;
        }
        let follows = [SWITCH, later::APART_SWITCH].iter().all(|name| std::env::var(name).is_err());
        crate::host::install_warp();
        let host = crate::host::host().expect("a host");
        let held = || {
            let (heaps, bytes, empty, _) = pools()[Kind::Upload as usize].held();
            (heaps, bytes / MB, empty)
        };
        let fill = |mb: u64, word: u32| {
            let (sent, data) = host.upload_buffer(Bytes::Upload, mb * MB).expect("upload memory");
            let words = unsafe { std::slice::from_raw_parts_mut(data.cast::<u32>(), (mb * MB / 4) as usize) };
            words.iter_mut().enumerate().for_each(|(at, slot)| *slot = at as u32 ^ word);
            (sent, words, word)
        };
        let whole = |words: &[u32], word: u32| words.iter().enumerate().all(|(at, slot)| *slot == at as u32 ^ word);
        let first = fill(1, 0);
        let wanted = stock::uploads(&host.device);
        let began = std::time::Instant::now();
        while held().0 < wanted && began.elapsed().as_secs() < 30 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(Kind::Upload.in_card_upload());
        assert_eq!((on(), held(), wanted), (follows, (7, 896, 6), 7));
        crate::diag::capture::world_drawn_for_test();
        let start = crate::host::now_ms();
        if !follows {
            second();
            assert_eq!(held(), (7, 896, 6));
            assert!(!super::super::demand::uploads_small(Kind::Upload), "and those of play are as large");
            return;
        }
        let look = |after: u64| {
            at(start + after, Some(after));
            held().0
        };
        assert_eq!([0, IDLE_MS - 1].map(look), [7, 7]);
        assert_eq!([IDLE_MS, IDLE_MS + 5_000].map(look), [6, 6]);
        assert_eq!([1, 2, 3, 4, 5, 6].map(|n| look(IDLE_MS + n * APART_MS)), [5, 4, 3, 2, 2, 2]);
        assert_eq!(held(), (2, 256, 1), "the one in use and one more");
        line();
        let burst: Vec<_> = (1..=20).map(|n| fill(24, n)).collect();
        let (heaps, mb, _) = held();
        println!("a burst of 480 MB: {heaps} heaps, {mb} MB");
        assert_eq!((mb - 256) % 32, 0);
        assert!((heaps as u64 - 2) * 32 == mb - 256 && mb >= 481, "those made in play are small");
        assert!(whole(first.1, first.2) && burst.iter().all(|(_, words, word)| whole(words, *word)));
        drop(burst);
    }
}
