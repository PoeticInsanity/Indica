// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod reach;
pub mod rests;

use std::sync::Mutex;

use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R11G11B10_FLOAT};

use super::carried::{
    self, CarriedOver, EYE, GROUP, Groups, IN_THE_MIDDLE, IN_THE_TITLE_S, Made, Part, Passes, Place, Places, Program, Reads, Recorded,
    Shape, Views,
};
use super::compiled::with_the_engine;
use super::{lock, still};
use crate::host::HostList;

const READS: u32 = 2;
const WRITES: u32 = 6;
const EACH: u64 = 8;
const VOLUMES: u64 = 2;
const REACH: u64 = 1;
const PICTURE_ROOM: usize = 0;
const VOLUME_ROOM: usize = 1;
const GRID: (Place, u64) = ((0, 101), 0x4b8);
const LOADS: &[DXGI_FORMAT] = &[DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R11G11B10_FLOAT];

const ONE_BY_ONE: &str = concat!(include_str!("fog_common.hlsl"), include_str!("fog.hlsl"));
const AT_ONCE: &str = concat!(include_str!("fog_common.hlsl"), include_str!("fog_at_once.hlsl"));
const KEPT_SIDE_BY_SIDE: &str = concat!("#define SIDE_BY_SIDE 1\n", include_str!("fog_common.hlsl"), include_str!("fog.hlsl"));
const SIDE_BY_SIDE: &str = concat!("#define SIDE_BY_SIDE 1\n", include_str!("fog_common.hlsl"), include_str!("fog_at_once.hlsl"));
const LOOKS_AROUND: &str = concat!(
    "#define LOOKS_AROUND 1\n#define SIDE_BY_SIDE 1\n",
    include_str!("fog_common.hlsl"),
    include_str!("fog_at_once.hlsl")
);

pub(super) static PASSES: Passes = Passes::of(Shape {
    what: "the fog",
    programs: &[
        Program::of("KEEPS", ONE_BY_ONE, with_the_engine!("fog.KEEPS")),
        Program::of("CARRIES", ONE_BY_ONE, with_the_engine!("fog.CARRIES")),
        Program::of("KEEPS_VEIL", ONE_BY_ONE, with_the_engine!("fog.KEEPS_VEIL")),
        Program::of("CARRIES_VEIL", ONE_BY_ONE, with_the_engine!("fog.CARRIES_VEIL")),
        Program::of("KEEPS_GLOW", ONE_BY_ONE, with_the_engine!("fog.KEEPS_GLOW")),
        Program::of("CARRIES_GLOW", ONE_BY_ONE, with_the_engine!("fog.CARRIES_GLOW")),
        Program::at_once("CARRIES", AT_ONCE),
        Program::side_by_side("KEEPS", KEPT_SIDE_BY_SIDE, with_the_engine!("fog_side_by_side.KEEPS")),
        Program::side_by_side("CARRIES", SIDE_BY_SIDE, with_the_engine!("fog_side_by_side.CARRIES")),
        Program::side_by_side("CARRIES", LOOKS_AROUND, with_the_engine!("fog_around.CARRIES")),
        Program::side_by_side("KEEPS_VEIL", KEPT_SIDE_BY_SIDE, with_the_engine!("fog_side_by_side.KEEPS_VEIL")),
        Program::side_by_side("CARRIES_VEIL", KEPT_SIDE_BY_SIDE, with_the_engine!("fog_side_by_side.CARRIES_VEIL")),
        Program::side_by_side("KEEPS_GLOW", KEPT_SIDE_BY_SIDE, with_the_engine!("fog_side_by_side.KEEPS_GLOW")),
        Program::side_by_side("CARRIES_GLOW", KEPT_SIDE_BY_SIDE, with_the_engine!("fog_side_by_side.CARRIES_GLOW")),
    ],
    launches: LAUNCHES.len() as u32,
    reads: READS,
    writes: WRITES,
    seen: 2,
    loads: LOADS,
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    Veil,
    Picture,
    Glow,
}

impl Of {
    fn room(self) -> usize {
        if self == Of::Picture { PICTURE_ROOM } else { VOLUME_ROOM }
    }

    fn other_room(self) -> Option<usize> {
        (self == Of::Picture).then_some(VOLUME_ROOM)
    }

    fn parts(self, reads: Reads) -> &'static [Part] {
        match (self, reads) {
            (Of::Picture, Reads::OneByOne) => &[(0, IN_THE_TITLE_S), (1, IN_THE_MIDDLE)],
            (Of::Picture, Reads::AtOnce) => &[(0, IN_THE_TITLE_S), (6, IN_THE_MIDDLE)],
            (Of::Picture, Reads::SideBySide) => &[(7, IN_THE_TITLE_S), (8, IN_THE_MIDDLE), (9, IN_THE_MIDDLE)],
            (Of::Veil, Reads::SideBySide) => &[(10, IN_THE_TITLE_S), (11, IN_THE_MIDDLE)],
            (Of::Glow, Reads::SideBySide) => &[(12, IN_THE_TITLE_S), (13, IN_THE_MIDDLE)],
            (Of::Veil, _) => &[(2, IN_THE_TITLE_S), (3, IN_THE_MIDDLE)],
            (Of::Glow, _) => &[(4, IN_THE_TITLE_S), (5, IN_THE_MIDDLE)],
        }
    }
}

#[derive(Debug)]
pub(crate) struct Launch {
    of: Of,
    program: u64,
    pub(crate) places: Places,
}

const fn launches(of_the_picture: &'static [(Place, u64)]) -> [Launch; 3] {
    let volume = Places { seen: &[((1, 0), EYE), GRID], reads: &[], writes: &[(1, 5)] };
    let picture = Places {
        seen: of_the_picture,
        reads: &[(1, 15), (1, 6)],
        writes: &[(1, 17), (1, 23), (1, 25), (1, 19), (1, 20), (1, 18)],
    };
    [
        Launch { of: Of::Veil, program: 0x914e_8614_1fa3_b37f, places: volume },
        Launch { of: Of::Picture, program: 0x982f_3ccc_d5c0_4294, places: picture },
        Launch { of: Of::Glow, program: 0xe10b_afd8_8a74_67ad, places: volume },
    ]
}

static LAUNCHES: [Launch; 3] = launches(&[((1, 2), EYE), GRID]);

impl Launch {
    fn written(&self, reads: &[[u32; 3]], writes: &[[u32; 3]]) -> Option<[u32; 3]> {
        let size = *writes.first().filter(|size| !size.contains(&0))?;
        let alike = reads.iter().chain(writes).all(|other| *other == size);
        (alike && (size[2] > 1) == (self.of != Of::Picture)).then_some(size)
    }
}

pub(crate) fn launch(program: u64) -> Option<&'static Launch> {
    if !still::keeps_fog() || !super::comes() {
        return None;
    }
    #[cfg(test)]
    if let Some(launch) = for_test::of(program) {
        return Some(launch);
    }
    LAUNCHES.iter().find(|launch| launch.program == program)
}

#[cfg(test)]
pub(crate) mod for_test {
    use super::{LAUNCHES, Launch, Mutex, lock};

    static PROGRAMS: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());

    pub(crate) fn launches() -> &'static [Launch; 3] {
        &LAUNCHES
    }

    pub(crate) fn at_rest() -> &'static [Launch; 3] {
        &super::rests::LAUNCHES
    }

    pub(crate) fn foggy(program: &str, launch: usize) {
        let program = u64::from_str_radix(program, 16).expect("the hash of a program");
        lock(&PROGRAMS).push((program, launch));
    }

    pub(crate) fn reach() -> Option<f32> {
        super::reach::said_for_test()
    }

    pub(super) fn of(program: u64) -> Option<&'static Launch> {
        lock(&PROGRAMS).iter().find(|(known, _)| *known == program).map(|&(_, launch)| &LAUNCHES[launch])
    }
}

struct Volume(Mutex<[u32; 3]>);

impl Volume {
    const fn unknown() -> Volume {
        Volume(Mutex::new([0; 3]))
    }

    fn each(&self, of: Of, size: [u32; 3]) -> [u32; 5] {
        let mut volume = lock(&self.0);
        if of == Of::Picture {
            return each(size, *volume);
        }
        *volume = size;
        each(size, [0; 3])
    }
}

fn each([width, height, _]: [u32; 3], [wide, high, deep]: [u32; 3]) -> [u32; 5] {
    [width, height, wide, high, deep]
}

fn words(of: Of, [width, height, deep]: [u32; 3]) -> u64 {
    let each = if of == Of::Picture { EACH } else { VOLUMES };
    each * u64::from(width) * u64::from(height) * u64::from(deep)
}

static VOLUME: Volume = Volume::unknown();

pub(crate) fn records(list: &HostList, launch: &'static Launch, views: &Views) -> Result<(), &'static str> {
    let size = launch.written(&views.read, &views.written).ok_or("its textures are not of the sizes known")?;
    let [width, height, deep] = size;
    let kept = words(launch.of, size);
    let aside = if launch.of == Of::Picture { carried::left_aside_room([width, height]) } else { REACH };
    let written = PASSES.record(
        list,
        still::with_the_fog(),
        Made {
            launch: launch.of as u32,
            parts: launch.of.parts(carried::reads()),
            each: VOLUME.each(launch.of, size),
            groups: Groups::Of([width.div_ceil(GROUP), height.div_ceil(GROUP), deep]),
            room: launch.of.room(),
            words: kept + aside,
            other: launch.of.other_room(),
            views,
            beside: None,
            tally: reach::tally(launch.of, kept),
        },
        "layer: the fog, carried over into the image in the middle",
    )?;
    let recorded = Recorded::one(launch.of as usize, None).kept_as(written);
    list.note_carried(CarriedOver { fog: recorded, ..CarriedOver::default() });
    Ok(())
}

pub(crate) fn not_followed(why: &'static str) {
    PASSES.not_followed(why);
}

#[cfg(test)]
mod tests;
