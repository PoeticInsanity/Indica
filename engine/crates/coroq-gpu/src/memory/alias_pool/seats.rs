// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use crate::submission::barriers::{LAYOUT_UNDEFINED, WHOLE};
use crate::textures::resource::HostTexture;

const TARGET: u32 = 0x1;
const DEPTH: u32 = 0x2;
const UNORDERED: u32 = 0x4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sharing {
    None,
    UnderWhole,
    Every,
}

fn sharing_from(setting: Option<&str>, for_this_card: bool) -> Sharing {
    match setting.map(str::trim) {
        Some("0") => Sharing::None,
        Some("1") => Sharing::UnderWhole,
        Some("2") => Sharing::Every,
        _ if for_this_card => Sharing::UnderWhole,
        _ => Sharing::None,
    }
}

fn sharing() -> Sharing {
    static SHARING: OnceLock<Sharing> = OnceLock::new();
    *SHARING.get_or_init(|| {
        let setting = std::env::var("COROQ_ALIAS_KEEPERS_SHARE").ok();
        let sharing = sharing_from(setting.as_deref(), super::tiles::for_this_card());
        tracing::info!(
            asked = setting,
            "alias pool tiles: the textures the title goes on with after it let go of them {} (COROQ_ALIAS_KEEPERS_SHARE: \
             0 none, 1 those that only textures covering them whole lie over, 2 those another lies over in part too; unless \
             set, 1 where COROQ_ALIAS_TILES=auto takes pages, and 0 elsewhere)",
            match sharing {
                Sharing::None => "have memory of their own",
                Sharing::UnderWhole =>
                    "share the pool's pages where every texture over them covers them whole, and keep what they hold until \
                     one of those is written",
                Sharing::Every =>
                    "share the pool's pages, and keep what they hold until a texture that covers them whole is written",
            },
        );
        sharing
    })
}

pub(super) fn on() -> bool {
    sharing() != Sharing::None
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Said {
    pub(crate) taken: bool,
    pub(crate) written: bool,
}

struct There {
    covers: Box<[u64]>,
    under_whole: bool,
    under_filled: bool,
    keepers: Mutex<Vec<Weak<HostTexture>>>,
}

impl There {
    fn lost_to(&self, writer: &HostTexture) {
        lock(&self.keepers)
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|keeper| !std::ptr::eq(Arc::as_ptr(keeper), writer))
            .for_each(|keeper| keeper.stated(WHOLE, LAYOUT_UNDEFINED));
    }
}

pub(super) struct Seats {
    there: Box<[There]>,
    holding: Box<[AtomicU64]>,
}

const WORD: usize = u64::BITS as usize;

impl Seats {
    pub(super) fn of(
        together: &[Vec<bool>],
        covers: impl Fn(usize, usize) -> bool,
        filled: impl Fn(usize) -> bool,
    ) -> Arc<Self> {
        let words = together.len().div_ceil(WORD);
        let there = |i: usize| {
            let others = || (0..together.len()).filter(|&j| j != i && together[i][j]);
            let mut covered = vec![0u64; words];
            others().filter(|&j| covers(i, j)).for_each(|j| covered[j / WORD] |= 1 << (j % WORD));
            There {
                covers: covered.into(),
                under_whole: others().all(|j| covers(j, i)),
                under_filled: others().any(|j| filled(j) && covers(j, i)),
                keepers: Mutex::default(),
            }
        };
        Arc::new(Self {
            there: (0..together.len()).map(there).collect(),
            holding: (0..words).map(|_| AtomicU64::new(0)).collect(),
        })
    }
}

#[derive(Clone)]
pub(crate) struct Seat {
    among: Arc<Seats>,
    at: usize,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Seat {
    pub(super) fn new(among: &Arc<Seats>, at: usize) -> Self {
        Self { among: among.clone(), at }
    }

    fn there(&self) -> &There {
        &self.among.there[self.at]
    }

    pub(super) fn lets_a_keeper_in(&self, sharing: Sharing, flags: u32) -> bool {
        let written_by_the_title = flags & (TARGET | UNORDERED) != 0 && flags & DEPTH == 0;
        written_by_the_title
            && !self.there().under_filled
            && match sharing {
                Sharing::None => false,
                Sharing::UnderWhole => self.there().under_whole,
                Sharing::Every => true,
            }
    }

    pub(crate) fn taken_by(&self, keeper: &Arc<HostTexture>, bytes: u64) {
        super::tiles::dump::let_in(self.at);
        COUNT[LET_IN].fetch_add(1, Relaxed);
        COUNT[LET_IN_BYTES].fetch_add(bytes, Relaxed);
        let mut keepers = lock(&self.there().keepers);
        keepers.retain(|keeper| keeper.strong_count() > 0);
        keepers.push(Arc::downgrade(keeper));
    }

    pub(crate) fn covers(&self, other: &Seat) -> bool {
        Arc::ptr_eq(&self.among, &other.among)
            && (self.at == other.at || self.there().covers[other.at / WORD] >> (other.at % WORD) & 1 == 1)
    }

    pub(crate) fn submitted(&self, copy: &HostTexture, sub: [u32; 6], layout: u32, said: Said) {
        if said.written {
            self.written_over(|there| there.lost_to(copy));
            self.there().lost_to(copy);
        }
        if !copy.keeps_on_shared_pages() {
            copy.stated(sub, layout);
        } else if copy.stated_for_the_first_time() || said.taken {
            copy.stated(sub, layout);
            self.holds();
        } else {
            copy.stated_where_held(sub, layout);
        }
    }

    fn holds(&self) {
        self.among.holding[self.at / WORD].fetch_or(1 << (self.at % WORD), Relaxed);
    }

    fn written_over(&self, mut lost: impl FnMut(&There)) {
        for (n, (&here, holding)) in self.there().covers.iter().zip(&self.among.holding).enumerate() {
            if here & holding.load(Relaxed) == 0 {
                continue;
            }
            let mut gone = here & holding.fetch_and(!here, Relaxed);
            while gone != 0 {
                lost(&self.among.there[n * WORD + gone.trailing_zeros() as usize]);
                gone &= gone - 1;
            }
        }
    }
}

pub(crate) fn lets_a_keeper_in(address: usize, flags: u32) -> bool {
    let sharing = sharing();
    sharing != Sharing::None && super::seat(address).is_some_and(|seat| seat.lets_a_keeper_in(sharing, flags))
}

const LET_IN: usize = 0;
const LET_IN_BYTES: usize = 1;
const HELD: usize = 2;
const GONE: usize = 3;
const GONE_EARLIER: usize = 4;
const GONE_DISCARDED: usize = 5;

static COUNT: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

#[cfg(test)]
pub(crate) fn taken() -> [u64; 2] {
    let count = |at: usize| COUNT[at].load(Relaxed);
    [count(HELD), count(GONE) + count(GONE_EARLIER)]
}

pub(crate) fn taken_in_the_list(held: bool) {
    COUNT[if held { HELD } else { GONE }].fetch_add(1, Relaxed);
}

pub(crate) fn taken_at_the_start(held: bool, discarded: bool) {
    COUNT[if held { HELD } else { GONE_EARLIER }].fetch_add(1, Relaxed);
    COUNT[GONE_DISCARDED].fetch_add(u64::from(!held && discarded), Relaxed);
}

pub(super) fn text() -> String {
    let [let_in, bytes, held, gone, earlier, discarded] = COUNT.each_ref().map(|n| n.load(Relaxed));
    if let_in == 0 {
        return String::new();
    }
    format!(
        "; {let_in} more on the shared pages and not kept out ({} MB, COROQ_ALIAS_KEEPERS_SHARE), which the title took from \
         UNDEFINED {held} times with what they held, {gone} times once another was written over them in the same list and \
         {earlier} times in an earlier one ({discarded} of these with the discard)",
        bytes >> 20
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seats() -> [Seat; 4] {
        let together: Vec<Vec<bool>> = [[0, 1, 1, 0], [1, 0, 0, 0], [1, 0, 0, 0], [0, 0, 0, 0]]
            .iter()
            .map(|row| row.iter().map(|&n| n == 1).collect())
            .collect();
        let seats = Seats::of(&together, |j, i| [(0, 1), (0, 2), (1, 0)].contains(&(j, i)), |_| false);
        std::array::from_fn(|at| Seat::new(&seats, at))
    }

    #[test]
    fn the_members_that_go_on_from_undefined_share_where_the_card_or_the_switch_says_so() {
        for (setting, [on_others, on_this_one]) in [
            (None, [Sharing::None, Sharing::UnderWhole]),
            (Some("yes"), [Sharing::None, Sharing::UnderWhole]),
            (Some("0"), [Sharing::None; 2]),
            (Some(" 1 "), [Sharing::UnderWhole; 2]),
            (Some("2"), [Sharing::Every; 2]),
        ] {
            assert_eq!([false, true].map(|on| sharing_from(setting, on)), [on_others, on_this_one], "{setting:?}");
        }
        let [torn, whole, ..] = seats();
        for flags in [TARGET, UNORDERED, TARGET | UNORDERED] {
            assert!(!whole.lets_a_keeper_in(Sharing::None, flags) && whole.lets_a_keeper_in(Sharing::UnderWhole, flags));
            assert!(!torn.lets_a_keeper_in(Sharing::UnderWhole, flags) && torn.lets_a_keeper_in(Sharing::Every, flags));
        }
        for flags in [0, DEPTH, DEPTH | UNORDERED] {
            assert!(!whole.lets_a_keeper_in(Sharing::Every, flags), "{flags:#x}: filled by the title, or in two copies");
        }
        let pair = [vec![false, true], vec![true, false]];
        for (filled, let_in) in [(None, [true, true]), (Some(0), [true, false]), (Some(1), [false, true])] {
            let seats = Seats::of(&pair, |_, _| true, |j| filled == Some(j));
            let lets = [0, 1].map(|at| Seat::new(&seats, at).lets_a_keeper_in(Sharing::Every, UNORDERED));
            assert_eq!(lets, let_in, "{filled:?}: no barrier tells when its contents are written");
        }
    }

    #[test]
    fn a_member_knows_which_others_it_covers_whole() {
        let [first, second, third, alone] = seats();
        assert!(first.covers(&second) && second.covers(&first) && first.covers(&third));
        assert!(!third.covers(&first), "a part of it only");
        assert!(!second.covers(&third) && !alone.covers(&first));
        assert!(alone.covers(&alone.clone()), "another texture at its address");
        let [elsewhere, ..] = seats();
        assert!(!elsewhere.covers(&second), "another layout of the pool");
    }

    #[test]
    fn a_write_takes_what_is_held_on_its_pages_and_nothing_else() {
        const MANY: usize = 150;
        let pair = |i: usize, j: usize| i.abs_diff(j) == 70;
        let together: Vec<Vec<bool>> = (0..MANY).map(|i| (0..MANY).map(|j| pair(i, j)).collect()).collect();
        let seats = Seats::of(&together, |_, _| true, |_| false);
        let seat = |at: usize| Seat::new(&seats, at);
        let lost_to = |at: usize| {
            let mut lost = Vec::new();
            seat(at).written_over(|there| lost.push(seats.there.iter().position(|one| std::ptr::eq(one, there)).unwrap()));
            lost
        };
        assert_eq!(lost_to(70), [0; 0], "nothing held yet");
        [0, 1, 70, 71, 140, 149].into_iter().for_each(|at| seat(at).holds());
        assert_eq!(lost_to(70), [0, 140]);
        assert_eq!(lost_to(70), [0; 0], "once");
        assert_eq!(lost_to(141), [71]);
        assert_eq!(lost_to(79), [149]);
        assert_eq!(lost_to(0), [70], "not its own");
        assert_eq!(lost_to(71), [1]);
    }
}
