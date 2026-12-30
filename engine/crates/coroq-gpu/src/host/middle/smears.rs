// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R16G16B16A16_FLOAT;

use super::carried::{GROUP, Groups, IN_THE_MIDDLE, IN_THE_TITLE_S, Made, Part, Passes, Places, Program, Shape, Views};
use super::compiled::with_the_engine;
#[cfg(test)]
use super::lock;
use super::still;
use crate::diag::turns::Turns;
use crate::host::HostList;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE_SMEARS";
const PROGRAM: u64 = 0x51e1_9585_b475_3814;
const READS: u32 = 1;
const WRITES: u32 = 2;
const HALVES: u32 = DXGI_FORMAT_R16G16B16A16_FLOAT.0 as u32;
const PARTS: &[Part] = &[(0, IN_THE_TITLE_S), (1, IN_THE_MIDDLE)];
const SOURCE: &str = include_str!("smears.hlsl");

static TURNS: Turns = Turns::of(SWITCH);
static HELD: AtomicU64 = AtomicU64::new(0);

pub(super) static PASSES: Passes = Passes::of(Shape {
    what: "the motion blur",
    programs: &[
        Program::of("KEEPS", SOURCE, with_the_engine!("smears.KEEPS")),
        Program::of("HOLDS", SOURCE, with_the_engine!("smears.HOLDS")),
    ],
    launches: 1,
    reads: READS,
    writes: WRITES,
    seen: 0,
    loads: &[DXGI_FORMAT_R16G16B16A16_FLOAT],
});

pub(crate) static PLACES: Places = Places { seen: &[], reads: &[], writes: &[(1, 3), (1, 4)] };

pub(crate) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    super::moves()
        && *ON.get_or_init(|| {
            let on = !std::env::var(SWITCH).is_ok_and(|asked| matches!(asked.trim(), "0" | "off" | "false"));
            tracing::info!(
                target: "coroq_gpu::host",
                on,
                "the image in the middle: what the title's image blurs as it moves stays blurred as far in it where it goes a \
                 little too slowly for the title to blur it ({SWITCH}: 0 as it goes there)"
            );
            on
        })
}

pub(crate) fn follows(program: u64) -> bool {
    if !asked() || !super::comes() || !TURNS.on() {
        return false;
    }
    #[cfg(test)]
    if for_test::knows(program) {
        return true;
    }
    program == PROGRAM
}

fn of_the_speeds(written: &[[u32; 3]]) -> Option<[u32; 2]> {
    let &[[across, down, 1], [width, height, 1]] = written else { return None };
    let covers = |tiles: u32, points: u32| tiles != 0 && [points / GROUP, points.div_ceil(GROUP)].contains(&tiles);
    (covers(across, width) && covers(down, height)).then_some([width, height])
}

pub(crate) fn records(list: &HostList, views: &Views) -> Result<(), &'static str> {
    let size = of_the_speeds(&views.written).ok_or("its textures are not of the sizes known")?;
    if views.formats.iter().any(|&format| format != HALVES) {
        return Err("its textures are not of the format known");
    }
    let [width, height] = size;
    PASSES.record(
        list,
        still::whenever_it_runs_again(),
        Made {
            launch: 0,
            parts: PARTS,
            each: [width, height, 0, 0, 0],
            groups: Groups::Of([width.div_ceil(GROUP), height.div_ceil(GROUP), 1]),
            room: 0,
            words: u64::from(width) * u64::from(height),
            other: None,
            views,
            beside: None,
            tally: None,
        },
        "layer: the motion blur, held in the image in the middle where the title's has it",
    )?;
    HELD.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

pub(crate) fn not_followed(why: &'static str) {
    PASSES.not_followed(why);
}

pub(super) fn taken() -> String {
    let left = PASSES.taken();
    match HELD.swap(0, Ordering::Relaxed) {
        0 if left.is_empty() => String::new(),
        held => format!(", the motion blur of {held} images held in the one between{left} ({SWITCH})"),
    }
}

#[cfg(test)]
pub(crate) mod for_test {
    use super::{Mutex, lock};

    static PROGRAMS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

    pub(crate) fn blurs(program: &str) {
        lock(&PROGRAMS).push(u64::from_str_radix(program, 16).expect("the hash of a program"));
    }

    pub(super) fn knows(program: u64) -> bool {
        lock(&PROGRAMS).contains(&program)
    }
}

#[cfg(test)]
mod tests;
