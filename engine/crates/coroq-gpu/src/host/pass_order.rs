// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::diag::turns::Turns;

#[cfg(test)]
pub(crate) mod faults;
pub(crate) mod plan;
pub(crate) mod programs;
pub(crate) mod tally;

const SWITCH: &str = "COROQ_PASS_ORDER";

static TURNS: Turns = Turns::of(SWITCH);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Title,
    Needed,
    TurnedRound,
}

#[cfg(test)]
thread_local! {
    pub(crate) static FORCED: std::cell::Cell<Option<Way>> = const { std::cell::Cell::new(None) };
    pub(crate) static PLACED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Asked {
    way: Way,
    proved: bool,
    second: bool,
    placed: bool,
    every: bool,
}

impl Asked {
    fn by(value: Option<&str>) -> Asked {
        let words: Vec<&str> = value.unwrap_or("").split(',').map(str::trim).collect();
        let way = match words[0] {
            "1" => Way::Needed,
            "turned" => Way::TurnedRound,
            _ => Way::Title,
        };
        let has = |word| way != Way::Title && words[1..].contains(&word);
        Asked { way, proved: has("proved"), second: has("second"), placed: has("placed"), every: has("every") }
    }
}

fn asked() -> Asked {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = Asked::by(std::env::var(SWITCH).ok().as_deref());
        let Asked { way, proved, second, placed, every } = asked;
        if way != Way::Title {
            tracing::info!(
                target: "coroq_gpu::host",
                ?way,
                proved,
                second,
                placed,
                every,
                programs = programs::PROVED.len(),
                "pass order: in each list, dispatches whose every access is known run as soon as what they need is \
                 done, those that share nothing between the same two waits; the title's order everywhere else, and for \
                 every program whose accesses nobody has read ({SWITCH}=1,every: any program) \
                 ({SWITCH}=1, off by default; =turned runs each step the other way round, to prove it; =1,proved \
                 looks at every pair of each order again before it is written, and keeps the title's at the first \
                 doubt; =1,second does the same in the lists written a second time for the image in the middle; =1,placed also \
                 knows the buffers and textures the title gives by their address alone)"
            );
        }
        asked
    })
}

pub(crate) fn on() -> bool {
    asked().way != Way::Title
}

pub(crate) fn takes(program: &str) -> bool {
    let asked = asked();
    programs::takes(program, asked.way == Way::Title || asked.every)
}

pub(crate) fn proves() -> bool {
    cfg!(test) || asked().proved
}

pub(crate) fn orders_second_lists() -> bool {
    asked().second
}

pub(crate) fn reads_placed() -> bool {
    #[cfg(test)]
    if PLACED.get() {
        return true;
    }
    asked().placed
}

fn apart() -> bool {
    static APART: OnceLock<bool> = OnceLock::new();
    *APART.get_or_init(|| {
        let why = match () {
            _ if crate::memory::card_budget::share_pool() => "the title's targets share their memory on this card",
            _ if crate::host::arc::waits_by_launch() => "this card is asked to run its indirect launches one at a time",
            _ => return true,
        };
        tracing::warn!(target: "coroq_gpu::host", "pass order: {why}, the order stays the title's");
        false
    })
}

pub(crate) fn now() -> Way {
    #[cfg(test)]
    if let Some(way) = FORCED.get() {
        return way;
    }
    if on() && apart() && TURNS.on() { asked().way } else { Way::Title }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_stays_the_title_s_unless_asked() {
        let is = |value, way, proved, second| {
            assert_eq!(Asked::by(value), Asked { way, proved, second, placed: false, every: false }, "{value:?}");
        };
        let nothing_asked = ["", "0", "anything", "proved", "0,proved,second", ",second", "placed", "0,placed"];
        for title in nothing_asked.map(Some).into_iter().chain([None]) {
            is(title, Way::Title, false, false);
        }
        is(Some(" 1 "), Way::Needed, false, false);
        is(Some("turned"), Way::TurnedRound, false, false);
        is(Some("1,proved"), Way::Needed, true, false);
        is(Some("1, second"), Way::Needed, false, true);
        is(Some("turned,second,proved"), Way::TurnedRound, true, true);
        let placed = Asked { way: Way::Needed, proved: true, second: false, placed: true, every: false };
        assert_eq!(Asked::by(Some("1, placed ,proved")), placed);
        assert_eq!(Asked::by(Some("1,every,placed,proved")), Asked { every: true, ..placed });
        assert!(!Asked::by(Some("0,every")).every);
    }
}
