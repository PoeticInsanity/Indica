// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};

use super::*;
use crate::host::Host;
use crate::host::middle::{BEHIND_FOR_TEST, MEANWHILE_FOR_TEST, MOVES_FOR_TEST};

const BY_THE_TITLE: &str = "draw each image in three parts, then the one in the middle, as the title does";
const AFTER: &str = "draw an image in the middle after each one in three parts, once that is over";
const BEHIND: &str = "draw an image in the middle after each one in three parts, part by part behind it";
const TIMED: &str = "draw an image in the middle after each one in three parts, part by part, each pass of both timed";
const QUEUED: &str = "COROQ_MIDDLE_IMAGE_QUEUED";
const NEVER_SENT: &str = "layer: a list written and never sent";
const MOVES: &str = "layer: what moves, half a step on, for the image in the middle";
const PARTS: u64 = 3;
const LISTS: u64 = PARTS + 1;
const APART: u64 = 0x110;
const TABLES: u64 = 2 * PLACES * PARTS;
const STANDS_AT_MOST: Duration = Duration::from_millis(500);

static PART: AtomicU64 = AtomicU64::new(0);
static STANDS: std::sync::OnceLock<ID3D12Fence> = std::sync::OnceLock::new();

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    if [AFTER, BEHIND, TIMED].contains(&role) {
        child.env(SWITCH, "1").env(QUEUED, if role == AFTER { "0" } else { "1" });
    }
    if role == TIMED {
        child.env("COROQ_GPU_PROFILE", "pass");
    }
}

fn step(image: u64, part: u64) -> u64 {
    PARTS * image + part
}

fn constants_of(image: u64, part: u64) -> u64 {
    place_of(image) + part * APART
}

fn all_parts_half_a_step(image: &Image<'_>, ahead: f32) -> Vec<Patch> {
    let number = RECORDED.load(Ordering::Relaxed);
    if number == 0 {
        return Vec::new();
    }
    let bytes = |of: [f32; 4]| of.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
    let moved = |part: u64| {
        let (at, step) = (constants_of(number, part), step(number, part));
        let (was, now) = match ahead < 0.0 {
            true => (as_the_title_gives(step), as_told(step)),
            false => (as_told(step), in_the_middle(step)),
        };
        let mut read = [0u8; 16];
        assert!((image.read_all)(&[(at, read.len())], &mut read));
        assert_eq!(read[..], bytes(was)[..], "part {part} of image {number}");
        Patch { at, was: bytes(was).into(), now: bytes(now).into() }
    };
    if ahead < 0.0 { vec![moved(PART.load(Ordering::Relaxed))] } else { (0..PARTS).map(moved).collect() }
}

fn stands_until_two_parts_are_behind() {
    let image = RECORDED.load(Ordering::Relaxed);
    if image == 0 {
        return;
    }
    std::thread::spawn(move || {
        let since = Instant::now();
        while BEHIND_FOR_TEST.load(Ordering::Relaxed) < image * (PARTS - 1) && since.elapsed() < STANDS_AT_MOST {
            std::thread::sleep(Duration::from_millis(1));
        }
        goes_on(image);
    });
}

fn goes_on(image: u64) {
    unsafe { STANDS.get().expect("a fence").Signal(image) }.expect("the card goes on");
}

struct InParts {
    scene: Moving,
    views: This,
    sums: [This; PARTS as usize],
    lists: Vec<[This; 2]>,
    host: &'static Host,
    drawn: ID3D12Fence,
}

impl InParts {
    fn new() -> InParts {
        let scene = Moving::new();
        let host = crate::host::host().expect("a card");
        let fence = || unsafe { host.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        assert!(STANDS.set(fence()).is_ok(), "one scene a process");
        let lists = (0..PLACES * LISTS).map(|_| allocator(DRAWS)).map(|from| [from, list(DRAWS, from)]).collect();
        let sums = std::array::from_fn(|_| committed(&bytes(SUMS_BYTES).with(STORES)));
        let parts = InParts { views: descriptor_heap(0, 2 * TABLES as u32, true), scene, sums, lists, host, drawn: fence() };
        for step in 0..TABLES {
            let [shown, stored] = parts.scene.turned(step);
            shown_view(shown, parts.table(step));
            stored_view(stored, parts.table(step) + VIEW);
        }
        parts
    }

    fn table(&self, step: u64) -> u64 {
        slots(self.views) + step % TABLES * 2 * VIEW
    }

    fn recorded(&self, list: This, (image, part): (u64, u64), constants: u64) {
        let step = step(image, part);
        let [shown, stored] = self.scene.turned(step);
        turned(list, shown, STORED, READ);
        turned(list, stored, READ, STORED);
        self.scene.averaged_into(list, (self.views, self.table(step)), constants, self.sums[part as usize]);
    }

    fn summed(&self) -> u64 {
        let card = Card::new(self.host);
        let words = self.sums.iter().flat_map(|sums| {
            let copy = crate::memory::shadow::find(address(*sums), SUMS_BYTES).expect("the sums on the card");
            read_back(self.host, &card, &copy.buffer, copy.offset(address(*sums)), SUMS_BYTES as usize / 4)
        });
        summed(words.flat_map(u32::to_le_bytes))
    }

    fn opened(&self, image: u64, part: u64) -> This {
        let [from, list] = self.lists[(image % PLACES * LISTS + part) as usize];
        call(list, 10, [from as u64, 0]);
        list
    }

    fn sent(&self, list: This) {
        call(list, CLOSE, []);
        call(self.scene.images.queue, 10, [1, at(&[list])]);
    }

    fn drawn_by_the_title(&self, image: u64, both: bool) {
        RECORDED.store(image, Ordering::Relaxed);
        for part in 0..PARTS {
            if part == PARTS - 1 && !both {
                self.the_card_stands(image);
            }
            PART.store(part, Ordering::Relaxed);
            let (list, at, step) = (self.opened(image, part), constants_of(image, part), step(image, part));
            self.scene.given(at, if both { as_told(step) } else { as_the_title_gives(step) });
            self.recorded(list, (image, part), at);
            self.sent(list);
        }
        if both {
            let list = self.opened(image, PARTS);
            self.recorded_in_the_middle(list, image);
            self.sent(list);
        }
        queued(self.scene.images.queue, 14, [self.scene.images.fence as u64, image]);
    }

    fn the_card_stands(&self, image: u64) {
        self.host.signal_graphics(&self.drawn, image).expect("a signal");
        let mut patience = Patience::begins();
        while unsafe { self.drawn.GetCompletedValue() } < image {
            assert!(!patience.is_lost(), "the parts before the last are not drawn");
            std::thread::sleep(Duration::from_millis(1));
        }
        unsafe { self.host.graphics().0.Wait(STANDS.get().expect("a fence"), image) }.expect("the card stands");
    }

    fn recorded_in_the_middle(&self, list: This, image: u64) {
        let [shown, stored] = self.scene.turned(step(image, PARTS - 1));
        turned(list, stored, STORED, READ);
        turned(list, shown, READ, STORED);
        for part in 0..PARTS {
            let constants = constants_of(image, PARTS + part);
            self.scene.given(constants, in_the_middle(step(image, part)));
            self.recorded(list, (image, part), constants);
        }
    }
}

fn in_parts(role: &str) {
    let parts = InParts::new();
    crate::pipeline::wait_until_all_made();
    let both = role == BY_THE_TITLE;
    if !both {
        crate::host::PresentQueue::for_test(parts.host);
        MOVES_FOR_TEST.set(all_parts_half_a_step).expect("set once");
        MEANWHILE_FOR_TEST.set(stands_until_two_parts_are_behind).expect("set once");
    }
    let scene = &parts.scene;
    scene.begun();
    for image in 1..=IMAGES {
        waited(scene.images.fence, image.saturating_sub(PLACES));
        parts.drawn_by_the_title(image, both);
        scene.images.shown();
        goes_on(image);
        waited(scene.images.fence, image);
        if role == TIMED {
            parts.host.recorded_and_never_sent(NEVER_SENT);
        }
        let [_, stored] = scene.turned(step(image, PARTS - 1));
        let (sums, picture) = (parts.summed(), summed(texels(stored).into_iter()));
        println!("image {image} ends with sums {sums:016x} and texels {picture:016x}");
    }
    crate::host::settle_for_sync();
    crate::tape::passes_told();
    parts.host.log_messages();
}

#[test]
fn an_image_in_the_middle_goes_part_by_part_while_the_card_draws_the_one_before() {
    if let Some((role, _)) = role() {
        in_parts(&role);
        return;
    }
    let test = "queued::an_image_in_the_middle_goes_part_by_part_while_the_card_draws_the_one_before";
    let told = told_by(test, [BY_THE_TITLE, AFTER, BEHIND]);
    let [by_the_title, after, behind] = told.each_ref().map(|told| ends(told));
    assert_eq!(by_the_title.len(), IMAGES as usize);
    assert!(by_the_title.windows(2).all(|two| two[0] != two[1]), "nothing moves: {by_the_title:?}");
    assert_eq!(after, by_the_title);
    assert_eq!(behind, by_the_title);
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES + 1, IMAGES + 1]);
    let ahead = "1 sent part by part, 2.0 of 3.0 parts while the card still drew the title's image";
    assert_eq!(told.each_ref().map(|told| told.matches(ahead).count() as u64), [0, 0, IMAGES]);
    told.iter().for_each(|told| without_a_fault(told));
}

type Passes<'a> = BTreeMap<&'a str, &'a str>;

fn passes<'a>(told: &'a str, whose: &str) -> BTreeMap<&'a str, Passes<'a>> {
    let pass = |text: &'a str| {
        let (counts, name) = text.split_once(" ms (")?.1.split_once(") ")?;
        Some((name.split_once(" < ").map_or(name, |(name, _)| name), counts))
    };
    let line = |line: &'a str| {
        let (over, each) = line.split_once(whose)?.1.rsplit_once(" => ")?;
        Some((over.split_once(" to qpc ")?.1.split_once(':')?.0, each.split(" | ").filter_map(pass).collect()))
    };
    told.lines().filter_map(line).collect()
}

#[test]
fn the_card_tells_the_time_of_both_images_pass_by_pass() {
    if let Some((role, _)) = role() {
        in_parts(&role);
        return;
    }
    let [told] = told_by("queued::the_card_tells_the_time_of_both_images_pass_by_pass", [TIMED]);
    assert_eq!(images_drawn_again(&told), IMAGES + 1);
    assert!(!told.contains(NEVER_SENT), "a list the card never had is told with the times of another");
    let whose = ["the card's time by pass (", "the image in the middle, the card's time for each pass ("];
    let [first, again] = whose.map(|whose| passes(&told, whose));
    assert!(!again.is_empty(), "nothing told of the image in the middle");
    for (at, passes) in &again {
        assert!(passes.keys().any(|pass| pass.ends_with("dispatches")), "{passes:?}");
        let (its_own, both): (Vec<_>, Vec<_>) = passes.iter().partition(|(pass, _)| pass.contains(" / layer: "));
        both.iter().for_each(|(pass, counts)| assert_eq!(first[at].get(*pass), Some(*counts), "{pass}"));
        assert!(its_own.iter().any(|(pass, _)| pass.ends_with(MOVES)), "{passes:?}");
        its_own.iter().for_each(|(pass, _)| assert!(!first[at].contains_key(*pass), "{pass} told of the title's image"));
    }
    without_a_fault(&told);
}
