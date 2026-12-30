// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R16_FLOAT, DXGI_FORMAT_R16_UINT};

use super::carried::{
    CarriedOver, EYE, GROUP, Groups, IN_THE_MIDDLE, IN_THE_TITLE_S, Made, Part, Passes, Places, Program, Recorded, Shape, Views,
};
use super::compiled::with_the_engine;
use super::still;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::presentation::middle_image;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_FAR_SHADOWS";
const READS: u32 = 6;
const WRITES: u32 = 6;
const COUNTER: u64 = 1524;

const BEFORE: [u64; 3] = [0xa1b2_0bc4_7e3c_9597, 0x1782_9ac7_1aab_4e8d, 0xe8c9_6235_8d86_2e3f];
const SUNS: usize = BEFORE.len() + 1;
const END: usize = BEFORE.len();
const LAMPS: usize = SUNS;
pub(super) const FOLLOWED: usize = SUNS + 2;

const SOURCE: &str = concat!(include_str!("light_common.hlsl"), include_str!("far.hlsl"));

static TURNS: Turns = Turns::of(SWITCH);

pub(super) static PASSES: Passes = Passes::of(Shape {
    what: "the shadows the rays find far away",
    programs: &[
        Program::of("KEEPS_SUN", SOURCE, with_the_engine!("far.KEEPS_SUN")),
        Program::of("CARRIES_SUN", SOURCE, with_the_engine!("far.CARRIES_SUN")),
        Program::of("KEEPS_LAMPS", SOURCE, with_the_engine!("far.KEEPS_LAMPS")),
        Program::of("CARRIES_LAMPS", SOURCE, with_the_engine!("far.CARRIES_LAMPS")),
    ],
    launches: LAUNCHES.len() as u32,
    reads: READS,
    writes: WRITES,
    seen: 2,
    loads: &[DXGI_FORMAT_R16_UINT, DXGI_FORMAT_R16_FLOAT],
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    Sun,
    Lamps,
}

impl Of {
    fn parts(self) -> &'static [Part] {
        match self {
            Of::Sun => &[(0, IN_THE_TITLE_S), (1, IN_THE_MIDDLE)],
            Of::Lamps => &[(2, IN_THE_TITLE_S), (3, IN_THE_MIDDLE)],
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
    Before(usize),
    End(&'static Launch),
}

static LAUNCHES: [Launch; 2] = [
    Launch {
        of: Of::Sun,
        program: 0xafee_a48b_bb99_13ad,
        places: Places { seen: &[((1, 4), EYE), ((0, 10), COUNTER)], reads: &[(1, 7)], writes: &[(1, 10)] },
    },
    Launch {
        of: Of::Lamps,
        program: 0xb0f7_1128_0e29_8008,
        places: Places { seen: &[((1, 4), EYE)], reads: &[(1, 5)], writes: &[(1, 6)] },
    },
];

impl Launch {
    fn written(&self, reads: &[[u32; 3]], writes: &[[u32; 3]]) -> Option<[u32; 2]> {
        let (&[width, height, _], &[across, down, _]) = reads.first().zip(writes.first())?;
        let halved = [width.div_ceil(2), height.div_ceil(2)] == [across, down];
        (halved && across * down != 0).then_some([width, height])
    }
}

pub(super) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = middle_image::brings(SWITCH);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: the shadows of the sun and of the lamps that rays find far away are carried over into it \
             from the title's image, and no ray is traced for them again ({SWITCH}: off unless 1)"
        );
        on
    })
}

pub(crate) fn follows(program: u64) -> Option<Follows> {
    if !still::keeps_far() || !super::comes() {
        return None;
    }
    #[cfg(test)]
    let program = still::kept::for_test::stood_for(program);
    if let Some(n) = BEFORE.iter().position(|&before| before == program) {
        return Some(Follows::Before(n));
    }
    LAUNCHES.iter().find(|launch| launch.program == program).map(Follows::End)
}

pub(super) fn whole(recorded: Recorded<FOLLOWED>) -> bool {
    let (suns, lamps) = recorded.launches.split_at(SUNS);
    let suns = suns == [1; SUNS] || suns == [0; SUNS];
    recorded.is_of_one_place() && suns && lamps[0] == lamps[1] && lamps[0] <= 1
}

pub(super) fn one_after_the_other(before: Recorded<FOLLOWED>, after: Recorded<FOLLOWED>) -> Recorded<FOLLOWED> {
    let ends_too_soon = before.launches[END] > 0 && after.launches[..END].iter().any(|&launches| launches > 0);
    before.with(after).and_apart_if(ends_too_soon)
}

fn notes(list: &HostList, launch: usize) {
    list.note_carried(CarriedOver { far: Recorded::one(launch, None), ..CarriedOver::default() });
}

pub(crate) fn notes_before(list: &HostList, n: usize) {
    notes(list, n);
}

fn words([width, height]: [u32; 2]) -> u64 {
    u64::from(width.div_ceil(2)) * u64::from(height.div_ceil(2))
}

pub(crate) fn records(list: &HostList, launch: &'static Launch, views: &Views) -> Result<(), &'static str> {
    let recorded = match launch.of {
        Of::Sun => END,
        Of::Lamps => {
            notes(list, LAMPS);
            LAMPS + 1
        }
    };
    if !TURNS.on() {
        return Ok(());
    }
    let size = launch.written(&views.read, &views.written).ok_or("its textures are not of the sizes known")?;
    let groups = size.map(|side| side.div_ceil(2 * GROUP));
    PASSES.record(
        list,
        still::with_what_is_far(),
        Made {
            launch: launch.of as u32,
            parts: launch.of.parts(),
            each: [size[0], size[1], 0, 0, 0],
            groups: Groups::Of([groups[0], groups[1], 1]),
            room: launch.of as usize,
            words: words(size),
            other: None,
            views,
            beside: None,
            tally: None,
        },
        "layer: the shadows the rays find far away, carried over into the image in the middle",
    )?;
    notes(list, recorded);
    Ok(())
}

pub(crate) fn not_followed(why: &'static str) {
    PASSES.not_followed(why);
}

#[cfg(test)]
pub(crate) mod for_test {
    use super::{BEFORE, LAUNCHES, Launch};

    pub(crate) fn launches() -> &'static [Launch; 2] {
        &LAUNCHES
    }

    pub(crate) fn programs() -> Vec<u64> {
        BEFORE.into_iter().chain(LAUNCHES.iter().map(|launch| launch.program)).collect()
    }
}

#[cfg(test)]
mod tests;
