// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::title_has;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SHADOW_PROGRAMS";

const GROUP: usize = 0x84D_CA20;
const IN_THE_VIEW: [u8; 4] = 0x49E0u32.to_le_bytes();
const COPIED: usize = 0x7B_50D3;
const COPIED_BYTES: [u8; 14] = [0x48, 0x8B, 0x05, 0x46, 0x79, 0xD2, 0x07, 0x48, 0x89, 0x86, 0xE0, 0x49, 0x00, 0x00];
const TAKEN: usize = 0x53_748C;
const TAKEN_BYTES: [u8; 7] = [0x48, 0x8B, 0x8E, 0xE0, 0x49, 0x00, 0x00];
const THEN: usize = TAKEN + TAKEN_BYTES.len();
const THEN_BYTES: [u8; 11] = [0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xE9, 0x42, 0x11, 0x92, 0x04];

static OF_BEFORE: AtomicU32 = AtomicU32::new(0);
static SAID: AtomicU32 = AtomicU32::new(0);

fn those_of_now(group: usize, of_before: usize) -> Vec<u8> {
    const MOV_RCX: [u8; 2] = [0x48, 0xB9];
    const MOV_RCX_AT_RCX: [u8; 3] = [0x48, 0x8B, 0x09];
    const CMP_RCX_AT_RSI: [u8; 3] = [0x48, 0x3B, 0x8E];
    const JE_RET: [u8; 2] = [0x74, 0x0F];
    const PUSH_RAX_MOV_RAX: [u8; 3] = [0x50, 0x48, 0xB8];
    const LOCK_INC_AT_RAX: [u8; 3] = [0xF0, 0xFF, 0x00];
    const POP_RAX: u8 = 0x58;
    const RET: u8 = 0xC3;
    let mut code = Vec::from(MOV_RCX);
    code.extend(group.to_le_bytes());
    code.extend(MOV_RCX_AT_RCX);
    code.extend(CMP_RCX_AT_RSI);
    code.extend(IN_THE_VIEW);
    code.extend(JE_RET);
    code.extend(PUSH_RAX_MOV_RAX);
    code.extend(of_before.to_le_bytes());
    code.extend(LOCK_INC_AT_RAX);
    code.extend([POP_RAX, RET]);
    code
}

unsafe fn take_those_of_now(base: usize) -> Result<(), String> {
    unsafe { title_has(base, &[(COPIED, &COPIED_BYTES), (TAKEN, &TAKEN_BYTES), (THEN, &THEN_BYTES)]) }?;
    let stub = those_of_now(base + GROUP, OF_BEFORE.as_ptr() as usize);
    unsafe { coroq_loader::call_stub(base + TAKEN, &TAKEN_BYTES, &stub) }.map_err(|e| e.to_string())
}

pub(super) fn render_frame_begins() {
    let all = OF_BEFORE.load(Relaxed);
    let lists = all.wrapping_sub(SAID.swap(all, Relaxed));
    if lists != 0 {
        tracing::info!(
            lists,
            "sun shadows: an image prepared before a renderer reset was drawn with the programs the reset made, \
             not with those it gave back ({SWITCH})"
        );
    }
}

fn on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "an image prepared before a renderer reset draws with the programs the reset gave back";
    if !on(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("sun shadows: {WITHOUT}, as the title does ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("sun shadows: the title's code is not known for this build: {WITHOUT}");
        return;
    }
    match unsafe { take_those_of_now(base) } {
        Ok(()) => tracing::debug!("hook: the programs of the sun's shadows are read as they are drawn, at title+{TAKEN:#x}"),
        Err(why) => tracing::warn!("sun shadows: {why}: {WITHOUT} ({SWITCH})"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    const USED: usize = 0x4E5_85E0;
    const LET_GO: usize = 0x328_F995;
    const GIVEN_BACK: usize = 0xD_3385_7400;
    const MADE_ANEW: usize = 0xD_3411_2240;

    struct Title {
        base: usize,
        view: Vec<usize>,
        draw: extern "system" fn(usize) -> usize,
    }

    impl Title {
        fn new() -> Self {
            let page = |rva: usize| rva & !0xFFF..(rva & !0xFFF) + 0x1000;
            let base = title_image::with_pages(page(GROUP).end, &[TAKEN, COPIED, USED, GROUP].map(page));
            for (rva, bytes) in [(COPIED, &COPIED_BYTES[..]), (TAKEN, &TAKEN_BYTES), (THEN, &THEN_BYTES)] {
                title_image::write(base + rva, bytes);
            }
            title_image::write(base + USED, &[0x48, 0x89, 0xC8, 0xC3]);
            let mut draw = vec![0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x48, 0xB8];
            draw.extend((base + TAKEN).to_le_bytes());
            draw.extend([0xFF, 0xE0]);
            let draw = unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(title_image::runnable(&draw)) };
            Self { base, view: vec![0; 0x49E0 / 8 + 1], draw }
        }

        fn make(&self, group: usize) {
            title_image::write(self.base + GROUP, &group.to_le_bytes());
        }

        fn prepare(&mut self) {
            self.view[0x49E0 / 8] = unsafe { ((self.base + GROUP) as *const usize).read_volatile() };
        }

        fn drawn_with(&self) -> usize {
            (self.draw)(self.view.as_ptr() as usize)
        }
    }

    #[test]
    fn an_image_prepared_before_a_reset_is_drawn_with_the_programs_the_reset_made() {
        let mut title = Title::new();
        title.make(GIVEN_BACK);
        title.prepare();
        title.make(MADE_ANEW);
        assert_eq!(title.drawn_with(), GIVEN_BACK, "the title's own code no longer shows the defect");

        assert_eq!(unsafe { take_those_of_now(title.base) }, Ok(()));
        let before = OF_BEFORE.load(Relaxed);
        assert_eq!(title.drawn_with(), MADE_ANEW);
        assert_eq!(OF_BEFORE.load(Relaxed), before + 1);

        title.prepare();
        assert_eq!(title.drawn_with(), MADE_ANEW);
        assert_eq!(OF_BEFORE.load(Relaxed), before + 1, "an image prepared after the reset is counted too");
    }

    #[test]
    fn other_code_is_left_alone() {
        for rva in [COPIED + 3, COPIED + 13, TAKEN + 3, THEN + 7] {
            let title = Title::new();
            let byte = unsafe { ((title.base + rva) as *const u8).read_volatile() };
            title_image::write(title.base + rva, &[byte ^ 1]);
            assert!(unsafe { take_those_of_now(title.base) }.is_err(), "title+{rva:#x}");
            assert_eq!(unsafe { ((title.base + TAKEN) as *const [u8; 3]).read_volatile() }, TAKEN_BYTES[..3]);
        }
    }

    #[test]
    fn the_title_gives_back_at_a_reset_what_the_view_keeps() {
        assert_eq!(title_image::BUILD, IMAGE);
        title_image::assert_holds(COPIED, &COPIED_BYTES);
        title_image::assert_holds(TAKEN, &TAKEN_BYTES);
        title_image::assert_holds(THEN, &THEN_BYTES);
        title_image::assert_holds(LET_GO - 5, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0x35]);
        title_image::assert_aims(&[(GROUP, COPIED + 3, 0), (GROUP, LET_GO + 3, 0), (USED, THEN + 7, 0)]);
        title_image::assert_holds(LET_GO + 0x14, &[0xBA, 0x40, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn it_is_on_unless_told_otherwise() {
        assert!(on(None) && on(Some("1")) && !on(Some(" 0 ")));
    }
}
