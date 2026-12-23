// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_game::subrender::{PatchedInstruction, RecordingThreadPatch};

pub(super) const IN_A_BYTE: usize = 8;

const TAKE_EXCHANGE: usize = 25;
const TAKE_STORE: usize = 49;
const RETURN_OR: usize = 15;

pub(super) struct WideMask {
    pub(super) take: Vec<u8>,
    pub(super) give_back: Vec<u8>,
    pub(super) start: Vec<u8>,
}

fn aim(code: &mut Vec<u8>, rva: usize, mask: usize) -> Option<()> {
    let next = (rva + code.len() + 4) as i64;
    code.extend(i32::try_from(mask as i64 - next).ok()?.to_le_bytes());
    Some(())
}

fn aimed_at(site: &PatchedInstruction, field: usize, after: usize) -> Option<usize> {
    let distance = i32::from_le_bytes(site.old.get(field..field + 4)?.try_into().ok()?);
    Some((site.rva + field + 4 + after).wrapping_add_signed(distance as isize))
}

fn mask_of(s: &RecordingThreadPatch) -> Option<usize> {
    let mask = aimed_at(&s.context_slots, 2, 1)?;
    let others = [
        aimed_at(&s.context_slot_take, 2, 0),
        aimed_at(&s.context_slot_take, TAKE_EXCHANGE, 0),
        aimed_at(&s.context_slot_return, RETURN_OR + 3, 0),
    ];
    others.iter().all(|&at| at == Some(mask)).then_some(mask)
}

fn take(site: &PatchedInstruction, mask: usize) -> Option<Vec<u8>> {
    let mut code = vec![0x0F, 0xB7, 0x0D];
    aim(&mut code, site.rva, mask)?;
    code.extend([0x89, 0xCA, 0x41, 0x89, 0xC8, 0x89, 0xC8, 0xF7, 0xDA, 0x21, 0xCA, 0x41, 0x29, 0xD0]);
    code.extend([0x66, 0xF0, 0x44, 0x0F, 0xB1, 0x05]);
    aim(&mut code, site.rva, mask)?;
    code.extend([0x39, 0xC1, 0x89, 0xC1, 0x75, 0xE2]);
    code.extend([0xF3, 0x0F, 0xBD, 0xCA, 0xB8, 0x1F, 0, 0, 0, 0x29, 0xC8, 0x90]);
    if code.len() != TAKE_STORE {
        return None;
    }
    code.extend(site.old.get(TAKE_STORE..)?);
    (code.len() == site.old.len()).then_some(code)
}

fn give_back(site: &PatchedInstruction, mask: usize) -> Option<Vec<u8>> {
    let mut code = site.old.get(..RETURN_OR)?.to_vec();
    code[4] += 1;
    code.extend([0x66, 0xF0, 0x09, 0x05]);
    aim(&mut code, site.rva, mask)?;
    code.push(0xC3);
    (code.len() == site.old.len()).then_some(code)
}

fn start(mask: usize, threads: usize) -> Vec<u8> {
    let slots = ((1u32 << threads) - 1) as u16;
    let mut stub = vec![0x50, 0x48, 0xB8];
    stub.extend((mask as u64).to_le_bytes());
    stub.extend([0x66, 0xC7, 0x00]);
    stub.extend(slots.to_le_bytes());
    stub.extend([0x58, 0xC3]);
    stub
}

pub(super) fn in_a_word(s: &RecordingThreadPatch, base: usize, threads: usize) -> Option<WideMask> {
    let mask = mask_of(s)?;
    if threads > u16::BITS as usize {
        return None;
    }
    Some(WideMask {
        take: take(&s.context_slot_take, mask)?,
        give_back: give_back(&s.context_slot_return, mask)?,
        start: start(base + mask, threads),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::title_image;
    use std::sync::atomic::{AtomicU16, Ordering};

    const SLOT_AT: usize = 0x12300;

    fn table() -> &'static RecordingThreadPatch {
        coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.subrender).unwrap()
    }

    struct Contexts {
        base: usize,
        take: usize,
        give_back: usize,
        mask: usize,
    }

    impl Contexts {
        fn new(s: &RecordingThreadPatch) -> Contexts {
            let mask = mask_of(s).unwrap();
            let page = |at: usize| at & !0xFFF..(at & !0xFFF) + 0x2000;
            let base = title_image::with_pages(mask + 0x3000, &[page(s.context_slot_take.rva), page(s.context_slot_return.rva), page(mask)]);
            let this = Contexts { base, take: base + s.context_slot_take.rva, give_back: base + s.context_slot_return.rva, mask: base + mask };
            title_image::write(this.take - 4, &[0x56, 0x48, 0x89, 0xCE]);
            title_image::write(this.take + s.context_slot_take.old.len(), &[0x5E, 0xC3]);
            this.hold(s.context_slot_take.old, s.context_slot_return.old);
            title_image::write(this.mask + 2, &[0xA5, 0x5A]);
            this
        }

        fn hold(&self, take: &[u8], give_back: &[u8]) {
            title_image::write(self.take, take);
            title_image::write(self.give_back, give_back);
        }

        fn widen(&self, s: &RecordingThreadPatch, threads: usize) {
            let wide = in_a_word(s, self.base, threads).unwrap();
            self.hold(&wide.take, &wide.give_back);
            let start: extern "C" fn() = unsafe { std::mem::transmute(title_image::runnable(&wide.start)) };
            start();
        }

        fn take(&self) -> i32 {
            let mut slot = 77i32;
            let take: extern "C" fn(usize) = unsafe { std::mem::transmute(self.take - 4) };
            take((&raw mut slot as usize).wrapping_sub(SLOT_AT));
            slot
        }

        fn give_back(&self, slot: i32) {
            let give_back: extern "C" fn(i32) = unsafe { std::mem::transmute(self.give_back) };
            give_back(slot);
        }

        fn free(&self) -> u16 {
            unsafe { AtomicU16::from_ptr(self.mask as *mut u16) }.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn the_title_takes_and_returns_a_slot_where_the_table_says() {
        let s = table();
        for site in [&s.context_slots, &s.context_slot_take, &s.context_slot_return] {
            title_image::assert_holds(site.rva, site.old);
        }
        assert_eq!(mask_of(s), Some(0x75D_DB7C));
    }

    #[test]
    fn a_byte_has_no_slot_for_a_ninth_context() {
        let contexts = Contexts::new(table());
        title_image::write(contexts.mask, &[0xFF, 0]);
        assert_eq!((0..9).map(|_| contexts.take()).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6, 7, -1]);
        contexts.give_back(9);
        assert_eq!(contexts.free(), 0);
    }

    #[test]
    fn a_word_gives_ten_contexts_ten_slots_and_takes_them_back() {
        let s = table();
        let contexts = Contexts::new(s);
        contexts.widen(s, 10);
        assert_eq!(contexts.free(), 0x3FF);
        assert_eq!((0..11).map(|_| contexts.take()).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, -1]);
        for slot in [-1, 9, 3, 8] {
            contexts.give_back(slot);
        }
        assert_eq!(contexts.free(), 1 << 3 | 1 << 8 | 1 << 9);
        assert_eq!([contexts.take(), contexts.take(), contexts.take(), contexts.take()], [3, 8, 9, -1]);
        assert_eq!(unsafe { std::slice::from_raw_parts((contexts.mask + 2) as *const u8, 2) }, [0xA5, 0x5A]);
    }

    #[test]
    fn the_store_of_the_slot_stays_where_the_title_jumps_to_it() {
        let s = table();
        let wide = in_a_word(s, 0, 10).unwrap();
        assert_eq!(wide.take.len(), s.context_slot_take.old.len());
        assert_eq!(wide.give_back.len(), s.context_slot_return.old.len());
        assert_eq!(wide.take[TAKE_STORE..], s.context_slot_take.old[TAKE_STORE..]);
        assert_eq!(wide.take[TAKE_STORE..], [0x89, 0x86, 0, 0x23, 1, 0]);
    }

    #[test]
    fn contexts_made_at_the_same_time_never_share_a_slot() {
        let s = table();
        let contexts = Contexts::new(s);
        contexts.widen(s, 10);
        let held = AtomicU16::new(0);
        std::thread::scope(|scope| {
            for _ in 0..10 {
                scope.spawn(|| {
                    for _ in 0..2000 {
                        let slot = contexts.take();
                        assert!((0..10).contains(&slot));
                        assert_eq!(held.fetch_or(1 << slot, Ordering::SeqCst) & 1 << slot, 0);
                        held.fetch_and(!(1 << slot), Ordering::SeqCst);
                        contexts.give_back(slot);
                    }
                });
            }
        });
        assert_eq!(contexts.free(), 0x3FF);
    }

    #[test]
    fn a_table_whose_places_name_two_masks_is_refused() {
        let mut s = *table();
        assert!(in_a_word(&s, 0, 16).is_some());
        assert!(in_a_word(&s, 0, 17).is_none());
        s.context_slot_return.rva += 1;
        assert!(in_a_word(&s, 0, 10).is_none());
    }
}
