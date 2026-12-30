// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering::Relaxed};

use coroq_hle::settings::levels::{FULL_WATER_REFLECTIONS, SWITCH};

use super::{instead_of, title_has};

type Fill = extern "system" fn();
type Announces = extern "system" fn(usize, u32, usize, *const Whole, u16);
type Copies = extern "system" fn(usize, *const [u64; 8], *const [u64; 4]);

const HALVINGS: [usize; 3] = [0x6B4_D788, 0x6B4_D888, 0x6B4_D988];
const UPSCALED: usize = 0x6B4_DF58;
const RESOLVE: (usize, [u8; 7]) = (0x4D_75D3, [0x80, 0x3D, 0x7E, 0x69, 0x67, 0x06, 0x00]);
const IS_ZERO_FROM_RAX: [u8; 6] = [0x48, 0x8B, 0x00, 0x80, 0x38, 0x00];
const FILL_CALL: (usize, [u8; 5]) = (0x262_3223, [0xE8, 0x38, 0xDE, 0xF6, 0x00]);
const FILL: usize = 0x359_1060;
const FILL_RUNS: [usize; 2] = [0x876_E10C, 0x876_E1C0];

const CONSTANTS: usize = 0x876_E9E8;
const UPSCALED_IN_CONSTANTS: u64 = 0xB8;
const NUMBER: usize = 0x12;
const NUMBERS: usize = 0xA94_3AB8;
const ANNOUNCE: usize = 0x4DB_CE00;
const COPY: usize = 0x52D_D400;
const CONTEXT: usize = 0x12A8;
const COMMAND_FOLLOWS: usize = 0x1_21A4;
const WRITTEN: u16 = 0x119;
const READ: u16 = 0x107;

const NOT_MADE: u32 = u32::MAX;

#[repr(C)]
struct Whole(u32, u16);

static BASE: AtomicUsize = AtomicUsize::new(0);
static WANTED: AtomicBool = AtomicBool::new(false);
static MADE_FOR: AtomicU32 = AtomicU32::new(NOT_MADE);
static FULL: AtomicBool = AtomicBool::new(false);
static RESOLVE_READS: AtomicUsize = AtomicUsize::new(0);
static NOT_UPSCALED: AtomicU8 = AtomicU8::new(0);

unsafe fn title<T: Copy>(rva: usize) -> T {
    unsafe { ((BASE.load(Relaxed) + rva) as *const T).read_volatile() }
}

unsafe fn tell_the_card(context: usize, upscaled: u32) {
    let base = BASE.load(Relaxed);
    let constants = base + CONSTANTS;
    unsafe {
        let announce: Announces = std::mem::transmute(base + ANNOUNCE);
        let copy: Copies = std::mem::transmute(base + COPY);
        let numbered = title::<u16>(CONSTANTS + NUMBER).wrapping_sub(1) < title::<u16>(NUMBERS);
        let command = || ((context + COMMAND_FOLLOWS) as *mut u8).write(1);
        let becomes = |state| {
            if numbered {
                command();
                announce(context, 0, constants, &Whole(u32::MAX, u16::MAX), state);
            }
        };
        becomes(WRITTEN);
        command();
        let to = [0, constants as u64, UPSCALED_IN_CONSTANTS, u64::MAX, 0, 0, 0, 0];
        copy(context, &to, &[1, &raw const upscaled as u64, size_of_val(&upscaled) as u64, 0]);
        becomes(READ);
    }
}

fn filled(context: impl FnOnce() -> usize) {
    let fill: Fill = unsafe { std::mem::transmute(BASE.load(Relaxed) + FILL) };
    let upscaled: u8 = unsafe { title(UPSCALED) };
    let otherwise = FULL.load(Relaxed) && upscaled != 0 && FILL_RUNS.iter().all(|&at| unsafe { title::<u8>(at) } == 1);
    if !otherwise {
        return fill();
    }
    let context = context();
    unsafe { tell_the_card(context, 0) };
    fill();
    unsafe { tell_the_card(context, upscaled.into()) };
}

extern "system" fn fill() {
    filled(|| unsafe { ((crate::hooks::title_tls_block() + CONTEXT) as *const usize).read() });
}

pub(super) unsafe fn place(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &[(RESOLVE.0, &RESOLVE.1), (FILL_CALL.0, &FILL_CALL.1)])?;
        RESOLVE_READS.store(base + UPSCALED, Relaxed);
        instead_of(base + RESOLVE.0, &RESOLVE.1, &[(&IS_ZERO_FROM_RAX, RESOLVE_READS.as_ptr() as usize)])?;
        BASE.store(base, Relaxed);
        coroq_loader::call_site(base + FILL_CALL.0, &FILL_CALL.1, fill as *const () as usize).map_err(|e| e.to_string())
    }
}

pub(super) fn at_reset(lists_apart: bool) {
    let base = BASE.load(Relaxed);
    if base == 0 {
        return;
    }
    let wanted = WANTED.load(Relaxed);
    MADE_FOR.store(wanted.into(), Relaxed);
    if wanted == FULL.load(Relaxed) {
        return;
    }
    let rows = HALVINGS.map(|at| (base + at) as *mut u32);
    if !lists_apart || rows.iter().any(|row| unsafe { row.read_volatile() } != u32::from(wanted)) {
        tracing::info!(lists_apart, "reflections: the size of the water's is left as it is ({SWITCH})");
        return;
    }
    rows.iter().for_each(|row| unsafe { row.write_volatile((!wanted).into()) });
    RESOLVE_READS.store(if wanted { NOT_UPSCALED.as_ptr() as usize } else { base + UPSCALED }, Relaxed);
    coroq_hle::reflections::water_in_full(wanted);
    FULL.store(wanted, Relaxed);
    let size = if wanted { "the picture's size" } else { "the title's own size" };
    tracing::info!("reflections: those of the water are made at {size} ({SWITCH})");
}

fn made_otherwise() -> bool {
    ![NOT_MADE, WANTED.load(Relaxed).into()].contains(&MADE_FOR.load(Relaxed))
}

pub(super) fn applied(_: usize) {
    WANTED.store(FULL_WATER_REFLECTIONS.level() == Some(1), Relaxed);
    if made_otherwise() {
        coroq_hle::dlss::ask_reset();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::super::super::title_image;
    use super::*;

    const RESOLVE_KINDS: usize = 0x4D_7752;
    const RESOLVE_UPSCALED: usize = 0x4D_75F7;
    const FULL_SIZE_RESOLVE: u32 = 0x16;
    const UPSCALING_RESOLVE: u32 = 0x55;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Did {
        Announced(u16),
        Wrote(u32),
        Filled,
    }

    static DID: Mutex<Vec<Did>> = Mutex::new(Vec::new());

    fn did() -> Vec<Did> {
        std::mem::take(&mut DID.lock().unwrap())
    }

    fn commanded(context: usize) {
        let follows = (context + COMMAND_FOLLOWS) as *mut u8;
        assert_eq!(unsafe { follows.replace(0) }, 1, "the title says a command follows");
    }

    extern "system" fn announced(context: usize, forced: u32, buffer: usize, part: *const Whole, state: u16) {
        commanded(context);
        let Whole(all, mips) = unsafe { part.read() };
        assert_eq!((forced, buffer, all, mips), (0, BASE.load(Relaxed) + CONSTANTS, u32::MAX, u16::MAX));
        DID.lock().unwrap().push(Did::Announced(state));
    }

    extern "system" fn copied(context: usize, to: *const [u64; 8], from: *const [u64; 4]) {
        commanded(context);
        let ([one, bytes, len, rest], constants) = (unsafe { from.read() }, BASE.load(Relaxed) + CONSTANTS);
        assert_eq!(unsafe { to.read() }, [0, constants as u64, 0xB8, u64::MAX, 0, 0, 0, 0]);
        assert_eq!((one, len, rest), (1, 4, 0));
        DID.lock().unwrap().push(Did::Wrote(unsafe { (bytes as *const u32).read() }));
    }

    extern "system" fn title_fills() {
        DID.lock().unwrap().push(Did::Filled);
    }

    fn mapped() -> Option<usize> {
        let code = [(RESOLVE.0, RESOLVE_KINDS + 8 - RESOLVE.0), (FILL_CALL.0, 5)];
        let data = [HALVINGS[0], FILL_RUNS[0], CONSTANTS, NUMBERS, FILL, ANNOUNCE, COPY];
        let base = title_image::with_code(&code, &data)?;
        let ours = [title_fills as *const (), announced as *const (), copied as *const ()];
        for (at, ours) in [FILL, ANNOUNCE, COPY].into_iter().zip(ours) {
            title_image::jump(base + at, ours as usize);
        }
        let ends = |pass: u32| [&[0xB8][..], &pass.to_le_bytes(), &[0xC3]].concat();
        title_image::write(base + RESOLVE_KINDS, &[0xC3]);
        title_image::write(base + RESOLVE_UPSCALED, &ends(UPSCALING_RESOLVE));
        title_image::write(base + FILL_CALL.0 - 4, &[0x48, 0x83, 0xEC, 0x28]);
        title_image::write(base + FILL_CALL.0 + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
        for (at, bytes) in [(CONSTANTS + NUMBER, 7u16), (NUMBERS, 9)] {
            title_image::write(base + at, &bytes.to_le_bytes());
        }
        for at in FILL_RUNS.into_iter().chain([UPSCALED, UPSCALED + 1]) {
            title_image::write(base + at, &[1]);
        }
        HALVINGS.iter().for_each(|at| title_image::write(base + at, &1u32.to_le_bytes()));
        Some(base)
    }

    #[test]
    fn the_water_alone_is_reflected_at_the_size_of_the_picture() {
        let Some(base) = mapped() else { return };
        let run = |at: usize| -> extern "system" fn() -> u32 { unsafe { std::mem::transmute(base + at) } };
        let (resolve, through_the_call) = (run(RESOLVE.0), run(FILL_CALL.0 - 4));
        let put = |at: usize, byte: u8| title_image::write(base + at, &[byte]);
        let halvings = || HALVINGS.map(|at| unsafe { ((base + at) as *const u32).read() });
        let mut context = vec![0u8; COMMAND_FOLLOWS + 1];
        let context = context.as_mut_ptr() as usize;
        let fills = || filled(|| context);
        let chosen = |level: Option<f64>| {
            FULL_WATER_REFLECTIONS.take(level);
            applied(base);
        };
        let as_the_title_does = |why: &str| {
            assert_eq!((halvings(), resolve()), ([1; 3], UPSCALING_RESOLVE), "{why}");
            fills();
            assert_eq!(did(), [Did::Filled], "{why}");
        };
        assert_eq!(resolve(), UPSCALING_RESOLVE, "the title's own code");
        put(UPSCALED, 0);
        assert_eq!(resolve(), FULL_SIZE_RESOLVE, "the title's own code");
        put(UPSCALED, 1);
        at_reset(true);
        assert_eq!(MADE_FOR.load(Relaxed), NOT_MADE, "nothing is placed yet");

        unsafe { place(base) }.expect("the title's own code");
        as_the_title_does("placed, nothing chosen");
        through_the_call();
        assert_eq!(did(), [Did::Filled], "the title's own call goes through ours");
        put(UPSCALED, 0);
        assert_eq!(resolve(), FULL_SIZE_RESOLVE, "all of them are at full size already");
        put(UPSCALED, 1);
        at_reset(true);
        as_the_title_does("made again, nothing chosen");

        chosen(Some(1.0));
        assert!(made_otherwise());
        as_the_title_does("chosen, not made yet");
        at_reset(false);
        assert!(!made_otherwise(), "asked for once");
        as_the_title_does("the lists of tiles would be freed twice");
        at_reset(true);
        assert_eq!((halvings(), resolve()), ([0; 3], FULL_SIZE_RESOLVE));
        fills();
        let around = |upscaled| [Did::Announced(0x119), Did::Wrote(upscaled), Did::Announced(0x107)];
        assert_eq!(did(), [&around(0)[..], &[Did::Filled], &around(1)].concat(), "the others keep theirs");
        for at in FILL_RUNS {
            put(at, 0);
            fills();
            assert_eq!(did(), [Did::Filled], "nothing is traced");
            put(at, 1);
        }
        put(UPSCALED, 0);
        fills();
        assert_eq!(did(), [Did::Filled], "the card knows it for all of them");
        put(UPSCALED, 1);
        title_image::write(base + CONSTANTS + NUMBER, &[0, 0]);
        fills();
        assert_eq!(did(), [Did::Wrote(0), Did::Filled, Did::Wrote(1)], "constants the title does not follow");

        for taken_back in [None, Some(0.0)] {
            chosen(Some(1.0));
            at_reset(true);
            assert_eq!(halvings(), [0; 3]);
            assert!(!made_otherwise());
            chosen(taken_back);
            assert!(made_otherwise() && halvings() == [0; 3], "until the title makes them again");
            at_reset(true);
            as_the_title_does("taken back");
        }

        HALVINGS.iter().for_each(|at| put(*at, 0));
        chosen(Some(1.0));
        at_reset(true);
        assert!(!FULL.load(Relaxed) && halvings() == [0; 3], "at full size without us");
        chosen(None);
        at_reset(true);
        assert_eq!(halvings(), [0; 3], "what is not ours stays");
        assert!(unsafe { place(base) }.is_err(), "placed once");
    }

    #[test]
    fn the_code_replaced_reads_and_calls_what_ours_does() {
        title_image::assert_aims(&[(UPSCALED, RESOLVE.0 + 2, 1), (FILL, FILL_CALL.0 + 1, 0)]);
    }
}
