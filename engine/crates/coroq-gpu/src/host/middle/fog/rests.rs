// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::super::carried::{CarriedOver, EYE, GROUP, Groups, Made, Part, Passes, Place, Program, Reads, Shape, Views};
use super::super::compiled::with_the_engine;
use super::super::{asked as in_the_middle, lock, runs_again, still};
use super::{GRID, LOADS, Launch, READS, Volume, WRITES, launches, reach, words};
use crate::host::frame_time::Origin;
use crate::host::{Host, HostList};
use crate::submission::frame;
use crate::submission::queue::host_queues::GRAPHICS;

const BRIGHTENED_BY: (Place, u64) = ((0, 6), 8);
const AWAY_FROM_IT: (Place, u64) = ((1, 27), 0xcc);
pub(super) const LOOKED_THROUGH: u64 = 16;
const REACH_IN_IT: u64 = 11;
const TOLD_EVERY: Duration = Duration::from_secs(10);
const OLDEST: u64 = 8;
const SWITCH: &str = "COROQ_MIDDLE_IMAGE_FOG_RESTS";
const SOURCE: &str = concat!("#define RESTS 1\n", include_str!("../fog_common.hlsl"), include_str!("../fog.hlsl"));

pub(in crate::host::middle) static PASSES: Passes = Passes::of(Shape {
    what: "the fog at rest",
    programs: &[
        Program::of("KEEPS", SOURCE, with_the_engine!("fog_at_rest.KEEPS")),
        Program::of("CARRIES", SOURCE, with_the_engine!("fog_at_rest.CARRIES")),
        Program::of("KEEPS_VEIL", SOURCE, with_the_engine!("fog_at_rest.KEEPS_VEIL")),
        Program::of("CARRIES_VEIL", SOURCE, with_the_engine!("fog_at_rest.CARRIES_VEIL")),
        Program::of("KEEPS_GLOW", SOURCE, with_the_engine!("fog_at_rest.KEEPS_GLOW")),
        Program::of("CARRIES_GLOW", SOURCE, with_the_engine!("fog_at_rest.CARRIES_GLOW")),
    ],
    launches: LAUNCHES.len() as u32,
    reads: READS,
    writes: WRITES,
    seen: 4,
    loads: LOADS,
});

pub(super) static LAUNCHES: [Launch; 3] = launches(&[((1, 2), EYE), GRID, BRIGHTENED_BY, AWAY_FROM_IT]);

static ASKED: AtomicBool = AtomicBool::new(false);
static CHOSEN: AtomicU8 = AtomicU8::new(Fog::Off as u8);
static STATE: Mutex<State> = Mutex::new(State::new());

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fog {
    #[default]
    Off,
    Runs,
    Keeps,
    Rests,
}

impl Fog {
    fn left_out(self) -> bool {
        self == Fog::Rests
    }

    fn goes_unkept(self) -> bool {
        self != Fog::Keeps
    }
}

pub fn asks() {
    ASKED.store(true, Relaxed);
}

pub fn choose(fog: Fog) {
    CHOSEN.store(fog as u8, Relaxed);
}

pub fn chosen() -> Fog {
    [Fog::Off, Fog::Runs, Fog::Keeps, Fog::Rests][usize::from(CHOSEN.load(Relaxed))]
}

pub fn may_rest() -> bool {
    !in_the_middle() || stays_away()
}

pub(crate) fn stays_away() -> bool {
    in_the_middle() && once_turned_off() && !runs_again()
}

fn once_turned_off() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| goes_by(std::env::var(SWITCH).ok().as_deref()))
}

fn goes_by(value: Option<&str>) -> bool {
    value.is_some_and(|value| matches!(value.trim(), "1" | "on" | "true"))
}

fn asked() -> bool {
    ASKED.load(Relaxed) && may_rest()
}

pub(crate) fn followed() -> bool {
    asked() && chosen() != Fog::Off
}

pub(crate) fn launch(program: u64) -> Option<&'static Launch> {
    if !followed() {
        return None;
    }
    #[cfg(test)]
    if let Some(launch) = super::for_test::of(program) {
        return Some(&LAUNCHES[launch.of as usize]);
    }
    LAUNCHES.iter().find(|launch| launch.program == program)
}

static VOLUME: Volume = Volume::unknown();

pub(crate) fn records(list: &HostList, launch: &'static Launch, views: &Views) -> Result<(), &'static str> {
    let size = launch.written(&views.read, &views.written).ok_or("its textures are not of the sizes known")?;
    let [width, height, deep] = size;
    list.note_holds_no_words();
    let kept = words(launch.of, size);
    let made = |parts: &'static [Part], tally| Made {
        launch: launch.of as u32,
        parts,
        each: VOLUME.each(launch.of, size),
        groups: Groups::Of([width.div_ceil(GROUP), height.div_ceil(GROUP), deep]),
        room: launch.of.room(),
        words: kept + LOOKED_THROUGH,
        other: launch.of.other_room(),
        views,
        beside: None,
        tally,
    };
    let (keeps, carries) = launch.of.parts(Reads::OneByOne).split_at(1);
    let reach = reach::tally(launch.of, kept + REACH_IN_IT);
    PASSES.record(list, still::when_the_fog_is_kept(), made(keeps, reach), "layer: the fog, kept for the image it rests in")?;
    let carried = PASSES.record(list, still::with_the_fog(), made(carries, None), "layer: the fog, carried over from the image before")?;
    let resting = Followed::one(launch.of as usize, (carried.at, size), chosen());
    list.note_carried(CarriedOver { resting, ..CarriedOver::default() });
    Ok(())
}

pub(crate) fn not_followed(why: &'static str) {
    PASSES.not_followed(why);
}

type Kept = [(u64, [u32; 3]); 3];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::host) struct Followed {
    launches: [u32; 3],
    kept: Kept,
    chosen: Option<Fog>,
    of_two_minds: bool,
}

impl Followed {
    fn one(launch: usize, onto: (u64, [u32; 3]), chosen: Fog) -> Followed {
        let there = |n: usize| n == launch;
        Followed {
            launches: from_fn(|n| u32::from(there(n))),
            kept: from_fn(|n| if there(n) { onto } else { Default::default() }),
            chosen: Some(chosen),
            of_two_minds: false,
        }
    }

    pub(in crate::host::middle) fn with(self, other: Followed) -> Followed {
        Followed {
            launches: from_fn(|n| self.launches[n] + other.launches[n]),
            kept: from_fn(|n| if self.launches[n] > 0 { self.kept[n] } else { other.kept[n] }),
            chosen: self.chosen.or(other.chosen),
            of_two_minds: self.of_two_minds
                || other.of_two_minds
                || self.chosen.zip(other.chosen).is_some_and(|(one, other)| one != other),
        }
    }

    fn is_there(self) -> bool {
        self.launches != [0; 3]
    }

    fn whole(self) -> Option<Kept> {
        (self.launches == [1; 3] && !self.of_two_minds).then_some(self.kept)
    }
}

#[derive(Clone, Copy, Default)]
struct Told {
    since: Option<Instant>,
    images: u32,
    kept: u32,
    rested: u32,
    not_whole: u32,
    not_kept: u32,
}

impl Told {
    const NONE: Told = Told { since: None, images: 0, kept: 0, rested: 0, not_whole: 0, not_kept: 0 };

    fn line(&mut self, now: Instant) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) < TOLD_EVERY {
            return None;
        }
        let anew = Told { since: Some(now), ..Told::NONE };
        let Told { images, kept, rested, not_whole, not_kept, .. } = std::mem::replace(self, anew);
        (kept + rested + not_whole + not_kept > 0).then(|| {
            format!(
                "the fog: carried over from the image before in {rested} of {images} images and kept for it in {kept}; made \
                 all the same in {} it was to rest in (not all of its launches followed {not_whole}, nothing kept just before \
                 {not_kept})",
                not_whole + not_kept
            )
        })
    }
}

struct State {
    said: Fog,
    kept: Option<(Kept, u64)>,
    told: Told,
}

impl State {
    const fn new() -> State {
        State { said: Fog::Keeps, kept: None, told: Told::NONE }
    }

    fn gives_way(&mut self) -> bool {
        if self.said != Fog::Rests {
            self.kept = None;
        }
        self.said != Fog::Rests
    }

    fn has_kept(&self, what: Kept, image: u64) -> bool {
        self.kept.is_some_and(|(kept, at)| kept == what && image.saturating_sub(at) <= OLDEST)
    }

    fn goes(&mut self, of: Followed, image: u64) -> Fog {
        if !of.is_there() {
            return if self.said == Fog::Rests { Fog::Runs } else { self.said };
        }
        match (of.chosen.unwrap_or_default(), of.whole()) {
            (Fog::Rests, Some(kept)) if self.has_kept(kept, image) => Fog::Rests,
            (Fog::Rests, whole) => {
                let refused = if whole.is_some() { &mut self.told.not_kept } else { &mut self.told.not_whole };
                *refused += 1;
                Fog::Runs
            }
            (Fog::Keeps, Some(_)) => Fog::Keeps,
            _ => Fog::Runs,
        }
    }

    fn went(&mut self, of: Followed, said: Fog, image: u64) {
        self.said = said;
        if of.is_there() {
            self.told.images += 1;
            self.told.kept += u32::from(said == Fog::Keeps);
            self.told.rested += u32::from(said == Fog::Rests);
            self.kept = match said {
                Fog::Off | Fog::Runs => None,
                Fog::Keeps => of.whole().map(|kept| (kept, image)),
                Fog::Rests => self.kept,
            };
        }
    }
}

pub(in crate::host) fn sends(host: &Host, (number, queue): (u64, usize), runs: &[&HostList]) {
    if !ASKED.load(Relaxed) || queue != GRAPHICS {
        return;
    }
    let (mut state, may_rest) = (lock(&STATE), may_rest());
    if !may_rest && state.gives_way() {
        return;
    }
    let of = runs.iter().fold(Followed::default(), |all, run| all.with(run.deferred().carried.resting));
    let image = frame::current();
    let goes = state.goes(of, image);
    let said = if goes == state.said || host.says_of_the_fog(number, goes) { goes } else { state.said };
    state.went(of, said, image);
    if !may_rest {
        state.gives_way();
    }
    if let Some(line) = state.told.line(Instant::now()) {
        tracing::info!(target: "coroq_gpu::host", "{line}");
    }
}

impl Host {
    fn says_of_the_fog(&self, number: u64, goes: Fog) -> bool {
        let list = self.recorded_beside(number, "layer: whether the fog rests in this image", Vec::new(), |list| {
            still::fog_goes(list, goes.left_out(), goes.goes_unkept());
        });
        let sent = list.is_some();
        if sent {
            unsafe { self.execute_lists_from(Origin::Small, GRAPHICS, &[list]) };
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Kept = [(0x1000, [107, 60, 68]), (0x9000, [642, 360, 1]), (0x1000, [107, 60, 68])];

    fn fog(chosen: Fog, kept: Kept) -> Followed {
        [2, 0, 1].into_iter().map(|n| Followed::one(n, kept[n], chosen)).fold(Followed::default(), Followed::with)
    }

    fn sent_in(image: u64, state: &mut State, of: Followed) -> Fog {
        let goes = state.goes(of, image);
        state.went(of, goes, image);
        goes
    }

    fn sent(state: &mut State, of: Followed) -> Fog {
        sent_in(0, state, of)
    }

    #[test]
    fn the_fog_rests_only_after_an_image_that_kept_it_whole() {
        let mut state = State::new();
        let nothing = Followed::default();
        assert_eq!(sent(&mut state, nothing), Fog::Keeps, "what the card holds before anything is said");
        assert_eq!(sent(&mut state, fog(Fog::Rests, AT)), Fog::Runs, "nothing was kept yet");
        assert_eq!(sent(&mut state, fog(Fog::Keeps, AT)), Fog::Keeps);
        assert_eq!(sent(&mut state, nothing), Fog::Keeps, "a submission without the fog says nothing new");
        assert_eq!(sent(&mut state, fog(Fog::Rests, AT)), Fog::Rests);
        assert_eq!(sent(&mut state, nothing), Fog::Runs, "whatever comes after the fog at rest runs");
        assert_eq!(sent(&mut state, nothing), Fog::Runs);
        assert_eq!(sent(&mut state, fog(Fog::Rests, AT)), Fog::Rests, "twice in a row, from what was kept last");
        assert_eq!(sent(&mut state, fog(Fog::Runs, AT)), Fog::Runs);
        assert_eq!(sent(&mut state, fog(Fog::Rests, AT)), Fog::Runs, "what was kept is older than the image before");
        let Told { images, kept, rested, not_whole, not_kept, .. } = state.told;
        assert_eq!([images, kept, rested, not_whole, not_kept], [6, 1, 2, 0, 2]);
    }

    #[test]
    fn a_fog_that_is_not_whole_or_not_where_it_was_kept_runs() {
        let after_a_kept_one = |of: Followed| {
            let mut state = State::new();
            sent(&mut state, fog(Fog::Keeps, AT));
            sent(&mut state, of)
        };
        let [volume, picture, light] = AT;
        assert_eq!(after_a_kept_one(fog(Fog::Rests, AT)), Fog::Rests);
        assert_eq!(after_a_kept_one(fog(Fog::Rests, [volume, (0xA000, picture.1), light])), Fog::Runs, "kept in another place");
        assert_eq!(after_a_kept_one(fog(Fog::Rests, [volume, (picture.0, [962, 540, 1]), light])), Fog::Runs, "of another size");
        let two = [0, 1].into_iter().map(|n| Followed::one(n, AT[n], Fog::Rests)).fold(Followed::default(), Followed::with);
        assert_eq!(after_a_kept_one(two), Fog::Runs, "one of its launches is not there");
        assert_eq!(after_a_kept_one(fog(Fog::Rests, AT).with(two)), Fog::Runs, "launched twice");
        let of_two_minds = two.with(Followed::one(2, AT[2], Fog::Keeps));
        assert_eq!(after_a_kept_one(of_two_minds), Fog::Runs, "its lists were written under two choices");
        let mut state = State::new();
        sent(&mut state, two.with(Followed { chosen: Some(Fog::Keeps), ..Followed::default() }));
        assert_eq!(state.kept, None);
        assert_eq!(sent(&mut state, fog(Fog::Rests, AT)), Fog::Runs, "what was not kept whole is not carried over");
    }

    #[test]
    fn it_gives_way_to_an_image_in_the_middle_only_once_the_card_was_told_that_the_fog_runs() {
        let mut state = State::new();
        sent(&mut state, fog(Fog::Keeps, AT));
        sent(&mut state, fog(Fog::Rests, AT));
        assert!(!state.gives_way(), "the next image would be left without its fog");
        assert_eq!(state.kept, Some((AT, 0)), "a list written at rest may still be sent");
        assert_eq!(sent(&mut state, fog(Fog::Rests, AT)), Fog::Rests);
        assert_eq!(sent(&mut state, Followed::default()), Fog::Runs);
        assert!(state.gives_way());
        assert_eq!(sent(&mut state, fog(Fog::Rests, AT)), Fog::Runs, "nothing kept before it is carried over after it");
    }

    #[test]
    fn it_rests_beside_an_image_in_the_middle_that_is_turned_off_unless_told_otherwise() {
        assert!([Some("1"), Some(" on "), Some("true")].into_iter().all(goes_by));
        assert!(![None, Some(""), Some("0"), Some("off")].into_iter().any(goes_by));
    }

    #[test]
    fn a_list_that_could_not_be_made_leaves_the_card_as_it_was_told_before() {
        let mut state = State::new();
        sent(&mut state, fog(Fog::Keeps, AT));
        let rests = fog(Fog::Rests, AT);
        assert_eq!(state.goes(rests, 1), Fog::Rests);
        state.went(rests, state.said, 1);
        assert_eq!((state.said, state.kept), (Fog::Keeps, Some((AT, 1))), "the image was made, and kept as the one before");
        assert_eq!(sent(&mut state, rests), Fog::Rests);
    }

    #[test]
    fn a_fog_kept_long_ago_is_not_carried_over() {
        let mut state = State::new();
        sent_in(100, &mut state, fog(Fog::Keeps, AT));
        for image in 101..=100 + OLDEST {
            assert_eq!(sent_in(image, &mut state, fog(Fog::Rests, AT)), Fog::Rests, "image {image}");
        }
        assert_eq!(sent_in(101 + OLDEST, &mut state, fog(Fog::Rests, AT)), Fog::Runs, "a choice nobody makes anew");
        sent_in(200, &mut state, fog(Fog::Keeps, AT));
        (201..264).for_each(|image| _ = sent_in(image, &mut state, Followed::default()));
        assert_eq!(sent_in(264, &mut state, fog(Fog::Rests, AT)), Fog::Runs, "nothing of it was followed for a while");
        assert_eq!(state.told.not_kept, 2);
    }

    #[test]
    fn it_tells_every_ten_seconds_how_often_the_fog_rested() {
        let (mut state, start) = (State::new(), Instant::now());
        assert_eq!(state.told.line(start), None);
        [Fog::Keeps, Fog::Rests, Fog::Runs].repeat(40).into_iter().for_each(|chosen| _ = sent(&mut state, fog(chosen, AT)));
        sent(&mut state, fog(Fog::Rests, AT));
        assert_eq!(state.told.line(start + Duration::from_secs(9)), None);
        let line = state.told.line(start + TOLD_EVERY).expect("a line");
        let told = ["in 40 of 121 images and kept for it in 40", "nothing kept just before 1"];
        assert!(told.iter().all(|told| line.contains(told)), "{line}");
        assert_eq!(state.told.line(start + 2 * TOLD_EVERY), None, "nothing to say of a fog that never rests");
    }
}
