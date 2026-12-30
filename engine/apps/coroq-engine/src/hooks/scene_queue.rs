// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use coroq_loader::{Moved, Sites};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SCENE_QUEUE";

const ENTRY: usize = 0x20;
const BUILT: usize = 47_500;
const ROOM: usize = 1 << 20;

const FIRST: usize = 0x940_BFF0;
const CURSOR: usize = 0x957_F170;
const OWNER: usize = 0x93F_6820;
const IN_OWNER: i32 = (FIRST - OWNER) as i32;
const SORT_KEY: i32 = IN_OWNER + 0x0C;
const TAIL: i32 = IN_OWNER + 0x18;

const QUEUE: Moved = Moved {
    rva: FIRST as u32,
    len: (BUILT * ENTRY) as u32,
    room: (ROOM * ENTRY) as u32,
    sites: Sites::Listed(&[
        0x80_D5D1, 0xD3_1124, 0xD3_11BF, 0xD3_11CE, 0xD3_1220, 0xE4_9D18,
        0x25F_54CA, 0x25F_79E3, 0x25F_AE6F, 0x25F_C412, 0x25F_D432, 0x25F_DC55,
        0x25F_EA4C, 0x260_0186, 0x260_098F, 0x260_15F3, 0x260_1863, 0x260_1B7E,
        0x260_263C, 0x260_2B1D, 0x267_86E7, 0x32A_EE16, 0x32A_EE47, 0x3D7_5839,
        0x3D7_7249, 0x544_CB67, 0x546_C69D, 0x547_BEA4, 0x547_BEB7, 0x547_BF6C,
    ]),
    extra: &[],
    fields: &[
        (0x10E_0D36, IN_OWNER),
        (0x10E_0D3E, IN_OWNER),
        (0x220_117E, TAIL),
        (0x25F_5512, IN_OWNER),
        (0x25F_551A, IN_OWNER),
        (0x266_B929, TAIL),
        (0x3D7_5901, IN_OWNER),
        (0x3D7_7276, IN_OWNER),
        (0x547_BFF7, SORT_KEY),
        (0x547_C0BF, IN_OWNER),
    ],
    subtracting: &[
        (0x220_0F32, -IN_OWNER),
        (0x266_B8B4, -IN_OWNER),
        (0x3D7_58C0, -IN_OWNER),
        (0x3D7_58ED, -IN_OWNER),
        (0x3D7_71DB, -IN_OWNER),
        (0x546_C607, -IN_OWNER),
        (0x547_BF87, -IN_OWNER),
    ],
};

const EMPTIED: usize = 0xE4_9D13;
const EMPTIED_CALL: [u8; 5] = [0xE8, 0x68, 0x68, 0x0F, 0x05];

static HOME: AtomicUsize = AtomicUsize::new(0);
static CURSOR_AT: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);
static PAST_BUILT: AtomicU64 = AtomicU64::new(0);

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

pub(crate) fn moved_to() -> Option<(usize, usize)> {
    match HOME.load(Ordering::Acquire) {
        0 => None,
        home => Some((home, ROOM)),
    }
}

fn entries(home: usize, cursor: usize) -> Option<usize> {
    let bytes = cursor.checked_sub(home)?;
    (bytes <= ROOM * ENTRY).then_some(bytes / ENTRY)
}

fn told(times: u64) -> bool {
    times.is_power_of_two()
}

fn note(entries: usize) {
    let most = MOST.fetch_max(entries, Ordering::Relaxed).max(entries);
    if entries <= BUILT {
        return;
    }
    let times = PAST_BUILT.fetch_add(1, Ordering::Relaxed) + 1;
    if told(times) {
        tracing::info!(
            entries,
            most,
            times,
            "scene queue: a frame drew more objects than the {BUILT} the title's own array holds; it would have written past its end"
        );
    }
}

unsafe extern "system" fn emptied(owner: *mut u8, value: i32, len: usize) -> *mut u8 {
    let cursor = unsafe { (CURSOR_AT.load(Ordering::Relaxed) as *const usize).read_volatile() };
    let home = HOME.load(Ordering::Relaxed);
    if let Some(entries) = entries(home, cursor) {
        note(entries);
        super::object_distances::drawn(home, entries);
        super::view_margin::drawn(entries);
        super::many_doors::drawn();
        super::small_objects::drawn(entries);
    }
    unsafe { std::ptr::write_bytes(owner, value as u8, len) };
    owner
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "the title keeps its own array of 47,500 objects a frame, whose end it does not check";
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("scene queue: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("scene queue: not placed for this build; {WITHOUT}");
        return;
    }
    let home = match unsafe { coroq_loader::move_data(base, &[QUEUE]) } {
        Ok(homes) => homes[0],
        Err(e) => {
            tracing::warn!("scene queue: not moved: {e}; {WITHOUT}");
            return;
        }
    };
    CURSOR_AT.store(base + CURSOR, Ordering::Relaxed);
    HOME.store(home, Ordering::Release);
    tracing::info!(
        room = ROOM,
        built = BUILT,
        home = format_args!("{home:#x}"),
        "scene queue: the title's list of objects drawn in a frame moved to a larger block ({SWITCH}=0: as before)"
    );
    if let Err(e) = unsafe { coroq_loader::call_site(base + EMPTIED, &EMPTIED_CALL, emptied as *const () as usize) } {
        tracing::warn!("scene queue: the frames past {BUILT} objects are not counted: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(requested(None));
        assert!(requested(Some("1")));
        for off in ["0", "off", " OFF ", "false", "no"] {
            assert!(!requested(Some(off)), "{off}");
        }
    }

    #[test]
    fn the_array_ends_where_the_title_keeps_its_cursor() {
        assert_eq!(FIRST + BUILT * ENTRY, CURSOR);
        assert_eq!(IN_OWNER, 0x1_57D0);
        assert!(QUEUE.room as usize / ENTRY > 20 * BUILT);
        assert!(QUEUE.subtracting.iter().all(|&(_, value)| value == -IN_OWNER));
    }

    #[test]
    fn a_cursor_outside_the_block_counts_no_entries() {
        let home = 0x1000_0030;
        assert_eq!(entries(home, 0), None);
        assert_eq!(entries(home, home), Some(0));
        assert_eq!(entries(home, home + 47_501 * ENTRY), Some(47_501));
        assert_eq!(entries(home, home + ROOM * ENTRY), Some(ROOM));
        assert_eq!(entries(home, home + ROOM * ENTRY + ENTRY), None);
    }

    #[test]
    fn a_frame_past_the_title_s_own_array_is_told_ever_more_rarely() {
        let told: Vec<u64> = (1..=100).filter(|&n| told(n)).collect();
        assert_eq!(told, [1, 2, 4, 8, 16, 32, 64]);
    }

    #[test]
    fn the_whole_title_image_follows_the_queue_to_its_new_place() {
        title_image::assert_holds(EMPTIED, &EMPTIED_CALL);
        let Some((base, _turn)) = title_image::mapped_without_running() else { return };
        assert_eq!(title_image::BUILD, IMAGE);
        let field = |rva: u32| i64::from(unsafe { ((base + rva as usize) as *const i32).read_unaligned() });
        let began = std::time::Instant::now();
        let homes = unsafe { coroq_loader::move_data(base, &[QUEUE]) }.expect("moved");
        println!("moved in {:?}", began.elapsed());
        let left_behind = Moved { sites: Sites::Searched(0), fields: &[], subtracting: &[], ..QUEUE };
        assert!(unsafe { coroq_loader::move_data(base, &[left_behind]) }.is_ok());
        let shift = homes[0] as i64 - (base + FIRST) as i64;
        for &(rva, value) in QUEUE.fields.iter().chain(QUEUE.subtracting) {
            let sign = if value < 0 { -1 } else { 1 };
            assert_eq!(field(rva), i64::from(value) + sign * shift, "title+{rva:#x}");
        }
        let loads_the_first_entry = 0xE4_9D18u32;
        assert_eq!((base + loads_the_first_entry as usize + 7) as i64 + field(loads_the_first_entry + 3), homes[0] as i64);
        assert!(unsafe { coroq_loader::move_data(base, &[QUEUE]) }.is_err());
    }
}
