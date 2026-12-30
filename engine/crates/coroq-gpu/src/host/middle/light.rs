// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod filled;
mod rides;

#[cfg(test)]
use std::sync::Mutex;
use std::sync::OnceLock;

use super::carried::{
    self, Beside, CarriedOver, EYE, GROUP, Groups, IN_THE_MIDDLE, IN_THE_TITLE_S, Made, Part, Passes, Place, Places, Program, Reads,
    Recorded, Shape, Views,
};
use super::compiled::with_the_engine;
#[cfg(test)]
use super::lock;
use super::still;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::presentation::middle_image;
use crate::presentation::upscale::rr::hit;

const READS: u32 = 6;
const WRITES: u32 = 6;
const EACH: u64 = 6;
const REACH: u32 = 2;

const BESIDE_WHAT_HID: u32 = 1;
const BESIDE_WHAT_RIDES: u32 = 2;
const ONLY_HOW_FAR: u32 = 4;
const WITHOUT_A_NOTE: u32 = 8;
const FROM_THE_EYE: u32 = 16;
const HOW_FAR_UNREAD: u32 = 32;

const EVERY_MIRROR: &str = "COROQ_MIDDLE_IMAGE_EVERY_MIRROR";
const ONLY_READ: &str = "COROQ_MIDDLE_IMAGE_REACH_ONLY_READ";

const ONE_BY_ONE: &str = concat!(
    include_str!("light_common.hlsl"),
    include_str!("light_uncovered.hlsl"),
    include_str!("light_rides.hlsl"),
    include_str!("light.hlsl")
);
const AT_ONCE: &str = concat!(
    include_str!("light_common.hlsl"),
    include_str!("light_uncovered.hlsl"),
    include_str!("light_rides.hlsl"),
    include_str!("light_at_once.hlsl")
);
const KEPT_SIDE_BY_SIDE: &str = concat!(
    "#define SIDE_BY_SIDE 1\n",
    include_str!("light_common.hlsl"),
    include_str!("light_uncovered.hlsl"),
    include_str!("light.hlsl")
);
const SIDE_BY_SIDE: &str = concat!(
    "#define SIDE_BY_SIDE 1\n",
    include_str!("light_common.hlsl"),
    include_str!("light_uncovered.hlsl"),
    include_str!("light_rides.hlsl"),
    include_str!("light_at_once.hlsl")
);
const LOOKS_AROUND: &str = concat!(
    "#define LOOKS_AROUND 1\n#define SIDE_BY_SIDE 1\n",
    include_str!("light_common.hlsl"),
    include_str!("light_uncovered.hlsl"),
    include_str!("light_rides.hlsl"),
    include_str!("light_at_once.hlsl")
);

pub(super) static PASSES: Passes = Passes::of(Shape {
    what: "the light the rays bring",
    programs: &[
        Program::of("KEEPS", ONE_BY_ONE, with_the_engine!("light.KEEPS")),
        Program::of("CARRIES", ONE_BY_ONE, with_the_engine!("light.CARRIES")),
        Program::of("NOTES", ONE_BY_ONE, with_the_engine!("light.NOTES")),
        Program::of("KEEPS_MIRRORS", ONE_BY_ONE, with_the_engine!("light.KEEPS_MIRRORS")),
        Program::of("MIRRORS", ONE_BY_ONE, with_the_engine!("light.MIRRORS")),
        Program::at_once("CARRIES", AT_ONCE),
        Program::at_once("MIRRORS", AT_ONCE),
        Program::side_by_side("KEEPS", KEPT_SIDE_BY_SIDE, with_the_engine!("light_side_by_side.KEEPS")),
        Program::side_by_side("CARRIES", SIDE_BY_SIDE, with_the_engine!("light_side_by_side.CARRIES")),
        Program::side_by_side("CARRIES", LOOKS_AROUND, with_the_engine!("light_around.CARRIES")),
        Program::side_by_side("NOTES", KEPT_SIDE_BY_SIDE, with_the_engine!("light_side_by_side.NOTES")),
        Program::side_by_side("KEEPS_MIRRORS", KEPT_SIDE_BY_SIDE, with_the_engine!("light_side_by_side.KEEPS_MIRRORS")),
        Program::side_by_side("MIRRORS", SIDE_BY_SIDE, with_the_engine!("light_side_by_side.MIRRORS")),
        Program::side_by_side("MIRRORS", LOOKS_AROUND, with_the_engine!("light_around.MIRRORS")),
    ],
    launches: LAUNCHES.len() as u32,
    reads: READS,
    writes: WRITES,
    seen: 1,
    loads: &[],
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    Ground,
    Mirrors,
}

impl Of {
    fn parts(self, reads: Reads) -> &'static [Part] {
        match (self, reads) {
            (Of::Ground, Reads::OneByOne) => &[(0, IN_THE_MIDDLE), (1, IN_THE_MIDDLE)],
            (Of::Ground, Reads::AtOnce) => &[(0, IN_THE_MIDDLE), (5, IN_THE_MIDDLE)],
            (Of::Ground, Reads::SideBySide) => &[(7, IN_THE_MIDDLE), (8, IN_THE_MIDDLE), (9, IN_THE_MIDDLE)],
            (Of::Mirrors, Reads::OneByOne) => &[(2, IN_THE_TITLE_S), (3, IN_THE_MIDDLE), (4, IN_THE_MIDDLE)],
            (Of::Mirrors, Reads::AtOnce) => &[(2, IN_THE_TITLE_S), (3, IN_THE_MIDDLE), (6, IN_THE_MIDDLE)],
            (Of::Mirrors, Reads::SideBySide) => {
                &[(10, IN_THE_TITLE_S), (11, IN_THE_MIDDLE), (12, IN_THE_MIDDLE), (13, IN_THE_MIDDLE)]
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct Launch {
    of: Of,
    program: u64,
    pub(crate) places: Places,
    pub(crate) traced: Option<Traced>,
    says_what_goes: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Traced {
    pub(crate) told: Place,
    pub(crate) from: u64,
    pub(crate) every_point: bool,
}

const OF_THE_PASS: Place = (0, 129);
const LESS_THAN_EVERY_POINT: Traced = Traced { told: OF_THE_PASS, from: 0, every_point: false };
const EVERY_POINT: Traced = Traced { told: OF_THE_PASS, from: 48, every_point: true };

const fn mirrors(program: u64, traced: Traced, reads: &'static [Place; READS as usize], writes: &'static [Place]) -> Launch {
    Launch {
        of: Of::Mirrors,
        program,
        places: Places { seen: &[((1, 1), EYE)], reads, writes },
        traced: Some(traced),
        says_what_goes: false,
    }
}

static LAUNCHES: [Launch; 2] = [
    Launch {
        of: Of::Ground,
        program: 0x34fb_51b8_a031_2e82,
        places: Places {
            seen: &[((1, 0), EYE)],
            reads: &[(0, 86), (0, 58), (0, 65), (1, 2), (1, 8)],
            writes: &[(1, 23), (1, 21), (1, 16), (1, 17), (1, 18), (1, 26)],
        },
        traced: None,
        says_what_goes: false,
    },
    Launch {
        says_what_goes: true,
        ..mirrors(
            0x7188_3e40_620a_567a,
            LESS_THAN_EVERY_POINT,
            &[(0, 94), (0, 56), (0, 66), (1, 11), (1, 7), (1, 2)],
            &[(1, 16), (1, 17)],
        )
    },
];

const AT_LESS: &[Place; READS as usize] = &[(0, 94), (0, 56), (0, 66), (1, 12), (1, 8), (1, 7)];
const AT_EACH: &[Place; READS as usize] = &[(0, 94), (0, 56), (0, 66), (1, 12), (1, 7), (1, 5)];

static OTHER_MIRRORS: [Launch; 5] = [
    mirrors(0x0ffd_3b91_1e35_e7d0, LESS_THAN_EVERY_POINT, AT_LESS, &[(1, 17), (1, 18)]),
    mirrors(0x6547_aeee_f562_cc81, LESS_THAN_EVERY_POINT, AT_LESS, &[(1, 17)]),
    mirrors(0x4031_c6c0_5fa7_ec48, EVERY_POINT, AT_EACH, &[(1, 15), (1, 16)]),
    mirrors(0x3c9d_23fa_83d6_3d43, EVERY_POINT, AT_EACH, &[(1, 15), (1, 16)]),
    mirrors(0x81c5_35cf_85fd_9fd5, EVERY_POINT, AT_EACH, &[(1, 15)]),
];

const AS_WIDE_AS_WHAT_IS_WRITTEN: [usize; 4] = [0, 1, 3, 4];
const OF_THE_WHOLE: usize = 5;

impl Launch {
    fn written(&self, reads: &[[u32; 2]], writes: &[[u32; 2]]) -> Option<[u32; 2]> {
        let size = *writes.first().filter(|size| !size.contains(&0))?;
        let alike = writes.iter().take(OF_THE_WHOLE).all(|other| *other == size);
        let wide = |n: usize| reads.get(n).is_some_and(|read| read[0] >= size[0] && read[1] >= size[1]);
        (alike && AS_WIDE_AS_WHAT_IS_WRITTEN.into_iter().all(wide)).then_some(size)
    }

    fn told(&self) -> u32 {
        let told = |so: bool, by: u32| if self.of == Of::Mirrors && so { by } else { 0 };
        told(!self.says_what_goes, ONLY_HOW_FAR)
            | told(self.places.writes.len() < 2, WITHOUT_A_NOTE)
            | told(self.traced.is_some_and(|traced| traced.every_point), FROM_THE_EYE)
    }
}

fn every_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(EVERY_MIRROR);
    let on = *ON.get_or_init(|| {
        let on = std::env::var(EVERY_MIRROR).is_ok_and(|said| matches!(said.trim(), "1" | "on" | "true"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: the light of the rays is also carried over into it where the reflections are traced at \
             every point, in Ultra or without the title's denoiser ({EVERY_MIRROR}: off unless 1)"
        );
        on
    });
    on && TURNS.on()
}

fn only_read() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(ONLY_READ);
    let on = *ON.get_or_init(|| {
        let on = middle_image::brings(ONLY_READ);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: how far its mirrors reach is worked out only where Ray Reconstruction reads it ({ONLY_READ}: on \
             with it, 0 off)"
        );
        on
    });
    on && TURNS.on()
}

fn left_unread<T>(reaches: Option<&Option<T>>, only_read: impl FnOnce() -> bool) -> u32 {
    if reaches.is_some_and(Option::is_none) && only_read() { HOW_FAR_UNREAD } else { 0 }
}

pub(crate) fn launch(program: u64) -> Option<&'static Launch> {
    if !still::keeps_light() || !super::comes() {
        return None;
    }
    #[cfg(test)]
    if let Some(launch) = for_test::of(program) {
        return Some(launch);
    }
    followed(program, every_mirror)
}

fn followed(program: u64, every_mirror: impl FnOnce() -> bool) -> Option<&'static Launch> {
    let of_it = |launch: &&Launch| launch.program == program;
    LAUNCHES.iter().find(of_it).or_else(|| OTHER_MIRRORS.iter().find(of_it).filter(|_| every_mirror()))
}

#[cfg(test)]
pub(crate) mod for_test {
    use super::{LAUNCHES, Launch, Mutex, OTHER_MIRRORS, lock};

    static PROGRAMS: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());

    pub(crate) fn launches() -> impl Iterator<Item = &'static Launch> {
        LAUNCHES.iter().chain(&OTHER_MIRRORS)
    }

    pub(crate) fn follows(program: u64) -> bool {
        super::followed(program, super::every_mirror).is_some()
    }

    pub(crate) fn programs() -> impl Iterator<Item = u64> {
        launches().map(|launch| launch.program)
    }

    pub(crate) fn lit(program: &str, launch: usize) {
        let program = u64::from_str_radix(program, 16).expect("the hash of a program");
        lock(&PROGRAMS).push((program, launch));
    }

    pub(super) fn of(program: u64) -> Option<&'static Launch> {
        lock(&PROGRAMS).iter().find(|(known, _)| *known == program).and_then(|&(_, launch)| launches().nth(launch))
    }
}

fn area([width, height]: [u32; 2]) -> u64 {
    u64::from(width) * u64::from(height)
}

fn tally_at(size: [u32; 2]) -> u64 {
    EACH * area(size) + area(size.map(|side| side.div_ceil(2)))
}

fn words(size: [u32; 2], traced: [u32; 2]) -> u64 {
    tally_at(size) + filled::TALLY + 2 * area(traced)
}

fn looks([beside_what_hid, beside_what_rides]: [bool; 2]) -> u32 {
    let asked = |on: bool, of: u32| if on { of } else { 0 };
    asked(beside_what_hid, BESIDE_WHAT_HID) | asked(beside_what_rides, BESIDE_WHAT_RIDES)
}

pub(crate) fn records(
    list: &HostList, launch: &'static Launch, views: &Views, traced: impl FnOnce(Traced, [u32; 2]) -> Option<[u32; 2]>,
) -> Result<(), &'static str> {
    let flat = |sizes: &[[u32; 3]]| sizes.iter().map(|&[width, height, _]| [width, height]).collect::<Vec<_>>();
    let (read, written) = (flat(&views.read), flat(&views.written));
    let size = launch.written(&read, &written).ok_or("its textures are not of the sizes known")?;
    let traced = match launch.traced {
        Some(at) => read.last().and_then(|&hit| traced(at, hit)).ok_or("the size its rays were traced at is not known")?,
        None => size.map(|side| side.div_ceil(2)),
    };
    if traced[0] > size[0] || traced[1] > size[1] {
        return Err("its rays were traced at more points than it writes");
    }
    let beside_it = [filled::on(), rides::on()];
    let beside = launch.traced.map(|_| Beside { at: REACH, reach: hit::taken_for_the_middle(traced) });
    let unread = left_unread(beside.as_ref().map(|beside| &beside.reach), only_read);
    let written = PASSES.record(
        list,
        still::with_the_light(),
        Made {
            launch: launch.of as u32,
            parts: launch.of.parts(carried::reads()),
            each: [size[0], size[1], traced[0], traced[1], looks(beside_it) | launch.told() | unread],
            groups: Groups::Of([size[0].div_ceil(GROUP), size[1].div_ceil(GROUP), 1]),
            room: 0,
            words: words(size, traced) + carried::left_aside_room(size),
            other: None,
            views,
            beside,
            tally: (beside_it != [false; 2] && launch.of == Of::Ground && filled::told()).then(|| filled::tally(tally_at(size))).flatten(),
        },
        "layer: the light the rays bring, carried over into the image in the middle",
    )?;
    let recorded = Recorded::one(launch.of as usize, Some((written.at, size))).kept_as(written);
    list.note_carried(CarriedOver { light: recorded, ..CarriedOver::default() });
    list.note_read_again(&views.onto);
    Ok(())
}

pub(super) fn taken() -> String {
    PASSES.taken() + &filled::taken()
}

pub(crate) fn not_followed(why: &'static str) {
    PASSES.not_followed(why);
}

#[cfg(test)]
pub(super) mod tests;
