// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_BONE_NUMBERS";
const WITHOUT: &str = "what is fixed to a bone that a broken object no longer has is looked for past its bones, and the game may stop";

const ASKS: usize = 0x131_A8DD;
const ASKS_CODE: [u8; 41] = [
    0x48, 0x8B, 0x4C, 0x24, 0x78, 0x48, 0x8B, 0x01, 0xFF, 0x90, 0xA8, 0x00, 0x00, 0x00, 0x8B, 0x54, 0x24, 0x74, 0x48, 0x89,
    0xC1, 0x4C, 0x8D, 0x84, 0x24, 0xA0, 0x00, 0x00, 0x00, 0xE8, 0x91, 0x67, 0xA8, 0x03, 0x8B, 0x48, 0x1C, 0x89, 0x4C, 0x24,
    0x78,
];
const ASKS_CALL: usize = 29;
const BONE: usize = 0x4DA_1090;
const BONE_CODE: [u8; 81] = [
    0x41, 0xC7, 0x00, 0x00, 0x00, 0x00, 0x00, 0x45, 0x31, 0xC9, 0x4C, 0x8B, 0x59, 0x18, 0x41, 0x0F, 0xB7, 0x43, 0x6C, 0x39,
    0xD0, 0x7F, 0x1B, 0x41, 0xBA, 0x04, 0x00, 0x00, 0x00, 0x4E, 0x8B, 0x1C, 0xD1, 0x41, 0x01, 0xC1, 0x29, 0xC2, 0x49, 0xFF,
    0xC2, 0x41, 0x0F, 0xB7, 0x43, 0x6C, 0x39, 0xC2, 0x7D, 0xEB, 0x49, 0x8B, 0x4B, 0x28, 0x48, 0x63, 0xC2, 0x48, 0x8D, 0x14,
    0x80, 0x48, 0xC1, 0xE2, 0x04, 0x48, 0x8D, 0x04, 0x11, 0x0F, 0xB7, 0x4C, 0x11, 0x4E, 0x44, 0x01, 0xC9, 0x41, 0x89, 0x08,
    0xC3,
];
const BONES: usize = 0x1D4;
const BONE_LEN: usize = 80;

static NO_BONE: [AtomicU64; BONE_LEN / 8] = [const { AtomicU64::new(0) }; BONE_LEN / 8];
static TITLE: AtomicUsize = AtomicUsize::new(0);
static MISSING: AtomicU64 = AtomicU64::new(0);

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

type Bone = unsafe extern "system" fn(usize, u32, *mut u32) -> usize;

unsafe extern "system" fn bone_or_none(skeleton: usize, number: u32, of_all: *mut u32) -> usize {
    let bones = if skeleton == 0 { 0 } else { unsafe { ((skeleton + BONES) as *const u32).read() } };
    if number < bones {
        let title: Bone = unsafe { std::mem::transmute(TITLE.load(Ordering::Acquire)) };
        return unsafe { title(skeleton, number, of_all) };
    }
    let times = MISSING.fetch_add(1, Ordering::Relaxed) + 1;
    if times.is_power_of_two() {
        tracing::warn!(
            times,
            number,
            bones,
            "broken objects: something was fixed to a bone that what is left of the object does not have; it is fixed to \
             none, as the title does without a bone"
        );
    }
    unsafe { of_all.write(0) };
    NO_BONE.as_ptr() as usize
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(ASKS, &ASKS_CODE), (BONE, &BONE_CODE)]) }?;
    TITLE.store(base + BONE, Ordering::Release);
    let call = std::array::from_fn(|i| ASKS_CODE[ASKS_CALL + i]);
    unsafe { coroq_loader::call_site(base + ASKS + ASKS_CALL, &call, bone_or_none as *const () as usize) }.map_err(|e| e.to_string())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("broken objects: {WITHOUT} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("broken objects: not placed for this build; {WITHOUT}");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!(
            "broken objects: a bone is asked for by its number only where there is one, at title+{:#x} ({SWITCH}=0: as before)",
            ASKS + ASKS_CALL
        ),
        Err(e) => tracing::warn!("broken objects: not placed: {e}; {WITHOUT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image::{self, runnable};
    use super::*;

    const NAME: usize = 0x1C;
    const OF_ALL: usize = 0x4E;

    #[test]
    fn the_code_is_the_titles() {
        title_image::assert_holds(ASKS, &ASKS_CODE);
        title_image::assert_holds(BONE, &BONE_CODE);
        assert_eq!(title_image::aims_at(ASKS, &ASKS_CODE, ASKS_CALL + 1, 0), BONE);
        assert_eq!(ASKS_CODE[ASKS_CALL + 5..][..3], [0x8B, 0x48, NAME as u8], "the name is read from the answer, whatever it is");
    }

    struct Piece {
        bones: Vec<[u8; BONE_LEN]>,
        body: [usize; 16],
    }

    impl Piece {
        fn of(names: &[u32], first: u16) -> Box<Self> {
            let bone = |(at, name): (u16, &u32)| {
                let mut bone = [0; BONE_LEN];
                bone[NAME..NAME + 4].copy_from_slice(&name.to_le_bytes());
                bone[OF_ALL..OF_ALL + 2].copy_from_slice(&(first + at).to_le_bytes());
                bone
            };
            let bones: Vec<_> = (0u16..).zip(names).map(bone).collect();
            let mut piece = Box::new(Piece { bones, body: [0; 16] });
            piece.body[0x28 / 8] = piece.bones.as_ptr() as usize;
            unsafe { ((&raw mut piece.body).cast::<u8>().add(0x6C)).cast::<u16>().write(names.len() as u16) };
            piece
        }

        fn at(&self) -> usize {
            (&raw const self.body) as usize
        }
    }

    fn skeleton(pieces: &[&Piece], left_behind: &[&Piece]) -> Box<[usize; 64]> {
        let mut skeleton = Box::new([0usize; 64]);
        for (place, piece) in skeleton[0x18 / 8..].iter_mut().zip(pieces.iter().chain(left_behind)) {
            *place = piece.at();
        }
        let bones = pieces.iter().map(|piece| piece.bones.len()).sum::<usize>() as u32;
        unsafe { ((&raw mut *skeleton).cast::<u8>().add(BONES)).cast::<u32>().write(bones) };
        skeleton
    }

    #[test]
    fn a_number_past_the_bones_left_gives_the_name_of_none_in_the_titles_own_code() {
        let (trunk, branch) = (Piece::of(&[11, 12], 0), Piece::of(&[21, 22, 23], 0));
        let broken = skeleton(&[&trunk], &[&branch]);
        let whole = skeleton(&[&trunk, &branch], &[]);
        let title = runnable(&BONE_CODE);
        let name = |bone: usize| unsafe { ((bone + NAME) as *const u32).read() };
        let asked = |by: Bone, skeleton: &[usize; 64], number: u32| {
            let mut of_all = u32::MAX;
            let bone = unsafe { by(skeleton.as_ptr() as usize, number, &raw mut of_all) };
            (name(bone), of_all)
        };
        let titles: Bone = unsafe { std::mem::transmute(title) };
        assert_eq!(asked(titles, &whole, 3), (22, 3));
        assert_eq!(asked(titles, &broken, 3), (22, 3), "the title answers from the piece that is gone");
        TITLE.store(title, Ordering::Release);
        for number in 0..5 {
            assert_eq!(asked(bone_or_none, &whole, number), asked(titles, &whole, number), "bone {number}");
        }
        assert_eq!([0, 1].map(|number| asked(bone_or_none, &broken, number).0), [11, 12]);
        let before = MISSING.load(Ordering::Relaxed);
        assert_eq!([2, 3, 4, u32::MAX].map(|number| asked(bone_or_none, &broken, number)), [(0, 0); 4]);
        let mut of_all = u32::MAX;
        assert_eq!((name(unsafe { bone_or_none(0, 0, &raw mut of_all) }), of_all), (0, 0), "no skeleton at all");
        assert!(MISSING.load(Ordering::Relaxed) >= before + 5);
    }

    #[test]
    fn the_title_asks_through_us_and_reads_the_name_from_the_answer() {
        extern "system" fn none(_: usize) -> usize {
            0
        }
        let mut code = vec![0x53, 0x48, 0x81, 0xEC, 0xC0, 0, 0, 0, 0x48, 0x89, 0x4C, 0x24, 0x78, 0x89, 0x54, 0x24, 0x74];
        let start = code.len();
        code.extend(ASKS_CODE);
        code.extend([0x89, 0xC8, 0x48, 0x81, 0xC4, 0xC0, 0, 0, 0, 0x5B, 0xC3]);
        let at = runnable(&code);
        let call = std::array::from_fn(|i| ASKS_CODE[ASKS_CALL + i]);
        unsafe { coroq_loader::call_site(at + start + ASKS_CALL, &call, bone_or_none as *const () as usize) }.expect("placed");
        let run: unsafe extern "system" fn(*const usize, u32) -> u32 = unsafe { std::mem::transmute(at) };
        let mut methods = [0usize; 32];
        methods[0xA8 / 8] = none as *const () as usize;
        let object = methods.as_ptr() as usize;
        assert_eq!(unsafe { run(&raw const object, 7) }, 0);
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!([None, Some("1"), Some("")].into_iter().all(requested));
        assert!(!["0", "off", " OFF ", "false", "no"].into_iter().any(|off| requested(Some(off))));
    }
}
