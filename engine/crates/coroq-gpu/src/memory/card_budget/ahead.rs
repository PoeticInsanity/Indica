// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Figures, Hold, figures, gate_hold, gate_on, hysteresis, look, may_grow, physical, shared_pressed};
use crate::memory::commit::margin;

const ABOVE_EMERGENCY: u64 = 512 << 20;

pub(crate) fn ahead_hold(bytes: u64) -> Option<Hold> {
    if *hysteresis::ENABLED && margin::arena_emergency_for(bytes.saturating_add(ABOVE_EMERGENCY)) {
        return None;
    }
    let (f, at_look) = look(true);
    if let Some(f) = f {
        let grown = crate::textures::heap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
        if !physical::room_for(f.used, grown, bytes) {
            return None;
        }
    }
    if gate_on() { gate_hold(bytes) } else { may_grow(bytes).then(Hold::none) }
}

pub(crate) fn ahead_pressed() -> bool {
    let emergency = if *hysteresis::ENABLED {
        margin::arena_emergency_for(0)
    } else {
        physical::is_tense() || margin::pressed()
    };
    shared_pressed() || goes_back(figures(), emergency)
}

fn goes_back(card: Option<Figures>, emergency: bool) -> bool {
    emergency || card.is_some_and(|f| f.used > f.target())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::{hysteresis::History, rules};
    use super::*;
    use crate::memory::commit::{arena_emergency, margin_pressed};
    use crate::textures::heap::ahead::{Did, Mode, Pool, Seen, look as look_at};

    const MB: u64 = 1 << 20;
    const HEAP: u64 = 64 * MB;
    const LIMIT_MB: u64 = 90_532;
    const SHORT_MB: u64 = 3_861;
    const EMERGENCY_MB: u64 = 1_024;
    const BUDGET_MB: u64 = 15_209;
    const DIP_MB: u64 = 13_848;

    struct Game {
        start: Instant,
        played: Duration,
        history: History,
        margin_mb: u64,
        used: u64,
        ahead: bool,
        made: u32,
        given_back: u32,
    }

    impl Game {
        fn new() -> Self {
            Self {
                start: Instant::now(),
                played: Duration::ZERO,
                history: History::default(),
                margin_mb: SHORT_MB,
                used: 9_954 * MB,
                ahead: false,
                made: 0,
                given_back: 0,
            }
        }

        fn figures(&mut self, budget_mb: u64) -> Figures {
            let system = budget_mb * MB;
            let emergency = arena_emergency(self.margin_mb, LIMIT_MB, 0);
            let now = self.start + self.played;
            let budget = self.history.observe_local(now, system, u64::MAX, [system, self.used], emergency, true);
            Figures { budget, system, used: self.used, shared: 0 }
        }

        fn play(&mut self, budget_mb: u64, ms: u64) {
            for _ in 0..ms / 50 {
                self.played += Duration::from_millis(50);
                let f = self.figures(budget_mb);
                let admitted = Figures { budget: f.system, ..f };
                let margin_mb = self.margin_mb;
                let emergency = |bytes: u64| arena_emergency(margin_mb, LIMIT_MB, bytes);
                let seen = Seen {
                    mode: Mode::On,
                    pool: Pool {
                        block: HEAP,
                        held: HEAP + if self.ahead { HEAP } else { 0 },
                        taken: HEAP - 20 * MB,
                        ahead: self.ahead,
                    },
                    grew: 0,
                    placed: false,
                    pressed: goes_back(Some(f), emergency(0)),
                    unused: false,
                };
                let fits = |bytes: u64| {
                    !emergency(bytes + ABOVE_EMERGENCY) && rules::may_grow(f.used, 0, bytes, admitted.target())
                };
                match look_at(seen, |bytes| fits(bytes).then_some(()), || Some(true), || true) {
                    Did::Made(_) => {
                        self.ahead = true;
                        self.made += 1;
                        self.used += HEAP;
                    }
                    Did::Dropped => {
                        self.ahead = false;
                        self.given_back += 1;
                        self.used -= HEAP;
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn a_heap_made_ahead_stays_through_the_dips_of_the_budget_while_the_commit_is_short() {
        let mut g = Game::new();
        assert!(margin_pressed(g.margin_mb, LIMIT_MB, false));
        assert!(!arena_emergency(g.margin_mb, LIMIT_MB, 0));
        for _ in 0..290 {
            g.play(DIP_MB, 1_400);
            assert!(g.ahead);
            g.play(BUDGET_MB, 350);
            assert!(g.ahead);
        }
        assert_eq!((g.made, g.given_back), (1, 0));
        g.used = g.figures(BUDGET_MB).target() + MB;
        g.play(BUDGET_MB, 1_000);
        assert_eq!((g.made, g.given_back), (1, 1));
    }

    #[test]
    fn the_commit_s_emergency_takes_the_heap_back_and_none_is_made_near_it() {
        let mut g = Game::new();
        g.play(BUDGET_MB, 1_000);
        assert_eq!((g.made, g.given_back), (1, 0));
        g.margin_mb = EMERGENCY_MB - 1;
        g.play(BUDGET_MB, 1_000);
        assert_eq!((g.made, g.given_back), (1, 1));
        g.margin_mb = EMERGENCY_MB + 512 + 63;
        g.play(BUDGET_MB, 1_000);
        assert_eq!((g.made, g.given_back), (1, 1));
        g.margin_mb = EMERGENCY_MB + 512 + 64;
        g.play(BUDGET_MB, 1_000);
        assert_eq!((g.made, g.given_back), (2, 1));
    }

    #[test]
    fn a_budget_that_falls_under_the_use_takes_the_heap_back() {
        let mut g = Game::new();
        g.play(BUDGET_MB, 1_000);
        assert_eq!((g.made, g.given_back), (1, 0));
        g.play(10_000, 1_000);
        assert_eq!((g.made, g.given_back), (1, 1));
    }
}
