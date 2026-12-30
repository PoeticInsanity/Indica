// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use super::*;
use crate::memory::alias_pool::tiles::tests::Card as Bare;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
use crate::submission::list::compute_tests::{compute_list, host_that_says_what_is_wrong, landed, sent};
use crate::submission::list::host_list;
use crate::submission::queue::host_queues::COMPUTE;

const AT: u64 = 0x7b_0000_0000;
const LEN: usize = 0x1_0000;
const TABLE: u64 = AT;
const OWN: u64 = AT + 0x800;
const MEMORY: u64 = AT + 0x1000;
const MEMORY_LEN: u64 = 0x3000;
const AIR_AT: u64 = MEMORY + 0x280;
const BLOCK: u64 = MEMORY + 0x1000;
const SUN_AT: u64 = MEMORY + 0x1A00;
const SCENE_AT: u64 = MEMORY + 0x2080;
const AIR_WRITTEN: u64 = AT + 0x8000;
const SCENE_WRITTEN: u64 = AT + 0x9000;
const TAG: u32 = 0x4549_5676;
const PLACES_OF: [u64; KINDS] = [AIR_AT, BLOCK + LIGHTS_FROM, SCENE_AT + EYE_FROM, SUN_AT];

const ALL: [Of; KINDS] = [Of::Air, Of::Lights, Of::Eye, Of::Sun];
const GOES_ON: u64 = 0xD0;
const SUN_BOUND: u64 = 768;

type Values = [Vec<u8>; KINDS];

fn bytes<const N: usize>(values: [f32; N]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn noon(image: u32) -> Values {
    let (sun, step) = (99_352.0 + image as f32, 0.001 * image as f32);
    [
        bytes::<AIR_WORDS>(from_fn(|n| 3.0 + n as f32 + step)),
        bytes([sun, sun, sun, 1.0, 0.0, 0.0, 0.2, 0.2, 0.2]),
        bytes([765.0 + step, 810.0, -17.0, 0.0]),
        bytes::<SUN_WORDS>(from_fn(|n| 0.65 - 0.01 * n as f32 + step)),
    ]
}

fn red() -> Values {
    [
        bytes::<AIR_WORDS>(from_fn(|n| 1.5 * (3.0 + n as f32))),
        bytes([99_352.0, 27_000.0, 27_000.0, 1.0, 0.0, 0.0, 0.2, 0.2, 0.2]),
        bytes([5_000_000.0, 810.0, -17.0, 0.0]),
        bytes::<SUN_WORDS>(from_fn(|n| 0.03 + 0.01 * n as f32)),
    ]
}

fn put<T: Copy>(at: u64, values: &[T]) {
    unsafe { std::ptr::copy_nonoverlapping(values.as_ptr(), at as *mut T, values.len()) };
}

struct Stand {
    host: &'static crate::host::Host,
    copy: std::sync::Arc<shadow::Shadow>,
    given: Option<ID3D12Resource>,
    sun: ID3D12Resource,
    image: u32,
}

impl Stand {
    fn new() -> Self {
        let host = host_that_says_what_is_wrong(&["COROQ_D3D12_DEBUG"]);
        let made = unsafe { VirtualAlloc(AT as *const _, LEN, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) };
        assert_eq!(made as u64, AT);
        for (entry, at, bytes) in [(AIR_ENTRY, AIR_AT, AIR_BYTES), (SCENE_ENTRY, SCENE_AT, SCENE_BYTES)] {
            put(TABLE + entry * ENTRY, &[TAG, at as u32, 1 << 30 | (bytes as u32) << 15 | (at >> 32) as u32]);
        }
        put(OWN + SUN_ENTRY * ENTRY, &[TAG, SUN_AT as u32, 1 << 30 | SUN_BYTES << 15 | (SUN_AT >> 32) as u32]);
        put(TABLE + LIGHTS_ENTRY * ENTRY, &[TAG, BLOCK as u32, 2 << 30 | (BLOCK >> 32) as u32]);
        shadow::register(1, MEMORY, MEMORY_LEN);
        let copy = shadow::find(MEMORY, MEMORY_LEN).expect("the card's copy");
        assert!(copy.stands_apart() && takes_copies(&copy.buffer));
        let sun = host.uav_buffer(Pool::Bind, 4096).expect("the constants of a list");
        Stand { host, copy, given: None, sun, image: 0 }
    }

    fn puts(&self, buffer: &ID3D12Resource, offset: u64, bytes: &[u8]) {
        let (from, data) = self.host.upload_buffer(Pool::Upload, bytes.len() as u64).expect("an upload buffer");
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len()) };
        Bare::new(self.host).run(self.host, |list| unsafe { list.CopyBufferRegion(buffer, offset, &from, 0, bytes.len() as u64) });
    }

    fn reads(&self, buffer: &ID3D12Resource, offset: u64, len: usize) -> Vec<u8> {
        let there = self.host.read_back_buffer(Pool::ReadBack, len as u64).expect("a buffer to read in");
        Bare::new(self.host).run(self.host, |list| unsafe { list.CopyBufferRegion(&there, 0, buffer, offset, len as u64) });
        let mut seen = std::ptr::null_mut();
        unsafe { there.Map(0, None, Some(&mut seen)) }.expect("mapped");
        unsafe { std::slice::from_raw_parts(seen.cast::<u8>(), len) }.to_vec()
    }

    fn place(&self, at: u64) -> u64 {
        self.copy.offset_in(at).expect("inside")
    }

    fn gives(&self, values: &Values) {
        for (at, bytes) in PLACES_OF.into_iter().zip(&values[..3]) {
            self.puts(&self.copy.buffer, self.place(at), bytes);
        }
        self.puts(&self.sun, SUN_BOUND, &values[3]);
        self.puts(&self.sun, SUN_BOUND + GOES_ON, &bytes([-2_192.7, -5_273.4]));
    }

    fn image(&mut self) -> Vec<String> {
        self.image_and(0)
    }

    fn image_and(&mut self, more: u32) -> Vec<String> {
        self.image += 1;
        for (at, bytes) in [AIR_WRITTEN, BLOCK + LIGHTS_FROM, SCENE_WRITTEN + EYE_FROM, SUN_AT].into_iter().zip(noon(self.image)) {
            put(at, &bytes);
        }
        copied(AIR_AT, AIR_WRITTEN, AIR_BYTES);
        copied(SCENE_AT, SCENE_WRITTEN, SCENE_BYTES);
        let list = compute_list();
        let recorded = host_list(list).expect("a host list");
        given(recorded, (SUN_AT, SUN_BYTES), &self.sun, SUN_BOUND);
        if let Some(buffer) = &self.given {
            given(recorded, (AIR_AT, AIR_BYTES as u32), buffer, 256);
            given(recorded, (SCENE_AT, SCENE_BYTES as u32), buffer, 512);
        }
        for hash in [FIRST, SEEN_FROM_THE_EYE, LAST] {
            dispatched(recorded, hash, TABLE, OWN);
        }
        (0..more).for_each(|_| dispatched(recorded, LAST, TABLE, OWN));
        landed(sent(list, COMPUTE, "the sky"), "the sky");
        SAID.take().into_iter().filter(|line| line.contains("the card's copy differs")).collect()
    }

    fn holds_the_titles(&self) -> [bool; KINDS] {
        let title = noon(self.image);
        from_fn(|n| {
            let (buffer, offset) = if n == 3 { (&self.sun, SUN_BOUND) } else { (&self.copy.buffer, self.place(PLACES_OF[n])) };
            let held = self.reads(buffer, offset, title[n].len());
            ALL[n].compared(held) == ALL[n].compared(title[n].clone())
        })
    }

    fn goes_well(&mut self) {
        for _ in 0..40 {
            self.gives(&noon(self.image + 1));
            self.image();
        }
        line(MOST_SAID);
    }
}

#[test]
fn what_the_card_holds_otherwise_than_the_title_is_said_and_copied_again() {
    const NAME: &str = "what_the_card_holds_otherwise_than_the_title_is_said_and_copied_again";
    if !is_the_child() {
        for switch in ["1", "look"] {
            in_a_process_with(module_path!(), NAME, true, &[(super::super::SWITCH, "1"), (super::SWITCH, switch)]);
        }
        return;
    }
    let mends = asked().expect("on");
    let mut stand = Stand::new();
    for _ in 0..40 {
        stand.gives(&noon(stand.image + 1));
        assert!(stand.image().is_empty(), "the same on both sides");
    }
    assert!(line(MOST_SAID).contains(" 0 others than the title's, 0 not landed, "), "{}", line(MOST_SAID));

    let mut said = Vec::new();
    let mut kept = [0; KINDS];
    for _ in 0..40 {
        stand.gives(&red());
        said.extend(stand.image());
        let held = stand.holds_the_titles();
        (0..KINDS).for_each(|n| kept[n] += u32::from(held[n]));
        line(MOST_SAID);
    }
    for (of, told) in [
        (Of::Air, " in the card's copy of its memory (the title's in none of the last "),
        (Of::Lights, "99352 27000 27000 0.2 0.2 0.2 in the card's copy"),
        (Of::Eye, ": 5000000 810 -17 in the card's copy"),
        (Of::Sun, ": 0.03 0.04 "),
    ] {
        let named = format!("the card's copy differs, {}, image ", of.name());
        let line = said.iter().find(|line| line.contains(&named)).unwrap_or_else(|| panic!("{named} is not said: {said:?}"));
        assert!(line.contains(told), "{told} is not in {line}");
        assert_eq!(line.ends_with("copied again until it is the title's"), mends && of != Of::Sun, "{line}");
    }
    println!("copied again {mends}: right on the card in {kept:?} of 40 images");
    let (mended, [left]) = (&kept[..3], &kept[3..]) else { unreachable!() };
    assert!(if mends { mended.iter().all(|&right| right >= 10) } else { mended == [0; 3] }, "{kept:?}");
    assert_eq!(*left, 0, "only said: a copy would undo what the extra image changes in it");

    stand.goes_well();
    let was = noon(stand.image);
    let mut said = Vec::new();
    for _ in 0..30 {
        if !mends {
            stand.gives(&was);
        }
        said.extend(stand.image());
    }
    assert!(said.iter().all(|line| line.contains("(the title's ") && line.contains(" images before)")), "{said:?}");
    println!("{}", said.first().expect("a copy left behind is told, with its age"));
    assert_eq!(stand.holds_the_titles(), [mends, mends, mends, false]);

    stand.goes_well();
    let bound = stand.host.uav_buffer(Pool::Bind, 8192).expect("the constants of a list");
    stand.given = Some(bound.clone());
    let mut said = Vec::new();
    for _ in 0..30 {
        stand.gives(&noon(stand.image + 1));
        let [air, _, eye, _] = red();
        stand.puts(&bound, 256, &air);
        stand.puts(&bound, 512 + EYE_FROM, &eye);
        said.extend(stand.image());
    }
    assert!(!said.is_empty() && said.iter().all(|line| line.contains(" where the sky's program reads it (")), "{said:?}");
    assert!(!said.iter().any(|line| [Of::Lights, Of::Sun].iter().any(|of| line.contains(of.name()))), "{said:?}");
    let [air, _, eye, _] = noon(stand.image);
    let held = [stand.reads(&bound, 256, air.len()) == air, stand.reads(&bound, 512 + EYE_FROM, eye.len()) == eye];
    assert_eq!(held, [mends; 2]);
    println!("{}", line(MOST_SAID));
}

#[test]
fn without_any_switch_few_images_are_read_and_a_card_that_holds_another_sky_is_said_and_mended() {
    const NAME: &str = "without_any_switch_few_images_are_read_and_a_card_that_holds_another_sky_is_said_and_mended";
    if !is_the_child() {
        in_a_process_with(module_path!(), NAME, true, &[]);
        return;
    }
    let time = [15i32, 6, 27];
    title_hour_is_at(time.as_ptr() as usize);
    let mut stand = Stand::new();
    let goes_well = |stand: &mut Stand| {
        for _ in 0..160 {
            stand.gives(&noon(stand.image + 1));
            assert_eq!(stand.image(), [""; 0], "the same on both sides");
        }
        let (read, line) = once::line();
        println!("{line}");
        assert!((12..=20).contains(&read), "the title's numbers are read in {read} images of 160");
        assert!(line.contains("160 images of the sky since the last line, at 15:06:27 in the title now, "), "{line}");
        assert!(!line.contains("not read yet"), "each of the four has its turn: {line}");
        line
    };
    assert!(goes_well(&mut stand).contains(" 0 others than the title's, 0 not landed, "));

    stand.gives(&noon(stand.image + 1));
    assert_eq!(stand.image_and(500), [""; 0]);
    println!("most of them not looked at: {}", once::line().1);

    for _ in 0..120 {
        stand.gives(&noon(stand.image));
        assert_eq!(stand.image(), [""; 0], "the card is an image late, which is no fault");
    }
    let (_, line) = once::line();
    assert!(line.contains(" 0 others than the title's, ") && !line.contains(" 0 looked at again from nearer"), "{line}");

    let mut said = Vec::new();
    for _ in 0..120 {
        stand.gives(&red());
        said.extend(stand.image());
        once::line();
    }
    println!("{said:#?}");
    for (of, told) in [
        (Of::Air, " in the card's copy of its memory (the title's in none of the last "),
        (Of::Lights, "99352 27000 27000 0.2 0.2 0.2 in the card's copy"),
        (Of::Eye, ": 5000000 810 -17 in the card's copy"),
        (Of::Sun, ": 0.03 0.04 "),
    ] {
        let named = format!("the card's copy differs, {}, image ", of.name());
        let line = said.iter().find(|line| line.contains(&named)).unwrap_or_else(|| panic!("{named} is not said: {said:?}"));
        assert!(line.contains(" at 15:06:27 in the title: ") && line.contains(told), "{told} is not in {line}");
        assert_eq!(line.ends_with("copied again until it is the title's"), of != Of::Sun, "{line}");
    }
    assert_eq!(stand.holds_the_titles(), [true, true, true, false]);

    for tag in [0, TAG, TAG] {
        put(TABLE + AIR_ENTRY * ENTRY, &[tag]);
        stand.gives(&red());
        stand.image();
        assert_eq!(stand.holds_the_titles()[0], tag == TAG, "an image where the air is not found does not end its repair");
    }

    for _ in 0..60 {
        stand.gives(&noon(stand.image + 1));
        stand.image();
    }
    once::line();
    goes_well(&mut stand);
}

#[test]
fn its_switch_looks_or_copies_again() {
    assert_eq!([None, Some("1"), Some(" on ")].map(asked_by), [Some(true); 3]);
    assert_eq!(asked_by(Some("look")), Some(false));
    assert_eq!(["0", " off", "false "].map(|value| asked_by(Some(value))), [None; 3]);
}
