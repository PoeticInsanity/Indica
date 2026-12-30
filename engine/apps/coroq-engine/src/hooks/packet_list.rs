// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_PACKET_LIST_SKIP";

const ROOM: usize = 5_500;
const COPIED: usize = 0x4F2_AB0C;
const LISTS: [u8; 3] = [0x8B, 0x4F, 0x04];
const RETURNS: usize = 0x4F2_AB4C;
const RETURNS_NOW: [u8; 3] = [0xEB, (RETURNS - COPIED - 2) as u8, 0x90];
const AROUND: [(usize, &[u8]); 3] = [
    (COPIED + 3, &[0x48, 0x8B, 0x03]),
    (0x4F2_AB32, &[0xF0, 0x48, 0x0F, 0xC7, 0x0F]),
    (RETURNS - 3, &[0xF0, 0xFF, 0x00, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3]),
];

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

unsafe fn skip(base: usize) -> Result<(), String> {
    let holds = |rva: usize, code: &[u8]| unsafe { std::slice::from_raw_parts((base + rva) as *const u8, code.len()) } == code;
    if let Some((rva, _)) = AROUND.iter().find(|(rva, code)| !holds(*rva, code)) {
        return Err(format!("title+{rva:#x} is not the code read for this fix"));
    }
    unsafe { coroq_loader::patch(base + COPIED, &LISTS, &RETURNS_NOW) }.map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let without = format!("the title notes each packet of drawn objects in a list, and waits for ever once a frame holds {ROOM}");
    if !wanted(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("object packets: {without} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("object packets: no site for this build: {without}");
        return;
    }
    match unsafe { skip(base) } {
        Ok(()) => tracing::info!("object packets: no longer noted in a list of {ROOM} that nothing reads ({SWITCH}=0: as before)"),
        Err(why) => tracing::warn!("object packets: {why}: {without}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
    use std::time::{Duration, Instant};

    use super::super::title_image;
    use super::*;

    const ADDS: usize = 0x4F2_AAD0;
    const COPIES: usize = 0x5F4_0560;
    const SETTINGS: usize = 0x2_8598;
    const CURSOR_AT: usize = 0x2_8578;
    const PACKETS_AT: usize = 0x2_8588;
    const COUNT_AT: usize = 0x2_8590;
    const OBJECT: usize = 4;

    #[test]
    fn the_list_is_skipped_unless_told() {
        for on in [None, Some(""), Some("1"), Some("on")] {
            assert!(wanted(on), "{on:?}");
        }
        for off in ["0", " Off ", "false", "no"] {
            assert!(!wanted(Some(off)), "{off}");
        }
    }

    fn window() -> Vec<u8> {
        let mut window = vec![0xCC; RETURNS + 8 - COPIED];
        for (rva, code) in AROUND.into_iter().chain([(COPIED, &LISTS[..])]) {
            window[rva - COPIED..rva - COPIED + code.len()].copy_from_slice(code);
        }
        window
    }

    fn base(window: &mut [u8]) -> usize {
        (window.as_mut_ptr() as usize).wrapping_sub(COPIED)
    }

    #[test]
    fn only_the_first_step_towards_the_list_changes() {
        assert_eq!(RETURNS_NOW, [0xEB, 0x3E, 0x90]);
        let mut code = window();
        assert_eq!(unsafe { skip(base(&mut code)) }, Ok(()));
        let mut expected = window();
        expected[..3].copy_from_slice(&RETURNS_NOW);
        assert!(code == expected);
        assert!(unsafe { skip(base(&mut code)) }.is_err());
        for at in [0, 4, 0x4F2_AB34 - COPIED, RETURNS - COPIED, RETURNS + 7 - COPIED] {
            let mut other = window();
            other[at] ^= 1;
            let before = other.clone();
            assert!(unsafe { skip(base(&mut other)) }.is_err(), "{at:#x}");
            assert!(other == before, "{at:#x}");
        }
    }

    #[repr(C, align(16))]
    #[derive(Default)]
    struct Place([AtomicU64; 2]);

    struct Frame {
        settings: Vec<AtomicUsize>,
        cursor: AtomicUsize,
        objects: Vec<AtomicU64>,
        places: Vec<Place>,
    }

    impl Frame {
        fn holding(packets: usize) -> &'static Self {
            let frame: &'static Self = Box::leak(Box::new(Self {
                settings: (0..SETTINGS / 8).map(|_| AtomicUsize::new(0)).collect(),
                cursor: AtomicUsize::new(0),
                objects: (0..16 * OBJECT).map(|_| AtomicU64::new(0)).collect(),
                places: (0..=ROOM).map(|_| Place::default()).collect(),
            }));
            frame.cursor.store(frame.objects.as_ptr() as usize, SeqCst);
            frame.settings[CURSOR_AT / 8].store(&raw const frame.cursor as usize, SeqCst);
            frame.settings[PACKETS_AT / 8].store(frame.places.as_ptr() as usize, SeqCst);
            frame.settings[COUNT_AT / 8].store(&raw const frame.places[ROOM] as usize, SeqCst);
            for place in &frame.places[..packets] {
                place.0.iter().for_each(|half| half.store(1, SeqCst));
            }
            frame.places[ROOM].0[0].store(packets as u64, SeqCst);
            frame
        }

        fn add(&self, base: usize, objects: &[u64]) {
            let mut packet = vec![(objects.len() as u64) << 32 | 0x140, 0];
            objects.iter().for_each(|&object| packet.extend([object; OBJECT]));
            let adds: extern "system" fn(&usize, *const u64) = unsafe { std::mem::transmute(base + ADDS) };
            adds(&(self.settings.as_ptr() as usize), packet.as_ptr());
        }

        fn packets(&self) -> usize {
            self.places[ROOM].0[0].load(SeqCst) as usize
        }

        fn objects(&self) -> Vec<u64> {
            let end = (self.cursor.load(SeqCst) - self.objects.as_ptr() as usize) / 8;
            let whole = |object: &[AtomicU64]| {
                let first = object[0].load(SeqCst);
                if object.iter().all(|part| part.load(SeqCst) == first) { first } else { 0 }
            };
            self.objects[..end].chunks_exact(OBJECT).map(whole).collect()
        }

        fn give_the_last_place_back(&self) {
            self.places[ROOM - 1].0.iter().for_each(|half| half.store(0, SeqCst));
            self.places[ROOM].0[0].store(ROOM as u64 - 1, SeqCst);
        }
    }

    extern "system" fn copies(to: *mut u8, from: *const u8, len: usize) -> *mut u8 {
        unsafe { std::ptr::copy_nonoverlapping(from, to, len) };
        to
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let began = Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_full_list_holds_the_title_for_ever_unless_it_is_skipped() {
        let Some(base) = title_image::with_code(&[(ADDS, RETURNS + 8 - ADDS), (COPIES, 6)], &[]) else { return };
        title_image::jump(base + COPIES, copies as *const () as usize);
        let frame = Frame::holding(ROOM - 1);
        frame.add(base, &[1, 2]);
        assert_eq!((frame.packets(), frame.objects()), (ROOM, vec![1, 2]));
        assert_eq!(frame.places[ROOM - 1].0.each_ref().map(|half| half.load(SeqCst)), [frame.objects.as_ptr() as u64, 2]);

        let held = std::thread::spawn(move || frame.add(base, &[3]));
        until("the objects are copied before the list is looked at", || frame.objects() == [1, 2, 3]);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!held.is_finished(), "the title found a place in a full list");
        frame.give_the_last_place_back();
        until("a place given back lets the title go on", || held.is_finished());
        assert_eq!(frame.packets(), ROOM);

        assert_eq!(unsafe { skip(base) }, Ok(()));
        let skips = std::thread::spawn(move || frame.add(base, &[4, 5]));
        until("a full list holds the title no more", || skips.is_finished());
        assert_eq!((frame.packets(), frame.objects()), (ROOM, vec![1, 2, 3, 4, 5]));
    }
}
