// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod keys;

use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_hle::settings::trees;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

const HIGH: f32 = 1.5;
const ULTRA: f32 = 2.0;

const SCALE: usize = 0x68B_D138;
const SCALES: usize = 0x620_34B8;
const ONE: usize = 0x5FC_6ED8;

const HANDOFF: usize = 0xDC_576F;
const HANDOFF_SCALED: [u8; 8] = [0xC5, 0xFA, 0x59, 0x05, 0xC1, 0x79, 0xAF, 0x05];
const HANDOFF_PLAIN: [u8; 8] = [0xC5, 0xFA, 0x59, 0x05, 0x61, 0x17, 0x20, 0x05];

const ARCHETYPE_INDEX: usize = 0x529_0F80;
const ARCHETYPE_COUNT: usize = 0x767_65A4;
const ARCHETYPE_ROWS: usize = 0x767_65A8;
const ARCHETYPE_GROUPS: usize = 0x767_65B0;
const ARCHETYPE_MAP: usize = 0x767_65B8;
const ARCHETYPES_MOST: u32 = 0xFFFF;
const NO_ARCHETYPE: u32 = 0x3F_FFFF;
const ROW_SIZE: usize = 0xE0;
const ROW_HANDLE: usize = 0x00;
const ROW_KEY: usize = 0x10;
const ROW_USED: usize = 0x24;
const ROW_INDEX: usize = 0x2A;

const OBJECT_MESH: usize = 0x08;
const OBJECT_ARCHETYPE: usize = 0x100;
const OBJECT_LAST_LEVEL: usize = 0x127;
const MESH_LEVELS: usize = 0x50;
const MESH_ENDS: usize = 0x70;

const PICK_LEVEL: usize = 0xB_0760;
const MARK_LEVELS: usize = 0x6_DFE0;
const LEVEL_ENDS: usize = 0x557_9CE0;
const LEVEL_ENDS_OWN_FADES: usize = 0x4ED_F2B0;
const MARKED_LEVELS: u16 = 0x1F;

const PLAIN_SCALE: [u8; 8] = [0xC7, 0x44, 0x24, 0x48, 0x00, 0x00, 0x80, 0x3F];

const READ: [(usize, &[u8]); 13] = [
    (SCALES, &[0, 0, 0x80, 0x3F, 0, 0, 0x80, 0x3F, 0, 0, 0xC0, 0x3F, 0, 0, 0, 0x40]),
    (ONE, &[0, 0, 0x80, 0x3F]),
    (ARCHETYPE_INDEX, &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x8B, 0x05, 0x24, 0x56, 0x3E, 0x02]),
    (PICK_LEVEL, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53]),
    (MARK_LEVELS, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53]),
    (LEVEL_ENDS, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0xC5]),
    (LEVEL_ENDS_OWN_FADES, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28]),
    (0x5_1BE1, &[0x48, 0x89, 0xCB]),
    (0x5_1C76, &PLAIN_SCALE),
    (0x8_FE5E, &[0x48, 0x89, 0xCF]),
    (0x8_FF16, &PLAIN_SCALE),
    (0x509_3273, &[0x49, 0x89, 0xCE]),
    (0x509_3F36, &PLAIN_SCALE),
];

struct Call {
    at: usize,
    old: [u8; 5],
    hook: usize,
}

struct Slot {
    at: usize,
    title: usize,
    hook: usize,
}

fn calls() -> [Call; 5] {
    [
        Call { at: 0x5_1C8C, old: [0xE8, 0xCF, 0xEA, 0x05, 0x00], hook: pick_for_rbx as *const () as usize },
        Call { at: 0x8_FF2C, old: [0xE8, 0x2F, 0x08, 0x02, 0x00], hook: pick_for_rdi as *const () as usize },
        Call { at: 0x509_3F4A, old: [0xE8, 0x11, 0xC8, 0x01, 0xFB], hook: pick_for_r14 as *const () as usize },
        Call { at: 0x4EC_70D1, old: [0xE8, 0x0A, 0x6F, 0x1A, 0xFB], hook: mark_levels as *const () as usize },
        Call { at: 0x557_9B17, old: [0xE8, 0xC4, 0x44, 0xAF, 0xFA], hook: mark_levels as *const () as usize },
    ]
}

fn slots() -> [Slot; 3] {
    [
        Slot { at: 0x646_D1E8, title: LEVEL_ENDS, hook: level_ends::<LEVEL_ENDS> as *const () as usize },
        Slot { at: 0x646_D858, title: LEVEL_ENDS, hook: level_ends::<LEVEL_ENDS> as *const () as usize },
        Slot {
            at: 0x646_DEB8,
            title: LEVEL_ENDS_OWN_FADES,
            hook: level_ends::<LEVEL_ENDS_OWN_FADES> as *const () as usize,
        },
    ]
}

type Address = *const u8;
type PickLevel = unsafe extern "system" fn(*mut u32, *mut i32, Address, u32, u32, u32, f32, u32, u8, f32);
type MarkLevels = unsafe extern "system" fn(Address, Address, Address, f32, *mut u16);
type LevelEnds = unsafe extern "system" fn(Address, *mut f32, *mut f32) -> u32;
type ArchetypeIndex = unsafe extern "system" fn(u32) -> u32;

static BASE: AtomicUsize = AtomicUsize::new(0);

unsafe fn read<T: Copy>(from: Address, offset: usize) -> T {
    unsafe { from.add(offset).cast::<T>().read_unaligned() }
}

fn widest(ends: &[f32; 4], last: usize, asked: f32) -> f32 {
    if !(1..=3).contains(&last) || (asked != HIGH && asked != ULTRA) {
        return 1.0;
    }
    let mut before = 0.0;
    for &end in &ends[..=last] {
        if !end.is_finite() || end <= before {
            return 1.0;
        }
        before = end;
    }
    [ULTRA, HIGH].into_iter().find(|&scale| scale <= asked && ends[last - 1] * scale < ends[last]).unwrap_or(1.0)
}

unsafe fn is_tree(base: Address, archetype: u32, index: impl FnOnce(u32) -> u32) -> bool {
    if archetype & NO_ARCHETYPE == NO_ARCHETYPE {
        return false;
    }
    unsafe {
        let count = base.add(ARCHETYPE_COUNT).cast::<u32>().read_volatile();
        let rows = base.add(ARCHETYPE_ROWS).cast::<Address>().read_volatile();
        let groups = base.add(ARCHETYPE_GROUPS).cast::<u32>().read_volatile();
        let map = base.add(ARCHETYPE_MAP).cast::<Address>().read_volatile();
        if rows.is_null() || map.is_null() || count == 0 || count > ARCHETYPES_MOST || !groups.is_power_of_two() {
            return false;
        }
        let index = index(archetype);
        if index >= count {
            return false;
        }
        let row = rows.add(index as usize * ROW_SIZE);
        read::<u32>(row, ROW_HANDLE) == archetype
            && read::<u8>(row, ROW_USED) != 0
            && u32::from(read::<u16>(row, ROW_INDEX)) == index
            && keys::TREES.binary_search(&read(row, ROW_KEY)).is_ok()
    }
}

unsafe fn scale_of(base: Address, object: Address, mesh: Address, last: u32, index: impl FnOnce(u32) -> u32) -> f32 {
    if !(1..=3).contains(&last) || object.is_null() || mesh.is_null() {
        return 1.0;
    }
    unsafe {
        let asked = base.add(SCALE).cast::<f32>().read_volatile();
        if (asked != HIGH && asked != ULTRA)
            || read::<Address>(object, OBJECT_MESH) != mesh
            || u32::from(read::<u8>(object, OBJECT_LAST_LEVEL) & 3) != last
            || !is_tree(base, read(object, OBJECT_ARCHETYPE), index)
        {
            return 1.0;
        }
        let levels = read::<[usize; 4]>(mesh, MESH_LEVELS);
        if levels.iter().enumerate().any(|(i, &level)| (level != 0) != (i <= last as usize)) {
            return 1.0;
        }
        widest(&read(mesh, MESH_ENDS), last as usize, asked)
    }
}

unsafe fn title_scale_of(object: Address, mesh: Address, last: u32) -> f32 {
    let base = BASE.load(Ordering::Acquire);
    unsafe {
        scale_of(base as Address, object, mesh, last, |archetype| {
            std::mem::transmute::<usize, ArchetypeIndex>(base + ARCHETYPE_INDEX)(archetype)
        })
    }
}

#[unsafe(naked)]
unsafe extern "system" fn pick_for_rbx() {
    core::arch::naked_asm!("mov [rsp + 0x50], rbx", "jmp {pick}", pick = sym pick_level)
}

#[unsafe(naked)]
unsafe extern "system" fn pick_for_rdi() {
    core::arch::naked_asm!("mov [rsp + 0x50], rdi", "jmp {pick}", pick = sym pick_level)
}

#[unsafe(naked)]
unsafe extern "system" fn pick_for_r14() {
    core::arch::naked_asm!("mov [rsp + 0x50], r14", "jmp {pick}", pick = sym pick_level)
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn pick_level(
    level: *mut u32,
    fade: *mut i32,
    mesh: Address,
    flags: u32,
    shift: u32,
    last: u32,
    distance: f32,
    forced: u32,
    hold: u8,
    object: Address,
) {
    unsafe {
        let title: PickLevel = std::mem::transmute(BASE.load(Ordering::Acquire) + PICK_LEVEL);
        let scale = title_scale_of(object, mesh, last);
        title(level, fade, mesh, flags, shift, last, distance, forced, hold, scale);
    }
}

unsafe extern "system" fn mark_levels(object: Address, entity: Address, pass: Address, scale: f32, marks: *mut u16) {
    unsafe {
        let title: MarkLevels = std::mem::transmute(BASE.load(Ordering::Acquire) + MARK_LEVELS);
        let last = u32::from(read::<u8>(object, OBJECT_LAST_LEVEL) & 3);
        if last != 0 && scale.is_finite() && scale > 0.0 {
            let most = title_scale_of(object, read(object, OBJECT_MESH), last);
            for wider in [ULTRA, HIGH] {
                if wider <= most && (scale * wider).is_finite() {
                    title(object, entity, pass, scale * wider, marks);
                    if marks.read_unaligned() & MARKED_LEVELS != 0 {
                        return;
                    }
                }
            }
        }
        title(object, entity, pass, scale, marks);
    }
}

unsafe extern "system" fn level_ends<const TITLE: usize>(object: Address, ends: *mut f32, fades: *mut f32) -> u32 {
    unsafe {
        let title: LevelEnds = std::mem::transmute(BASE.load(Ordering::Acquire) + TITLE);
        let last = title(object, ends, fades);
        if (1..=3).contains(&last) {
            let most = title_scale_of(object, read(object, OBJECT_MESH), last);
            if most > 1.0 {
                let given = ends.cast::<[f32; 4]>().read_unaligned();
                let scale = widest(&given, last as usize, most);
                for (i, end) in given[..last as usize].iter().enumerate() {
                    ends.add(i).write_unaligned(end * scale);
                }
            }
        }
        last
    }
}

unsafe fn same(at: usize, bytes: &[u8]) -> bool {
    unsafe { std::slice::from_raw_parts(at as Address, bytes.len()) == bytes }
}

unsafe fn put_back(at: usize, old: &[u8]) {
    let now = unsafe { std::slice::from_raw_parts(at as Address, old.len()) }.to_vec();
    if now != old
        && let Err(e) = unsafe { coroq_loader::patch(at, &now, old) }
    {
        tracing::error!("trees: title+{:#x} not put back: {e}", at - BASE.load(Ordering::Acquire));
    }
}

unsafe fn place(base: usize) -> Result<(), String> {
    let (calls, slots) = (calls(), slots());
    let mut expected: Vec<(usize, Vec<u8>)> = vec![(HANDOFF, HANDOFF_SCALED.to_vec())];
    expected.extend(calls.iter().map(|c| (c.at, c.old.to_vec())));
    expected.extend(slots.iter().map(|s| (s.at, (base + s.title).to_le_bytes().to_vec())));
    let mut relied_on = READ.iter().copied().chain(expected.iter().map(|(at, old)| (*at, &old[..])));
    if let Some((at, _)) = relied_on.find(|&(at, bytes)| unsafe { !same(base + at, bytes) }) {
        return Err(format!("title+{at:#x} is not what this option was read from"));
    }
    BASE.store(base, Ordering::Release);
    let placed = unsafe {
        coroq_loader::patch(base + HANDOFF, &HANDOFF_SCALED, &HANDOFF_PLAIN)
            .and_then(|()| calls.iter().try_for_each(|c| coroq_loader::call_site(base + c.at, &c.old, c.hook)))
            .and_then(|()| {
                slots.iter().try_for_each(|s| {
                    coroq_loader::patch(base + s.at, &(base + s.title).to_le_bytes(), &s.hook.to_le_bytes())
                })
            })
    };
    placed.map_err(|e| {
        for (at, old) in expected.iter().rev() {
            unsafe { put_back(base + at, old) };
        }
        e.to_string()
    })
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !trees::detail_asked() {
        tracing::info!("trees: Tree quality held at the title's own ({}=0)", trees::ABOVE_SWITCH);
        return;
    }
    const WITHOUT: &str = "Tree quality held at the title's own, above which trees vanish between their mesh and their imposter";
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("trees: no site for this build (tree levels): {WITHOUT}");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => {
            trees::detail_placed();
            tracing::info!(
                "trees: High and Ultra keep {} trees' meshes detailed x{HIGH} and x{ULTRA} farther, up to the distance \
                 where each ends, and the imposters start where the title's own quality starts them ({}=0: Tree quality \
                 held at the title's own)",
                keys::TREES.len(),
                trees::ABOVE_SWITCH
            );
        }
        Err(why) => tracing::warn!("trees: {why}: {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{Roomy, roomy};
    use super::*;

    const IMAGE_BYTES: usize = 0x767_7000;

    struct Title {
        image: Roomy,
        rows: Vec<u8>,
        object: Vec<u8>,
        mesh: Vec<u8>,
    }

    const HANDLE: u32 = 0x40_0007;

    fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
        bytes[at..at + value.len()].copy_from_slice(value);
    }

    impl Title {
        fn blank() -> Self {
            Self { image: roomy(IMAGE_BYTES), rows: vec![0; 4 * ROW_SIZE], object: vec![0; 0x200], mesh: vec![0; 0x100] }
        }

        fn with_code() -> Self {
            let mut title = Self::blank();
            let base = title.base();
            for (at, bytes) in READ {
                put(&mut title.image, at, bytes);
            }
            put(&mut title.image, HANDOFF, &HANDOFF_SCALED);
            for call in calls() {
                put(&mut title.image, call.at, &call.old);
            }
            for slot in slots() {
                put(&mut title.image, slot.at, &(base + slot.title).to_le_bytes());
            }
            title
        }

        fn with_tree(asked: f32, ends: [f32; 4], last: u8) -> Self {
            let mut title = Self::blank();
            put(&mut title.image, SCALE, &asked.to_le_bytes());
            put(&mut title.image, ARCHETYPE_COUNT, &4u32.to_le_bytes());
            let rows = title.rows.as_ptr() as usize;
            put(&mut title.image, ARCHETYPE_ROWS, &rows.to_le_bytes());
            put(&mut title.image, ARCHETYPE_GROUPS, &8u32.to_le_bytes());
            put(&mut title.image, ARCHETYPE_MAP, &rows.to_le_bytes());
            let row = 2 * ROW_SIZE;
            put(&mut title.rows, row + ROW_HANDLE, &HANDLE.to_le_bytes());
            put(&mut title.rows, row + ROW_KEY, &keys::TREES[12].to_le_bytes());
            put(&mut title.rows, row + ROW_USED, &[1]);
            put(&mut title.rows, row + ROW_INDEX, &2u16.to_le_bytes());
            let mesh = title.mesh.as_ptr() as usize;
            put(&mut title.object, OBJECT_MESH, &mesh.to_le_bytes());
            put(&mut title.object, OBJECT_ARCHETYPE, &HANDLE.to_le_bytes());
            put(&mut title.object, OBJECT_LAST_LEVEL, &[0xF8 | last]);
            for level in 0..=usize::from(last) {
                put(&mut title.mesh, MESH_LEVELS + 8 * level, &1usize.to_le_bytes());
            }
            for (i, end) in ends.iter().enumerate() {
                put(&mut title.mesh, MESH_ENDS + 4 * i, &end.to_le_bytes());
            }
            title
        }

        fn base(&self) -> usize {
            self.image.as_ptr() as usize
        }

        fn scale(&self, last: u32) -> f32 {
            let (object, mesh) = (self.object.as_ptr(), self.mesh.as_ptr());
            unsafe { scale_of(self.image.as_ptr(), object, mesh, last, |handle| if handle == HANDLE { 2 } else { u32::MAX }) }
        }
    }

    const PALM: [f32; 4] = [18.0, 30.0, 45.0, 9998.0];

    #[test]
    fn the_trees_are_sorted_and_none_is_a_proxy() {
        assert!(keys::TREES.windows(2).all(|pair| pair[0] < pair[1]));
        for proxy in [0xA8D4_A1BC_E1A0_5953, 0x2D44_C031_0B64_CAE6, 0x6540_53D6_EE21_87C9] {
            assert!(keys::TREES.binary_search(&proxy).is_err());
        }
    }

    #[test]
    fn a_tree_is_widened_no_farther_than_its_last_level() {
        for (end, high, ultra) in [
            (9998.0, 1.5, 2.0),
            (91.0, 1.5, 2.0),
            (90.0, 1.5, 1.5),
            (67.5, 1.0, 1.0),
            (40.0, 1.0, 1.0),
            (f32::NAN, 1.0, 1.0),
            (f32::INFINITY, 1.0, 1.0),
        ] {
            let ends = [18.0, 30.0, 45.0, end];
            assert_eq!([1.0, HIGH, ULTRA].map(|asked| widest(&ends, 3, asked)), [1.0, high, ultra], "{end}");
        }
        assert_eq!(widest(&[10.0, 17.0, 0.0, 0.0], 1, ULTRA), HIGH);
        assert_eq!(widest(&[10.0, 20.0, 30.0, 0.0], 2, ULTRA), 1.0);
    }

    #[test]
    fn what_is_not_a_rising_run_of_levels_keeps_the_title_s_distances() {
        for last in [0, 4] {
            assert_eq!(widest(&PALM, last, ULTRA), 1.0);
        }
        for asked in [f32::NAN, 0.0, 1.0, 3.0] {
            assert_eq!(widest(&PALM, 3, asked), 1.0);
        }
        for ends in [[0.0, 15.0, 30.0, 9998.0], [18.0, 18.0, 45.0, 9998.0], [18.0, 30.0, 25.0, 9998.0]] {
            assert_eq!(widest(&ends, 3, ULTRA), 1.0);
        }
    }

    #[test]
    fn only_a_whole_known_tree_is_widened() {
        assert_eq!(Title::with_tree(ULTRA, PALM, 3).scale(3), ULTRA);
        assert_eq!(Title::with_tree(HIGH, PALM, 3).scale(3), HIGH);
        assert_eq!(Title::with_tree(1.0, PALM, 3).scale(3), 1.0);
        assert_eq!(Title::with_tree(ULTRA, PALM, 3).scale(2), 1.0);
        let changed = |change: &dyn Fn(&mut Title)| {
            let mut title = Title::with_tree(ULTRA, PALM, 3);
            change(&mut title);
            title.scale(3)
        };
        let row = 2 * ROW_SIZE;
        assert_eq!(changed(&|t| put(&mut t.rows, row + ROW_KEY, &1u64.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.rows, row + ROW_USED, &[0])), 1.0);
        assert_eq!(changed(&|t| put(&mut t.rows, row + ROW_INDEX, &3u16.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.rows, row + ROW_HANDLE, &8u32.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.object, OBJECT_ARCHETYPE, &NO_ARCHETYPE.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.object, OBJECT_ARCHETYPE, &9u32.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.object, OBJECT_MESH, &1usize.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.mesh, MESH_LEVELS + 8, &0usize.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.image, ARCHETYPE_COUNT, &2u32.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.image, ARCHETYPE_ROWS, &0usize.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.image, ARCHETYPE_MAP, &0usize.to_le_bytes())), 1.0);
        assert_eq!(changed(&|t| put(&mut t.image, ARCHETYPE_GROUPS, &0u32.to_le_bytes())), 1.0);
    }

    #[test]
    fn the_imposters_start_from_the_title_s_own_constant_one() {
        let target = |code: [u8; 8]| HANDOFF + 8 + i32::from_le_bytes(code[4..].try_into().unwrap()) as usize;
        assert_eq!(HANDOFF_SCALED[..4], HANDOFF_PLAIN[..4]);
        assert_eq!((target(HANDOFF_SCALED), target(HANDOFF_PLAIN)), (SCALE, ONE));
    }

    #[test]
    fn each_call_leads_to_the_function_its_hook_stands_for() {
        let target = |call: &Call| (call.at + 5).wrapping_add_signed(i32::from_le_bytes(call.old[1..].try_into().unwrap()) as isize);
        assert_eq!(calls().map(|call| target(&call)), [PICK_LEVEL, PICK_LEVEL, PICK_LEVEL, MARK_LEVELS, MARK_LEVELS]);
    }

    #[test]
    fn every_site_is_changed_or_none() {
        let changed: Vec<usize> =
            calls().map(|call| call.at).into_iter().chain(slots().map(|slot| slot.at)).chain([HANDOFF]).collect();
        let code = |title: &Title| changed.iter().map(|&at| title.image[at..at + 8].to_vec()).collect::<Vec<_>>();

        let title = Title::with_code();
        let before = code(&title);
        assert_eq!(unsafe { place(title.base()) }, Ok(()));
        assert!(code(&title).iter().zip(&before).all(|(now, old)| now != old));
        assert_eq!(title.image[HANDOFF..HANDOFF + 8], HANDOFF_PLAIN);
        for slot in slots() {
            assert_eq!(title.image[slot.at..slot.at + 8], slot.hook.to_le_bytes());
        }

        for at in READ.iter().map(|&(at, _)| at).chain(changed.iter().copied()) {
            let mut title = Title::with_code();
            title.image[at] ^= 0x10;
            let before = code(&title);
            assert!(unsafe { place(title.base()) }.is_err(), "{at:#x}");
            assert_eq!(code(&title), before, "{at:#x}");
        }
    }
}
