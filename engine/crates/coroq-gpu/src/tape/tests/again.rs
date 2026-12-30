// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod alike;
mod apart;
mod beside;
mod distant;
mod foggy;
mod lamps;
mod lit;
mod paned;
mod patience;
mod queued;
mod shorter;
mod shown;
mod smeared;
mod topped;
mod upscaled;
mod whole;

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use patience::{Patience, TOO_LONG};

use super::program::code::*;
use super::program::{self, COMPUTE, DESCRIPTOR, PIXEL, POSITION_ELEMENT, Parameter, SRV, Stage, TABLE, TARGET_ELEMENT, UAV, Used};
use super::title::*;
use super::{
    CARD, EVERY_LIST, Has, LISTS_NOTED, a_card, ended_by_a_process_of_its_own, every_list_is_noted, faults_but,
    played_by_a_process_of_its_own, rays, role, texels, tries, without_a_fault,
};
use crate::device::object::This;
use crate::host::compute_queue::behind;
use crate::host::late_open;
use crate::host::middle::{BUFFERS_SHARED_FOR_TEST, SHARED_FOR_TEST};
use crate::memory::alias_pool::tiles::tests::Card;
use crate::memory::fed_heap::title_memory::tests::{heap_of, read_back, shown_to_the_layer};
use crate::memory::fed_heap::{self, Event};
use crate::presentation::between::{Image, Patch};
use crate::submission::list::notes::for_test as list_notes;

const SWITCH: &str = "COROQ_MIDDLE_IMAGE";
const WITH_RAYS: &str = "COROQ_MIDDLE_IMAGE_RAYS";
const FOR_TEST: &str = "COROQ_MIDDLE_IMAGE_FOR_TEST";
const STEPS: &str = "COROQ_MIDDLE_IMAGE_TRIAL_BATCHES";
const FETCHED: &str = "COROQ_HEAP_FETCHED";

const ONCE: &str = "draw each image once";
const LEFT: &str = "draw each image again, its counts left as they ended";
const PUT_BACK: &str = "draw each image again, its counts put back";
const SPOILT: &str = "draw each image again, its counts put back wrong";
const LATE: &str = "draw each image again, given up as the card has not finished it in time";
const WAITED_FOR: &str = "draw each image again, another thread waiting meanwhile for all that was sent";
const A_FEW_AT_A_TIME: &str = "draw images again a few at a time";
const NOT_FINISHED: &str = "draw images again a few at a time, the card not done in time";
const LANDED: &str = "draw each image again, given up as its lists have landed meanwhile";
const LOOKED_AT: &str = "draw each image again, all of the title's memory looked at";
const COUNTED_ONCE: &str = "draw each image again, what it counts anywhere counted once";
const NO_ROOM: &str = "draw each image again, one list or another of its own not opening";
const WAITED_BEFORE: &str = "draw each image again, the first ones waited for before they are shown";
const SHARED: &str = "draw each image again, what some store once sharing its memory";
const SHARED_BUFFERS: &str = "draw each image again, the buffers some store into once sharing their memory";
const MOVED_TWICE: &str = "draw each image again, what moves with time moved again";
const LAYOUTS_LEFT: &str = "draw each image again, its textures in the layouts they ended in";
const MOVED_ON: &str = "draw an image in the middle after each, what moves half a step on";
const BOTH_BY_THE_TITLE: &str = "draw each image and the one in the middle as the title does";
const RAYS_LEFT: &str = "draw an image in the middle after each, what its rays meet left where it was";
const BY_INDICES: &str = "draw each image again, its triangles by their indices";
const AS_THE_CARD_SAYS: &str = "draw each image again, its triangles as the card says";
const MESHLETS_ONCE: &str = "draw each image once, by meshlets";
const MESHLETS_AGAIN: &str = "draw each image again, by meshlets";
const MESHLETS_TWICE: &str = "draw each image again, by meshlets drawn again as well";
const STORED_ONCE: &str = "draw each image once, its pixels stored by their program";
const STORED_AGAIN: &str = "draw each image again, its pixels stored by their program";

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    for name in [SWITCH, FOR_TEST, STEPS] {
        child.env_remove(name);
    }
    child.env(WITH_RAYS, "1");
    let how = match role {
        LEFT => Some("left"),
        PUT_BACK | WAITED_FOR | LANDED | LOOKED_AT | COUNTED_ONCE | SHARED | SHARED_BUFFERS => Some(""),
        BY_INDICES | AS_THE_CARD_SAYS | MESHLETS_AGAIN | STORED_AGAIN => Some(""),
        SPOILT => Some("spoilt"),
        LATE => Some("late"),
        A_FEW_AT_A_TIME => Some("steps"),
        NOT_FINISHED => Some("steps stopped"),
        NO_ROOM => Some("room"),
        WAITED_BEFORE => Some("stands"),
        MOVED_TWICE | MESHLETS_TWICE => Some("moves"),
        LAYOUTS_LEFT => Some("layouts"),
        _ => None,
    };
    if let Some(how) = how {
        child.env(SWITCH, "price").env(FOR_TEST, how);
    }
    if [MOVED_ON, RAYS_LEFT].contains(&role) {
        child.env(SWITCH, "1");
    }
    if [A_FEW_AT_A_TIME, NOT_FINISHED].contains(&role) {
        child.env(STEPS, "1,2");
    }
    copied_by_the_processor_unless_told(child);
    alike::switched(child, role);
    apart::switched(child, role);
    beside::switched(child, role);
    queued::switched(child, role);
    shorter::switched(child, role);
    distant::switched(child, role);
    foggy::switched(child, role);
    paned::switched(child, role);
    smeared::switched(child, role);
    topped::switched(child, role);
    upscaled::switched(child, role);
    lit::switched(child, role);
    lamps::switched(child, role);
    whole::switched(child, role);
}

fn copied_by_the_processor_unless_told(child: &mut std::process::Command) {
    if std::env::var_os(FETCHED).is_none() {
        child.env(FETCHED, "0");
    }
}

const IN_CARD: [&str; 5] =
    ["COROQ_GPU_UPLOAD_HEAPS", "COROQ_FED_HEAP_DIRECT", "COROQ_SCRATCH_IN_CARD", "COROQ_TABLES_IN_CARD", "COROQ_OBJECT_DIRECT"];

#[test]
fn every_scene_goes_as_well_where_the_processor_writes_the_cards_memory() {
    const NAME: &str = "every_scene_goes_as_well_where_the_processor_writes_the_cards_memory";
    if std::env::var_os(CARD).is_some() || IN_CARD.into_iter().any(|switch| std::env::var_os(switch).is_some()) {
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().expect("test executable"));
    child.args(["tape::tests::again::", "--skip", NAME, "--nocapture", "--test-threads=4"]).envs(IN_CARD.map(|switch| (switch, "1")));
    let output = child.output().expect("the scenes, in a process of their own");
    let told = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let written = |how: &str| told.matches(&format!("the fed graphics heap written in place {how} ")).count();
    assert!(output.status.success(), "{told}");
    assert!(written("on") > 0 && written("off") == 0, "{} in place, {} not", written("on"), written("off"));
}

const BY_THE_DRIVER: [(&str, &str, &str); 2] =
    [("rtx5080", "none", "card none 0 0 ordinary"), ("rtx5080", "small", "none card 420 400 window")];

#[test]
fn every_scene_goes_as_well_where_the_driver_puts_the_heap_on_the_card() {
    if std::env::var_os(CARD).is_some() || IN_CARD.into_iter().any(|switch| std::env::var_os(switch).is_some()) {
        return;
    }
    for (card, uploads, driver) in BY_THE_DRIVER {
        let mut child = std::process::Command::new(std::env::current_exe().expect("test executable"));
        child.args(["tape::tests::again::", "--skip", "every_scene_goes_as_well_", "--nocapture", "--test-threads=4"]);
        child.envs([
            ("COROQ_CARD_AS", card),
            ("COROQ_GPU_UPLOAD_HEAPS", uploads),
            ("COROQ_TEST_HEAP_BY_DRIVER", driver),
        ]);
        let output = child.env("COROQ_HEAP_BY_DRIVER", "1").output().expect("the scenes, in a process of their own");
        let told = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        let said = |what: &str| told.matches(what).count();
        let [written, copied] =
            ["the processor writes it on the card, in a", "the copy queue sends it to the card"].map(said);
        println!("{card}, {driver}: {written} written on the card, {copied} copied");
        assert!(output.status.success(), "{told}");
        assert!(written > 0 && copied == 0, "{card}: {written} written on the card, {copied} copied");
    }
}

#[test]
fn every_scene_goes_as_well_where_the_card_fetches_the_heap() {
    if [CARD, FETCHED].into_iter().chain(IN_CARD).any(|switch| std::env::var_os(switch).is_some()) {
        return;
    }
    for (fetched, in_card) in [("1", "0"), ("all", "1")] {
        let mut child = std::process::Command::new(std::env::current_exe().expect("test executable"));
        child.args(["tape::tests::again::", "--skip", "every_scene_goes_as_well_", "--nocapture", "--test-threads=4"]);
        let output = child.envs(IN_CARD.map(|switch| (switch, in_card))).env(FETCHED, fetched).output();
        let output = output.expect("the scenes, in a process of their own");
        let told = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        let opened = told.matches("opened to the card where the title writes it").count();
        assert!(output.status.success(), "{fetched}: {told}");
        assert!(opened > 0, "{fetched}: fetched by the card in no scene");
    }
}

const TWICE: [&str; 6] = [
    "COROQ_MIDDLE_IMAGE_OWN_LISTS",
    "COROQ_MIDDLE_IMAGE_EMPTY_SHUT",
    "COROQ_DEFERRED_TWINS",
    "COROQ_BARRIERS_BEHIND",
    "COROQ_LISTS_OPENED_LATE",
    "COROQ_DEFERRED_SHOWN",
];
const TOLD_ASIDE: [&str; 2] = ["COROQ_MIDDLE_IMAGE_TOLD_ASIDE", "COROQ_MIDDLE_IMAGE_TABLES_ASIDE"];
const PLACED_SOONER: [&str; 3] = ["COROQ_MIDDLE_IMAGE_READ_ONCE", "COROQ_MIDDLE_IMAGE_READS_SPREAD", "COROQ_MIDDLE_IMAGE_WRITES_AT_ONCE"];
const NOTHING_TWICE: [&str; 2] = ["COROQ_MIDDLE_IMAGE_READ_ONCE", "COROQ_MIDDLE_IMAGE_NOTHING_TWICE"];

fn told_by_every_scene_with(asked: &[&str]) -> Option<String> {
    told_by_every_scene_but(&[], asked)
}

fn told_by_every_scene_but(left_out: &[&str], asked: &[&str]) -> Option<String> {
    let known = || IN_CARD.into_iter().chain(TWICE).chain(TOLD_ASIDE).chain(PLACED_SOONER).chain(NOTHING_TWICE).chain([LISTS_NOTED]);
    if std::env::var_os(CARD).is_some() || known().any(|switch| std::env::var_os(switch).is_some()) {
        return None;
    }
    let mut child = std::process::Command::new(std::env::current_exe().expect("test executable"));
    child.args(["tape::tests::again::", "--skip", "every_scene_goes_as_well_", "--nocapture", "--test-threads=4"]);
    child.args(left_out.iter().flat_map(|scene| ["--skip", scene]));
    let asked = asked.iter().map(|switch| switch.split_once('=').unwrap_or((switch, "1")));
    let output = child.envs(asked).output().expect("the scenes, in a process of their own");
    let told = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "{told}");
    Some(told)
}

fn most_said(told: &str, what: &str) -> f64 {
    let count = |line: &str| line.split_once(what)?.0.rsplit(' ').next()?.parse::<f64>().ok();
    told.lines().filter_map(count).fold(0.0, f64::max)
}

#[test]
fn every_scene_goes_as_well_with_its_lists_written_a_second_time() {
    let Some(told) = told_by_every_scene_with(&TWICE) else { return };
    assert!(most_said(&told, " lists written a second time") > 0.0, "none written a second time: {told}");
    assert!(most_said(&told, " lists of barriers went behind") >= IMAGES as f64 - 1.0, "each keeps a list of its own: {told}");
    assert!(most_said(&told, " empty lists never opened") >= (IMAGES - PLACES) as f64, "opened to look for them: {told}");
    let shown = |how: &str| told.matches(&format!("the lists that write the picture the title shows are {how}")).count();
    let shown = ["written to their end by the stream workers", "finished by the thread that records them"].map(shown);
    assert!(shown.into_iter().all(|scenes| scenes > 0), "{shown:?} scenes whose shown picture goes with the packets, or does not");
}

#[test]
fn every_scene_goes_as_well_with_the_next_image_told_aside() {
    let Some(told) = told_by_every_scene_with(&TOLD_ASIDE) else { return };
    assert!(most_said(&told, " times an image the next one told aside") > 0.0, "none told aside: {told}");
    assert!(most_said(&told, " lists read aside") > 0.0, "no closed list read aside: {told}");
}

#[test]
fn every_scene_goes_as_well_with_what_moves_read_once_by_all_and_written_at_once() {
    let Some(told) = told_by_every_scene_with(&PLACED_SOONER) else { return };
    assert!(most_said(&told, " places an image written by") > 0.0, "all copied place by place: {told}");
    assert!(most_said(&told, " KB the first time had read") > 0.0, "nothing read once for two places: {told}");
    assert!(most_said(&told, " pieces an image read by several threads at once") > 0.0, "all read by one thread: {told}");
}

#[test]
fn every_scene_goes_as_well_with_nothing_that_moves_read_nor_copied_twice() {
    let Some(told) = told_by_every_scene_with(&NOTHING_TWICE) else { return };
    assert!(most_said(&told, " KB an image lent where they were read") > 0.0, "all copied before they are looked at: {told}");
    assert!(most_said(&told, " KB the first time had read") > 0.0, "nothing read once for two places: {told}");
}

#[test]
fn every_scene_goes_as_well_with_every_list_noted() {
    let Some(told) = told_by_every_scene_with(&[&format!("{LISTS_NOTED}={}", EVERY_LIST.lists)]) else { return };
    assert!(most_said(&told, " lists noted so far") >= IMAGES as f64, "not each list was noted: {told}");
    assert!(images_drawn_again(&told) > 0, "no image in the middle: {told}");
}

const IN_GROUPS: [&str; 3] = ["COROQ_SEND_EARLY", "COROQ_SEND_EARLY_MAX_INFLIGHT=0", crate::host::LEAST_IN_GROUPS_FOR_TEST];

const POSED_AT_THE_CARDS_END: [&str; 4] = [
    "a_lamp_he_holds_goes_where_a_pose_told_late_puts_his_hand",
    "a_pose_told_late_is_shown_where_the_hand_turned_the_view",
    "a_pose_told_once_its_image_is_placed_is_shown_in_it",
    "cloth_goes_half_way_to_where_the_title_writes_it_for_the_next_image",
];

#[test]
fn every_scene_goes_as_well_with_its_calls_sent_in_groups_but_a_pose_told_at_the_end() {
    let Some(told) = told_by_every_scene_but(&POSED_AT_THE_CARDS_END, &IN_GROUPS) else { return };
    assert!(most_said(&told, " groups sent ahead of their call's last") > 0.0, "each call sent as one: {told}");
}

fn in_groups() -> bool {
    std::env::var_os(IN_GROUPS[0]).is_some()
}

pub(super) fn is_sent_in_groups(role: &str, told: &str) {
    let ahead = most_said(told, " groups sent ahead of their call's last");
    assert!(!in_groups() || ahead > 0.0, "{role}: each call sent as one");
}

fn told_already(ahead: f32, read: &[u8], now: &[u8]) -> bool {
    ahead < 0.0 && read == now && in_groups()
}

fn told_by<const N: usize>(test: &str, roles: [&str; N]) -> [String; N] {
    told_and_kept(test, roles, |_| ()).0
}

fn told_and_kept<const N: usize, T>(test: &str, roles: [&str; N], kept: impl FnOnce([&Path; N]) -> T) -> ([String; N], T) {
    let folder = std::env::temp_dir().join(format!("coroq-again-{}-{}", std::process::id(), test.replace("::", "-")));
    let folders: [_; N] = std::array::from_fn(|n| folder.join(n.to_string()));
    let told = std::array::from_fn(|n| {
        std::fs::create_dir_all(&folders[n]).expect("a folder");
        played_by_a_process_of_its_own(&format!("again::{test}"), roles[n], &folders[n])
    });
    let kept = kept(folders.each_ref().map(|folder| folder.as_path()));
    std::fs::remove_dir_all(&folder).expect("the folder");
    (told, kept)
}

fn images_drawn_again(told: &str) -> u64 {
    told.matches("the image in the middle: 1 drawn").count() as u64
}

const START: usize = 0x33_0000_0000;
const LEN: usize = 1 << 20;
const IMAGES: u64 = 12;
const ONE_AT_A_TIME: u64 = 6;
const PLACES: u64 = 3;

struct Images {
    queue: This,
    fence: This,
    lists: Vec<[This; 2]>,
    buffer: This,
    picture: This,
    samplers: This,
    closing: Option<Closing>,
}

struct Closing {
    lists: Vec<[This; 2]>,
    empty: Vec<[This; 2]>,
    texture: This,
    read: std::cell::Cell<bool>,
}

fn one_for_each_place() -> Vec<[This; 2]> {
    (0..PLACES).map(|_| allocator(DRAWS)).map(|from| [from, list(DRAWS, from)]).collect()
}

impl Closing {
    fn asked() -> Option<Closing> {
        let texture = || committed(&plane(SIDE, SIDE, STORES));
        (behind::asked() || in_groups()).then(|| Closing {
            lists: one_for_each_place(),
            empty: one_for_each_place(),
            texture: texture(),
            read: Default::default(),
        })
    }

    fn empty(&self, place: u64) -> This {
        let [from, list] = self.empty[place as usize];
        call(list, 10, [from as u64, 0]);
        call(list, CLOSE, []);
        println!("{} empty lists never opened", late_open::opened_for_test()[2]);
        list
    }

    fn recorded(&self, place: u64) -> This {
        let [from, list] = self.lists[place as usize];
        call(list, 10, [from as u64, 0]);
        let [before, after] = if self.read.replace(!self.read.get()) { [READ, COMMON] } else { [COMMON, READ] };
        turned(list, self.texture, before, after);
        call(list, CLOSE, []);
        println!("{} lists of barriers went behind", behind::tally::for_test()[behind::tally::WENT]);
        list
    }
}

impl Images {
    fn new() -> Images {
        a_card();
        Images::made()
    }

    fn made() -> Images {
        assert_eq!(shown_to_the_layer(START, LEN), START as u64);
        assert!(heap_of(START as u64, LEN).fed(), "not the title's graphics heap");
        fed_heap::cards_own(&[(START + OWN as usize, START + LEN)]);
        Images {
            queue: queue(DRAWS),
            fence: fence(),
            lists: one_for_each_place(),
            buffer: at_address(START as u64, &bytes(LEN as u64).with(STORES)),
            picture: committed(&plane(SIDE, SIDE, TARGET)),
            samplers: descriptor_heap(1, 8, true),
            closing: Closing::asked(),
        }
    }

    fn opened(&self, place: u64) -> This {
        let [from, list] = self.lists[place as usize];
        call(list, 10, [from as u64, 0]);
        list
    }

    fn sent(&self, list: This, value: u64) {
        call(list, CLOSE, []);
        let last = self.closing.as_ref().map(|closing| [closing.empty(value % PLACES), closing.recorded(value % PLACES)]);
        let lists: Vec<This> = std::iter::once(list).chain(last.into_iter().flatten()).collect();
        call(self.queue, 10, [lists.len() as u64, at(&lists[..])]);
        queued(self.queue, 14, [self.fence as u64, value]);
    }

    fn shown(&self) {
        self.shows(self.picture);
    }

    fn shows(&self, picture: This) {
        let shown = [picture];
        let mut plane = [0u64; 9];
        (plane[1], plane[2]) = (1, at(&shown));
        assert_eq!(queued(self.queue, 30, [1, at(&plane), 0]) as i32, 0);
        crate::host::middle::is_over();
        if every_list_is_noted() {
            println!("{} lists noted so far", list_notes::begun());
        }
    }

    fn all(&self, record: impl Fn(This, u64), said: impl Fn(u64)) {
        for image in 1..=IMAGES {
            if image > ONE_AT_A_TIME {
                waited(self.fence, image.saturating_sub(PLACES));
            }
            let list = self.opened(image % PLACES);
            record(list, image);
            self.sent(list, image);
            self.shown();
            waited_for_all();
            if image <= ONE_AT_A_TIME {
                waited(self.fence, image);
                said(image);
            }
        }
        waited(self.fence, IMAGES);
        said(IMAGES);
    }
}

const A_LOOK: Duration = Duration::from_millis(500);
const TO_BE_WAITING: Duration = Duration::from_millis(50);
static WAITING: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

fn waits_for_all() {
    let mut waiting = WAITING.lock().expect("one at a time");
    assert!(waiting.is_none(), "the one before still waits");
    *waiting = Some(std::thread::spawn(crate::host::settle_for_sync));
    std::thread::sleep(TO_BE_WAITING);
}

fn waited_for_all() {
    if let Some(waiting) = WAITING.lock().expect("one at a time").take() {
        waiting.join().expect("all that was sent has landed");
    }
}

fn stops_if_it_stands_still() {
    std::thread::spawn(|| {
        let mut patience = Patience::begins();
        while !patience.is_lost() {
            std::thread::sleep(A_LOOK);
        }
        println!("nothing moves any more");
        std::process::exit(1);
    });
}

const PLACE: u64 = 0x1_0000;
const GROUPS: u64 = 0x1000;
const LANES: u64 = 0x2000;
const OWN: u64 = 0xf_0000;
const LANES_IN_A_GROUP: u32 = 64;
const SHADERS: u32 = 0x1000;
const INDIRECT_CALLS: u32 = 0x800;
const STORING: u32 = 0x10;
const ARGUMENTS: u32 = 0x200;
const VIEW: u64 = 32;
const ONE_STORED: [u32; 8] = [0, 0, 1, 1 << 8, 0, 0, 0, 0];

fn counting() -> Vec<u8> {
    through_a_view(buffer_atomic_add(3, 12, 2))
}

fn looking() -> Vec<u8> {
    through_a_view(buffer_load4(4, 12, 2))
}

fn through_a_view(what: Vec<u32>) -> Vec<u8> {
    let code = [
        s_mov(8, 0),
        s_mov(9, number(0)),
        s_load4(12, 8, 0),
        v_mov(2, number(0)),
        v_mov(3, number(1)),
        what,
        vec![END],
    ]
    .concat();
    let stage = Stage {
        at: COMPUTE,
        parameters: &[Parameter { kind: TABLE, registers: 1, at: 0, slot: 0 }],
        used: &[Used { resource: UAV, root: TABLE, offset: 0, stride: 4, words: 4, at: 0, slot: 0 }],
        data: &[
            (0x24, &(1u32 << 1 | 1 << 7).to_le_bytes()),
            (0x28, &LANES_IN_A_GROUP.to_le_bytes()),
            (0x2c, &1u32.to_le_bytes()),
            (0x30, &1u32.to_le_bytes()),
        ],
        code: &code,
    };
    program::container(&[stage], &[], &[])
}

fn waited_for_in(list: This, buffer: This, between: [u32; 4]) {
    let [stages, uses] = [0, 2].map(|n| u64::from(between[n]) | u64::from(between[n + 1]) << 32);
    call(list, 146, [1, at(&[2 | 1 << 32, at(&[stages, uses, buffer as u64, 0, u64::MAX])])]);
}

struct Counted {
    images: Images,
    views: This,
    counting: This,
    looking: Option<This>,
    dispatches: This,
}

impl Counted {
    fn new() -> Counted {
        let played = |by: &str| role().is_some_and(|(role, _)| role == by);
        a_card();
        newer_device();
        let counted = Counted {
            images: Images::made(),
            views: descriptor_heap(0, 2 * PLACES as u32 + 2, true),
            counting: compute_pipeline(&counting()),
            looking: played(LOOKED_AT).then(|| compute_pipeline(&looking())),
            dispatches: command_signature(2, 3),
        };
        if played(COUNTED_ONCE) {
            let program = crate::pipeline::program_hashes(counted.counting).next().expect("a program").to_owned();
            crate::host::middle::stands_for_test(&program);
        }
        let places = (0..PLACES).flat_map(|place| [GROUPS, LANES].map(|words| place * PLACE + words));
        for (n, at_place) in places.chain([OWN, 0]).enumerate() {
            let to_the_end = at_place == 0 || played(COUNTED_ONCE);
            let words = if to_the_end { (LEN as u64 - at_place) / 4 } else { 1 };
            let seen = [1 << 32, at_place / 4, words | 4 << 32, 0, 0];
            call(device(), 19, [counted.images.buffer as u64, 0, at(&seen), counted.view(0, n as u64)]);
        }
        counted
    }

    fn view(&self, place: u64, n: u64) -> u64 {
        slots(self.views) + (2 * place + n) * VIEW
    }

    fn counts(&self, list: This, place: u64, n: u64) {
        let table = self.view(place, n);
        crate::submission::tablefill::filled(table, at(&ONE_STORED));
        call(list, 35, [0, table]);
    }

    fn recorded(&self, list: This, image: u64) {
        let place = image % PLACES;
        let memory = START as u64 + place * PLACE;
        write(memory + GROUPS, &[0u32, 1, 1]);
        write(memory + LANES, &[0u32]);
        write(START as u64 + OWN, &[0xdead_beefu32]);
        fed_heap::written((memory + GROUPS) as usize, (LANES - GROUPS) as usize + 4, Event::WriteBack);
        let buffer = self.images.buffer;
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        call(list, 25, [self.counting as u64]);
        self.counts(list, place, 0);
        call(list, 14, [1, 1, 1]);
        self.counts(list, PLACES, 0);
        call(list, 14, [1, 1, 1]);
        waited_for_in(list, buffer, [SHADERS, INDIRECT_CALLS, STORING, ARGUMENTS]);
        self.counts(list, place, 1);
        listed(list, 59, [self.dispatches as u64, 1, buffer as u64, place * PLACE + GROUPS, 0, 0]);
        waited_for_in(list, buffer, [INDIRECT_CALLS | SHADERS, SHADERS, ARGUMENTS | STORING, STORING]);
        if let Some(looking) = self.looking {
            call(list, 25, [looking as u64]);
            self.counts(list, PLACES, 1);
            call(list, 14, [1, 1, 1]);
        }
    }
}

fn counted() {
    let scene = Counted::new();
    crate::pipeline::wait_until_all_made();
    let host = crate::host::host().expect("a card");
    crate::overlay::bench::a_flight_for_test();
    if role().is_some_and(|(role, _)| role == WAITED_FOR) {
        stops_if_it_stands_still();
        crate::host::middle::MEANWHILE_FOR_TEST.set(waits_for_all).expect("set once");
    }
    if role().is_some_and(|(role, _)| role == LANDED) {
        crate::host::middle::MEANWHILE_FOR_TEST.set(crate::host::middle::lands_meanwhile).expect("set once");
    }
    let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
    let said = |image: u64| {
        let place = image % PLACES * PLACE;
        let word = |at: u64| read_back(host, &card, &heap.buffer, heap.offset_in(START as u64 + at).expect("inside"), 1)[0];
        println!("image {image} counted {} groups and {} lanes, {} kept", word(place + GROUPS), word(place + LANES), word(OWN));
    };
    scene.images.all(|list, image| scene.recorded(list, image), said);
    (IMAGES + 1 - PLACES..IMAGES).for_each(said);
    host.log_messages();
}

const STANDS: u64 = 3;
const RESTS: u64 = 3;
const A_REST: Duration = Duration::from_secs(5);

fn waited_before_shown() {
    let scene = Counted::new();
    crate::pipeline::wait_until_all_made();
    let host = crate::host::host().expect("a card");
    let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
    let own = heap.offset_in(START as u64 + OWN).expect("inside");
    let (mut ran, start) = (0, Instant::now());
    for image in 1..=IMAGES {
        if image == STANDS + RESTS + 1 {
            std::thread::sleep(A_REST + TO_BE_WAITING);
        }
        let from = start.elapsed();
        let list = scene.images.opened(image % PLACES);
        scene.recorded(list, image);
        scene.images.sent(list, image);
        if image <= STANDS {
            waited(scene.images.fence, image);
        }
        scene.images.shown();
        waited(scene.images.fence, image);
        let now = read_back(host, &card, &heap.buffer, own, 1)[0] / LANES_IN_A_GROUP;
        let times = now - std::mem::replace(&mut ran, now);
        println!("image {image} ran {times} times from {} to {} ms", from.as_millis(), start.elapsed().as_millis());
        println!("no image follows since {}", crate::presentation::middle_image::alone_since().unwrap_or(0));
    }
    host.log_messages();
}

fn times_run(told: &str) -> Vec<[u64; 3]> {
    let of = |line: &str| {
        let (times, rest) = line.split_once(" ran ")?.1.split_once(" times from ")?;
        let (from, to) = rest.strip_suffix(" ms")?.split_once(" to ")?;
        Some([times.parse().ok()?, from.parse().ok()?, to.parse().ok()?])
    };
    told.lines().filter_map(of).collect()
}

#[test]
fn an_image_the_title_waits_for_is_let_go_and_others_are_drawn_again_later() {
    if role().is_some() {
        waited_before_shown();
        return;
    }
    let test = "an_image_the_title_waits_for_is_let_go_and_others_are_drawn_again_later";
    let held_up = |images: &[[u64; 3]]| {
        let within = |from: usize, to: usize| images[to][2] < images[from][1] + A_REST.as_millis() as u64;
        !within(0, STANDS as usize - 1) || !within(STANDS as usize - 1, (STANDS + RESTS) as usize - 1)
    };
    let mut tries = (0..3).map(|_| told_by(test, [WAITED_BEFORE])).map(|[told]| (times_run(&told), told));
    let (images, told) = tries.find(|(images, _)| !held_up(images)).expect("the PC held it up each time");
    let times = images.iter().map(|&[times, ..]| times).collect::<Vec<_>>();
    assert_eq!(times, [1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2], "{images:?}");
    let alone = told.lines().filter_map(|line| line.split_once("no image follows since ")?.1.parse::<i64>().ok()).collect::<Vec<_>>();
    let since = alone[STANDS as usize];
    assert_ne!(since, 0, "the first one that is not asked for again says it");
    assert_eq!(alone, [0, 0, 0, since, since, since, 0, 0, 0, 0, 0, 0]);
    assert_eq!(told.matches("none is drawn for 5 s, the title stood still behind 3 images within 5 s").count(), 1);
    assert!(told.contains(&format!(" {STANDS} as the title stood still behind its fences")));
    without_a_fault(&told);
}

#[test]
fn an_image_whose_lists_do_not_open_is_drawn_once() {
    if role().is_some() {
        counted();
        return;
    }
    let told = told_by("an_image_whose_lists_do_not_open_is_drawn_once", [ONCE, NO_ROOM]);
    let of_the_title = |told: &str| counts(told).into_iter().map(|[groups, lanes, _]| [groups, lanes]).collect::<Vec<_>>();
    assert_eq!(of_the_title(&told[1]), of_the_title(&told[0]));
    let ran = |told: &str| counts(told).into_iter().map(|[.., kept]| kept / LANES_IN_A_GROUP).collect::<Vec<_>>();
    assert_eq!([ran(&told[0]), ran(&told[1])], [vec![1, 2, 3, 4, 5, 6, 12, 12, 12], vec![1, 2, 3, 4, 6, 7, 14, 14, 14]]);
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, 2]);
    assert!(told[1].contains(" 10 as no room for what it takes"));
    told.iter().for_each(|told| without_a_fault(told));
}

fn counts(told: &str) -> Vec<[u32; 3]> {
    let of = |line: &str| {
        let (groups, rest) = line.split_once(" counted ")?.1.split_once(" groups and ")?;
        let (lanes, kept) = rest.split_once(" lanes, ")?;
        Some([groups.parse().ok()?, lanes.parse().ok()?, kept.strip_suffix(" kept")?.parse().ok()?])
    };
    told.lines().filter_map(of).collect()
}

#[test]
fn an_image_drawn_again_counts_from_where_the_title_left_it() {
    if role().is_some() {
        counted();
        return;
    }
    let told = told_by("an_image_drawn_again_counts_from_where_the_title_left_it", [ONCE, LEFT, PUT_BACK, SPOILT]);
    let lanes = |groups: u32| groups * LANES_IN_A_GROUP;
    let (one, two) = (LANES_IN_A_GROUP, 2 * LANES_IN_A_GROUP);
    let read = (1..=ONE_AT_A_TIME).chain([IMAGES; PLACES as usize]).map(|images| images as u32);
    let counted = |of: [u32; 2], each: u32| read.clone().map(|images| [of[0], of[1], images * each]).collect::<Vec<_>>();
    let (once, again) = ([one, lanes(one)], [two, lanes(one) + lanes(two)]);
    let expected = [counted(once, one), counted(again, two), counted(once, two), counted(once, one)];
    assert_eq!(told.each_ref().map(|told| counts(told)), expected);
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES, IMAGES, 0]);
    let ended = "2 put back (8 bytes), 1 of the card's own left as they were, 2 ended as in the first image, 0 with the same words in \
                 another order, 1 apart (1 of them the card's own)";
    assert_eq!(told[2].matches(ended).count() as u64, IMAGES - 1);
    assert_eq!(told[3].matches("is not back as the title left it").count() as u64, IMAGES);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn an_image_drawn_again_stands_neither_a_late_card_nor_another_thread_in_the_way() {
    if role().is_some() {
        counted();
        return;
    }
    let told = told_by(
        "an_image_drawn_again_stands_neither_a_late_card_nor_another_thread_in_the_way",
        [ONCE, LATE, PUT_BACK, WAITED_FOR],
    );
    let [once, late, put_back, waited_for] = told.each_ref().map(|told| counts(told));
    assert_eq!(late, once);
    assert_eq!(waited_for, put_back);
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, 0, IMAGES, IMAGES]);
    assert_eq!(told[1].matches(&format!(" {IMAGES} as the card had not finished it in time")).count(), 1);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn images_are_drawn_again_a_few_at_a_time_and_no_more_once_the_card_is_late() {
    let test = "images_are_drawn_again_a_few_at_a_time_and_no_more_once_the_card_is_late";
    if role().is_some() {
        counted();
        return;
    }
    let [once, a_few] = told_by(test, [ONCE, A_FEW_AT_A_TIME]);
    let groups = |told: &str| counts(told).into_iter().map(|[groups, lanes, _]| [groups, lanes]).collect::<Vec<_>>();
    assert_eq!(groups(&a_few), groups(&once));
    assert_eq!([&once, &a_few].map(|told| images_drawn_again(told)), [0, IMAGES]);
    let said = |what: &str| a_few.matches(&format!("a few at a time: {what}")).count();
    let steps = ["step 1 of 2, 1 of them", "step 1 of 2 drawn", "step 2 of 2, 2 of them", "step 2 of 2 drawn", "every step went well"];
    assert_eq!(steps.map(said), [1; 5]);
    [&once, &a_few].into_iter().for_each(|told| without_a_fault(told));
    let folder = std::env::temp_dir().join(format!("coroq-again-{}-not-finished", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let (status, told) = ended_by_a_process_of_its_own(&format!("again::{test}"), NOT_FINISHED, &folder);
    std::fs::remove_dir_all(&folder).expect("the folder");
    assert!(!status.success());
    let part = if in_groups() { "part 1 of " } else { "part 1 of 7 after" };
    assert_eq!(told.matches(&format!("the card had not finished {part}")).count(), 1);
    assert_eq!((images_drawn_again(&told), counts(&told).len()), (0, 0), "nothing goes on after it");
}

#[test]
fn an_image_whose_lists_have_landed_is_not_drawn_again() {
    if role().is_some() {
        counted();
        return;
    }
    let told = told_by("an_image_whose_lists_have_landed_is_not_drawn_again", [ONCE, PUT_BACK, LANDED]);
    assert_eq!(counts(&told[2]), counts(&told[0]));
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES, 0]);
    let sends = if in_groups() { "2," } else { "1," };
    let landed = format!("not sent, what its lists read may be gone: Faults {{ card_lost: false, landed: {sends}");
    assert_eq!(told.each_ref().map(|told| told.matches(&landed).count()), [0, 0, 4]);
    assert_eq!(told[2].matches(&format!(" {IMAGES} as what its lists read may be gone")).count(), 1);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn an_image_that_looks_at_all_of_the_titles_memory_is_drawn_again() {
    if role().is_some() {
        counted();
        return;
    }
    let told = told_by("an_image_that_looks_at_all_of_the_titles_memory_is_drawn_again", [ONCE, LOOKED_AT]);
    let of_the_title = |told: &str| counts(told).into_iter().map(|[groups, lanes, _]| [groups, lanes]).collect::<Vec<_>>();
    assert_eq!(of_the_title(&told[1]), of_the_title(&told[0]));
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES]);
    assert_eq!(told[1].matches("a range that cannot be put back").count(), 0);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn what_an_image_counts_anywhere_is_counted_once() {
    if role().is_some() {
        counted();
        return;
    }
    let told = told_by("what_an_image_counts_anywhere_is_counted_once", [ONCE, COUNTED_ONCE]);
    assert_eq!(counts(&told[1]), counts(&told[0]));
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES]);
    assert_eq!(told[1].matches(" 0 put back (0 bytes), 0 of the card's own").count() as u64, IMAGES);
    told.iter().for_each(|told| without_a_fault(told));
}

const CONSTANTS: u64 = 0x100;
const TEXELS: u64 = 0x8_0000;
const TEXELS_ROW: u64 = 512;
const SUMS_BYTES: u64 = SIDE as u64 * SIDE as u64 * 16;
const ONE_SHOWN_ONE_STORED: [u32; 8] = [0, 0, 2 | 1 << 24, 1 << 8, 0, 0, 0, 1 << 16];

struct Moving {
    images: Images,
    views: This,
    pair: [This; 2],
    sums: This,
    averaging: This,
}

impl Moving {
    fn new() -> Moving {
        Moving::made(STORES)
    }

    fn made(flags: u32) -> Moving {
        let moving = Moving {
            images: Images::new(),
            views: descriptor_heap(0, 4, true),
            pair: std::array::from_fn(|_| committed(&plane(SIDE, SIDE, flags))),
            sums: committed(&bytes(SUMS_BYTES).with(STORES)),
            averaging: compute_pipeline(&compute_program()),
        };
        for turn in 0..2 {
            let [shown, stored] = moving.turned(turn);
            shown_view(shown, moving.table(turn));
            stored_view(stored, moving.table(turn) + VIEW);
        }
        let memory = START as u64;
        write(memory + CONSTANTS, &[0.875f32, 0.75, 1.0, 1.0]);
        for row in 0..SIDE {
            let texel = |x: u32| [(2 * x) as u8, (2 * row) as u8, (x ^ row) as u8, 255];
            let line: Vec<[u8; 4]> = (0..SIDE).map(texel).collect();
            write(memory + TEXELS + u64::from(row) * TEXELS_ROW, &line);
        }
        fed_heap::written(START, LEN, Event::WriteBack);
        moving
    }

    fn turned(&self, image: u64) -> [This; 2] {
        let [a, b] = self.pair;
        if image % 2 == 1 { [a, b] } else { [b, a] }
    }

    fn table(&self, image: u64) -> u64 {
        slots(self.views) + image % 2 * 2 * VIEW
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        let [first, other] = self.pair;
        turned(list, first, COMMON, COPIED_INTO);
        let from = [self.images.buffer as u64, 1, TEXELS, u64::from(RGBA8) | u64::from(SIDE) << 32, u64::from(SIDE) | 1 << 32, TEXELS_ROW];
        call(list, 16, [at(&[first as u64, 0, 0, 0, 0, 0]), 0, 0, 0, at(&from), 0]);
        turned(list, first, COPIED_INTO, STORED);
        turned(list, other, COMMON, READ);
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn recorded(&self, list: This, image: u64) {
        self.recorded_by(list, image, START as u64 + CONSTANTS);
    }

    fn recorded_by(&self, list: This, image: u64, constants: u64) {
        let [shown, stored] = self.turned(image);
        turned(list, shown, STORED, READ);
        turned(list, stored, READ, STORED);
        self.averaged(list, image, constants);
    }

    fn recorded_anew(&self, list: This, image: u64, targets: u64) {
        let [shown, stored] = self.turned(image);
        turned(list, shown, STORED, READ);
        turned(list, stored, READ, DRAWN);
        call(list, 52, [targets + image % 2 * DRAWN_VIEW, at(&[0.5f32, 0.25, 0.75, 1.0]), 0, 0]);
        turned(list, stored, DRAWN, STORED);
        self.averaged(list, image, START as u64 + CONSTANTS);
    }

    fn averaged(&self, list: This, image: u64, constants: u64) {
        self.averaged_into(list, (self.views, self.table(image)), constants, self.sums);
    }

    fn averaged_into(&self, list: This, (views, table): (This, u64), constants: u64, sums: This) {
        call(list, 32, [2, at(&[views, self.images.samplers])]);
        call(list, 25, [self.averaging as u64]);
        crate::submission::tablefill::filled(table, at(&ONE_SHOWN_ONE_STORED));
        call(list, 35, [0, table]);
        call(list, 41, [1, constants]);
        call(list, 45, [2, address(sums)]);
        call(list, 14, [u64::from(SIDE / 8), u64::from(SIDE / 8), 1]);
    }
}

static RECORDED: AtomicU64 = AtomicU64::new(0);

const LIT_THE_SAME: std::ops::Range<u64> = 15..205;

fn moved_by(image: u64, by: f32) -> [f32; 4] {
    if LIT_THE_SAME.contains(&image) {
        return [1.0 + by, 1.0 + by, 1.0 - by, 1.0];
    }
    let step = if image < LIT_THE_SAME.start { image } else { image - (LIT_THE_SAME.end - LIT_THE_SAME.start) } as f32;
    [0.5 + 0.02 * step + by, 0.875 - 0.03 * step + by, 1.0 - 0.01 * step - by, 1.0]
}

fn as_the_title_gives(image: u64) -> [f32; 4] {
    moved_by(image, 0.0)
}

fn as_told(image: u64) -> [f32; 4] {
    moved_by(image, 0.0625)
}

fn in_the_middle(image: u64) -> [f32; 4] {
    moved_by(image, 0.125)
}

fn place_of(image: u64) -> u64 {
    START as u64 + image % PLACES * PLACE + CONSTANTS + PLACES * PLACE
}

fn half_a_step(image: &Image<'_>, ahead: f32) -> Vec<Patch> {
    let number = RECORDED.load(Ordering::Relaxed);
    if number == 0 {
        return Vec::new();
    }
    let bytes = |of: [f32; 4]| of.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
    let (was, now) = match ahead < 0.0 {
        true => (as_the_title_gives(number), as_told(number)),
        false => (as_told(number), in_the_middle(number)),
    };
    let mut read = [0u8; 16];
    assert!((image.read_all)(&[(place_of(number), read.len())], &mut read));
    if told_already(ahead, &read, &bytes(now)) {
        return Vec::new();
    }
    assert_eq!(read[..], bytes(was)[..], "image {number}");
    vec![Patch { at: place_of(number), was: bytes(was).into(), now: bytes(now).into() }]
}

impl Moving {
    fn given(&self, at: u64, lights: [f32; 4]) {
        write(at, &lights);
        fed_heap::written(at as usize, 16, Event::WriteBack);
    }

    fn recorded_moving(&self, list: This, image: u64, both: bool) {
        let place = place_of(image);
        RECORDED.store(image, Ordering::Relaxed);
        self.given(place, if both { as_told(image) } else { as_the_title_gives(image) });
        self.recorded_by(list, image, place);
        if both {
            let [_, stored] = self.turned(image);
            for written in [stored, self.sums] {
                turned(list, written, STORED, READ);
                turned(list, written, READ, STORED);
            }
            self.given(place + CONSTANTS, in_the_middle(image));
            self.averaged(list, image, place + CONSTANTS);
        }
    }
}

fn summed(bytes: impl Iterator<Item = u8>) -> u64 {
    bytes.fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3))
}

fn moved(role: &str) {
    let scene = Moving::new();
    crate::pipeline::wait_until_all_made();
    let (both, middle) = (role == BOTH_BY_THE_TITLE, role == MOVED_ON);
    let host = crate::host::host().expect("a card");
    if middle {
        crate::host::PresentQueue::for_test(host);
        crate::host::middle::MOVES_FOR_TEST.set(half_a_step).expect("set once");
    } else {
        let program = crate::pipeline::program_hashes(scene.averaging).next().expect("a program").to_owned();
        crate::host::middle::stands_for_test(&program);
    }
    scene.begun();
    let (card, heap) = (Card::new(host), heap_of(START as u64, LEN));
    let said = |image: u64| {
        if middle {
            let words = read_back(host, &card, &heap.buffer, heap.offset_in(place_of(image)).expect("inside"), 4);
            assert_eq!(words[..], as_the_title_gives(image).map(f32::to_bits)[..], "image {image}, once the one in the middle is drawn");
        }
        let sums = crate::memory::shadow::find(address(scene.sums), SUMS_BYTES).expect("the sums on the card");
        let from = sums.offset(address(scene.sums));
        let words = read_back(host, &card, &sums.buffer, from, SUMS_BYTES as usize / 4);
        let [_, stored] = scene.turned(image);
        let (sums, picture) = (summed(words.iter().flat_map(|word| word.to_le_bytes())), summed(texels(stored).into_iter()));
        println!("image {image} ends with sums {sums:016x} and texels {picture:016x}");
    };
    let recorded = |list, image| match both || middle {
        true => scene.recorded_moving(list, image, both),
        false => {
            let shared_in = |of: &str| role == of && SHARED_IN.contains(&image);
            SHARED_FOR_TEST.store(shared_in(SHARED), Ordering::Relaxed);
            BUFFERS_SHARED_FOR_TEST.store(shared_in(SHARED_BUFFERS), Ordering::Relaxed);
            scene.recorded(list, image);
        }
    };
    scene.images.all(recorded, said);
    host.log_messages();
}

fn ends(told: &str) -> Vec<&str> {
    told.lines().filter_map(|line| Some(line.split_once(" ends with sums ")?.1)).collect()
}

#[test]
fn an_image_drawn_again_leaves_nothing_behind() {
    if let Some((role, _)) = role() {
        moved(&role);
        return;
    }
    let test = "an_image_drawn_again_leaves_nothing_behind";
    let told = told_by(test, [ONCE, PUT_BACK, MOVED_TWICE]);
    let [once, put_back, moved_twice] = told.each_ref().map(|told| ends(told));
    assert_eq!(once.len(), ONE_AT_A_TIME as usize + 1);
    assert!(once.windows(2).all(|two| two[0] != two[1]), "nothing moves: {once:?}");
    assert_eq!(put_back, once);
    assert!(once.iter().zip(&moved_twice).all(|(once, twice)| once != twice), "{moved_twice:?}");
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES + 1, IMAGES + 1]);
    told.iter().for_each(|told| without_a_fault(told));
    if std::env::var_os(super::CARD).is_some() {
        return;
    }
    let [left] = told_by(test, [LAYOUTS_LEFT]);
    let faults = left.lines().filter(|line| line.contains("D3D12 debug layer") && line.contains("severity=1")).count();
    assert!(faults > 0, "the layouts are left and nothing says so");
    assert_eq!(images_drawn_again(&left), IMAGES + 1);
}

const SHARED_IN: std::ops::Range<u64> = 4..7;
const READ_LATER_FOR: u64 = 3;

#[test]
fn no_image_is_drawn_again_while_what_is_filled_once_shares_its_memory() {
    if let Some((role, _)) = role() {
        moved(&role);
        return;
    }
    let test = "no_image_is_drawn_again_while_what_is_filled_once_shares_its_memory";
    let told = told_by(test, [ONCE, SHARED, SHARED_BUFFERS]);
    let [once, shared, shared_buffers] = told.each_ref().map(|told| ends(told));
    assert_eq!(shared, once);
    assert_eq!(shared_buffers, once);
    let left = SHARED_IN.end - SHARED_IN.start + READ_LATER_FOR;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES + 1 - left, IMAGES + 1 - left]);
    let why = format!(" {left} as a texture or a buffer filled lately in the title's image only shares its memory with others");
    assert_eq!(told.each_ref().map(|told| told.contains(&why)), [false, true, true]);
    assert_eq!(told[1].matches(" is stored into in the title's image only").count(), 2);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn an_image_in_the_middle_is_the_one_the_title_would_draw_there() {
    if let Some((role, _)) = role() {
        moved(&role);
        return;
    }
    let told = told_by("an_image_in_the_middle_is_the_one_the_title_would_draw_there", [BOTH_BY_THE_TITLE, MOVED_ON]);
    let [both, moved_on] = told.each_ref().map(|told| ends(told));
    assert_eq!(both.len(), ONE_AT_A_TIME as usize + 1);
    assert!(both.windows(2).all(|two| two[0] != two[1]), "nothing moves: {both:?}");
    assert_eq!(moved_on, both);
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES + 1]);
    assert_eq!(told[1].matches("1 places (0.0 KB) moved half a step on in each").count() as u64, IMAGES);
    told.iter().for_each(|told| without_a_fault(told));
}

const CORNERS: u64 = 0x200;
const INDICES: u64 = 0x240;
const WANTED: u64 = 0x260;
const MESHLETS: u64 = 0x300;
const MESHLETS_SIZED: u64 = 0x400;
const WRITTEN_UP_TO: u64 = 0x500;
const DRAWN_VIEW: u64 = 128;
const TWO_SHOWN: [u32; 8] = [0, 0, 2 | 2 << 24, 0, 0, 0, 0, 1 << 16];
const TWO_SHOWN_ONE_STORED: [u32; 9] = [0, 0, 3 | 2 << 24, 1 << 8, 0, 0, 0, 1 << 16, 2 << 16];
const ONE_GIVEN: [u32; 7] = [0, 0, 1, 1 << 24, 0, 0, 0];

#[derive(Clone, Copy)]
enum How {
    Plainly,
    ByIndices,
    AsTheCardSays(This),
    ByMeshlets,
}

fn adding_program() -> Vec<u8> {
    let code = [
        interpolate(4, 0, 0),
        interpolate(5, 0, 1),
        v_to_integer(2, 2),
        v_to_integer(3, 3),
        s_mov(4, 0),
        s_mov(5, number(0)),
        s_load8(8, 4, 0),
        image_load(6, 8, 2),
        (6..9).flat_map(|channel| v_mul(channel, HALF, channel)).collect(),
        v_add(4, v(4), 6),
        v_add(5, v(5), 7),
        v_mov(9, ONE),
        export(COLOUR, [4, 5, 8, 9]),
        vec![END],
    ]
    .concat();
    looking_at(&code, &[view(SRV, 0, 2, 0)])
}

fn storing_program() -> Vec<u8> {
    let code = [
        interpolate(4, 0, 0),
        interpolate(5, 0, 1),
        v_to_integer(2, 2),
        v_to_integer(3, 3),
        s_mov(4, 0),
        s_mov(5, number(0)),
        s_load8(8, 4, 0),
        s_load8(16, 4, 32),
        s_load8(24, 4, 64),
        image_load(6, 8, 2),
        image_load(10, 16, 2),
        v_mul(6, HALF, 6),
        v_mul(7, HALF, 7),
        v_mul(14, v(4), 10),
        v_mul(15, v(5), 11),
        v_add(14, v(14), 6),
        v_add(15, v(15), 7),
        v_mul(16, HALF, 8),
        v_mov(17, ONE),
        image_store(14, 24, 2),
        export(COLOUR, [14, 15, 16, 17]),
        vec![END],
    ]
    .concat();
    looking_at(&code, &[view(SRV, 0, 2, 0), view(SRV, 0, 2, 8), view(UAV, 0, 2, 16)])
}

fn looking_at(code: &[u32], used: &[Used]) -> Vec<u8> {
    let stage = Stage {
        at: PIXEL,
        parameters: &[PIXEL_TABLE],
        used,
        data: &[
            (0x24, &[6, 1, 15, 0, 0, 0, 0, 0]),
            (0x124, &[1, 0, 0, 0]),
            (0x134, &(2u32 | 3 << 8).to_le_bytes()),
            (0x13c, &0xfu32.to_le_bytes()),
        ],
        code,
    };
    program::container(&[stage], &[POSITION_ELEMENT, VARIED], &[TARGET_ELEMENT])
}

struct Drawing {
    images: Images,
    views: This,
    targets: This,
    pair: [This; 2],
    drawing: This,
    another: Option<This>,
    how: How,
    stores: bool,
}

impl Drawing {
    fn new(role: &str) -> Drawing {
        Drawing::onto(role, SIDE)
    }

    fn onto(role: &str, height: u32) -> Drawing {
        let stores = [STORED_ONCE, STORED_AGAIN].contains(&role);
        let how = match role {
            BY_INDICES => How::ByIndices,
            AS_THE_CARD_SAYS => How::AsTheCardSays(command_signature(0, 4)),
            MESHLETS_ONCE | MESHLETS_AGAIN | MESHLETS_TWICE => How::ByMeshlets,
            _ => How::Plainly,
        };
        let pixel = if stores { storing_program() } else { pixel_program() };
        let drawing = Drawing {
            images: Images::new(),
            views: descriptor_heap(0, 6 + PLACES as u32, true),
            targets: descriptor_heap(2, 3, false),
            pair: std::array::from_fn(|_| committed(&plane(SIDE, height, TARGET | if stores { STORES } else { 0 }))),
            drawing: match how {
                How::ByMeshlets => super::mesh::drawing_pipeline(&adding_program()),
                _ => drawing_pipeline(&vertex_program(), &pixel, false),
            },
            another: alike::BOTH_DRAW.contains(&role).then(|| drawing_pipeline(&vertex_program(), &adding_program(), false)),
            how,
            stores,
        };
        for (n, texture) in drawing.pair.into_iter().enumerate() {
            [0, VIEW].into_iter().for_each(|next| shown_view(texture, drawing.table(n) + next));
            drawn_view(texture, drawing.target(n));
        }
        if stores {
            drawing.pair.into_iter().rev().enumerate().for_each(|(n, texture)| stored_view(texture, drawing.table(n) + 2 * VIEW));
            drawn_view(drawing.images.picture, drawing.target(2));
        }
        for place in 0..PLACES {
            let memory = START as u64 + place * PLACE;
            write(memory + INDICES, &[0u16, 1, 2]);
            write(memory + WANTED, &[3u32, 1, 0, 0]);
            call(device(), 17, [at(&[memory + MESHLETS_SIZED, 256]), drawing.sizes(place)]);
        }
        fed_heap::written(START, (PLACES * PLACE) as usize, Event::WriteBack);
        drawing
    }

    fn table(&self, shown: usize) -> u64 {
        slots(self.views) + shown as u64 * 3 * VIEW
    }

    fn sizes(&self, place: u64) -> u64 {
        slots(self.views) + (6 + place) * VIEW
    }

    fn target(&self, n: usize) -> u64 {
        slots(self.targets) + n as u64 * DRAWN_VIEW
    }

    fn drawn(&self, list: This, onto: usize, memory: u64) {
        for drawing in [Some(self.drawing), self.another].into_iter().flatten() {
            self.drawn_by(drawing, list, onto, memory);
        }
    }

    fn drawn_by(&self, drawing: This, list: This, onto: usize, memory: u64) {
        call(list, 25, [drawing as u64]);
        call(list, 20, [4]);
        call(list, 21, [1, at(&[0.0f32, 0.0, SIDE as f32, SIDE as f32, 0.0, 1.0])]);
        call(list, 22, [1, at(&[0u32, 0, SIDE, SIDE])]);
        call(list, 50, [1, at(&[self.target(if self.stores { 2 } else { onto })]), 0, 0]);
        if let How::ByMeshlets = self.how {
            call(list, 44, [1, memory + MESHLETS]);
            call(list, 40, [3, 2, at(&[0.0f32; 2]), 0]);
            let sizes = self.sizes((memory - START as u64) / PLACE);
            crate::submission::tablefill::filled(sizes, at(&ONE_GIVEN));
            call(list, 36, [4, sizes]);
        } else {
            call(list, 42, [0, memory + CONSTANTS]);
            call(list, 44, [1, memory + CORNERS]);
        }
        let shown = if self.stores { at(&TWO_SHOWN_ONE_STORED) } else { at(&TWO_SHOWN) };
        crate::submission::tablefill::filled(self.table(1 - onto), shown);
        call(list, 36, [2, self.table(1 - onto)]);
        match self.how {
            How::Plainly => _ = call(list, 12, [3, 1, 0, 0]),
            How::ByIndices => {
                call(list, 47, [at(&[memory + INDICES, 6 | 57 << 32])]);
                call(list, 13, [3, 1, 0, 0, 0]);
            }
            How::AsTheCardSays(draws) => {
                _ = listed(list, 59, [draws as u64, 1, self.images.buffer as u64, memory - START as u64 + WANTED, 0, 0]);
            }
            How::ByMeshlets => super::mesh::one_drawn(list),
        }
    }

    fn drawn_state(&self) -> u32 {
        if self.stores { STORED } else { DRAWN }
    }

    fn both_drawn(&self, list: This, image: u64) {
        let memory = START as u64 + image % PLACES * PLACE;
        let turn = (image % 5) as f32 * 0.1;
        write(memory + MESHLETS, &super::mesh::meshlets(image));
        super::mesh::sized(memory + MESHLETS_SIZED, turn);
        write(memory + CONSTANTS, &[turn, -turn, 0.0, 0.0]);
        write(memory + CORNERS, &[[-1.0f32, -1.0, 0.25, 0.5], [3.0, -1.0, 0.75, 0.25], [-1.0, 3.0, 0.5, 0.75]]);
        fed_heap::written((memory + CONSTANTS) as usize, (WRITTEN_UP_TO - CONSTANTS) as usize, Event::WriteBack);
        call(list, 32, [2, at(&[self.views, self.images.samplers])]);
        let ([a, b], drawn) = (self.pair, self.drawn_state());
        self.drawn(list, 0, memory);
        turned(list, a, drawn, READ);
        turned(list, b, READ, drawn);
        self.drawn(list, 1, memory);
        turned(list, a, READ, drawn);
        turned(list, b, drawn, READ);
    }

    fn begun(&self) {
        let list = self.images.opened(0);
        let [a, b] = self.pair;
        if self.stores {
            turned(list, self.images.picture, COMMON, DRAWN);
        }
        turned(list, a, COMMON, self.drawn_state());
        turned(list, b, COMMON, READ);
        self.both_drawn(list, 0);
        self.images.sent(list, 0);
        self.images.shown();
    }

    fn begun_anew(&self, list: This, onto: usize) {
        call(list, 52, [self.target(onto), at(&[0.5f32, 0.25, 0.75, 1.0]), 0, 0]);
    }

    fn recorded(&self, list: This, image: u64) {
        let [a, b] = self.pair;
        if self.another.is_some() {
            turned(list, b, READ, DRAWN);
            [0, 1].into_iter().for_each(|onto| self.begun_anew(list, onto));
            turned(list, b, DRAWN, READ);
            self.both_drawn(list, image);
            return;
        }
        turned(list, a, self.drawn_state(), COPIED_FROM);
        turned(list, b, READ, COPIED_INTO);
        call(list, 17, [b as u64, a as u64]);
        turned(list, a, COPIED_FROM, DRAWN);
        turned(list, b, COPIED_INTO, READ);
        self.begun_anew(list, 0);
        if self.stores {
            turned(list, a, DRAWN, STORED);
        }
        self.both_drawn(list, image);
    }
}

fn drawn_onto(role: &str) {
    let scene = Drawing::new(role);
    crate::pipeline::wait_until_all_made();
    let program = crate::pipeline::program_hashes(scene.drawing).last().expect("a program").to_owned();
    match alike::DRAWN_ALIKE.contains(&role) {
        true => crate::host::middle::kept_for_test(&program, "clouds"),
        false => crate::host::middle::stands_for_test(&program),
    }
    scene.begun();
    let said = |image: u64| {
        let [first, second] = scene.pair.map(|texture| summed(texels(texture).into_iter()));
        println!("image {image} ends with sums {first:016x} and texels {second:016x}");
    };
    scene.images.all(|list, image| scene.recorded(list, image), said);
    assert_eq!(crate::submission::draw::drops::since_the_last_line(), "none", "a draw was dropped");
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn an_image_drawn_again_leaves_what_is_drawn_once_as_it_was() {
    if let Some((role, _)) = role() {
        drawn_onto(&role);
        return;
    }
    let told = told_by("an_image_drawn_again_leaves_what_is_drawn_once_as_it_was", [ONCE, PUT_BACK, MOVED_TWICE]);
    let [once, put_back, moved_twice] = told.each_ref().map(|told| ends(told));
    assert_eq!(once.len(), ONE_AT_A_TIME as usize + 1);
    assert!(once.windows(2).all(|two| two[0] != two[1]), "nothing moves: {once:?}");
    assert_eq!(put_back, once);
    assert!(once.iter().zip(&moved_twice).all(|(once, twice)| once != twice), "{moved_twice:?}");
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES + 1, IMAGES + 1]);
    told.iter().for_each(|told| without_a_fault(told));
}

#[test]
fn what_is_drawn_once_is_left_out_however_it_is_drawn() {
    if let Some((role, _)) = role() {
        drawn_onto(&role);
        return;
    }
    let roles =
        [ONCE, BY_INDICES, AS_THE_CARD_SAYS, MESHLETS_ONCE, MESHLETS_AGAIN, MESHLETS_TWICE, STORED_ONCE, STORED_AGAIN];
    let told = told_by("what_is_drawn_once_is_left_out_however_it_is_drawn", roles);
    let [once, by_indices, as_the_card_says, meshlets, meshlets_again, meshlets_twice, stored, stored_again] =
        told.each_ref().map(|told| ends(told));
    for ends in [&once, &meshlets, &stored] {
        assert_eq!(ends.len(), ONE_AT_A_TIME as usize + 1);
        assert!(ends.windows(2).all(|two| two[0] != two[1]), "nothing moves: {ends:?}");
    }
    assert_eq!([&by_indices, &as_the_card_says], [&once; 2]);
    assert_eq!([&meshlets_again, &stored_again], [&meshlets, &stored]);
    assert!(meshlets.iter().zip(&meshlets_twice).all(|(once, twice)| once != twice), "{meshlets_twice:?}");
    let again = IMAGES + 1;
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, again, again, 0, again, again, 0, again]);
    told.iter().for_each(|told| without_a_fault(told));
}

fn filled_anew() {
    let scene = Moving::made(STORES | TARGET);
    let targets = descriptor_heap(2, 2, false);
    for turn in 0..2 {
        drawn_view(scene.turned(turn)[1], slots(targets) + turn * DRAWN_VIEW);
    }
    crate::pipeline::wait_until_all_made();
    let program = crate::pipeline::program_hashes(scene.averaging).next().expect("a program").to_owned();
    crate::host::middle::stands_for_test(&program);
    scene.begun();
    let said = |image: u64| {
        let [_, stored] = scene.turned(image);
        println!("image {image} ends with sums {:016x}", summed(texels(stored).into_iter()));
    };
    scene.images.all(|list, image| scene.recorded_anew(list, image, slots(targets)), said);
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn what_an_image_fills_once_is_not_cleared_a_second_time() {
    if role().is_some() {
        filled_anew();
        return;
    }
    let told = told_by("what_an_image_fills_once_is_not_cleared_a_second_time", [ONCE, PUT_BACK]);
    let [once, put_back] = told.each_ref().map(|told| ends(told));
    assert_eq!(once.len(), ONE_AT_A_TIME as usize + 1);
    assert!(once.windows(2).all(|two| two[0] != two[1]), "nothing moves: {once:?}");
    assert_eq!(put_back, once);
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES - 1]);
    assert_eq!(told.each_ref().map(|told| told.contains("not yet known to be filled in the title's image only")), [false, true]);
    told.iter().for_each(|told| without_a_fault(told));
}

fn put_back_before_it_adds() {
    let scene = Moving::new();
    crate::pipeline::wait_until_all_made();
    let program = crate::pipeline::program_hashes(scene.averaging).next().expect("a program").to_owned();
    crate::host::middle::stands_for_test(&program);
    scene.begun();
    let said = |image: u64| {
        let [_, stored] = scene.turned(image);
        println!("image {image} ends with sums {:016x}", summed(texels(stored).into_iter()));
    };
    let recorded = |list, image| {
        turned(list, scene.sums, STORED, COPIED_INTO);
        call(list, 15, [scene.sums as u64, 0, scene.images.buffer as u64, TEXELS + image * 16, SUMS_BYTES / 2]);
        turned(list, scene.sums, COPIED_INTO, STORED);
        scene.recorded(list, image);
    };
    scene.images.all(recorded, said);
    crate::host::host().expect("a card").log_messages();
}

#[test]
fn an_image_that_puts_back_what_it_fills_once_is_not_drawn_again() {
    if role().is_some() {
        put_back_before_it_adds();
        return;
    }
    let told = told_by("an_image_that_puts_back_what_it_fills_once_is_not_drawn_again", [ONCE, PUT_BACK]);
    let [once, put_back] = told.each_ref().map(|told| ends(told));
    assert_eq!(once.len(), ONE_AT_A_TIME as usize + 1);
    assert_eq!(put_back, once);
    assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, 1]);
    assert_eq!(told.each_ref().map(|told| told.contains("stores where one of the title's image only does")), [false, true]);
    told.iter().for_each(|told| without_a_fault(told));
}

fn a_word(_: &Image<'_>, ahead: f32) -> Vec<Patch> {
    let moves = RECORDED.load(Ordering::Relaxed) != 0 && ahead > 0.0;
    moves.then(|| Patch { at: START as u64 + CONSTANTS, was: [0; 4].into(), now: [1; 4].into() }).into_iter().collect()
}

fn traced(role: &str, folder: &Path) {
    let images = Images::new();
    let rays = rays::Rays::new();
    crate::pipeline::wait_until_all_made();
    let host = crate::host::host().expect("a card");
    let topped = topped::begins(role, &rays);
    if topped || [MOVED_ON, RAYS_LEFT].contains(&role) {
        crate::host::PresentQueue::for_test(host);
        crate::host::middle::MOVES_FOR_TEST.set(a_word).expect("set once");
    }
    if topped || role == MOVED_ON {
        crate::host::middle::RAYS_FOR_TEST.set(|| rays::told_ahead(RECORDED.load(Ordering::Relaxed))).expect("set once");
    }
    shorter::begins(role);
    images.shown();
    let apart = |image: u64| {
        rays.kept(folder, image);
        images.shown();
    };
    let record = |list, image| {
        RECORDED.store(image, Ordering::Relaxed);
        rays.built(image, list);
        topped::reads(role, list, &rays);
        if role == BOTH_BY_THE_TITLE {
            rays.built_on(image, list);
        }
    };
    images.all(record, apart);
    host.log_messages();
}

#[test]
fn an_image_drawn_again_leaves_the_rays_the_same_structures() {
    if let Some((role, folder)) = role() {
        traced(&role, &folder);
        return;
    }
    let alike = (0..tries(Has::Rays)).any(|_| {
        let of = |[once, again]: [&Path; 2]| {
            (1..=ONE_AT_A_TIME).chain([IMAGES]).all(|image| rays::traced_alike(once, again, image) == rays::Ends::Alike)
        };
        let (told, alike) = told_and_kept("an_image_drawn_again_leaves_the_rays_the_same_structures", [ONCE, PUT_BACK], of);
        assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES]);
        told.iter().for_each(|told| without_a_fault(told));
        alike
    });
    assert!(alike, "the rays end elsewhere");
}

fn instances_moved_on(told: &str) -> u64 {
    let of = |line: &str| line.split_once(" instances of the ray tracing with them")?.0.rsplit_once(' ')?.1.parse::<u64>().ok();
    told.lines().filter_map(of).sum()
}

#[test]
fn the_rays_of_an_image_in_the_middle_meet_what_moves_where_the_title_would_put_it() {
    if let Some((role, folder)) = role() {
        traced(&role, &folder);
        return;
    }
    let images = || (1..=ONE_AT_A_TIME).chain([IMAGES]);
    let alike = (0..tries(Has::Rays)).any(|_| {
        let of = |[both, moved_on, left]: [&Path; 3]| {
            assert!(images().all(|image| rays::traced_alike(both, left, image) != rays::Ends::Alike), "nothing moves");
            images().all(|image| rays::traced_alike(both, moved_on, image) == rays::Ends::Alike)
        };
        let test = "the_rays_of_an_image_in_the_middle_meet_what_moves_where_the_title_would_put_it";
        let (told, alike) = told_and_kept(test, [BOTH_BY_THE_TITLE, MOVED_ON, RAYS_LEFT], of);
        assert_eq!(told.each_ref().map(|told| images_drawn_again(told)), [0, IMAGES, IMAGES]);
        let [none, on, left] = told.each_ref().map(|told| instances_moved_on(told));
        assert_eq!((none, left), (0, 0));
        assert!((rays::MOVED_ON * ONE_AT_A_TIME..=rays::MOVED_ON * IMAGES).contains(&on), "{on} instances moved on");
        told.iter().for_each(|told| without_a_fault(told));
        alike
    });
    assert!(alike, "the rays end elsewhere");
}
