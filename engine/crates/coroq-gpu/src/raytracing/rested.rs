// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};
use std::sync::{Mutex, MutexGuard};

use crate::diag::turns::Turns;
use crate::memory::regions::touches_owned;
use crate::pipeline::host::HostPipeline;
use crate::presentation::middle_image;
use crate::presentation::upscale::rr;

pub(crate) type Place = (usize, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    LeftOut,
    CarriedOn,
    LitAgain,
    FirstGroupOnly,
    ShownAgain,
}

const ROLES: usize = Role::ShownAgain as usize + 1;

#[derive(Debug)]
pub(crate) struct Pass {
    pub(crate) program: u64,
    pub(crate) constants: Place,
    pub(crate) role: Role,
}

impl Pass {
    pub(crate) fn chain(&self) -> &'static Chain {
        match self.role {
            Role::LeftOut | Role::CarriedOn | Role::LitAgain => &LIGHT,
            Role::FirstGroupOnly | Role::ShownAgain => &MIRRORS,
        }
    }
}

const fn pass(program: u64, constants: Place, role: Role) -> Pass {
    Pass { program, constants, role }
}

pub(crate) static PASSES: [Pass; 18] = [
    pass(0xb538_852f_58c9_9307, (1, 8), Role::LeftOut),
    pass(0xdf93_b9fe_80e2_b9c2, (1, 3), Role::LeftOut),
    pass(0x39f0_e9ae_b156_a61c, (1, 16), Role::LeftOut),
    pass(0xcb6a_dcc6_da26_13ff, (1, 16), Role::LeftOut),
    pass(0x2809_db6c_31de_483d, (1, 4), Role::LeftOut),
    pass(0x76fd_b58d_bf70_1cbe, (1, 1), Role::LeftOut),
    pass(0x66d8_f8f6_a74f_eddb, (1, 6), Role::LeftOut),
    pass(0xf22a_76fc_b967_ee59, (1, 14), Role::LeftOut),
    pass(0xffdb_4344_5541_c981, (1, 4), Role::LeftOut),
    pass(0xb48d_48f8_304e_5bd3, (1, 18), Role::LeftOut),
    pass(0x6bb4_93a3_9685_ddcc, (1, 18), Role::LeftOut),
    pass(0x8cb2_7ccf_2d50_c606, (1, 16), Role::CarriedOn),
    pass(0x51b2_cf55_e244_b3f5, (1, 4), Role::LeftOut),
    pass(0x2dc3_64df_5d32_78b8, (1, 18), Role::LeftOut),
    pass(0x940c_2635_dc13_12f4, (1, 18), Role::LeftOut),
    pass(0x34fb_51b8_a031_2e82, (1, 28), Role::LitAgain),
    pass(0x2cc4_c197_ee29_e291, (0, 129), Role::FirstGroupOnly),
    pass(0x7188_3e40_620a_567a, (0, 129), Role::ShownAgain),
];

pub(crate) static BUFFERS: [[Place; 2]; 4] = [[(1, 2), (1, 10)], [(1, 0), (1, 11)], [(1, 1), (1, 12)], [(1, 4), (0, 35)]];
pub(crate) static TEXTURES: [[Place; 2]; 2] = [[(1, 7), (1, 13)], [(1, 9), (1, 6)]];
pub(crate) const HITS: Place = (1, 2);
pub(crate) const TRACED_AT: u64 = 0;
pub(crate) const WHOLE_AT: u64 = 0x30;

pub(crate) const SORTS: u64 = 0x8dd8_d739_047f_e557;
pub(crate) const SORTED: [Place; 2] = [(1, 5), (1, 7)];
pub(crate) const LAUNCHES: [Place; 2] = [(1, 4), (1, 6)];
pub(crate) const GATHERS: u64 = 0xffdb_4344_5541_c981;
pub(crate) const GATHERED: [Place; 1] = [(1, 0)];
pub(crate) const REFLECTS: u64 = 0xf41a_fb81_0c1e_29c6;
pub(crate) const REFLECTED: [Place; 2] = [(1, 0), (1, 2)];
pub(crate) const TILES: Place = (1, 4);

static ANY: AtomicBool = AtomicBool::new(false);

pub(crate) fn asked() -> bool {
    ANY.load(Relaxed)
}

pub(crate) fn copied(to: u64, from: u64, len: u64) {
    for chain in [&LIGHT, &MIRRORS] {
        let at = chain.constants_at.load(Acquire);
        if at != 0 && (to..to.saturating_add(len)).contains(&at) {
            chain.constants_copied(at, from + (at - to), len - (at - to));
        }
    }
}

pub static SHADES: Shades = Shades {
    asked: AtomicBool::new(false),
    turns: Turns::of(SHADES_SWITCH),
    tiles: Mutex::new(0..0),
    left_out: AtomicU64::new(0),
};
pub const SHADES_SWITCH: &str = "COROQ_REST_LEAVES_HITS";

pub struct Shades {
    asked: AtomicBool,
    turns: Turns,
    tiles: Mutex<Range<u64>>,
    left_out: AtomicU64,
}

impl Shades {
    pub fn asks(&self) {
        self.asked.store(true, Release);
    }

    pub(crate) fn asked(&self) -> bool {
        self.asked.load(Relaxed)
    }

    pub(crate) fn in_turn(&self) -> bool {
        self.asked() && self.turns.on()
    }

    fn tiles(&self) -> MutexGuard<'_, Range<u64>> {
        self.tiles.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn tiles_of_the_mirrors(&self, at_rest: Option<Range<u64>>) {
        *self.tiles() = at_rest.unwrap_or(0..0);
    }

    pub(crate) fn are_of_the_mirrors_at_rest(&self, launch: u64) -> bool {
        self.tiles().contains(&launch) && MIRRORS.rests_now()
    }

    pub(crate) fn left_out(&self) {
        self.left_out.fetch_add(1, Relaxed);
    }

    pub(crate) fn taken(&self) -> u64 {
        self.left_out.swap(0, Relaxed)
    }
}

pub(crate) fn followed(program: u64) -> Option<&'static Pass> {
    PASSES.iter().find(|pass| pass.program == program)
}

pub static LIGHT: Chain = Chain::of("the light the rays gather", 40, 32, HostPipeline::of_the_light_at_rest);
pub static MIRRORS: Chain = Chain::of("what the mirrors show", 0x180, 64, HostPipeline::of_the_mirrors_at_rest);

struct Constants {
    at: u64,
    copied: Vec<u8>,
}

pub struct Chain {
    what: &'static str,
    count_at: u64,
    counts: u32,
    program: fn() -> Option<&'static HostPipeline>,
    asked: AtomicBool,
    at_rest: AtomicU64,
    newest: AtomicU32,
    constants_at: AtomicU64,
    constants: Mutex<Constants>,
    can_be_carried: AtomicBool,
    stopped: AtomicBool,
    why: Mutex<Vec<&'static str>>,
    done: [AtomicU64; ROLES],
}

impl Chain {
    const fn of(what: &'static str, count_at: u64, counts: u32, program: fn() -> Option<&'static HostPipeline>) -> Chain {
        Chain {
            what,
            count_at,
            counts,
            program,
            asked: AtomicBool::new(false),
            at_rest: AtomicU64::new(0),
            newest: AtomicU32::new(0),
            constants_at: AtomicU64::new(0),
            constants: Mutex::new(Constants { at: 0, copied: Vec::new() }),
            can_be_carried: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            why: Mutex::new(Vec::new()),
            done: [const { AtomicU64::new(0) }; ROLES],
        }
    }

    pub fn asks(&self) {
        self.asked.store(true, Release);
        ANY.store(true, Release);
    }

    pub(crate) fn asked(&self) -> bool {
        self.asked.load(Relaxed)
    }

    pub(crate) fn count_at(&self) -> u64 {
        self.count_at
    }

    pub(crate) fn program(&self) -> Option<&'static HostPipeline> {
        (self.program)()
    }

    pub fn ready(&self) -> bool {
        self.can_be_carried.load(Acquire) && self.may_rest()
    }

    pub(crate) fn may_rest(&self) -> bool {
        !self.stopped.load(Relaxed) && !rr::denoising() && middle_image::running().is_none() && self.program().is_some()
    }

    pub fn picture(&self, count: u32, rests: bool) {
        let bit = 1 << (count % self.counts);
        if rests { self.at_rest.fetch_or(bit, Release) } else { self.at_rest.fetch_and(!bit, Release) };
        self.newest.store(count, Release);
    }

    pub(crate) fn is_the_newest(&self, count: Option<u32>) -> Result<(), &'static str> {
        let count = count.ok_or("the number of the picture is not known")?;
        let newest = (count ^ self.newest.load(Acquire)).is_multiple_of(self.counts);
        newest.then_some(()).ok_or("the number of the picture is not the one the title was given")
    }

    fn constants(&self) -> MutexGuard<'_, Constants> {
        self.constants.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn constants_copied(&self, at: u64, from: u64, len: u64) {
        let mut copied = vec![0; len.min(self.count_at + 4) as usize];
        let read = !touches_owned(from as usize, copied.len()) && crate::host::read_title(from as *const u8, &mut copied);
        let mut constants = self.constants();
        if constants.at == at {
            constants.copied = if read { copied } else { Vec::new() };
        }
    }

    pub(crate) fn reads(&self, at: u64, first: u64, into: &mut [u8]) -> bool {
        let mut constants = self.constants();
        if constants.at != at {
            *constants = Constants { at, copied: Vec::new() };
            self.constants_at.store(at, Release);
        }
        if let Some(copied) = constants.copied.get(first as usize..first as usize + into.len()) {
            into.copy_from_slice(copied);
            return true;
        }
        drop(constants);
        let there = at.saturating_add(first);
        !touches_owned(there as usize, into.len()) && crate::host::read_title(there as *const u8, into)
    }

    pub fn at_rest(&self, count: u32) -> bool {
        self.at_rest.load(Acquire) >> (count % self.counts) & 1 == 1
    }

    fn rests_now(&self) -> bool {
        let at = self.constants_at.load(Acquire);
        let mut count = [0; 4];
        if at == 0 || !self.reads(at, self.count_at, &mut count) {
            return false;
        }
        let count = u32::from_le_bytes(count);
        self.at_rest(count) && self.is_the_newest(Some(count)).is_ok()
    }

    pub(crate) fn can_be_carried(&self, can: Result<bool, &'static str>) {
        self.can_be_carried.store(can == Ok(true), Release);
        if let Err(why) = can {
            self.say(why, "it does not rest for now");
        }
    }

    pub(crate) fn stops(&self, why: &'static str) {
        self.stopped.store(true, Relaxed);
        self.say(why, "it rests no more");
    }

    fn say(&self, why: &'static str, then: &str) {
        let mut said = self.why.lock().unwrap_or_else(|e| e.into_inner());
        if !said.contains(&why) {
            said.push(why);
            let what = self.what;
            tracing::warn!(why, "{what}, at the console's pace: {then} (said once for each reason)");
        }
    }

    pub(crate) fn done(&self, role: Role) {
        self.done[role as usize].fetch_add(1, Relaxed);
    }

    fn second(&self, frames: f64) -> Option<[f64; ROLES]> {
        self.asked().then(|| std::array::from_fn(|role| self.done[role].swap(0, Relaxed) as f64 / frames))
    }
}

pub(crate) fn second(frames: f64) {
    if let Some([left_out, carried_on, lit_again, ..]) = LIGHT.second(frames)
        && carried_on > 0.0
    {
        tracing::info!(
            target: "coroq_gpu::host",
            "the light the rays gather, at rest, per frame: {left_out:.2} of the title's launches left out, what they kept carried on \
             {carried_on:.2} times, the picture lit again from what it held {lit_again:.2} times"
        );
    }
    if let Some([.., first_group_only, shown_again]) = MIRRORS.second(frames)
        && first_group_only + shown_again > 0.0
    {
        tracing::info!(
            target: "coroq_gpu::host",
            "what the mirrors show, at rest, per frame: the points to trace listed for one corner only {first_group_only:.2} times, \
             shown again from the picture before {shown_again:.2} times"
        );
    }
    let hits = SHADES.taken();
    if hits > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            "the light and the mirrors, at rest, per frame: {:.1} launches that shade what a ray hit left out",
            hits as f64 / frames
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::middle::hashed;

    #[test]
    fn a_picture_rests_by_its_own_count_whatever_the_others_do() {
        for chain in [&LIGHT, &MIRRORS] {
            let counts = chain.counts;
            chain.picture(7, true);
            chain.picture(8, false);
            assert_eq!([7, 8, counts + 7, counts + 8, 7 + 0x1_0000].map(|n| chain.at_rest(n)), [true, false, true, false, true]);
            chain.picture(counts + 7, false);
            assert_eq!([7, counts + 7].map(|n| chain.at_rest(n)), [false; 2]);
            (0..2 * counts).for_each(|count| chain.picture(count, count % 3 == 0));
            assert!((counts..2 * counts).all(|count| chain.at_rest(count) == (count % 3 == 0)));
            (0..counts).for_each(|count| chain.picture(count, false));
            assert!((0..counts).all(|count| !chain.at_rest(count)));
        }
    }

    #[test]
    fn the_constants_are_those_the_title_copied_there_last_and_not_what_the_memory_holds() {
        fn none() -> Option<&'static HostPipeline> {
            None
        }
        static CHAIN: Chain = Chain::of("a chain", 40, 32, none);
        let memory = [0xFF_u8; 64];
        let written: [[u8; 64]; 2] = std::array::from_fn(|copy| std::array::from_fn(|n| (64 * copy + n) as u8));
        let at = memory.as_ptr() as u64;
        let read = |first: u64| {
            let mut bytes = [0; 4];
            CHAIN.reads(at, first, &mut bytes).then_some(bytes)
        };
        assert_eq!(read(40), Some([0xFF; 4]), "nothing copied there yet");
        for (copy, bytes) in written.iter().enumerate() {
            CHAIN.constants_copied(at, bytes.as_ptr() as u64, 64);
            let first = 64 * copy as u8;
            assert_eq!([0, 40].map(read), [0, 40].map(|n| Some([0, 1, 2, 3].map(|byte| first + n + byte))));
        }
        CHAIN.constants_copied(at + 64, written[0].as_ptr() as u64, 64);
        assert_eq!(read(40), Some([104, 105, 106, 107]), "copied elsewhere");
    }

    #[test]
    fn a_picture_is_the_newest_by_its_number_however_much_of_it_the_title_keeps() {
        fn none() -> Option<&'static HostPipeline> {
            None
        }
        static CHAIN: Chain = Chain::of("a chain", 40, 32, none);
        for newest in [5, 37, 0x1_0005] {
            CHAIN.picture(newest, false);
            assert!([5, 37, 0xFFE5].into_iter().all(|count| CHAIN.is_the_newest(Some(count)).is_ok()), "{newest}");
            assert!([Some(4), Some(21), None].into_iter().all(|count| CHAIN.is_the_newest(count).is_err()), "{newest}");
        }
    }

    #[test]
    fn each_pass_is_known_by_its_program() {
        let named = |program: &str| hashed(program).and_then(followed).map(|pass| (pass.constants, pass.role));
        assert_eq!(named("34fb51b8a0312e82"), Some(((1, 28), Role::LitAgain)));
        assert_eq!(named("8cb27ccf2d50c606"), Some(((1, 16), Role::CarriedOn)));
        assert_eq!(named("b538852f58c99307"), Some(((1, 8), Role::LeftOut)));
        assert_eq!(named("2cc4c197ee29e291"), Some(((0, 129), Role::FirstGroupOnly)));
        assert_eq!(named("71883e40620a567a"), Some(((0, 129), Role::ShownAgain)));
        assert_eq!(["17e736204a05a105", "af702fa3ced4e6be", "7168dd781ca7efb9"].map(named), [None; 3]);
        let known: std::collections::BTreeSet<u64> = PASSES.iter().map(|pass| pass.program).collect();
        assert_eq!(known.len(), PASSES.len());
        let of = |chain: &'static Chain| PASSES.iter().filter(move |pass| std::ptr::eq(pass.chain(), chain));
        assert_eq!((of(&LIGHT).count(), of(&MIRRORS).count()), (16, 2));
        assert_eq!(of(&LIGHT).filter(|pass| pass.role != Role::LeftOut).count(), 2);
    }

    #[test]
    fn what_is_carried_on_goes_from_what_was_to_what_is_and_nothing_twice() {
        let places: Vec<Place> = BUFFERS.iter().chain(&TEXTURES).flatten().copied().collect();
        let apart: std::collections::BTreeSet<Place> = places.iter().copied().collect();
        assert_eq!((places.len(), apart.len()), (12, 12));
    }
}
