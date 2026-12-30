// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering::Acquire, Ordering::Relaxed};

use super::super::title_has;
use super::title::Title;

const TABLES: usize = 0x358_9A40;
const TABLES_ENTRY: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40];
const CONSTANTS: usize = 0x357_3AD0;
const CONSTANTS_ENTRY: [u8; 8] = [0x56, 0x48, 0x81, 0xEC, 0x40, 0x03, 0x00, 0x00];
const KNOWN: [(usize, &[u8]); 2] = [(TABLES, &TABLES_ENTRY), (CONSTANTS, &CONSTANTS_ENTRY)];

const AT_WORK: usize = 0x876_D283;
const CURRENT: usize = 0x876_AA30;
const CHANGED: usize = 0x876_D281;
const WAS_CUT: usize = 0x876_D282;
const WAS_HURRIED: usize = 0x876_D284;
const ALL_AT_ONCE: [usize; 2] = [0xAB4_8E98, 0xAB4_8EA0];
const SMOKE_CURRENT: usize = 0x876_AA0C;
const PICTURES: usize = 0x876_AA34;
const LISTS: usize = 0x876_AA80;
const LIST: usize = 0xE04;
const COUNT: usize = 0xE00;
const LIGHT: usize = 28;
const MOST_LIGHTS: usize = COUNT / LIGHT;
const LIGHT_KIND: usize = 0x18;
const FIXED_LIGHTS: usize = 2;
const NO_LIGHT: u32 = 1;
const DRAWN: usize = 0x876_D2E0;
const DRAWN_COUNT: usize = 0x876_E0E0;
const SHARES: [usize; 2] = [0xAB4_A5DC, 0xAB4_A5E0];
const BUDGETS: [Place; 4] = [
    Place { budget: 0x6B4_DD80, share: SHARES[0], room: 2048 },
    Place { budget: 0x6B4_DD84, share: SHARES[1], room: 2048 },
    Place { budget: 0x6B4_DE0C, share: SHARES[0], room: 16384 },
    Place { budget: 0x6B4_DE10, share: SHARES[1], room: 16384 },
];
const LANES: u32 = 32;
const VOLUMES: [usize; 2] = [0x876_D0A0, 0x876_D190];
const BEFORE: usize = 0x50;

const RESTED: [usize; 21] = [
    0x357_44E7, 0x357_4BFA, 0x357_5943, 0x357_650C, 0x357_97D7, 0x357_A048, 0x357_A8F7, 0x357_ACB7, 0x357_B9A3, 0x357_C1D7,
    0x357_C7E7, 0x357_CCBA, 0x357_DA90, 0x358_05CC, 0x358_3EF4, 0x358_4540, 0x358_50D7, 0x358_55F0, 0x358_8117, 0x358_86F7,
    0x358_9E7C,
];
const LIGHTS_READ: [(usize, [u8; 2]); 8] = [
    (0x1E_6D06, [0x8B, 0x15]),
    (0x1E_6F72, [0x8B, 0x05]),
    (0x203_00FD, [0x8B, 0x05]),
    (0x203_0147, [0x8B, 0x05]),
    (0x358_41F2, [0x2B, 0x05]),
    (0x358_42E8, [0x8B, 0x0D]),
    (0x358_D0C0, [0x8B, 0x05]),
    (0x358_D0E5, [0x2B, 0x05]),
];

static TABLES_BODY: AtomicUsize = AtomicUsize::new(0);
static PLACED: OnceLock<Probes> = OnceLock::new();

type Corners = [[f32; 4]; 5];

struct Place {
    budget: usize,
    share: usize,
    room: u32,
}

#[derive(Default)]
struct Budget {
    titles: AtomicU32,
    ours: AtomicU32,
}

#[repr(C, align(8))]
struct Own {
    at_work: AtomicU8,
    lights: AtomicU32,
    budgets: [Budget; BUDGETS.len()],
}

impl Own {
    fn new(at_work: u8, lights: u32) -> Own {
        Own { at_work: AtomicU8::new(at_work), lights: AtomicU32::new(lights), budgets: Default::default() }
    }
}

fn enough_for(runs: f64, titles: u32, share: f32, room: u32) -> u32 {
    let room = if share > 0.0 { (f64::from(room) / f64::from(share)) as u32 } else { room };
    let asked = (f64::from(titles) * runs).ceil() as u32;
    if runs > 1.0 { asked.min(room / LANES * LANES).next_multiple_of(LANES).max(titles) } else { titles }
}

struct Edit {
    at: usize,
    old: Vec<u8>,
    new: Vec<u8>,
}

fn aimed(base: usize, at: usize, [code, field]: [u8; 2], compared: Option<u8>, target: usize) -> Option<Vec<u8>> {
    let next = base + at + 6 + usize::from(compared.is_some());
    let distance = i32::try_from(target as i64 - next as i64).ok()?;
    Some([code, field].into_iter().chain(distance.to_le_bytes()).chain(compared).collect())
}

fn edits(base: usize, own: &Own) -> Option<Vec<Edit>> {
    let (at_work, lights) = (own.at_work.as_ptr() as usize, own.lights.as_ptr() as usize);
    let rested = RESTED.map(|at| (at, [0x80, 0x3D], Some(1), AT_WORK, at_work));
    let read = LIGHTS_READ.map(|(at, code)| (at, code, None, CURRENT, lights));
    let edit = |(at, code, compared, title, ours)| {
        let aimed = |target| aimed(base, at, code, compared, target);
        Some(Edit { at: base + at, old: aimed(base + title)?, new: aimed(ours)? })
    };
    rested.into_iter().chain(read).map(edit).collect()
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &KNOWN)? };
    let own = coroq_loader::near_data(base + TABLES, size_of::<Own>()).map_err(|e| e.to_string())? as *mut Own;
    unsafe { own.write(Own::new(0, 0)) };
    let own: &'static Own = unsafe { &*own };
    let edits = edits(base, own).ok_or("no memory in reach of the title's code")?;
    unsafe { coroq_loader::detour(base + TABLES, &TABLES_ENTRY, &[], tables as *const () as usize, &TABLES_BODY) }
        .map_err(|e| format!("title+{TABLES:#x}: {e}"))?;
    let edits: Vec<(usize, &[u8], &[u8])> = edits.iter().map(|edit| (edit.at, &edit.old[..], &edit.new[..])).collect();
    unsafe { coroq_loader::patch_all(&edits) }.map_err(|e| e.to_string())?;
    let _ = PLACED.set(Probes { title: Title(base), own });
    Ok(())
}

pub(super) fn placed() -> Option<Probes> {
    PLACED.get().copied()
}

extern "system" fn tables() {
    let original: extern "system" fn() = unsafe { std::mem::transmute(TABLES_BODY.load(Acquire)) };
    match placed().filter(|probes| probes.rests()) {
        Some(probes) => probes.constants(),
        None => original(),
    }
}

#[derive(Clone, Copy)]
pub(super) struct Probes {
    title: Title,
    own: &'static Own,
}

impl Probes {
    unsafe fn read<T: Copy>(self, rva: usize) -> T {
        unsafe { self.title.read(rva) }
    }

    unsafe fn write<T>(self, rva: usize, value: T) {
        unsafe { self.title.write(rva, value) };
    }

    fn rests(self) -> bool {
        self.own.at_work.load(Relaxed) == 0 && unsafe { self.read::<u8>(AT_WORK) } != 0
    }

    pub(super) unsafe fn unsettled(self) -> bool {
        let said = |rva: usize| unsafe { self.read::<u8>(rva) } != 0;
        [CHANGED, WAS_CUT, WAS_HURRIED].into_iter().any(said) || !said(AT_WORK) || !unsafe { self.title.rays() }
    }

    pub(super) unsafe fn wanted_now(self) -> bool {
        let value = |rva: usize| unsafe { self.read::<f32>(rva) };
        ALL_AT_ONCE.into_iter().any(|share| value(share) >= 1.0) || unsafe { self.a_light_of_its_own_came() }
    }

    fn list(self, of: u32) -> usize {
        LISTS + (of & 1) as usize * LIST
    }

    unsafe fn count(self, list: usize) -> usize {
        (unsafe { self.read::<u32>(list + COUNT) } as usize).min(MOST_LIGHTS)
    }

    unsafe fn a_light_of_its_own_came(self) -> bool {
        let mine = self.own.lights.load(Relaxed);
        let (now, before) = (self.list(mine), self.list(1 ^ mine));
        let lit = |list: usize, light: usize| unsafe {
            light < self.count(list) && self.read::<u32>(list + light * LIGHT + LIGHT_KIND) != NO_LIGHT
        };
        (0..FIXED_LIGHTS).any(|light| lit(now, light) && !lit(before, light))
    }

    pub(super) unsafe fn looks_after(self, runs: f64) -> f32 {
        let mut largest = 0.0f32;
        for (place, budget) in BUDGETS.iter().zip(&self.own.budgets) {
            let (now, share) = unsafe { (self.read::<u32>(place.budget), self.read::<f32>(place.share)) };
            if now != budget.ours.load(Relaxed) {
                budget.titles.store(now, Relaxed);
            }
            let ours = enough_for(runs, budget.titles.load(Relaxed), share, place.room);
            if ours != now {
                unsafe { self.write(place.budget, ours) };
            }
            budget.ours.store(ours, Relaxed);
            largest = largest.max(share);
        }
        largest
    }

    pub(super) unsafe fn run(self, update: extern "system" fn()) {
        let list = self.list(self.own.lights.load(Relaxed));
        let count = unsafe { self.count(list) };
        let corners = unsafe { self.corners() };
        update();
        let at_work = unsafe { self.read::<u8>(AT_WORK) };
        self.own.at_work.store(at_work, Relaxed);
        if at_work != 0 {
            unsafe {
                self.volumes_were_at(corners);
                self.lights_drawn(count);
            }
        }
    }

    pub(super) unsafe fn rest(self) {
        self.own.at_work.store(0, Relaxed);
        unsafe {
            self.lights_drawn(self.count(self.list(self.own.lights.load(Relaxed))));
            self.write(SMOKE_CURRENT, 1u32.wrapping_sub(self.read(SMOKE_CURRENT)));
            self.write(PICTURES, self.read::<u32>(PICTURES).wrapping_add(1) & 0xFFFF);
        }
    }

    unsafe fn corners(self) -> [Corners; VOLUMES.len()] {
        VOLUMES.map(|volumes| unsafe { self.read(volumes) })
    }

    unsafe fn volumes_were_at(self, corners: [Corners; VOLUMES.len()]) {
        VOLUMES.into_iter().zip(corners).for_each(|(volumes, corners)| unsafe { self.write(volumes + BEFORE, corners) });
    }

    unsafe fn lights_drawn(self, count: usize) {
        let mine = self.own.lights.load(Relaxed) & 1;
        let (now, before) = (self.list(mine), self.list(1 ^ mine));
        unsafe {
            self.write(now + COUNT, count as u32);
            let base = self.title.0;
            std::ptr::copy_nonoverlapping((base + now) as *const u8, (base + DRAWN) as *mut u8, count * LIGHT);
            self.write(DRAWN_COUNT, count as u32);
            self.write(before + COUNT, 0u32);
        }
        self.own.lights.store(1 ^ mine, Relaxed);
    }

    fn constants(self) {
        let write: extern "system" fn() = unsafe { std::mem::transmute(self.title.0 + CONSTANTS) };
        write();
    }
}

#[cfg(test)]
pub(super) mod for_test {
    use super::super::super::title_image::write;
    use super::*;

    pub(in super::super) const PAGES: [std::ops::Range<usize>; 5] = [
        0x1E_6000..0x1E_7000,
        0x357_3000..0x358_E000,
        0x6B4_D000..0x6B4_E000,
        0x876_A000..0x876_F000,
        0xAB4_8000..0xAB4_C000,
    ];
    pub(in super::super) const SMOKE: [usize; 5] = [0x358_0E28, 0x358_1768, 0x358_1FBC, 0x358_2A13, 0x358_3010];
    pub(in super::super) const RESTED: [usize; 21] = super::RESTED;
    pub(in super::super) const LIGHTS: [usize; 4] = [0x1E_6D06, 0x1E_6F72, 0x203_00FD, 0x358_D0C0];

    pub(in super::super) fn at_work(base: usize, counted: impl Fn(usize, &[u8], usize, &[u8]) -> Vec<u8>) {
        let put = |rva: usize, bytes: &[u8]| write(base + rva, bytes);
        let at = |code: usize, target: usize| (target as i32 - code as i32 - 4).to_le_bytes();
        put(TABLES, &counted(TABLES, &TABLES_ENTRY, 1, &[0x48, 0x83, 0xC4, 0x40, 0x5B, 0x5F, 0x5E, 0xC3]));
        put(CONSTANTS, &counted(CONSTANTS, &CONSTANTS_ENTRY, 2, &[0x48, 0x81, 0xC4, 0x40, 3, 0, 0, 0x5E, 0xC3]));
        for compared in RESTED.into_iter().chain(SMOKE) {
            put(compared, &[&[0x80, 0x3D][..], &at(compared + 3, AT_WORK), &[1, 0x0F, 0x94, 0xC0, 0xC3]].concat());
        }
        for (read, code) in LIGHTS_READ {
            let back: &[u8] = if code == [0x8B, 0x15] { &[0x89, 0xD0, 0xC3] } else { &[0xC3] };
            put(read, &[&code[..], &at(read + 2, CURRENT), back].concat());
        }
        put(AT_WORK, &[1]);
        budget_is(base, 256);
    }

    pub(in super::super) fn budget_is(base: usize, probes: u32) {
        BUDGETS.iter().for_each(|place| write(base + place.budget, &probes.to_le_bytes()));
    }

    pub(in super::super) fn budgets(base: usize) -> [u32; 4] {
        BUDGETS.map(|place| unsafe { Title(base).read(place.budget) })
    }

    pub(in super::super) fn tables(base: usize) {
        let code: extern "system" fn() = unsafe { std::mem::transmute(base + TABLES) };
        code();
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::{assert_aims, assert_holds, with_pages, write};
    use super::super::title::for_test as quiet_title;
    use super::for_test::{PAGES, SMOKE, budget_is, budgets};
    use super::*;

    #[test]
    fn the_title_is_as_it_was_read() {
        KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
        for at in RESTED {
            assert_holds(at, &[0x80, 0x3D]);
            assert_holds(at + 6, &[1]);
            assert_aims(&[(AT_WORK, at + 2, 1)]);
        }
        for (at, code) in LIGHTS_READ {
            assert_holds(at, &code);
            assert_aims(&[(CURRENT, at + 2, 0)]);
        }
        assert_aims(&[
            (AT_WORK, 0x22_CBEF, 0),
            (WAS_CUT, 0x22_CD0F, 0),
            (WAS_HURRIED, 0x22_CD62, 0),
            (ALL_AT_ONCE[1], 0x22_CD6E, 0),
            (ALL_AT_ONCE[0], 0x22_CD76, 0),
            (LISTS, 0x22_D15C, 0),
            (DRAWN, 0x22_D163, 0),
            (DRAWN_COUNT, 0x22_D184, 0),
            (CURRENT, 0x22_D1F9, 0),
            (SMOKE_CURRENT, 0x22_D20A, 0),
            (PICTURES, 0x22_D21B, 0),
            (TABLES, 0xC4_CE7E, 0),
            (AT_WORK, TABLES + 9, 1),
            (CONSTANTS, 0x358_9A55, 0),
            (BUDGETS[0].budget, 0x358_A94C, 0),
            (BUDGETS[0].share, 0x358_A96A, 0),
            (BUDGETS[1].budget, 0x358_A962, 0),
            (BUDGETS[1].share, 0x358_A977, 0),
            (BUDGETS[2].budget, 0x357_7034, 0),
            (BUDGETS[2].share, 0x357_7052, 0),
            (BUDGETS[3].budget, 0x357_704A, 0),
            (BUDGETS[3].share, 0x357_705F, 0),
            (FOLLOWING[0].0, 0x22_CC0F, 0),
            (VOLUMES[0], 0x22_CC16, 0),
            (FOLLOWING[0].1, 0x22_CC1D, 0),
            (FOLLOWING[1].0, 0x22_CC6D, 0),
            (VOLUMES[0], 0x22_CC74, 0),
            (FOLLOWING[1].1, 0x22_CC7B, 0),
            (FOLLOWING[0].0, 0x202_EA4A, 0),
            (FOLLOWING[0].1, 0x202_EA51, 0),
            (FOLLOWING[1].0, 0x202_EB7B, 0),
            (FOLLOWING[1].1, 0x202_EC16, 0),
            (VOLUMES[0], 0x357_3F50, 0),
        ]);
        let into_the_table = |register: u8, field: usize| {
            let [field, high, ..] = field.to_le_bytes();
            [0xC4, 0xA1, 0x78, 0x29, 0x84 | register << 3, 0x01, field, high, 0, 0]
        };
        assert_holds(0x22_CC3F, &[0xC4, 0xA1, 0x78, 0x29, 0x54, 0x01, BEFORE as u8]);
        assert_holds(0x22_CC97, &into_the_table(0, VOLUMES[1] - VOLUMES[0]));
        assert_holds(0x22_CCA1, &into_the_table(2, VOLUMES[1] - VOLUMES[0] + BEFORE));
        BUDGETS.iter().for_each(|place| assert_holds(place.budget, &256u32.to_le_bytes()));
    }

    #[test]
    fn the_smoke_keeps_the_titles_own_answer() {
        let lights = [0x358_4184, 0x203_00B6];
        for at in SMOKE.into_iter().chain(lights) {
            assert_aims(&[(AT_WORK, at + 2, 1)]);
            assert!(!RESTED.contains(&at), "title+{at:#x} is asked in every picture");
        }
    }

    #[test]
    fn edits_lead_to_our_own_answers_and_only_change_where_the_code_looks() {
        let own = Own::new(0, 0);
        let base = (&raw const own as usize) - 0x1000_0000;
        let edits = edits(base, &own).expect("in reach");
        assert_eq!(edits.len(), RESTED.len() + LIGHTS_READ.len());
        for edit in &edits {
            assert_eq!((edit.old.len(), &edit.old[..2], edit.old.get(6)), (edit.new.len(), &edit.new[..2], edit.new.get(6)));
            assert_holds(edit.at - base, &edit.old);
            let distance = i32::from_le_bytes(edit.new[2..6].try_into().expect("four bytes"));
            let target = (edit.at + edit.new.len()).wrapping_add_signed(distance as isize);
            let ours = if edit.new.len() == 7 { own.at_work.as_ptr() as usize } else { own.lights.as_ptr() as usize };
            assert_eq!(target, ours);
        }
        assert!(super::edits(base + (1 << 33), &own).is_none(), "out of reach");
    }

    fn probes_of(own: Own) -> Probes {
        let base = with_pages(PAGES[4].end, &PAGES[2..]);
        Probes { title: Title(base), own: Box::leak(Box::new(own)) }
    }

    fn light(place: f32) -> [u8; LIGHT] {
        let mut bytes = [0; LIGHT];
        bytes[..4].copy_from_slice(&place.to_le_bytes());
        bytes
    }

    fn kind(probes: Probes, light: usize, kind: u32) {
        unsafe { probes.write(probes.list(probes.own.lights.load(Relaxed)) + light * LIGHT + LIGHT_KIND, kind) };
    }

    fn push(probes: Probes, lights: &[f32]) {
        let list = probes.list(probes.own.lights.load(Relaxed));
        for (k, &place) in lights.iter().enumerate() {
            write(probes.title.0 + list + (k + FIXED_LIGHTS) * LIGHT, &light(place));
        }
        (0..FIXED_LIGHTS).for_each(|k| kind(probes, k, NO_LIGHT));
        unsafe { probes.write(list + COUNT, (lights.len() + FIXED_LIGHTS) as u32) };
    }

    fn drawn(probes: Probes) -> Vec<f32> {
        let count = unsafe { probes.read::<u32>(DRAWN_COUNT) } as usize;
        (FIXED_LIGHTS..count).map(|k| unsafe { probes.read::<f32>(DRAWN + k * LIGHT) }).collect()
    }

    #[test]
    fn without_rays_the_probes_are_never_settled() {
        let pages: Vec<_> = quiet_title::PAGES.into_iter().chain(PAGES).collect();
        let base = with_pages(PAGES[4].end, &pages);
        quiet_title::quiet(base);
        let own = Own::new(1, 0);
        let probes = Probes { title: Title(base), own: Box::leak(Box::new(own)) };
        unsafe {
            probes.write(AT_WORK, 1u8);
            assert!(!probes.unsettled());
            for rays in [false, true] {
                quiet_title::answers_rays(base, rays);
                assert_eq!(probes.unsettled(), !rays);
            }
            for said in [CHANGED, WAS_CUT, WAS_HURRIED] {
                probes.write(said, 1u8);
                assert!(probes.unsettled(), "title+{said:#x}");
                probes.write(said, 0u8);
            }
            probes.write(AT_WORK, 0u8);
            assert!(probes.unsettled());
        }
    }

    #[test]
    fn a_resting_picture_draws_its_own_lights_and_turns_the_smoke() {
        let probes = probes_of(Own::new(1, 1));
        unsafe {
            probes.write(PICTURES, 0xFFFEu32);
            probes.write(CURRENT, 1u32);
        }
        for (picture, smoke) in [(0u32, 1u32), (1, 0), (2, 1)] {
            push(probes, &[picture as f32, 7.0]);
            unsafe { probes.rest() };
            assert_eq!(drawn(probes), [picture as f32, 7.0]);
            assert_eq!(probes.own.at_work.load(Relaxed), 0);
            unsafe {
                assert_eq!(probes.read::<u32>(SMOKE_CURRENT), smoke);
                assert_eq!(probes.read::<u32>(PICTURES), (0xFFFF + picture) & 0xFFFF);
                assert_eq!(probes.read::<u32>(CURRENT), 1, "the tables that were written last stay the ones read");
                assert_eq!(probes.count(probes.list(probes.own.lights.load(Relaxed))), 0, "the next picture starts its list");
            }
        }
    }

    static THE_BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    extern "system" fn as_the_title_updates() {
        let own = Box::leak(Box::new(Own::new(0, 0)));
        let probes = Probes { title: Title(THE_BASE.load(Relaxed)), own };
        unsafe {
            probes.write(AT_WORK, 1u8);
            let current = probes.read::<u32>(CURRENT);
            probes.write(DRAWN_COUNT, probes.read::<u32>(probes.list(current) + COUNT));
            probes.write(probes.list(1 ^ current) + COUNT, 0u32);
            probes.write(CURRENT, 1 ^ current);
        }
    }

    #[test]
    fn a_run_after_a_rest_draws_the_lights_of_its_own_picture() {
        let probes = probes_of(Own::new(1, 0));
        THE_BASE.store(probes.title.0, Relaxed);
        for (picture, rests) in [false, true, false, false, true, true, false].into_iter().enumerate() {
            push(probes, &[picture as f32]);
            let tables = unsafe { probes.read::<u32>(CURRENT) };
            unsafe { if rests { probes.rest() } else { probes.run(as_the_title_updates) } };
            assert_eq!(drawn(probes), [picture as f32]);
            assert_eq!(probes.own.at_work.load(Relaxed), u8::from(!rests));
            assert_eq!(unsafe { probes.read::<u32>(CURRENT) } != tables, !rests, "the tables turn only when they are made");
        }
    }

    const FOLLOWING: [(usize, usize); VOLUMES.len()] = [(0x876_A860, 0x876_A8B0), (0x876_A940, 0x876_A990)];
    static FOLLOWED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn volumes_go_to(probes: Probes, corners: [Corners; VOLUMES.len()]) {
        for ((now, before), corners) in FOLLOWING.into_iter().zip(corners) {
            unsafe {
                probes.write(before, probes.read::<Corners>(now));
                probes.write(now, corners);
            }
        }
    }

    extern "system" fn as_the_title_tells_of_the_volumes() {
        let title = Title(FOLLOWED.load(Relaxed));
        unsafe {
            title.write(AT_WORK, 1u8);
            for (volumes, (now, before)) in VOLUMES.into_iter().zip(FOLLOWING) {
                title.write(volumes, title.read::<Corners>(now));
                title.write(volumes + BEFORE, title.read::<Corners>(before));
            }
        }
    }

    #[test]
    fn a_run_is_told_all_the_way_the_volumes_went_since_the_run_before_it() {
        let probes = probes_of(Own::new(1, 0));
        FOLLOWED.store(probes.title.0, Relaxed);
        let corners = |picture: usize, far_m: f32| -> [Corners; VOLUMES.len()] {
            let along = |kind: usize, volume: usize| (picture * (volume + 1) + 10 * kind) as f32 + far_m;
            [0, 1].map(|kind| [0, 1, 2, 3, 4].map(|volume| [along(kind, volume), -along(kind, volume), 0.5, 0.0]))
        };
        let told = || unsafe { [probes.corners(), VOLUMES.map(|volumes| probes.read::<Corners>(volumes + BEFORE))] };
        let titles_own = || FOLLOWING.map(|(_, before)| unsafe { probes.read::<Corners>(before) });
        let mut by_the_last_run = told();
        let mut rested = false;
        for (picture, rests) in [false, false, true, false, false, true, true, false, false].into_iter().enumerate() {
            let now = corners(picture, if picture < 6 { 0.0 } else { 4000.0 });
            volumes_go_to(probes, now);
            unsafe { if rests { probes.rest() } else { probes.run(as_the_title_tells_of_the_volumes) } };
            if rests {
                assert_eq!(told(), by_the_last_run, "picture {picture}: at rest the volumes stay where they were made");
            } else {
                assert_eq!(told(), [now, by_the_last_run[0]], "picture {picture}: what entered during a rest is told too");
                assert!(rested || told()[1] == titles_own(), "picture {picture}: without a rest it is the title's own answer");
                by_the_last_run = told();
            }
            rested = rests;
        }
    }

    #[test]
    fn only_a_light_with_a_place_of_its_own_asks_for_a_run_when_it_comes() {
        let probes = probes_of(Own::new(1, 0));
        let came = |own: [u32; FIXED_LIGHTS], lights: &[f32]| {
            push(probes, lights);
            own.into_iter().enumerate().for_each(|(light, of)| kind(probes, light, of));
            let came = unsafe { probes.wanted_now() };
            unsafe { probes.rest() };
            came
        };
        assert!(!came([NO_LIGHT, NO_LIGHT], &[1.0]));
        assert!(!came([NO_LIGHT, NO_LIGHT], &[1.0, 4.0, 9.0]), "those are looked for where they are in the world");
        assert_eq!([came([2, NO_LIGHT], &[1.0]), came([2, NO_LIGHT], &[1.0])], [true, false], "the player's own");
        assert_eq!([came([2, 4], &[]), came([NO_LIGHT, 4], &[]), came([2, 4], &[])], [true, false, true]);
    }

    #[test]
    fn a_run_looks_after_the_probes_of_the_runs_it_stands_for_and_then_after_the_titles_own() {
        let probes = probes_of(Own::new(1, 0));
        let looks_after = |runs: f64| {
            unsafe { probes.looks_after(runs) };
            budgets(probes.title.0)
        };
        budget_is(probes.title.0, 256);
        assert_eq!([1.0, 2.0, 1.0, 1.37, 0.0].map(looks_after), [256, 512, 256, 352, 256].map(|probes| [probes; 4]));
        looks_after(2.0);
        unsafe { probes.write(BUDGETS[1].budget, 128u32) };
        assert_eq!(looks_after(2.0), [512, 256, 512, 512], "the title chose another one meanwhile");
        assert_eq!(looks_after(1.0), [256, 128, 256, 256]);
        for (titles, twice) in [(0, [0; 4]), (33, [96; 4]), (1500, [2048, 2048, 3008, 3008]), (3000, [3000, 3000, 6016, 6016])] {
            budget_is(probes.title.0, titles);
            assert_eq!([2.0, 1.0].map(looks_after), [twice, [titles; 4]]);
        }
    }

    #[test]
    fn a_run_never_looks_after_more_probes_than_it_has_room_for_whatever_share_the_place_asks_for() {
        let probes = probes_of(Own::new(1, 0));
        budget_is(probes.title.0, 256);
        let shares = [(1.0, [512; 4]), (4.0, [512; 4]), (5.0, [384, 384, 512, 512]), (20.0, [256, 256, 512, 512])];
        for (share, twice) in shares {
            SHARES.into_iter().for_each(|place| unsafe { probes.write(place, share) });
            assert_eq!(unsafe { [probes.looks_after(2.0), share] }, [share; 2]);
            assert_eq!(budgets(probes.title.0), twice, "{share}");
            for (place, ours) in BUDGETS.iter().zip(twice) {
                assert!(ours == 256 || ours as f32 * share <= place.room as f32, "{share}");
            }
        }
        unsafe { probes.write(SHARES[1], 0.5f32) };
        assert_eq!(unsafe { probes.looks_after(2.0) }, 20.0, "the largest one is told");
        assert_eq!(budgets(probes.title.0), [256, 512, 512, 512]);
        unsafe { probes.looks_after(1.0) };
        assert_eq!(budgets(probes.title.0), [256; 4]);
    }

    #[test]
    fn a_title_that_wants_every_probe_at_once_gets_them_in_every_picture() {
        let probes = probes_of(Own::new(1, 0));
        for share in ALL_AT_ONCE {
            let wanted = |value: f32| unsafe {
                probes.write(share, value);
                probes.wanted_now()
            };
            assert_eq!([wanted(0.97), wanted(1.0), wanted(0.0)], [false, true, false]);
        }
    }
}
