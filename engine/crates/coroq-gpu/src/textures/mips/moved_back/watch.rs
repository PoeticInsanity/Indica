// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::memory::card_budget::again::has_room;
use crate::textures::heap::BLOCK;

pub(super) const OUTSIDE: u64 = 192 << 20;
pub(super) const LEFT: u64 = 64 << 20;
pub(super) const STEADY_MS: u64 = 10_000;
const SETTLED_MS: u64 = 2_000;
pub(super) const WATCHED_MS: u64 = 60_000;
const WAIT_MOST_MS: u64 = 960_000;

pub(super) struct Look {
    pub(super) outside: u64,
    pub(super) used: u64,
    pub(super) most: u64,
    pub(super) level: u8,
    pub(super) over: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Back,
    NoRoom,
    AllLooked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Said {
    Begins { outside: u64 },
    Ends(End),
    Judged { back: u64, stays: u64, out_again: u64, wait_ms: u64 },
}

#[derive(Clone, Copy)]
enum State {
    Rests,
    Wanted { since: u64 },
    Going { before: u64 },
    Watched { since: u64, before: u64, left: Option<u64>, out_again: u64 },
}

pub(super) struct Watch {
    state: State,
    stays: u64,
    wait_ms: u64,
}

impl Look {
    fn room_for(&self, more: u64) -> bool {
        has_room(self.used, self.most, self.level, self.over, more)
    }
}

impl Watch {
    pub(super) const NEW: Self = Self { state: State::Rests, stays: 0, wait_ms: STEADY_MS };

    pub(super) fn rests(&self) -> bool {
        matches!(self.state, State::Rests)
    }

    fn wanted(&self, look: &Look) -> bool {
        look.outside >= self.stays.saturating_add(OUTSIDE) && look.room_for(OUTSIDE)
    }

    pub(super) fn second(&mut self, now: u64, look: &Look, all_looked: bool) -> Option<Said> {
        match self.state {
            State::Rests => {
                self.stays = self.stays.min(look.outside);
                if self.wanted(look) {
                    self.state = State::Wanted { since: now };
                }
                None
            }
            State::Wanted { since } => {
                if !self.wanted(look) {
                    self.state = State::Rests;
                    return None;
                }
                if now - since < self.wait_ms {
                    return None;
                }
                self.state = State::Going { before: look.outside };
                Some(Said::Begins { outside: look.outside })
            }
            State::Going { before } => {
                let end = if look.outside <= LEFT {
                    End::Back
                } else if !look.room_for(BLOCK) {
                    End::NoRoom
                } else if all_looked {
                    End::AllLooked
                } else {
                    return None;
                };
                self.state = State::Watched { since: now, before, left: None, out_again: 0 };
                Some(Said::Ends(end))
            }
            State::Watched { since, before, left, out_again } => {
                let left = left.or_else(|| (now - since >= SETTLED_MS).then_some(look.outside));
                let out_again = left.map_or(0, |left| out_again.max(look.outside.saturating_sub(left)));
                self.state = State::Watched { since, before, left, out_again };
                let stays = left.filter(|_| now - since >= WATCHED_MS)?;
                self.wait_ms =
                    if out_again >= LEFT { (self.wait_ms * 2).clamp(WATCHED_MS, WAIT_MOST_MS) } else { STEADY_MS };
                self.stays = stays;
                self.state = State::Rests;
                Some(Said::Judged { back: before.saturating_sub(stays), stays, out_again, wait_ms: self.wait_ms })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::card_budget::pressure::{CALM, GIVE, LOWER};

    const MB: u64 = 1 << 20;
    const EIGHT_GB_MOST: u64 = 6_560;

    fn look(outside: u64, used: u64, level: u8) -> Look {
        Look { outside: outside * MB, used: used * MB, most: EIGHT_GB_MOST * MB, level, over: false }
    }

    fn said(watch: &mut Watch, seconds: std::ops::Range<u64>, look: Look, all_looked: bool) -> Vec<(u64, Said)> {
        seconds.filter_map(|n| Some((n, watch.second(n * 1000, &look, all_looked)?))).collect()
    }

    fn begins(mb: u64) -> Said {
        Said::Begins { outside: mb * MB }
    }

    #[test]
    fn what_a_peak_put_out_comes_back_ten_seconds_after_the_room_does() {
        let mut watch = Watch::NEW;
        assert!(said(&mut watch, 0..30, look(700, 7_190, GIVE), false).is_empty(), "the card is still full");
        assert!(said(&mut watch, 30..40, look(700, 6_368, LOWER), false).is_empty());
        assert_eq!(said(&mut watch, 40..60, look(700, 6_368, LOWER), false), [(40, begins(700))]);
        assert_eq!(said(&mut watch, 60..62, look(40, 6_558, LOWER), false), [(60, Said::Ends(End::Back))]);
    }

    #[test]
    fn nothing_moves_without_room_or_for_little() {
        for quiet in [look(700, 6_369, CALM), look(191, 4_000, CALM), look(700, 4_000, GIVE)] {
            let mut watch = Watch::NEW;
            assert!(said(&mut watch, 0..600, quiet, false).is_empty());
        }
        let over = Look { over: true, ..look(700, 4_000, CALM) };
        let mut watch = Watch::NEW;
        assert!(said(&mut watch, 0..600, over, false).is_empty());
    }

    #[test]
    fn room_that_comes_and_goes_begins_nothing() {
        let mut watch = Watch::NEW;
        for n in 0..60 {
            let begin = n * 10;
            assert!(said(&mut watch, begin..begin + 9, look(700, 6_000, CALM), false).is_empty());
            assert!(said(&mut watch, begin + 9..begin + 10, look(700, 7_000, LOWER), false).is_empty());
        }
    }

    #[test]
    fn it_stops_when_the_room_goes_or_all_was_looked_at() {
        for (now, all_looked, end) in [
            (look(700, 6_497, LOWER), false, End::NoRoom),
            (look(700, 6_000, GIVE), false, End::NoRoom),
            (look(700, 6_000, CALM), true, End::AllLooked),
            (look(64, 7_209, GIVE), true, End::Back),
        ] {
            let mut watch = Watch::NEW;
            assert_eq!(said(&mut watch, 0..11, look(700, 6_000, CALM), false), [(10, begins(700))]);
            assert!(said(&mut watch, 11..20, look(700, 6_496, LOWER), false).is_empty());
            assert_eq!(said(&mut watch, 20..22, now, all_looked), [(20, Said::Ends(end))]);
        }
    }

    #[test]
    fn what_stays_out_is_left_there_until_more_goes_out() {
        let mut watch = Watch::NEW;
        assert_eq!(said(&mut watch, 0..11, look(700, 6_000, CALM), false).len(), 1);
        assert_eq!(said(&mut watch, 11..12, look(300, 6_000, CALM), true), [(11, Said::Ends(End::AllLooked))]);
        let judged = Said::Judged { back: 400 * MB, stays: 300 * MB, out_again: 0, wait_ms: STEADY_MS };
        assert_eq!(said(&mut watch, 12..1_000, look(300, 6_000, CALM), false), [(71, judged)]);
        assert!(said(&mut watch, 1_000..2_000, look(491, 6_000, CALM), false).is_empty());
        assert_eq!(said(&mut watch, 2_000..2_011, look(492, 6_000, CALM), false), [(2_010, begins(492))]);
    }

    #[test]
    fn what_goes_out_again_within_the_minute_is_counted_and_the_next_time_waits_longer() {
        let mut watch = Watch::NEW;
        let mut now = 0;
        for wait in [60, 120, 240, 480, 960, 960] {
            let begun = said(&mut watch, now..now + 1_000, look(700, 6_000, CALM), false);
            assert_eq!(begun.len(), 1, "{wait}");
            now = begun[0].0 + 1;
            assert_eq!(said(&mut watch, now..now + 5, look(0, 6_000, CALM), false), [(now, Said::Ends(End::Back))]);
            let judged = said(&mut watch, now + 5..now + 61, look(700, 6_000, CALM), false);
            let again = Said::Judged { back: 700 * MB, stays: 0, out_again: 700 * MB, wait_ms: wait * 1000 };
            assert_eq!(judged, [(now + 60, again)]);
            now += 61;
        }
        let begun = said(&mut watch, now..now + 1_000, look(700, 6_000, CALM), false);
        assert_eq!(begun, [(now + 960, begins(700))]);
    }
}
