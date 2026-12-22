// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_RELEASE_LISTS";

pub(crate) const BUILT: usize = 40_000;
pub(crate) const ROOM: usize = 1 << 18;
const HEAD: usize = 8;
const ENTRY: usize = 4;
const FRAMES: usize = 2;

const OPERATION: usize = 7;
type Use = (usize, [u8; 3]);

struct List {
    what: &'static str,
    first: usize,
    count: usize,
    addressed: [Use; 2],
    framed: [Use; 2],
}

const LISTS: [List; 2] = [
    List {
        what: "records of its GPU pools",
        first: 0x8F2_3D30,
        count: 0x8FC_0174,
        addressed: [(0xB_44B5, [0x4C, 0x8D, 0x0D]), (0x524_4DC6, [0x48, 0x8D, 0x3D])],
        framed: [(0xB_44D3, [0x4D, 0x69, 0xC0]), (0x524_4DE6, [0x48, 0x69, 0xC0])],
    },
    List {
        what: "draw records",
        first: 0x8F7_1F50,
        count: 0x8FC_0178,
        addressed: [(0xB_4485, [0x4C, 0x8D, 0x05]), (0x524_4EA3, [0x48, 0x8D, 0x35])],
        framed: [(0xB_449A, [0x48, 0x69, 0xD2]), (0x524_4EBD, [0x48, 0x69, 0xC0])],
    },
];

const FRAME_ENDS: usize = 0x524_4D50;
const FRAME_ENDS_ENTRY: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54];

static TITLE: AtomicUsize = AtomicUsize::new(0);
static FRAME_ENDS_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static MOST: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static PAST_BUILT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

const fn frame_bytes(entries: usize) -> usize {
    HEAD + ENTRY * entries
}

const fn list_bytes(entries: usize) -> usize {
    FRAMES * frame_bytes(entries)
}

struct Change {
    at: usize,
    old: [u8; OPERATION],
    new: [u8; OPERATION],
}

fn operation(head: [u8; 3], value: i32) -> [u8; OPERATION] {
    let mut code = [0; OPERATION];
    code[..3].copy_from_slice(&head);
    code[3..].copy_from_slice(&value.to_le_bytes());
    code
}

fn addressing(at: usize, head: [u8; 3], to: usize) -> Option<[u8; OPERATION]> {
    i32::try_from(to as i64 - (at + OPERATION) as i64).ok().map(|displacement| operation(head, displacement))
}

fn changes(base: usize, block: usize) -> Option<Vec<Change>> {
    let mut changes = Vec::new();
    for (k, list) in LISTS.iter().enumerate() {
        let home = block + k * list_bytes(ROOM);
        for (rva, head) in list.addressed {
            let at = base + rva;
            changes.push(Change { at, old: addressing(at, head, base + list.first)?, new: addressing(at, head, home)? });
        }
        for (rva, head) in list.framed {
            let of = |entries| operation(head, frame_bytes(entries) as i32);
            changes.push(Change { at: base + rva, old: of(BUILT), new: of(ROOM) });
        }
    }
    Some(changes)
}

unsafe fn enlarge(base: usize) -> Result<usize, String> {
    let block = coroq_loader::near_data(base + LISTS[0].first, LISTS.len() * list_bytes(ROOM)).map_err(|e| e.to_string())?;
    let changes = changes(base, block).ok_or("the block of ours is out of reach")?;
    let known = |c: &&Change| unsafe { std::slice::from_raw_parts(c.at as *const u8, OPERATION) } != c.old;
    if let Some(other) = changes.iter().find(known) {
        return Err(format!("title+{:#x} is not the code read for them", other.at - base));
    }
    for (k, change) in changes.iter().enumerate() {
        if let Err(e) = unsafe { coroq_loader::patch(change.at, &change.old, &change.new) } {
            for done in &changes[..k] {
                let _ = unsafe { coroq_loader::patch(done.at, &done.new, &done.old) };
            }
            return Err(e.to_string());
        }
    }
    Ok(block)
}

fn note(list: usize, count: usize) {
    let most = MOST[list].fetch_max(count, Ordering::Relaxed).max(count);
    if count <= BUILT {
        return;
    }
    let times = PAST_BUILT[list].fetch_add(1, Ordering::Relaxed) + 1;
    if times.is_power_of_two() {
        tracing::info!(
            count,
            most,
            times,
            "release lists: a frame gave back more {} than the {BUILT} the title's own list holds; it would have written past its end",
            LISTS[list].what
        );
    }
}

extern "system" fn frame_ends() {
    let base = TITLE.load(Ordering::Relaxed);
    for (k, list) in LISTS.iter().enumerate() {
        note(k, unsafe { ((base + list.count) as *const u32).read_volatile() } as usize);
    }
    let original: extern "system" fn() = unsafe { std::mem::transmute(FRAME_ENDS_ORIGINAL.load(Ordering::Acquire)) };
    original();
}

pub(crate) fn install(blake3_hex: &str, base: usize) -> bool {
    const WITHOUT: &str = "the title's lists of the records a frame gives back hold 40,000 each, whose end it does not check";
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("release lists: {WITHOUT} ({SWITCH}=0)");
        return false;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("release lists: not placed for this build; {WITHOUT}");
        return false;
    }
    let block = match unsafe { enlarge(base) } {
        Ok(block) => block,
        Err(e) => {
            tracing::warn!("release lists: not enlarged: {e}; {WITHOUT}");
            return false;
        }
    };
    TITLE.store(base, Ordering::Relaxed);
    tracing::info!(
        home = format_args!("{block:#x}"),
        "release lists: the title's two lists of the records a frame gives back moved to a block of {} MiB, {ROOM} records a \
         frame instead of {BUILT} ({SWITCH}=0: as before)",
        (LISTS.len() * list_bytes(ROOM)) >> 20
    );
    let hook = frame_ends as *const () as usize;
    if let Err(e) = unsafe { coroq_loader::detour(base + FRAME_ENDS, &FRAME_ENDS_ENTRY, &[], hook, &FRAME_ENDS_ORIGINAL) } {
        tracing::warn!("release lists: the frames past {BUILT} records are not counted: {e}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    const PUT_POOL_RECORD: (usize, [u8; 51]) = (
        0xB_44B0,
        [
            0xB8, 0x01, 0x00, 0x00, 0x00, 0x4C, 0x8D, 0x0D, 0x74, 0xF8, 0xE6, 0x08, 0x0F, 0xB6, 0xC9, 0xC1, 0xE2, 0x08, 0xF0, 0x0F,
            0xC1, 0x05, 0xAA, 0xBC, 0xF0, 0x08, 0x09, 0xCA, 0x44, 0x8B, 0x05, 0x9D, 0xBC, 0xF0, 0x08, 0x4D, 0x69, 0xC0, 0x08, 0x71,
            0x02, 0x00, 0x4D, 0x01, 0xC1, 0x41, 0x89, 0x54, 0x81, 0x08, 0xC3,
        ],
    );
    const PUT_DRAW_RECORD: (usize, [u8; 42]) = (
        0xB_4480,
        [
            0xB8, 0x01, 0x00, 0x00, 0x00, 0x4C, 0x8D, 0x05, 0xC4, 0xDA, 0xEB, 0x08, 0xF0, 0x0F, 0xC1, 0x05, 0xE4, 0xBC, 0xF0, 0x08,
            0x8B, 0x15, 0xD6, 0xBC, 0xF0, 0x08, 0x48, 0x69, 0xD2, 0x08, 0x71, 0x02, 0x00, 0x49, 0x01, 0xD0, 0x41, 0x89, 0x4C, 0x80,
            0x08, 0xC3,
        ],
    );
    const FRAME: usize = 0x8FC_0170;
    const AFTER_THE_DRAW_RECORDS: usize = 0x8FC_0160;
    const END: usize = 0x8FC_1000;

    fn title_of_ours() -> usize {
        let base = title_image::with_pages(END, &[0xB_4000..0xB_5000, 0x524_4000..0x524_6000, 0x8F2_3000..END]);
        for change in changes(base, base).unwrap() {
            title_image::write(change.at, &change.old);
        }
        title_image::write(base + PUT_POOL_RECORD.0, &PUT_POOL_RECORD.1);
        title_image::write(base + PUT_DRAW_RECORD.0, &PUT_DRAW_RECORD.1);
        base
    }

    fn give_back(base: usize, frame: u32, records: std::ops::Range<u32>) {
        let put: extern "system" fn(u32) = unsafe { std::mem::transmute(base + PUT_DRAW_RECORD.0) };
        let put_pool: extern "system" fn(u32, u32) = unsafe { std::mem::transmute(base + PUT_POOL_RECORD.0) };
        unsafe { ((base + FRAME) as *mut u32).write(frame) };
        for record in records {
            put(record);
            put_pool(9, record);
        }
    }

    fn word(at: usize) -> u32 {
        unsafe { (at as *const u32).read() }
    }

    #[test]
    fn the_title_writes_past_its_own_list_from_the_record_after_the_last() {
        let base = title_of_ours();
        give_back(base, 1, 1..40_001);
        assert_eq!(word(base + AFTER_THE_DRAW_RECORDS), 0);
        give_back(base, 1, 40_001..40_002);
        assert_eq!(word(base + AFTER_THE_DRAW_RECORDS), 40_001);
    }

    #[test]
    fn a_frame_gives_back_a_whole_larger_pool_inside_the_block_of_ours() {
        let base = title_of_ours();
        let block = unsafe { enlarge(base) }.unwrap();
        for frame in 0..2u32 {
            for list in &LISTS {
                unsafe { ((base + list.count) as *mut u32).write(0) };
            }
            give_back(base, frame, 1..65_536);
            for (k, list) in LISTS.iter().enumerate() {
                assert_eq!(word(base + list.count), 65_535);
                let first = block + k * list_bytes(ROOM) + frame as usize * frame_bytes(ROOM) + HEAD;
                let kept = |record: u32| if k == 0 { record << 8 | 9 } else { record };
                for record in [1, 40_000, 40_001, 65_535] {
                    assert_eq!(word(first + ENTRY * (record as usize - 1)), kept(record));
                }
            }
        }
        let own = (LISTS[0].first..AFTER_THE_DRAW_RECORDS + 8).step_by(4);
        assert!(own.clone().all(|rva| word(base + rva) == 0));
        assert!(unsafe { enlarge(base) }.is_err());
    }

    #[test]
    fn code_that_is_not_the_title_s_is_left_as_it_is() {
        let base = title_of_ours();
        let last = base + LISTS[1].framed[1].0;
        unsafe { (last as *mut u8).write(0x90) };
        assert!(unsafe { enlarge(base) }.unwrap_err().contains("0x5244ebd"));
        let first = &changes(base, base).unwrap()[0];
        assert_eq!(unsafe { std::slice::from_raw_parts(first.at as *const u8, OPERATION) }, first.old);
    }

    #[test]
    fn the_lists_and_their_uses_are_those_of_the_title_image() {
        let base = 0x1_4000_0000;
        for change in changes(base, base).unwrap() {
            title_image::assert_holds(change.at - base, &change.old);
        }
        title_image::assert_holds(PUT_POOL_RECORD.0, &PUT_POOL_RECORD.1);
        title_image::assert_holds(PUT_DRAW_RECORD.0, &PUT_DRAW_RECORD.1);
        title_image::assert_holds(FRAME_ENDS, &FRAME_ENDS_ENTRY);
        assert_eq!(title_image::BUILD, IMAGE);
        assert_eq!(LISTS[1].first + list_bytes(BUILT), AFTER_THE_DRAW_RECORDS);
    }

    #[test]
    fn nothing_in_the_whole_title_image_is_left_at_the_entries_of_its_lists() {
        use coroq_loader::{MoveError, Moved, Sites, move_data};
        const HASH: u32 = 0x8F9_F22C;
        const ADDS_A_HASH: u32 = 0x3CA_91EA;
        const WRITES_TO_A_HEAD: [u32; 2] = [4, 3];
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        unsafe { enlarge(base) }.expect("enlarged");
        let left = |from: u32, to: u32, uses: u32| Moved {
            rva: from,
            len: to - from,
            room: to - from,
            sites: Sites::Searched(uses),
            extra: &[],
            fields: &[],
            subtracting: &[],
        };
        let mut ranges = Vec::new();
        for (list, writes) in LISTS.iter().zip(WRITES_TO_A_HEAD) {
            for frame in 0..FRAMES {
                let head = (list.first + frame * frame_bytes(BUILT)) as u32;
                let (entries, end) = (head + HEAD as u32, head + frame_bytes(BUILT) as u32);
                ranges.push(left(head, entries, writes));
                if (entries..end).contains(&HASH) {
                    ranges.extend([left(entries, HASH, 0), left(HASH + ENTRY as u32, end, 0)]);
                } else {
                    ranges.push(left(entries, end, 0));
                }
            }
        }
        let searched = unsafe { move_data(base, &ranges) };
        assert!(searched.is_ok(), "{searched:?}");
        let hash = unsafe { move_data(base, &[left(HASH, HASH + ENTRY as u32, 0)]) };
        assert!(matches!(hash, Err(MoveError::ImageRelative(ADDS_A_HASH, 0))), "{hash:?}");
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(requested(None));
        assert!(requested(Some("1")));
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!requested(Some(off)), "{off}");
        }
    }
}
