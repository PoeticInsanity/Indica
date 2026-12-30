// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod in_play;

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, ID3D12Resource};

use super::*;
use crate::host::Screen;
use crate::presentation::framegen::{dlssfg, fsrswap, xefg};
use crate::presentation::reflex;

const GENERATED: &str = "COROQ_MIDDLE_IMAGE_GENERATED";
const THREAD: &str = "COROQ_MIDDLE_IMAGE_THREAD";
const QUEUED: &str = "COROQ_MIDDLE_IMAGE_QUEUED";
const NEXT_CAMERA: &str = "COROQ_MIDDLE_IMAGE_NEXT_CAMERA";
const FORESEEN: &str = "COROQ_MIDDLE_IMAGE_FORESEEN";
const ROOM: &str = "COROQ_PRESENT_ROOM";
const SEEN: &str = " is seen as ";

#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    TheTitle,
    TheEngine,
    AThread,
    AThreadOnceItsCameraCould,
    AThreadOnceTheMouseTold,
    IntelsRuntime,
    AmdsRuntime,
    AmdsRuntimeAlone,
}

impl By {
    fn a_runtime(self) -> bool {
        self == By::IntelsRuntime || self.amds()
    }

    fn amds(self) -> bool {
        matches!(self, By::AmdsRuntime | By::AmdsRuntimeAlone)
    }
}

const THROUGH_XESS: &str = "show each image and the one in the middle after it, one generated before each by Intel's runtime";
const THROUGH_AMD: &str = "show each image and the one in the middle after it, one generated before each by AMD's runtime";
const THROUGH_AMD_ALONE: &str = "show each image and none in the middle, one generated before each by AMD's runtime";
const REFUSED_AFTER: u64 = 7;
const ROLES: [(&str, By, u32); 12] = [
    ("show each image and the one in the middle as the title draws them, one generated before each", By::TheTitle, 1),
    ("show each image and the one in the middle after it, one generated before each", By::TheEngine, 1),
    ("show each image and the one in the middle after it, sent by a thread of its own, one generated before each", By::AThread, 1),
    ("show each image and the one in the middle behind it, its next camera waited for", By::AThreadOnceItsCameraCould, 1),
    ("show each image and the one in the middle behind it, after a last look at the mouse", By::AThreadOnceTheMouseTold, 1),
    (THROUGH_XESS, By::IntelsRuntime, 1),
    (THROUGH_AMD, By::AmdsRuntime, 1),
    (THROUGH_AMD_ALONE, By::AmdsRuntimeAlone, 1),
    ("show each image and the one in the middle as the title draws them, three generated before each", By::TheTitle, 3),
    ("show each image and the one in the middle after it, sent by a thread of its own, three generated before each", By::AThread, 3),
    ("show each image and the one in the middle as the title draws them, five generated before each", By::TheTitle, 5),
    ("show each image and the one in the middle after it, sent by a thread of its own, five generated before each", By::AThread, 5),
];

fn of_role(role: &str) -> Option<(By, u32)> {
    ROLES.into_iter().find_map(|(name, by, each)| (name == role).then_some((by, each)))
}

pub(super) fn switched(child: &mut std::process::Command, role: &str) {
    [GENERATED, FORESEEN].into_iter().for_each(|switch| _ = child.env_remove(switch));
    in_play::switched(child, role);
    let Some((by, _)) = of_role(role) else { return };
    child.envs([("COROQ_FG_PRESENT_QUEUE", "1"), ("COROQ_FG_HISTORY_BREAKS", "0"), ("COROQ_FG_HANG_FALLBACK", "0")]);
    child.env(ROOM, "wait");
    if by != By::TheTitle {
        child.envs([(SWITCH, "1"), (UPSCALED, "1"), (GENERATED, "1"), (THREAD, if by == By::TheEngine { "0" } else { "1" })]);
    }
    if [By::AThreadOnceItsCameraCould, By::AThreadOnceTheMouseTold].contains(&by) {
        child.envs([QUEUED, NEXT_CAMERA].map(|switch| (switch, "1")));
    }
    if by == By::AThreadOnceTheMouseTold {
        child.env(FORESEEN, "1");
    }
    if by == By::IntelsRuntime {
        child.envs([("COROQ_FRAME_GENERATOR", "xess"), ("COROQ_XESS_SWAPCHAIN", "1"), ("COROQ_XEFG_MFG", "0")]);
        child.env_remove(GENERATED).env(THREAD, "0").envs(of_the_tree("xess").map(|folder| ("COROQ_XESS_PATH", folder)));
    }
    if by.amds() {
        let takes_the_middle = if by == By::AmdsRuntime { "1" } else { "0" };
        child.envs([("COROQ_FRAME_GENERATOR", "fsr"), ("COROQ_FSR_SWAPCHAIN", "1"), ("COROQ_FSR_MIDDLE", takes_the_middle)]);
        child.env_remove(GENERATED).env(THREAD, "0").envs(of_the_tree("fsr").map(|folder| ("COROQ_FSR_PATH", folder)));
    }
}

fn a_hand_turns_the_view() {
    crate::host::middle::looks_once_more_for_test();
    crate::title_chose_its_camera([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3], None);
    std::thread::spawn(|| {
        loop {
            crate::title_mouse_moved([2, 0]);
            crate::title_camera_took_the_mouse([2, 0]);
            std::thread::sleep(Duration::from_millis(1));
        }
    });
}

struct Player {
    scene: Upscaling,
    still_depth: ID3D12Resource,
    screen: Screen,
    by_the_engine: bool,
    by: By,
    each: u32,
    sent: Cell<u64>,
}

impl Player {
    fn new((by, each): (By, u32)) -> Player {
        clock_stopped_for_test();
        STEPS.set(&UNEVEN).expect("set once");
        MISSES.set(Misses::Two).expect("set once");
        crate::platform::scheduled_for_test();
        crate::presentation::keep_alive::off_for_test();
        let scene = Upscaling::new(super::By::StandIn);
        crate::pipeline::wait_until_all_made();
        crate::host::middle::MOVES_FOR_TEST.set(half_a_step).expect("set once");
        let program = crate::pipeline::program_hashes(scene.keeping).next().expect("a program").to_owned();
        crate::host::middle::stands_for_test(&program);
        ngx_for_test::offers_to_generate(each);
        dlssfg::ask_generator(Some(match by {
            By::IntelsRuntime => 3,
            By::AmdsRuntime | By::AmdsRuntimeAlone => 2,
            _ => 1,
        }));
        dlssfg::ask(each);
        dlssfg::prepare().iter().for_each(|line| println!("{line}"));
        if by == By::AThreadOnceItsCameraCould {
            crate::presentation::lead::camera_comes_in_time_for_test();
        }
        if by == By::AThreadOnceTheMouseTold {
            a_hand_turns_the_view();
        }
        let like_its_own = crate::host::desc_of(crate::textures::resource::host_resource(scene.depth).expect("the depth"));
        let still_depth = dlssfg::texture(&like_its_own, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE).expect("room");
        let host = crate::host::host().expect("a card");
        let screen = match by {
            By::IntelsRuntime => Screen::through_xess(host, OUTPUT),
            By::AmdsRuntime | By::AmdsRuntimeAlone => Screen::through_amd(host, OUTPUT),
            _ => Screen::of(host, OUTPUT, 2 * (1 + each)),
        };
        if by == By::IntelsRuntime {
            reflex::without_a_driver_for_test();
            reflex::tick_begin();
        }
        Player { scene, still_depth, screen, by_the_engine: by != By::TheTitle, by, each, sent: Cell::new(0) }
    }

    fn of_an_image(&self) -> usize {
        1 + self.each as usize
    }

    fn gives_a_still_one(&self) {
        dlssfg::submit_for_warp(self.still_depth.clone(), RENDER, seen_from().expect("a camera"), Default::default());
    }

    fn draws(&self, image: u64, drawn: Drawn, constants: u64) {
        let scene = &self.scene;
        scene.told(drawn, constants);
        let list = scene.lists.recorded(|list| {
            scene.drawn(list, image, drawn, constants);
            scene.seen_as_it_is(list);
            if self.by_the_engine && image == *MISSED.start() {
                crate::submission::list::host_list(list).expect("its host list").note_goes_only_once();
            }
        });
        self.sent.set(self.sent.get() + 1);
        call(scene.images.queue, 10, [1, at(&[list])]);
        queued(scene.images.queue, 14, [scene.images.fence as u64, self.sent.get()]);
    }

    fn shows(&self) -> Vec<u64> {
        let before = self.screen.presents();
        self.scene.images.shows(self.scene.seen);
        let mut patience = Patience::begins();
        while !dlssfg::idle() {
            assert!(!patience.is_lost(), "its pictures are not all shown");
            std::thread::sleep(Duration::from_millis(1));
        }
        waited(self.scene.images.fence, self.sent.get());
        let shown = self.screen.last(self.screen.presents() - before);
        shown.iter().map(|texels| summed(texels.iter().flatten().copied())).collect()
    }

    fn shows_through_a_runtime(&self, announced: usize) -> Vec<u64> {
        if self.by == By::IntelsRuntime {
            reflex::frame_built();
            reflex::tick_end();
            reflex::frame_posted(0);
            reflex::tick_begin();
            reflex::submit_begin();
            reflex::submit_end_before_pace();
        }
        self.scene.images.shows(self.scene.seen);
        waited(self.scene.images.fence, self.sent.get());
        xefg::on_card::pictures(announced).iter().map(|texels| summed(texels.iter().flatten().copied())).collect()
    }

    fn goes(&self, image: u64) -> Vec<u64> {
        SENT.store(image, Ordering::Relaxed);
        self.draws(image, if self.by_the_engine { Drawn::given(image) } else { Drawn::told(image) }, place_of(image));
        let mut seen = self.shows();
        if !self.by_the_engine && has_one_after(image) {
            self.draws(image, Drawn::drawn_by_the_title_after(image), place_of(image) + 2 * VECTORS);
            seen.extend(self.shows());
        }
        seen
    }
}

fn plays(role: &str) {
    let player = Player::new(of_role(role).expect("one of its roles"));
    let since = Instant::now();
    loop {
        player.gives_a_still_one();
        if player.shows().len() == player.of_an_image() {
            break;
        }
        assert!(since.elapsed() < TOO_LONG, "nothing is generated");
    }
    player.scene.begins();
    player.gives_a_still_one();
    let still = player.shows();
    let images = if player.by_the_engine { 2 } else { 1 };
    assert_eq!(still.len(), images * player.of_an_image(), "the first one, before anything moves");
    for image in 1..=LAST {
        let seen: Vec<_> = player.goes(image).iter().map(|sum| format!("{sum:016x}")).collect();
        println!("image {image}{SEEN}{}", seen.join(" then "));
    }
    crate::host::host().expect("a card").log_messages();
}

fn plays_through_a_runtime(by: By) {
    let player = Player::new((by, 1));
    let (still, announced, refuses) = match by {
        By::AmdsRuntime => (4, OF_AMD, &fsrswap::REFUSES_ONE_FOR_TEST),
        By::AmdsRuntimeAlone => (2, OF_AMD_ALONE, &fsrswap::REFUSES_ONE_FOR_TEST),
        _ => (2, OF_XESS, &xefg::REFUSES_ONE_FOR_TEST),
    };
    let waits_for_none = |when: &str| {
        assert!(!fsrswap::takes_the_middle() && !xefg::takes_the_middle(), "{when}: an image in the middle is waited for, and none comes");
    };
    let since = Instant::now();
    loop {
        player.gives_a_still_one();
        if player.shows_through_a_runtime(0).len() == player.of_an_image() {
            break;
        }
        assert!(since.elapsed() < TOO_LONG, "nothing is generated");
    }
    xefg::on_card::all_are_shown();
    waits_for_none("before anything moves");
    player.scene.begins();
    player.gives_a_still_one();
    println!("the still one: {} pictures", player.shows_through_a_runtime(still).len());
    for image in 1..=LAST {
        SENT.store(image, Ordering::Relaxed);
        player.draws(image, Drawn::given(image), place_of(image));
        refuses.store(image == REFUSED_AFTER, Ordering::Relaxed);
        let seen: Vec<_> = player.shows_through_a_runtime(announced[image as usize - 1]).iter().map(|sum| format!("{sum:016x}")).collect();
        println!("image {image}{SEEN}{}", seen.join(" then "));
        waits_for_none(&format!("after image {image}"));
    }
    crate::host::host().expect("a card").log_messages();
}

const OF_XESS: [usize; LAST as usize] = [1, 3, 4, 2, 1, 3, 2, 3];
const OF_AMD: [usize; LAST as usize] = [4, 4, 4, 2, 2, 4, 2, 4];
const OF_AMD_ALONE: [usize; LAST as usize] = [2; LAST as usize];

fn all_show_the_same<const N: usize>(test: &str, roles: [&str; N], each: usize) -> Option<[String; N]> {
    if let Some((role, _)) = role() {
        plays(&role);
        return None;
    }
    let told = told_by(&format!("upscaled::generated::{test}"), roles);
    let seen = told.each_ref().map(|told| told.lines().filter_map(|line| line.split_once(SEEN)).map(|(_, seen)| seen).collect::<Vec<_>>());
    let title = &seen[0];
    assert_eq!(title.len(), LAST as usize);
    for (image, seen) in (1..=LAST).zip(title) {
        let mut pictures: Vec<_> = seen.split(" then ").collect();
        assert_eq!(pictures.len(), if has_one_after(image) { 2 } else { 1 } * (1 + each), "image {image}");
        pictures.sort_unstable();
        pictures.dedup();
        assert_eq!(pictures.len(), seen.split(" then ").count(), "image {image}: nothing tells its pictures apart");
    }
    for (role, seen) in roles.iter().zip(&seen).skip(1) {
        assert_eq!(seen, title, "{role}");
    }
    told.iter().for_each(|told| without_a_fault(told));
    Some(told)
}

#[test]
fn each_image_and_the_one_in_the_middle_have_one_generated_before_them() {
    let [title, engine, thread, ..] = ROLES.map(|(name, ..)| name);
    all_show_the_same("each_image_and_the_one_in_the_middle_have_one_generated_before_them", [title, engine, thread], 1);
}

#[test]
fn the_one_in_the_middle_has_them_too_once_its_next_camera_could_come() {
    let [title, _, _, behind, ..] = ROLES.map(|(name, ..)| name);
    let test = "the_one_in_the_middle_has_them_too_once_its_next_camera_could_come";
    let Some([_, behind]) = all_show_the_same(test, [title, behind], 1) else { return };
    assert!(behind.contains("1 sent part by part, 0.0 of "), "it did not go behind the title's image, or before that was over");
}

#[test]
fn the_one_in_the_middle_has_them_too_after_a_last_look_at_the_mouse() {
    let [title, _, _, _, behind, ..] = ROLES.map(|(name, ..)| name);
    let test = "the_one_in_the_middle_has_them_too_after_a_last_look_at_the_mouse";
    let Some([_, behind]) = all_show_the_same(test, [title, behind], 1) else { return };
    let alone = crate::host::alone::SWITCH;
    if std::env::var(alone).is_ok_and(|ms| ms.trim() != "0") {
        println!("{alone}: not judged here: each list is waited for, so what is generated may be over before the image leaves");
        return;
    }
    assert!(behind.contains("; 1 of 1 looked at once more, "), "it never left before what is generated was over");
}

#[test]
fn each_image_and_the_one_in_the_middle_have_three_generated_before_them() {
    let [.., title, thread, _, _] = ROLES.map(|(name, ..)| name);
    all_show_the_same("each_image_and_the_one_in_the_middle_have_three_generated_before_them", [title, thread], 3);
}

#[test]
fn each_image_and_the_one_in_the_middle_have_five_generated_before_them() {
    let [.., title, thread] = ROLES.map(|(name, ..)| name);
    all_show_the_same("each_image_and_the_one_in_the_middle_have_five_generated_before_them", [title, thread], 5);
}

#[test]
fn intels_runtime_generates_before_the_one_in_the_middle_too_and_goes_on_after_one_missed_or_refused() {
    const NAME: &str = "intels_runtime_generates_before_the_one_in_the_middle_too_and_goes_on_after_one_missed_or_refused";
    generated_by_a_runtime(NAME, THROUGH_XESS, OF_XESS, r"xess\libxess_fg.dll");
}

#[test]
fn amds_runtime_generates_before_the_one_in_the_middle_too_and_goes_on_after_one_missed_or_refused() {
    const NAME: &str = "amds_runtime_generates_before_the_one_in_the_middle_too_and_goes_on_after_one_missed_or_refused";
    generated_by_a_runtime(NAME, THROUGH_AMD, OF_AMD, r"fsr\amd_fidelityfx_framegeneration_dx12.dll");
}

#[test]
fn amds_runtime_waits_for_no_image_in_the_middle_while_none_may_come() {
    const NAME: &str = "amds_runtime_waits_for_no_image_in_the_middle_while_none_may_come";
    if role().is_some() {
        return plays_through_a_runtime(By::AmdsRuntimeAlone);
    }
    if !in_the_tree(r"fsr\amd_fidelityfx_framegeneration_dx12.dll") {
        return;
    }
    let [told] = told_by(&format!("upscaled::generated::{NAME}"), [THROUGH_AMD_ALONE]);
    println!("{told}");
    let shown: Vec<_> = told.lines().filter_map(|line| line.split_once(SEEN)).map(|(_, seen)| seen.split(" then ").count()).collect();
    assert_eq!(shown, OF_AMD_ALONE);
    without_a_fault(&told);
}

fn in_the_tree(file: &str) -> bool {
    let there = of_the_tree(file).is_some_and(|file| file.is_file());
    if !there {
        println!("what this runtime shows is not looked at: no bin/native/{} in the tree of CARGO_MANIFEST_DIR", file.replace('\\', "/"));
    }
    there
}

fn generated_by_a_runtime(test: &str, through: &str, announced: [usize; LAST as usize], file: &str) {
    if let Some((role, _)) = role() {
        let by = of_role(&role).expect("one of its roles").0;
        if by.a_runtime() { plays_through_a_runtime(by) } else { plays(&role) }
        return;
    }
    if !in_the_tree(file) {
        return;
    }
    let told = told_by(&format!("upscaled::generated::{test}"), [ROLES[0].0, through]);
    let [title, runtime] = told.each_ref().map(|told| {
        let images = told.lines().filter_map(|line| line.split_once(SEEN));
        images.map(|(_, seen)| seen.split(" then ").collect::<Vec<_>>()).collect::<Vec<_>>()
    });
    println!("{}", told[1]);
    assert_eq!([title.len(), runtime.len()], [LAST as usize; 2]);
    for (image, (title, shown)) in (1..=LAST).zip(title.iter().zip(&runtime)) {
        assert_eq!(shown.len(), announced[image as usize - 1], "image {image}: {shown:?}");
        let own: Vec<_> = title.iter().skip(1).step_by(2).filter(|own| shown.contains(own)).collect();
        let expected = shown.len().div_ceil(2);
        assert_eq!(own.len(), expected, "image {image}: {shown:?} of {title:?}");
        assert_eq!(shown.last(), own.last().copied(), "image {image}: its own comes last");
    }
    told.iter().for_each(|told| without_a_fault(told));
}
