// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use super::carried::{
    CarriedOver, EYE, Groups, IN_THE_MIDDLE, IN_THE_TITLE_S, Launched, Made, Part, Passes, Places, Program, Recorded, Shape, Views,
};
use super::compiled::with_the_engine;
#[cfg(test)]
use super::lock;
use super::still;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_PANES";
const READS: u32 = 6;
const WRITES: u32 = 6;
const NEARER: u64 = 0x530;
const FADES: u64 = 0x760;
const TILES: [(u64, Of); 2] = [(0x5e7c_d6d3_557a_6c35, Of::Water), (0xa14c_1da4_be7b_9837, Of::Glass)];
const ENDS: usize = TILES.len();

const SOURCE: &str = concat!(include_str!("light_common.hlsl"), include_str!("panes.hlsl"));

static TURNS: Turns = Turns::of(SWITCH);
static TIMES: AtomicU32 = AtomicU32::new(0);

pub(super) static PASSES: Passes = Passes::of(Shape {
    what: "the light the rays bring to the water and the panes",
    programs: &[
        Program::of("KEEPS_WATER", SOURCE, with_the_engine!("panes.KEEPS_WATER")),
        Program::of("CARRIES_WATER", SOURCE, with_the_engine!("panes.CARRIES_WATER")),
        Program::of("KEEPS_GLASS", SOURCE, with_the_engine!("panes.KEEPS_GLASS")),
        Program::of("CARRIES_GLASS", SOURCE, with_the_engine!("panes.CARRIES_GLASS")),
    ],
    launches: LAUNCHES.len() as u32,
    reads: READS,
    writes: WRITES,
    seen: 4,
    loads: &[],
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    Water,
    Glass,
}

impl Of {
    fn parts(self) -> &'static [Part] {
        match self {
            Of::Water => &[(0, IN_THE_TITLE_S), (1, IN_THE_MIDDLE)],
            Of::Glass => &[(2, IN_THE_TITLE_S), (3, IN_THE_MIDDLE)],
        }
    }
}

#[derive(Debug)]
pub(crate) struct Launch {
    of: Of,
    program: u64,
    pub(crate) places: Places,
}

pub(crate) enum Follows {
    Tiles(usize),
    End(&'static Launch),
}

static LAUNCHES: [Launch; 2] = [
    Launch {
        of: Of::Water,
        program: 0x9a33_a94e_2820_9a2f,
        places: Places {
            seen: &[((1, 1), EYE), ((1, 0), 4), ((1, 1), EYE), ((1, 1), EYE)],
            reads: &[(1, 4), (1, 2), (1, 6), (1, 12)],
            writes: &[(1, 18)],
        },
    },
    Launch {
        of: Of::Glass,
        program: 0x3499_2f2b_65a7_89a5,
        places: Places {
            seen: &[((1, 1), EYE), ((1, 0), 4), ((0, 28), NEARER), ((0, 25), FADES)],
            reads: &[(0, 117), (1, 2), (1, 6), (0, 66), (0, 94)],
            writes: &[(1, 19)],
        },
    },
];

const DEPTH: usize = 0;
const OF_THE_RAYS: [usize; 2] = [1, 2];

impl Launch {
    fn written(&self, reads: &[[u32; 3]], writes: &[[u32; 3]]) -> Option<[u32; 2]> {
        let &[width, height, _] = writes.first().filter(|size| !size.contains(&0))?;
        let of = |n: usize| reads.get(n).map(|&[width, height, _]| [width, height]);
        let halved = [width.div_ceil(2), height.div_ceil(2)];
        let alike = of(DEPTH) == Some([width, height]) && OF_THE_RAYS.into_iter().all(|n| of(n) == Some(halved));
        alike.then_some([width, height])
    }
}

pub(super) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = middle_image::brings(SWITCH);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: where it takes the light the rays bring from the title's image, it also takes what the \
             water and the panes mirror, and traces no ray for them again ({SWITCH}: off unless 1)"
        );
        on
    })
}

pub(crate) fn follows(program: u64) -> Option<Follows> {
    if !still::keeps_panes() || !super::comes() {
        return None;
    }
    #[cfg(test)]
    if let Some(follows) = for_test::of(program) {
        return Some(follows);
    }
    if let Some(&(_, of)) = TILES.iter().find(|(tiles, _)| *tiles == program) {
        return Some(Follows::Tiles(of as usize));
    }
    LAUNCHES.iter().find(|launch| launch.program == program).filter(|_| TURNS.on()).map(Follows::End)
}

pub(super) fn whole(recorded: Recorded<{ 2 * ENDS }>) -> bool {
    let (ends, tiles) = recorded.launches.split_at(ENDS);
    recorded.is_of_one_place() && ends == tiles && ends.iter().all(|launches| *launches <= 1)
}

pub(crate) fn notes_tiles(list: &HostList, of: usize) {
    list.note_carried(CarriedOver { panes: Recorded::one(ENDS + of, None), ..CarriedOver::default() });
}

fn words([width, height]: [u32; 2]) -> u64 {
    let of = |by: u32| u64::from(width.div_ceil(by)) * u64::from(height.div_ceil(by));
    of(1) + 2 * of(2) + of(8)
}

pub(crate) fn records(
    list: &HostList, launch: &'static Launch, views: &Views, launched: Option<Launched<'_>>,
) -> Result<(), &'static str> {
    let size = launch.written(&views.read, &views.written).ok_or("its textures are not of the sizes known")?;
    let launched = launched.ok_or("the card does not tell how many groups it takes")?;
    PASSES.record(
        list,
        still::with_the_panes(),
        Made {
            launch: launch.of as u32,
            parts: launch.of.parts(),
            each: [size[0], size[1], 0, 1 + TIMES.fetch_add(1, Ordering::Relaxed), 0],
            groups: Groups::AsTheTitleS(launched),
            room: launch.of as usize,
            words: words(size),
            other: None,
            views,
            beside: None,
            tally: None,
        },
        "layer: what the water and the panes mirror, carried over into the image in the middle",
    )?;
    list.note_carried(CarriedOver { panes: Recorded::one(launch.of as usize, None), ..CarriedOver::default() });
    Ok(())
}

pub(crate) fn not_followed(why: &'static str) {
    PASSES.not_followed(why);
}

#[cfg(test)]
pub(crate) mod for_test {
    use super::{Follows, LAUNCHES, Launch, Mutex, TILES, lock};

    static PROGRAMS: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());

    pub(crate) fn launches() -> &'static [Launch; 2] {
        &LAUNCHES
    }

    pub(in crate::host::middle) fn tiles_and_ends() -> [[u64; 2]; 2] {
        [TILES.map(|(program, _)| program), LAUNCHES.each_ref().map(|launch| launch.program)]
    }

    pub(crate) fn mirrors(program: &str, launch: usize) {
        let program = u64::from_str_radix(program, 16).expect("the hash of a program");
        lock(&PROGRAMS).push((program, launch));
    }

    pub(super) fn of(program: u64) -> Option<Follows> {
        let launch = lock(&PROGRAMS).iter().find(|(known, _)| *known == program).map(|&(_, launch)| launch)?;
        Some(LAUNCHES.get(launch).map_or(Follows::Tiles(launch % LAUNCHES.len()), Follows::End))
    }
}

#[cfg(test)]
mod tests;
