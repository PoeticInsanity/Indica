// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{LOST, MOST_SAID, Patch, SUMS, SWITCH, Side, lock};
use crate::memory::fed_heap;
use crate::presentation::between::Bytes;

const IS_LOST_AFTER: Duration = Duration::from_millis(50);
const MOST: Duration = Duration::from_millis(500);

struct Rewritten {
    at: u64,
    was: Bytes,
    now: Vec<u8>,
    since: Instant,
    alike: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    There,
    Lost,
    NotTold,
}

static REWRITTEN: Mutex<Vec<Rewritten>> = Mutex::new(Vec::new());

pub(super) fn looks_at(written: Vec<(Vec<u8>, Patch)>) {
    let since = Instant::now();
    let new = |(now, Patch { at, was, .. })| Rewritten { at, was, now, since, alike: None };
    lock(&REWRITTEN).extend(written.into_iter().map(new));
}

impl Rewritten {
    fn looked(
        &mut self, title: Option<Vec<u8>>, card: impl FnOnce() -> Option<Option<Vec<u8>>>, at: Duration,
    ) -> Option<Found> {
        if title.is_none_or(|title| title != self.now) {
            return Some(Found::NotTold);
        }
        let too_late = (at >= MOST).then_some(Found::NotTold);
        match card() {
            Some(None) => Some(Found::NotTold),
            Some(Some(card)) if card == self.now => Some(Found::There),
            Some(Some(card)) if card[..] == self.was[..] => {
                let since = *self.alike.get_or_insert(at);
                if at >= since + IS_LOST_AFTER { Some(Found::Lost) } else { too_late }
            }
            _ => {
                self.alike = None;
                too_late
            }
        }
    }

    fn found(&mut self) -> Option<Found> {
        let (at, len) = (self.at, self.was.len());
        let read = |read: &dyn Fn(&mut [u8]) -> bool| {
            let mut bytes = vec![0; len];
            read(&mut bytes).then_some(bytes)
        };
        let title = read(&|to| crate::host::read_title(at as *const u8, to));
        let card = || fed_heap::is_at_rest(at, len).then(|| read(&|to| fed_heap::read_from_the_card(at, to)));
        self.looked(title, card, self.since.elapsed())
    }
}

pub(super) fn landed() {
    static SAID: AtomicU64 = AtomicU64::new(0);
    let sums = &SUMS[Side::With as usize];
    lock(&REWRITTEN).retain_mut(|rewritten| {
        let found = rewritten.found();
        match found {
            Some(Found::Lost) => {
                sums[LOST].fetch_add(1, Relaxed);
                if SAID.fetch_add(1, Relaxed) < MOST_SAID {
                    tracing::warn!(
                        target: "coroq_gpu::host",
                        "the image in the middle: {} bytes of bones at {:#x} are on the card as they were put back, not as the \
                         title wrote them since: what it wrote is lost ({SWITCH})",
                        rewritten.was.len(),
                        rewritten.at,
                    );
                }
            }
            Some(Found::NotTold) => _ = sums[LOST + 1].fetch_add(1, Relaxed),
            Some(Found::There) | None => {}
        }
        found.is_none()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewritten() -> Rewritten {
        Rewritten { at: 0, was: [1; 4].into(), now: vec![2; 4], since: Instant::now(), alike: None }
    }

    fn looks(title: impl Fn(u64) -> u8, card: impl Fn(u64) -> Option<Option<Vec<u8>>>) -> Option<(Found, u64)> {
        let mut of = rewritten();
        (0..1000).find_map(|ms| Some((of.looked(Some(vec![title(ms); 4]), || card(ms), Duration::from_millis(ms))?, ms)))
    }

    #[test]
    fn what_the_title_wrote_is_lost_only_where_the_card_keeps_what_was_put_back() {
        let keeps = |of: u8| move |_| Some(Some(vec![of; 4]));
        assert_eq!(looks(|_| 2, keeps(1)), Some((Found::Lost, 50)), "what the title has yet to tell of is not lost");
        assert_eq!(looks(|_| 2, keeps(2)), Some((Found::There, 0)));
        assert_eq!(looks(|_| 2, keeps(3)), Some((Found::NotTold, 500)), "moved again since");
        assert_eq!(looks(|_| 2, |_| None), Some((Found::NotTold, 500)), "copies are still to come");
        assert_eq!(looks(|_| 2, |_| Some(None)), Some((Found::NotTold, 0)), "the processor does not reach the card's memory");
        let comes_late = |ms: u64| if ms < 30 { None } else { Some(Some(vec![2; 4])) };
        assert_eq!(looks(|_| 2, comes_late), Some((Found::There, 30)));
    }

    #[test]
    fn a_later_write_that_is_there_does_not_vouch_for_the_one_before() {
        let writes_again = |ms: u64| if ms < 4 { 2 } else { 5 };
        let there = |ms: u64| Some(Some(vec![if ms < 4 { 1 } else { 5 }; 4]));
        assert_eq!(looks(writes_again, there), Some((Found::NotTold, 4)));
        assert_eq!(rewritten().looked(None, || Some(Some(vec![1; 4])), Duration::ZERO), Some(Found::NotTold));
    }
}
