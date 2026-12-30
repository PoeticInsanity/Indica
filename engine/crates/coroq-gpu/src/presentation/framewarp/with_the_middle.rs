// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::card_tests::{Bench, HAND, SIZE, TURNED_AT, decor, hand, in_the_sign, looked_at, packed, taken_at, unpacked};
use super::input;
use super::pose::tests::yaw_view;
use super::warp::READ;
use crate::diag::card_time::costs::errors;
use crate::host::middle::{self, Around, Guides};
use crate::host::{Host, PresentQueue, Screen, references, transition};
use crate::presentation::between::CameraStep;
use crate::presentation::display::Layout;
use crate::presentation::framegen::dlssfg::{self, Camera};
use crate::presentation::framegen::{hudless, trace};
use crate::presentation::upscale::{dlss, ngx_for_test};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};
use crate::textures::resource::HostTexture;

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R10G10B10A2_UNORM;
const COMMON: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;
const EVERY_US: u64 = 33_333;
const SHOWN_AFTER_US: u64 = 45_000;
const SOONER_US: u64 = 4_000;
const IMAGES: u64 = 14;
const SETTLED: usize = 5;
const STUCK: Duration = Duration::from_secs(20);
const THE_GENERATOR_DIMS_BY: f64 = 0.75;
const SWITCHES: [&str; 4] = ["COROQ_MIDDLE_IMAGE", "COROQ_MIDDLE_IMAGE_RAYS", "COROQ_MIDDLE_IMAGE_GENERATED", "COROQ_D3D12_DEBUG"];

static STOOD: AtomicU64 = AtomicU64::new(0);
static GOES_ON_BY: AtomicU64 = AtomicU64::new(0);
static TAKEN: AtomicU64 = AtomicU64::new(0);
static FIRST_PERSON: AtomicBool = AtomicBool::new(false);

fn until<T>(what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        if let Some(found) = there() {
            return found;
        }
        assert!(since.elapsed() < STUCK, "{what}: not in {:?}", since.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[derive(Clone, Copy)]
struct Part {
    from_us: u64,
    first: u64,
    degrees_a_second: f64,
}

impl Part {
    fn chosen_at(&self, image: u64) -> u64 {
        TURNED_AT + self.from_us + (image - self.first) * EVERY_US
    }

    fn yaw(&self, image: u64) -> f64 {
        taken_at(self.chosen_at(image))
    }

    fn chooses(&self, image: u64) {
        for at in [&STOOD, &TAKEN] {
            at.store(self.chosen_at(image), Relaxed);
        }
        middle::title_clock_moved(EVERY_US as f32 / 1e6);
        middle::image_built(image);
        let [right, up, back, place] = yaw_view(self.yaw(image)).to_world.map(|[x, y, z, _]| [x, y, z].map(|v| v as f32));
        middle::title_chose_its_camera([right, up, back], place, None);
    }
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    own: f64,
    shown: f64,
}

struct Title {
    host: &'static Host,
    screen: Screen,
    picture: Arc<HostTexture>,
    depth: ID3D12Resource,
    fence: ID3D12Fence,
    sent: Vec<Bench<'static>>,
    generated: u32,
    one_before: bool,
    presented: u32,
    turned_to: f64,
    left_as_drawn: bool,
}

impl Title {
    fn new(generated: u32) -> Title {
        if generated > 0 {
            crate::platform::scheduled_for_test();
            ngx_for_test::takes_the_place_of_nvidias();
            ngx_for_test::offers_to_generate(generated);
        }
        crate::host::install_warp();
        crate::presentation::keep_alive::off_for_test();
        let host = crate::host::host().expect("the software card");
        if generated > 0 {
            dlss::ask_upscaler(Some(dlss::DLSS));
            dlss::taken_for_test(dlss::DLSS);
            dlssfg::ask_generator(Some(1));
            dlssfg::ask(generated);
            dlssfg::prepare().iter().for_each(|line| println!("{line}"));
        }
        let picture = super::warp::texture(SIZE, FORMAT, false, COMMON).expect("a picture");
        let picture = Arc::new(HostTexture::own(picture, COMMON.0 as u32));
        let fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        let mut bench = Bench::new(host);
        let depth = bench.picture(&vec![0; (SIZE[0] * SIZE[1]) as usize], DXGI_FORMAT_R32_FLOAT);
        let screen = Screen::holding(host, SIZE, (2 * (1 + generated)).max(4), FORMAT);
        let presented = screen.presents();
        let mut title = Title { host, screen, picture, depth, fence, sent: Vec::new(), generated, one_before: false, presented, turned_to: 0.0, left_as_drawn: false };
        title.sends(bench);
        title
    }

    fn sends(&mut self, bench: Bench<'static>) {
        unsafe { bench.list.Close() }.expect("closed");
        self.sent.push(bench);
        let sent = self.sent.last().expect("a list");
        drop(self.host.run_for_present(&sent.list, &self.fence, self.sent.len() as u64).expect("sent"));
    }

    fn landed(&self) {
        until("the title's lists", || (unsafe { self.fence.GetCompletedValue() } >= self.sent.len() as u64).then_some(()));
    }

    fn draws(&mut self, without_the_sign: &hudless::Picture, yaw: f64) {
        let mut bench = Bench::new(self.host);
        let drawn = decor(yaw);
        let signed = drawn.iter().enumerate().map(|(n, &texel)| if in_the_sign(n) { [1.0; 3] } else { texel }).collect();
        for (to, rest, picture) in [(&without_the_sign.texture, hudless::REST, &drawn), (&self.picture.texture, COMMON, &signed)] {
            let from = bench.picture(&packed(picture, FORMAT), FORMAT);
            bench.holds(to);
            unsafe {
                bench.list.ResourceBarrier(&[
                    transition(&from, READ, D3D12_RESOURCE_STATE_COPY_SOURCE),
                    transition(to, rest, D3D12_RESOURCE_STATE_COPY_DEST),
                ]);
                bench.list.CopyResource(to, &from);
                bench.list.ResourceBarrier(&[transition(to, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
            }
        }
        self.sends(bench);
    }

    fn draws_its_own(&mut self, yaw: f64) -> Arc<hudless::Picture> {
        let matrix = yaw_view(yaw).to_world.map(|row| row.map(|v| v as f32));
        let camera = Camera { matrix, near: 0.1, far: 1000.0, fov_degrees: 60.0, aspect: 16.0 / 9.0 };
        dlssfg::submit_for_warp(self.depth.clone(), SIZE, camera, input::sample());
        if self.generated == 0 && !input::wanted() {
            drop(hudless::take(&self.picture.texture, true, SIZE, FORMAT, "no one: Frame Warp is paused"));
        }
        let bare = until("a picture without the interface", || hudless::given_for_test(&self.picture.texture, SIZE, FORMAT));
        self.draws(&bare, yaw);
        bare
    }

    fn presents(&self, image: u64) -> bool {
        if self.generated == 0 {
            return self.host.present(&self.picture, &[], image).is_some();
        }
        self.gives(image, Around { one_before: self.one_before, one_after: true }, false)
    }

    fn gives(&self, image: u64, around: Around, read_now: bool) -> bool {
        let mut trace = trace::Frame::begin(image, SIZE, FORMAT.0, 0);
        (trace.around, trace.read_now) = (around, read_now);
        let formats = (FORMAT, FORMAT);
        dlssfg::present(self.host, &self.screen.swap_chain(), (&self.picture, None), &[], SIZE, Layout::whole(SIZE), formats, &mut trace)
    }

    fn presents_the_middle(&self, image: u64, guides: &Guides) -> bool {
        if self.generated == 0 {
            self.host.present_middle(&self.picture, &[], image, guides)
        } else {
            dlssfg::present_middle(self.host, &self.picture, &[], guides).is_ok()
        }
    }

    fn of_an_image(&self) -> u32 {
        1 + self.generated
    }

    fn all_are_shown(&mut self) -> bool {
        until("its pictures on the screen", || dlssfg::idle().then_some(()));
        let before = std::mem::replace(&mut self.presented, self.screen.presents());
        self.presented - before == self.of_an_image()
    }

    fn starts(&mut self) {
        if self.generated > 0 {
            until("the first generated picture", || {
                drop(self.draws_its_own(0.0));
                (self.presents(0) && self.all_are_shown()).then_some(())
            });
        }
    }

    fn on_the_screen(&mut self, own: f64) -> Vec<Seen> {
        assert!(self.all_are_shown(), "each image is shown with those generated before it");
        let from = std::mem::replace(&mut self.turned_to, own);
        let of_an_image = self.of_an_image();
        let left_as_drawn = self.left_as_drawn;
        let seen = |(nth, texels): (u32, Vec<[u8; 4]>)| {
            let the_sign_stays = texels.iter().enumerate().filter(|(n, _)| in_the_sign(*n)).all(|(_, &texel)| texel == [255; 4]);
            let by_the_generator = left_as_drawn && nth < of_an_image;
            assert!(the_sign_stays || by_the_generator, "the interface does not move with the scene, picture {nth} of {of_an_image}");
            let words: Vec<u32> = texels.into_iter().map(u32::from_le_bytes).collect();
            let mut picture = unpacked(&words, FORMAT);
            if nth < of_an_image {
                picture.iter_mut().flatten().for_each(|part| *part /= THE_GENERATOR_DIMS_BY);
            }
            let own = from + (own - from) * f64::from(nth) / f64::from(of_an_image);
            Seen { own: own.to_degrees(), shown: looked_at(&picture).0 }
        };
        (1..).zip(self.screen.last(of_an_image)).map(seen).collect()
    }

    fn step(&mut self, part: &Part, image: u64) -> (Vec<Seen>, Vec<Seen>) {
        let yaws = [image, image + 1].map(|image| part.yaw(image));
        part.chooses(image + 1);
        let at = part.chosen_at(image) + SHOWN_AFTER_US;
        STOOD.store(at - 10_000, Relaxed);
        let bare = self.draws_its_own(yaws[0]);
        STOOD.store(at, Relaxed);
        middle::image_presented(image);
        assert!(self.presents(image));
        let title = self.on_the_screen(yaws[0]);
        middle::again(None);
        let half = (yaws[1] - yaws[0]) / 2.0;
        self.draws(&bare, yaws[0] + half);
        drop(bare);
        let sooner = if self.generated == 0 { SOONER_US } else { 0 };
        STOOD.store(at + EVERY_US / 2 - sooner, Relaxed);
        let (sin, cos) = half.sin_cos();
        let turned = [[cos, -sin, 0.0], [sin, cos, 0.0], [0.0, 0.0, 1.0]];
        let guides = Guides::for_test(CameraStep { turned, ..CameraStep::NONE });
        self.one_before = self.presents_the_middle(image, &guides);
        let middle = if self.one_before { self.on_the_screen(yaws[0] + half) } else { Vec::new() };
        (title, middle)
    }
}

fn started(generated: u32) -> Title {
    input::set_input_source(|| {
        let first_person = FIRST_PERSON.load(Relaxed);
        input::Input { first_person, ..hand(STOOD.fetch_add(GOES_ON_BY.load(Relaxed), Relaxed), TAKEN.load(Relaxed)) }
    });
    dlssfg::set_camera_source(|| None);
    let mut title = Title::new(generated);
    super::set_setting(true);
    while !super::ahead::ready() {
        std::thread::sleep(Duration::from_millis(4));
    }
    title.starts();
    title
}

fn shown_as_the_camera_turns(asked: bool, generated: u32) {
    let mut title = started(generated);
    let of_a_step = 2 * u64::from(title.of_an_image());
    GOES_ON_BY.store(if generated == 0 { 0 } else { EVERY_US / of_a_step }, Relaxed);
    let mut first = 1;
    for (from_us, degrees_a_second, least) in [(100_000, 40.0, 0.4), (2_000_000, 8.0, 0.2)] {
        HAND.store(f64::to_bits(f64::to_radians(degrees_a_second)), Relaxed);
        let part = Part { from_us, first, degrees_a_second };
        part.chooses(first);
        let steps: Vec<_> = (first..first + IMAGES).map(|image| title.step(&part, image)).collect();
        first += IMAGES + 1;
        if !asked {
            assert!(steps.iter().skip(1).all(|(_, middle)| middle.is_empty()), "Frame Warp moves the title's images: {steps:?}");
            continue;
        }
        let even = part.degrees_a_second * EVERY_US as f64 / 1e6 / of_a_step as f64;
        assert!(steps.iter().all(|(_, middle)| !middle.is_empty()), "an image in the middle after each: {steps:?}");
        let settled: Vec<Seen> = steps.into_iter().skip(SETTLED).flat_map(|(title, middle)| [title, middle]).flatten().collect();
        let each: Vec<f64> = settled.windows(2).map(|two| (two[1].shown - two[0].shown) / even).collect();
        let nearer: Vec<f64> = settled.iter().map(|one| one.shown - one.own).collect();
        println!("{generated} generated, {degrees_a_second:.0} degrees a second: steps {each:.2?}, nearer to the hand by {nearer:.2?} degrees");
        assert!(each.iter().all(|step| (0.75..=1.25).contains(step)), "{each:.2?}");
        assert!(nearer.iter().all(|&by| by > least), "{nearer:.2?}");
    }
    title.landed();
    match title.host.device.cast::<ID3D12InfoQueue>() {
        Ok(messages) => assert_eq!(errors(&messages), [""; 0], "what Direct3D's own checks say"),
        Err(_) => println!("no debug layer on this PC"),
    }
}

#[test]
fn the_images_in_the_middle_turn_on_the_same_way_as_the_title_s() {
    const NAME: &str = "the_images_in_the_middle_turn_on_the_same_way_as_the_title_s";
    if is_the_child() {
        return shown_as_the_camera_turns(true, 0);
    }
    in_a_process_with(module_path!(), NAME, true, &SWITCHES.map(|switch| (switch, "1")));
}

#[test]
fn unless_it_is_asked_for_none_is_shown_between_two_that_frame_warp_turns() {
    const NAME: &str = "unless_it_is_asked_for_none_is_shown_between_two_that_frame_warp_turns";
    if is_the_child() {
        return shown_as_the_camera_turns(false, 0);
    }
    in_a_process_with(module_path!(), NAME, true, &SWITCHES.map(|switch| (switch, if switch.ends_with("GENERATED") { "0" } else { "1" })));
}

fn with_generated_ones(name: &str, generated: u32) {
    if is_the_child() {
        return shown_as_the_camera_turns(true, generated);
    }
    let switches = SWITCHES.map(|switch| (switch, "1"));
    in_a_process_with(module_path!(), name, true, &[&switches[..], &[("COROQ_FG_PRESENT_QUEUE", "1"), ("COROQ_FG_HISTORY_BREAKS", "0")]].concat());
}

#[test]
fn one_picture_generated_before_each_image_turns_on_the_same_way() {
    with_generated_ones("one_picture_generated_before_each_image_turns_on_the_same_way", 1);
}

#[test]
fn three_pictures_generated_before_each_image_turn_on_the_same_way() {
    with_generated_ones("three_pictures_generated_before_each_image_turn_on_the_same_way", 3);
}

fn left_as_drawn(name: &str, generated: u32) {
    if !is_the_child() {
        let switches = SWITCHES.map(|switch| (switch, "1"));
        let more = [("COROQ_FRAME_WARP_THIRD_PERSON", "0"), ("COROQ_FG_PRESENT_QUEUE", "1"), ("COROQ_FG_HISTORY_BREAKS", "0")];
        return in_a_process_with(module_path!(), name, true, &[&switches[..], &more].concat());
    }
    let mut title = started(generated);
    title.left_as_drawn = true;
    HAND.store(f64::to_bits(f64::to_radians(40.0)), Relaxed);
    let part = Part { from_us: 100_000, first: 1, degrees_a_second: 40.0 };
    part.chooses(1);
    let steps: Vec<_> = (1..=IMAGES).map(|image| title.step(&part, image)).collect();
    let away: Vec<f64> = steps.into_iter().flat_map(|(title, middle)| [title, middle]).flatten().map(|one| one.shown - one.own).collect();
    println!("{generated} generated: {} pictures shown, away from where they were drawn by {away:.3?} degrees", away.len());
    assert!(away.iter().all(|by| by.abs() < 0.05), "{away:.3?}");
    assert_eq!(super::standing().word(), "third_person");
    title.landed();
}

#[test]
fn in_third_person_the_title_s_images_are_shown_as_they_were_drawn() {
    left_as_drawn("in_third_person_the_title_s_images_are_shown_as_they_were_drawn", 0);
}

#[test]
fn in_third_person_the_generated_ones_too_are_shown_as_they_were_made() {
    left_as_drawn("in_third_person_the_generated_ones_too_are_shown_as_they_were_made", 1);
}

#[test]
fn paused_in_third_person_it_keeps_no_other_from_the_image() {
    const NAME: &str = "paused_in_third_person_it_keeps_no_other_from_the_image";
    if !is_the_child() {
        let switches = SWITCHES.map(|switch| (switch, if switch.ends_with("GENERATED") { "0" } else { "1" }));
        return in_a_process_with(module_path!(), NAME, true, &[&switches[..], &[("COROQ_FRAME_WARP_THIRD_PERSON", "0")]].concat());
    }
    let mut title = started(0);
    title.left_as_drawn = true;
    HAND.store(f64::to_bits(f64::to_radians(40.0)), Relaxed);
    let part = Part { from_us: 100_000, first: 1, degrees_a_second: 40.0 };
    part.chooses(1);
    let kept_from_it = || crate::host::middle_image_refused() == Some(crate::host::MiddleImageRefused::FrameWarp);
    let mut image = 0;
    for first_person in [false, true, false] {
        FIRST_PERSON.store(first_person, Relaxed);
        for nth in 0..4 {
            image += 1;
            let (_, middle) = title.step(&part, image);
            let state = (super::moves_images(), input::wanted(), kept_from_it());
            assert_eq!(super::rests_in_third_person(), !first_person, "first person {first_person}, image {nth}");
            println!("first person {first_person}, image {nth}: {state:?}, {} in the middle, {}", middle.len(), super::standing().word());
            if nth > 1 {
                assert_eq!(state, (first_person, first_person, first_person), "first person {first_person}, image {nth}");
                assert_eq!(middle.is_empty(), first_person, "first person {first_person}, image {nth}");
                assert_eq!(super::standing().word() == "third_person", !first_person);
            }
        }
    }
    super::set_setting(false);
    assert!(!super::rests_in_third_person(), "turned off, it rests no more");
    title.landed();
}

#[test]
fn the_depth_a_picture_is_turned_by_stays_until_the_picture_has_left() {
    const NAME: &str = "the_depth_a_picture_is_turned_by_stays_until_the_picture_has_left";
    if !is_the_child() {
        let switches = [("COROQ_MIDDLE_IMAGE", "0"), ("COROQ_FG_PRESENT_QUEUE", "1"), ("COROQ_FG_HISTORY_BREAKS", "0")];
        return in_a_process_with(module_path!(), NAME, true, &switches);
    }
    let mut title = started(1);
    let depth = super::warp::texture(SIZE, DXGI_FORMAT_R32_FLOAT, false, READ).expect("a depth");
    let of_the_screen = PresentQueue::for_test(title.host);
    until("the pictures before it have left", || (of_the_screen.completed() >= of_the_screen.last()).then_some(()));
    let screen: ID3D12Fence = unsafe { title.host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    unsafe { of_the_screen.queue.Wait(&screen, 1) }.expect("a screen that takes no picture");
    let before = std::mem::replace(&mut title.depth, depth.clone());
    drop(title.draws_its_own(0.0));
    title.depth = before;
    let sent = of_the_screen.last();
    assert!(title.gives(1, Around::default(), false), "it is shown with a generated one before it");
    assert!(references(&depth) > 1, "its pictures are turned by the depth");
    assert!(!title.gives(2, Around::default(), true), "the next one goes to the window alone");
    title.sends(Bench::new(title.host));
    title.landed();
    assert!(!title.gives(3, Around::default(), true), "nor the one after, once the title's own queue has done its work");
    assert!(of_the_screen.last() > sent && of_the_screen.completed() == sent, "the turned pictures wait for the screen");
    assert!(references(&depth) > 1, "the card has yet to read the depth");
    unsafe { screen.Signal(1) }.expect("the screen takes them");
    until("the depth is let go of", || {
        assert!(!title.gives(4, Around::default(), true));
        (references(&depth) == 1).then_some(())
    });
    title.landed();
}
