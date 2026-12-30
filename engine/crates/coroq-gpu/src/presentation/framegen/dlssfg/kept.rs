// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use super::{Feature, Generator, Presenting, asked, held, wanted_of};
use crate::memory::{ballast, card_budget::features};
use crate::presentation::framegen::automatic::{self, Reason, Room};
use crate::presentation::middle_image::{self, Stopped};
use crate::presentation::upscale::dlss;

pub(super) const SWITCH: &str = "COROQ_FG_KEPT_WHILE_SUSPENDED";
const SECONDS_TO_TAKE_IT_BACK: u32 = 2;
const ROOMY_CARD_MB: u64 = 11_500;

struct Kept {
    feature: Arc<Feature>,
    render: Option<[u32; 2]>,
    mb: u64,
    since: Instant,
    awaited: u32,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn asked_for(value: Option<&str>, card_mb: u64) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => card_mb >= ROOMY_CARD_MB,
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let card_mb = ballast::effective_size() >> 20;
        let on = asked_for(std::env::var(SWITCH).ok().as_deref(), card_mb);
        tracing::info!(
            on,
            card_mb,
            "DLSS frame generation: while the automatic mode suspends it, NVIDIA's part of it is {} ({SWITCH}: 1 kept, 0 let \
             go, unset kept on cards of {ROOMY_CARD_MB} MB or more)",
            if on { "kept, as long as the card has its reserve free" } else { "let go, and made again when it goes on" }
        );
        on
    })
}

fn is_short(room: Option<Room>) -> bool {
    room.is_some_and(|room| !room.holds(0))
}

fn figures(room: Option<Room>) -> String {
    room.map_or_else(|| "no figures".to_owned(), |r| format!("{} MB free, {} MB of reserve", r.free_mb, r.reserve_mb))
}

pub(super) fn keep(presenting: &mut Presenting) {
    if !automatic::holding() || !on() {
        return;
    }
    let room = automatic::room_now();
    if is_short(room) {
        tracing::info!("DLSS frame generation: suspended and let go, the card is short of memory ({})", figures(room));
        return;
    }
    let Some(feature) = presenting.feature.take_if(|feature| feature.made_for.generator == Generator::Dlss) else { return };
    let mb = features::held(features::Feature::FrameGeneration) >> 20;
    tracing::info!(
        kept_mb = mb,
        "DLSS frame generation: suspended and kept ready; it is let go if the card has less than its reserve free ({})",
        figures(room)
    );
    let before = held(&KEPT).replace(Kept { feature, render: dlss::context_render(), mb, since: Instant::now(), awaited: 0 });
    drop(before);
}

pub(super) fn take_back(generator: Generator) -> Option<Arc<Feature>> {
    let kept = held(&KEPT).take()?;
    if generator != Generator::Dlss {
        lets_go(kept, "another generator goes on");
        return None;
    }
    tracing::info!("DLSS frame generation: goes on with the part kept while it was suspended");
    Some(kept.feature)
}

#[cfg(test)]
pub(super) fn is_there() -> bool {
    held(&KEPT).is_some()
}

pub(crate) fn kept_mb() -> u64 {
    held(&KEPT).as_ref().map_or(0, |kept| kept.mb)
}

pub(super) fn shown_at(picture: (u32, u32, i32)) {
    let other = held(&KEPT).take_if(|kept| kept.feature.made_for.picture != picture);
    if let Some(kept) = other {
        lets_go(kept, "the picture has another size or format");
    }
}

pub(crate) fn second(room: impl FnOnce() -> Option<Room>) {
    let Some((made, render, since)) = held(&KEPT).as_ref().map(|kept| (kept.feature.made_for, kept.render, kept.since)) else { return };
    let (generator, each, _) = wanted_of(asked());
    let [then, now] = [render, dlss::context_render()].map(|render| render.map(|render| made.for_size(render)));
    let room = room();
    let short = is_short(room) || automatic::suspension() == Some(Reason::VramShort);
    let wanted_by_the_middle = middle_image::missed_since(since) == Some(Stopped::NoRoom);
    let awaited = !automatic::holding();
    let gone = held(&KEPT).take_if(|kept| {
        kept.awaited += u32::from(awaited);
        generator != Generator::Dlss || each == 0 || then != now || short || wanted_by_the_middle || kept.awaited > SECONDS_TO_TAKE_IT_BACK
    });
    let Some(kept) = gone else { return };
    if generator != Generator::Dlss || each == 0 {
        lets_go(kept, "it is asked for no more");
    } else if then != now {
        lets_go(kept, "DLSS draws at another size");
    } else if short {
        lets_go(kept, &format!("the card is short of memory, {}", figures(room)));
    } else if wanted_by_the_middle {
        lets_go(kept, "the image in the middle found no room");
    } else {
        lets_go(kept, "nothing took it back");
    }
}

fn lets_go(kept: Kept, why: &str) {
    tracing::info!(kept_mb = kept.mb, "DLSS frame generation: the part kept while it is suspended is let go: {why}");
    drop(kept);
}

#[test]
fn it_is_kept_on_a_card_of_12_gb_and_only_above_the_reserve() {
    const SIZES_MB: [u64; 7] = [0, 7_957, 9_983, 11_027, 11_994, 12_216, 16_002];
    let kept_by = |value: Option<&str>| SIZES_MB.map(|card_mb| asked_for(value, card_mb));
    for unset in [None, Some(""), Some("yes")] {
        assert_eq!(kept_by(unset), [false, false, false, false, true, true, true], "{unset:?}");
    }
    assert_eq!([Some(" 0 "), Some(" 1 ")].map(kept_by), [[false; 7], [true; 7]]);
    let room = |free_mb| Some(Room { free_mb, reserve_mb: 950 });
    assert_eq!([room(5316), room(950), room(949), room(-20), None].map(is_short), [false, false, true, true, false]);
}
