// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::{Bound, FLAG_IN_PARTS, GROUPS_PER_PART, WATCHED_BIT, guard};
use crate::diag::turns::Turns;
use crate::host::host;
use crate::memory::host_pools::Pool;
use crate::pipeline::host::HostPipeline;

pub(crate) const SWITCH: &str = "COROQ_INDIRECT_HELD";
pub(crate) const PARTS: u32 = 1;

const LIVING_PARTICLES: u32 = 51_200;
pub(crate) const PARTICLE_GROUPS: u32 = LIVING_PARTICLES.div_ceil(64);

static OF_THE_PARTICLES: [&str; 16] = [
    "186de5778eb555c8",
    "1dac1718759424f2",
    "44094a03d6d521c5",
    "585ecfc8622dffca",
    "660814153af43185",
    "69c072bfde147108",
    "77095215a4b360e5",
    "8dbbdc8470b9ab03",
    "90fe2f65e9e589b5",
    "919d6cf07d39b9f8",
    "9baa8cce3a8ad332",
    "c1eee35dbc50a9ef",
    "c9da71da40af2e28",
    "caf96a3229145fa6",
    "e91575ce58238137",
    "f8f50ab85e7b10bb",
];

static NOT_FOLLOWED: [&str; 5] =
    ["06bb6e728c7c99bf", "0873f80dd84a3c5c", "130d3d04172e5456", "6d7fe7745ab9c6d8", "f22a76fcb967ee59"];

const FLAG_PARTICLES: u32 = 1024;
const FLAG_WHOLE: u32 = 2048;
const FLAG_GREATEST: u32 = 4096;

const PLACES: usize = 512;
const OTHERS: &str = "one of the programs after the first 510";

static TURNS: Turns = Turns::of(SWITCH);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    None,
    Unread,
    All,
}

impl Held {
    fn asked(value: Option<&str>) -> Held {
        match value.map(str::trim) {
            Some("unread") => Held::Unread,
            Some("1" | "on" | "true") => Held::All,
            _ => Held::None,
        }
    }
}

fn mode() -> Held {
    static MODE: OnceLock<Held> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = Held::asked(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            "indirect launches the title sizes on the card and Coroq sent as they were: {} ({SWITCH}: off by default, 1 \
             both, unread only the first of the two)",
            match mode {
                Held::None => "still so, without a bound".to_owned(),
                Held::Unread => format!(
                    "those of a program nobody has read for its bound are held to {GROUPS_PER_PART} groups a side first, or \
                     {PARTICLE_GROUPS} for the particles; the large ones go without, but for {}",
                    NOT_FOLLOWED.join(", ")
                ),
                Held::All => format!(
                    "held first, those of a program nobody has read for its bound to {GROUPS_PER_PART} groups a side, or \
                     {PARTICLE_GROUPS} for the particles, the large ones to {} in a row and {GROUPS_PER_PART} a side otherwise",
                    super::whole::LEAST
                ),
            }
        );
        mode
    })
}

fn held(mode: Held, bound: Option<Bound>, whole: bool, program: &str) -> Option<u32> {
    let not_followed = NOT_FOLLOWED.contains(&program);
    let greatest = if not_followed { FLAG_GREATEST } else { 0 };
    let particles = if OF_THE_PARTICLES.binary_search(&program).is_ok() { FLAG_PARTICLES } else { 0 };
    let how = match (mode, whole) {
        (Held::None, _) => None,
        (_, true) => (not_followed || mode == Held::All).then_some(FLAG_WHOLE),
        (_, false) if not_followed => bound.map(|_| FLAG_WHOLE),
        (_, false) => (bound == Some(Bound::Unread)).then_some(particles),
    };
    how.map(|how| FLAG_IN_PARTS | how | greatest)
}

pub(crate) fn how(p: &HostPipeline, whole: bool) -> Option<u32> {
    if guard::decided() || !TURNS.on() {
        return None;
    }
    let program = p.stages.first().map_or("", |stage| stage.shader.hash.as_str());
    let how = held(mode(), p.dispatch.bound, whole, program)?;
    Some(how | place(program, how) << WATCHED_BIT)
}

pub(crate) fn warm() {
    if mode() != Held::None {
        let _ = super::clamp_for(PARTS);
    }
}

pub(super) fn defines() -> String {
    format!("#define HELD 1\n#define OF_THE_PARTICLES {PARTICLE_GROUPS}u\n")
}

struct Asked {
    program: String,
    most: u32,
    said: [u32; 2],
}

static ASKED: Mutex<Vec<Asked>> = Mutex::new(Vec::new());

fn place(program: &str, how: u32) -> u32 {
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    let at = asked.iter().position(|a| a.program == program).unwrap_or_else(|| {
        let full = asked.len() >= PLACES - 2;
        if asked.len() < PLACES - 1 {
            let most = match how & (FLAG_PARTICLES | FLAG_WHOLE) {
                FLAG_PARTICLES => PARTICLE_GROUPS,
                FLAG_WHOLE => super::whole::LEAST,
                _ => GROUPS_PER_PART,
            };
            asked.push(Asked { program: if full { OTHERS } else { program }.to_owned(), most, said: [0; 2] });
        }
        asked.len() - 1
    });
    at as u32 + 1
}

static TOLD: OnceLock<Option<(ID3D12Resource, usize)>> = OnceLock::new();

pub(super) fn told() -> Option<u64> {
    let made = TOLD.get_or_init(|| {
        let (buffer, words) = host()?.shared_buffer(Pool::Bind, PLACES as u64 * 8)?;
        unsafe { words.write_bytes(0, PLACES * 8) };
        Some((buffer, words as usize))
    });
    made.as_ref().map(|(buffer, _)| unsafe { buffer.GetGPUVirtualAddress() })
}

fn grown(said: &mut u32, asked: u32) -> bool {
    let grown = asked != 0 && asked / 2 >= *said;
    if grown {
        *said = asked;
    }
    grown
}

pub(crate) fn second() {
    let Some(Some((_, words))) = TOLD.get() else { return };
    let words = *words as *const [u32; 2];
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    for (k, Asked { program, most, said }) in asked.iter_mut().enumerate() {
        let [greatest, cut] = unsafe { words.add(k + 1).read_volatile() };
        if grown(&mut said[0], greatest) {
            tracing::info!(
                target: "coroq_gpu::host",
                program = %program,
                asked = greatest,
                "indirect: the most groups on a side a program asked for so far, one whose number nobody could follow to its \
                 end; said again when it doubles ({SWITCH})"
            );
        }
        if grown(&mut said[1], cut) {
            tracing::warn!(
                target: "coroq_gpu::host",
                program = %program,
                asked = cut,
                most = *most,
                "indirect: a program asked for more groups than its bound allows, and those past it did not run; said again \
                 when it doubles ({SWITCH})"
            );
        }
    }
}

#[cfg(test)]
pub(crate) fn asked_for_test(program: &str) -> Option<[u32; 2]> {
    let at = ASKED.lock().unwrap_or_else(PoisonError::into_inner).iter().position(|a| a.program == program)?;
    let (_, words) = TOLD.get()?.as_ref()?;
    Some(unsafe { (*words as *const [u32; 2]).add(at + 1).read_volatile() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_is_held_where_nothing_else_bounds_it() {
        let asked = [Some("on"), Some("1"), Some("unread"), Some(" 0 ")].map(Held::asked);
        assert_eq!(asked, [Held::All, Held::All, Held::Unread, Held::None]);
        assert_eq!(Held::asked(None), Held::None, "off by default");
        let unread = Some(Bound::Unread);
        let held = |mode, bound, whole| super::held(mode, bound, whole, "6000000000000001");
        assert_eq!(asked.map(|mode| held(mode, unread, false).is_some()), [true, true, true, false]);
        assert_eq!(asked.map(|mode| held(mode, None, true).is_some()), [true, true, false, false]);
        for read in [Bound::Cpu, Bound::Writer, Bound::Screen, Bound::HalfReflections, Bound::ScreenTiles] {
            assert_eq!(held(Held::All, Some(read), false), None, "{read:?}");
        }
        assert_eq!(held(Held::All, None, false), None, "it runs in parts");
    }

    #[test]
    fn the_particles_never_need_more_groups_than_their_pool_fills() {
        assert!(OF_THE_PARTICLES.is_sorted());
        assert!(OF_THE_PARTICLES.iter().all(|hash| super::super::bounded(hash) == Some(Bound::Unread)));
        let of_the_particles =
            |program| held(Held::All, Some(Bound::Unread), false, program).map(|how| how & FLAG_PARTICLES != 0);
        assert_eq!(OF_THE_PARTICLES.map(of_the_particles), [Some(true); 16]);
        assert_eq!(PARTICLE_GROUPS, 800);
        let one_thread_a_texel = ["2561af9577c47289", "cabb87599722e59a", "c06aa62112ffba4c", "e8f6ae0597846841"];
        assert_eq!(one_thread_a_texel.map(of_the_particles), [Some(false); 4], "a particle can ask for 4,096 of them");
        assert_eq!(of_the_particles("6000000000000001"), Some(false));
    }

    #[test]
    fn the_programs_whose_number_nobody_followed_are_held_and_counted_with_the_unread_ones() {
        assert!(NOT_FOLLOWED.is_sorted());
        for program in NOT_FOLLOWED {
            let bound = super::super::bounded(program);
            assert_ne!(bound, Some(Bound::Unread), "{program}: its launch is a large one");
            let greatest = |(mode, whole)| held(mode, bound, whole, program).map(|how| how & FLAG_GREATEST != 0);
            assert_eq!([Held::None, Held::Unread, Held::All].map(|mode| greatest((mode, true))), [None, Some(true), Some(true)]);
            assert_eq!(greatest((Held::Unread, false)), bound.map(|_| true), "{program}: in parts, or without a bound");
            let whole = held(Held::Unread, bound, false, program).map(|how| how & FLAG_WHOLE != 0);
            assert_eq!(whole, bound.map(|_| true), "{program}: it can ask for more than 65,535 of them");
        }
        assert_eq!(held(Held::All, None, true, "6000000000000001").map(|how| how & FLAG_GREATEST), Some(0));
    }

    #[test]
    fn a_number_is_said_the_first_time_then_when_it_doubles() {
        let mut said = 0;
        let asked = [0, 5, 5, 9, 10, 19, 20, u32::MAX, u32::MAX];
        assert_eq!(asked.map(|asked| grown(&mut said, asked)), [false, true, false, false, true, false, true, true, false]);
    }

    #[test]
    fn a_program_keeps_its_place_and_the_last_one_is_shared() {
        let places: Vec<u32> = (0..PLACES + 8).map(|k| place(&format!("{k:016x}"), 0)).collect();
        assert_eq!(places[..PLACES - 2], (1..PLACES as u32 - 1).collect::<Vec<_>>());
        assert!(places[PLACES - 2..].iter().all(|&at| at == PLACES as u32 - 1), "{:?}", &places[PLACES - 2..]);
        assert_eq!(place(&format!("{:016x}", 7), 0), 8);
        let last = ASKED.lock().unwrap().pop().map(|asked| asked.program);
        assert_eq!(last.as_deref(), Some(OTHERS));
    }
}
