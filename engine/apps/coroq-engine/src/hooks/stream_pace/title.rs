// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(super) const STAGE: usize = 0xCA_3370;
pub(super) const STAGE_ENTRY: [u8; 5] = [0x56, 0x48, 0x83, 0xEC, 0x20];
const FOCUS: usize = 0x4F8_C5C0;
const FOCUS_ENTRY: [u8; 13] = [0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE, 0xE8, 0x53, 0x00, 0x00, 0x00];
const HURRIED: usize = 0x1F6_9500;
const HURRIED_ENTRY: [u8; 11] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x35, 0x25, 0xC6, 0x4E, 0x05];
const CUT: usize = 0x202_E660;
const CUT_ENTRY: [u8; 16] =
    [0x80, 0x3D, 0x61, 0xBA, 0x73, 0x06, 0x00, 0x0F, 0x84, 0x03, 0xE7, 0xD7, 0x02, 0xB0, 0x01, 0xC3];
const SAY_DONE: usize = 0x22A_1B50;
const SAY_DONE_ENTRY: [u8; 7] = [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x0D];
const TELL_NEXT: usize = 0x3E8_1640;
const TELL_NEXT_ENTRY: [u8; 13] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x80, 0xB9, 0xCC, 0x07, 0x00, 0x00, 0x01];

pub(super) const KNOWN: [(usize, &[u8]); 6] = [
    (STAGE, &STAGE_ENTRY),
    (FOCUS, &FOCUS_ENTRY),
    (HURRIED, &HURRIED_ENTRY),
    (CUT, &CUT_ENTRY),
    (SAY_DONE, &SAY_DONE_ENTRY),
    (TELL_NEXT, &TELL_NEXT_ENTRY),
];

const STREAMER: usize = 0x764_B240;
const ALL_AT_ONCE: usize = 0;
const ASKED: usize = 0x1_6914;
const GRAPH: usize = 0x745_5E68;
const WAS_STARVED: usize = 0x4A4;
const STARVED: usize = 0x98D_26D0;
const LOADER: usize = 0x7BC_5D90;
const DONE: [usize; 2] = [0xA8, 0x140];
const JUMP_M: f32 = 20.0;
#[cfg(test)]
const NEXT: usize = 0xA02_DFB8;

#[repr(C, align(16))]
struct Place([f32; 4]);

#[derive(Clone, Copy)]
pub(super) struct Title {
    pub(super) base: usize,
}

pub(super) fn jumped(before: [f32; 3], now: [f32; 3]) -> bool {
    let apart = (0..3).map(|k| (now[k] - before[k]).powi(2)).sum::<f32>();
    !matches!(apart.partial_cmp(&(JUMP_M * JUMP_M)), Some(std::cmp::Ordering::Less))
}

impl Title {
    unsafe fn read<T: Copy>(self, rva: usize) -> T {
        unsafe { ((self.base + rva) as *const T).read_volatile() }
    }

    unsafe fn field<T: Copy + Default>(self, object: usize, field: usize) -> T {
        match unsafe { self.read::<usize>(object) } {
            0 => T::default(),
            made => unsafe { ((made + field) as *const T).read_volatile() },
        }
    }

    unsafe fn says(self, rva: usize) -> bool {
        let question: extern "system" fn() -> u8 = unsafe { std::mem::transmute(self.base + rva) };
        question() != 0
    }

    pub(super) unsafe fn focus(self) -> [f32; 3] {
        let place: extern "system" fn(*mut Place) = unsafe { std::mem::transmute(self.base + FOCUS) };
        let mut at = Place([0.0; 4]);
        place(&mut at);
        [at.0[0], at.0[1], at.0[2]]
    }

    pub(super) unsafe fn cut(self) -> bool {
        unsafe { self.says(CUT) }
    }

    pub(super) unsafe fn in_a_hurry(self) -> bool {
        unsafe {
            self.field::<u32>(STREAMER, ALL_AT_ONCE) != 0
                || self.field::<u8>(STREAMER, ASKED) != 0
                || self.field::<u8>(GRAPH, WAS_STARVED) != 0
                || self.read::<u8>(STARVED) != 0
                || self.says(HURRIED)
        }
    }

    pub(super) unsafe fn say_done(self) {
        let say: extern "system" fn(usize, usize) -> u8 = unsafe { std::mem::transmute(self.base + SAY_DONE) };
        say(0, 0);
    }

    pub(super) unsafe fn done(self) -> u64 {
        DONE.map(|kind| unsafe { self.field::<u64>(LOADER, kind) }).into_iter().fold(0, u64::wrapping_add)
    }
}

#[cfg(test)]
pub(super) mod fake {
    use super::super::super::title_image::{with_pages, write};
    use super::*;

    const HURRY_MARK: usize = 0x745_5B30;
    const AT: usize = 0x876_A200;
    const BEGUN: usize = 0x876_A300;
    const CUT_MARK: usize = 0x876_A0C8;
    const FOCUS_OF: usize = 0x4F8_C620;
    const CUT_ELSE: usize = 0x4DA_CD70;
    const ARMED: usize = 0x7CC;
    const AWAITED: usize = 0x7C8;

    #[derive(Clone, Copy, Debug)]
    pub(in super::super) enum Hurry {
        AllAtOnce,
        Asked,
        WasStarved,
        Starved,
        Hurried,
    }

    pub(in super::super) const HURRIES: [Hurry; 5] =
        [Hurry::AllAtOnce, Hurry::Asked, Hurry::WasStarved, Hurry::Starved, Hurry::Hurried];

    fn at(code: usize, target: usize) -> [u8; 4] {
        (target as i32 - code as i32 - 4).to_le_bytes()
    }

    pub(in super::super) fn a_title() -> usize {
        let code = [STAGE, FOCUS, HURRIED, CUT, CUT_ELSE, SAY_DONE, TELL_NEXT].map(|rva| rva & !0xFFF);
        let data = [STREAMER, GRAPH, STARVED, LOADER, AT, NEXT].map(|rva| rva & !0xFFF);
        let pages: Vec<_> = code.into_iter().chain(data).map(|page| page..page + 0x1000).collect();
        let base = with_pages(NEXT + 0x1000, &pages);
        let put = |rva: usize, bytes: &[u8]| write(base + rva, bytes);
        KNOWN.into_iter().for_each(|(rva, bytes)| put(rva, bytes));
        let its_graph = [
            &[0xFF, 0x05][..],
            &at(STAGE + 7, BEGUN),
            &[0xE8],
            &at(STAGE + 12, SAY_DONE),
            &[0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3],
        ];
        put(STAGE + 5, &its_graph.concat());
        let tell = [&at(SAY_DONE + 7, NEXT)[..], &[0xE8], &at(SAY_DONE + 12, TELL_NEXT), &[0xB0, 0x01]].concat();
        put(SAY_DONE + 7, &[&tell[..], &[0x48, 0x83, 0xC4, 0x28, 0xC3]].concat());
        let one_less = [0x75, 0x07, 0xF0, 0xFF, 0x89, 0xC8, 0x07, 0x00, 0x00, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xC3];
        put(TELL_NEXT + 13, &one_less);
        let moved =
            [&[0x0F, 0x28, 0x05][..], &at(FOCUS + 16, AT), &[0x0F, 0x29, 0x06, 0x48, 0x83, 0xC4, 0x30, 0x5E, 0xC3]]
                .concat();
        put(FOCUS + 13, &moved);
        put(FOCUS_OF, &[0xC3]);
        put(HURRIED + 11, &[0x89, 0xF0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]);
        put(CUT_ELSE, &[0x31, 0xC0, 0xC3]);
        for object in [STREAMER, GRAPH, LOADER, NEXT] {
            let made: &'static mut [u64] = Box::leak(vec![0u64; 0x3000].into_boxed_slice());
            put(object, &(made.as_ptr() as usize).to_le_bytes());
        }
        base
    }

    pub(in super::super) fn begun(base: usize) -> u32 {
        unsafe { ((base + BEGUN) as *const u32).read_volatile() }
    }

    fn next(base: usize) -> usize {
        unsafe { ((base + NEXT) as *const usize).read_volatile() }
    }

    pub(in super::super) fn the_next_awaits_two(base: usize) {
        write(next(base) + ARMED, &[1]);
        write(next(base) + AWAITED, &2u32.to_le_bytes());
    }

    pub(in super::super) fn still_awaited(base: usize) -> u32 {
        unsafe { ((next(base) + AWAITED) as *const u32).read_volatile() }
    }

    pub(in super::super) fn walk(base: usize, metres: f32) {
        let x = unsafe { ((base + AT) as *const f32).read_volatile() };
        write(base + AT, &(x + metres).to_le_bytes());
    }

    pub(in super::super) fn hurry(base: usize, hurry: Hurry, on: bool) {
        let object = |rva: usize| unsafe { ((base + rva) as *const usize).read_volatile() };
        let mark = match hurry {
            Hurry::AllAtOnce => object(STREAMER) + ALL_AT_ONCE,
            Hurry::Asked => object(STREAMER) + ASKED,
            Hurry::WasStarved => object(GRAPH) + WAS_STARVED,
            Hurry::Starved => base + STARVED,
            Hurry::Hurried => base + HURRY_MARK,
        };
        write(mark, &[u8::from(on)]);
    }

    #[test]
    fn a_cut_is_what_the_title_says_and_what_is_done_is_the_sum_of_two_counts() {
        let title = Title { base: a_title() };
        assert!(!unsafe { title.cut() });
        write(title.base + CUT_MARK, &[1]);
        assert!(unsafe { title.cut() });
        let loader = unsafe { title.read::<usize>(LOADER) };
        DONE.into_iter().zip([7u64, 30]).for_each(|(kind, count)| write(loader + kind, &count.to_le_bytes()));
        assert_eq!(unsafe { title.done() }, 37);
        write(title.base + LOADER, &0u64.to_le_bytes());
        assert_eq!(unsafe { title.done() }, 0, "a title that has not made it yet");
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::title_image::{assert_aims, assert_holds};
    use super::*;

    const BEGIN: usize = 0xCA_33E0;
    const END: usize = 0x47_0A10;
    const PART_ENDS: usize = 0x5D_F580;
    const PART_MAY_GO: usize = 0x69_5E30;
    const PRESSURE: usize = 0x227_9A30;
    const ALL_AT_ONCE_IS_SET: usize = 0x6E_D1E9;
    const STEPS: usize = 0x589_F200;
    const ARM_NEXT: usize = 0x4A_B570;
    const LAST_TASK: usize = 0x1DD_E183;
    const SCRIPTS_END: usize = 0x69_5E60;
    const GIVE: usize = 0x518_0CD0;
    const GIVE_LAST: usize = 0x20A_02A0;

    #[test]
    fn the_title_is_as_it_was_read() {
        KNOWN.into_iter().for_each(|(rva, bytes)| assert_holds(rva, bytes));
        assert_aims(&[
            (0x4D9_EDA0, STAGE + 6, 0),
            (GRAPH, STAGE + 0x17, 0),
            (BEGIN, STAGE + 0x21, 0),
            (PRESSURE, BEGIN + 0x10, 0),
            (FOCUS, BEGIN + 0x2A, 0),
            (0x764_B240, 0x4D9_EDA3, 0),
            (STARVED, 0x1F8_B54B, 0),
            (0x745_5B30, HURRIED + 7, 0),
            (LOADER, 0x9D_A6E1, 0),
        ]);
        assert_holds(STAGE + 0xA, &[0x8A, 0x80, 0x14, 0x69, 0x01, 0x00]);
        assert_holds(ALL_AT_ONCE_IS_SET, &[0x89, 0x37]);
        assert_holds(PRESSURE + 0x93, &[0x88, 0x86, 0xA4, 0x04, 0x00, 0x00]);
    }

    #[test]
    fn a_stage_that_did_not_begin_is_neither_waited_for_nor_ended() {
        for (rva, graph) in [(END, END + 8), (PART_ENDS, PART_ENDS + 7), (PART_MAY_GO, PART_MAY_GO + 3)] {
            assert_aims(&[(GRAPH, graph, 0)]);
            let compared = if rva == END { [0x80, 0xBE] } else { [0x80, 0xB8] };
            assert_holds(graph + 4, &[&compared[..], &[0x80, 0x04, 0x00, 0x00, 0x01, 0x75]].concat());
        }
        assert_holds(BEGIN + 0x140, &[0xC6, 0x86, 0x80, 0x04, 0x00, 0x00, 0x01]);
    }

    #[test]
    fn the_graph_after_it_waits_for_two_ends_and_its_last_task_gives_one() {
        assert_aims(&[
            (ARM_NEXT, STEPS + 0xB2, 0),
            (STAGE, STEPS + 0xC3, 0),
            (NEXT, ARM_NEXT + 3, 0),
            (SAY_DONE, LAST_TASK + 3, 0),
            (NEXT, SAY_DONE + 7, 0),
            (TELL_NEXT, SAY_DONE + 12, 0),
            (GIVE, TELL_NEXT + 0x25, 0),
            (GIVE_LAST, TELL_NEXT + 0x43, 0),
            (GIVE, SCRIPTS_END + 0x21, 0),
            (GIVE_LAST, SCRIPTS_END + 0x3D, 0),
        ]);
        let two_awaited = [[0xC6, 0x81, 0xCC, 0x07, 0, 0, 1].as_slice(), &[0xC7, 0x81, 0xC8, 0x07, 0, 0, 2, 0, 0, 0]];
        assert_holds(ARM_NEXT + 0x10, &two_awaited.concat());
        assert_holds(TELL_NEXT + 0x29, &[0xF0, 0xFF, 0x8F, 0xC8, 0x07, 0, 0, 0x75]);
        assert_holds(SCRIPTS_END + 0x25, &[0xF0, 0xFF, 0x8E, 0xC8, 0x07, 0, 0, 0x75]);
    }

    #[test]
    fn a_jump_is_more_than_twenty_metres_in_a_picture() {
        let from = [1000.0, -500.0, 30.0];
        assert!(!jumped(from, [1003.0, -497.0, 31.0]));
        assert!(jumped(from, [1000.0, -521.0, 30.0]));
        assert!(jumped(from, [f32::NAN, 0.0, 0.0]));
    }
}
