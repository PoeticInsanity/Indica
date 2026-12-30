// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port for IndicaFX on the neural picture (source
// stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use std::path::PathBuf;
use std::sync::atomic::Ordering::Release;

use super::super::super::{late, pairs};
use super::*;
use crate::diag::turns;
use crate::presentation::upscale::nr::{self, Choices, Mode};
use crate::presentation::upscale::{dlss, ngx_for_test as ngx};
use crate::submission::barriers::{ACCESS_COPY_SOURCE, bracket, record_textures};
use crate::submission::queue::host_queues::GRAPHICS;

const ASYNC: &str = "COROQ_NR_ASYNC";
const TURNS: &str = "COROQ_TURNS";
const STORY: &str = "COROQ_TEST_NR_STORY";
/// With IndicaFX on DLSS 5's picture; it waits for the model, so nothing is held back.
const CANDY: &str = "COROQ_TEST_CANDY";
const NO_MODEL: &str = "no model on a compute queue";
const MODEL_REFUSED: &str = "an evaluation of the model refused";
const GENERATION_REFUSED: &str = "a generation refused";
const SMALLER: [u32; 2] = [512, 288];
const IN_USE: u32 = 3;
const EACH: u32 = 3;
const ON: Choices = Choices { mode: Mode::On, ..Choices::DEFAULT };

struct Played {
    title: Title,
    guides: [ID3D12Resource; 2],
    plane: Arc<HostTexture>,
    screen: ID3D12Resource,
    serial: u64,
    n: u32,
    holds: bool,
    with_a_plane: bool,
    held: bool,
    tells: Option<u32>,
    generated: bool,
    chapters: u32,
    beside: u32,
}

fn dim(x: i32, y: i32) -> u32 {
    if interface(x, y) { 0x8000_0000 | grain(x, y) * 0x0001_0101 } else { 0 }
}

impl Played {
    fn new(host: &'static Host, [width, height]: [u32; 2]) -> Played {
        let size = [width, height];
        let title = Title::new(host, size, size.map(|side| side / 2));
        let made = |size, format, state| texture(&flat(size, format), state).expect("a texture");
        Played {
            guides: [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT].map(|format| made(title.render, format, INPUT_REST)),
            plane: Arc::new(HostTexture::own(made(size, FORMAT, COMMON), COMMON.0 as u32)),
            screen: made(size, FORMAT, PICTURE_REST),
            title,
            serial: 0,
            n: 0,
            holds: false,
            with_a_plane: true,
            held: false,
            tells: None,
            generated: false,
            chapters: 0,
            beside: 0,
        }
    }

    fn draws(&mut self, reset: bool) {
        self.n += 1;
        self.serial += 1;
        let (title, n) = (&mut self.title, self.n);
        let (shown, before) = (title.shown[n as usize % 2].clone(), title.shown[(n as usize + 1) % 2].clone());
        let ([depth_of, vectors_of], plane) = (self.guides.clone(), self.plane.clone());
        let moved = STEP * n as i32;
        title.writes(&[(&before.texture, COMMON, &noise), (&depth_of, INPUT_REST, &noise), (&vectors_of, INPUT_REST, &noise)]);
        title.writes(&[
            (&shown.texture, COMMON, &|x, y| world(x - moved, y)),
            (&plane.texture, COMMON, &|x, y| dim(x, y + moved)),
            (&depth_of, INPUT_REST, &|x, y| depth(x, y + moved)),
            (&vectors_of, INPUT_REST, &vectors),
        ]);
        let epoch = INPUT_EPOCH.load(Acquire);
        let copies = input_copies(epoch, &depth_of, &vectors_of).expect("copies of the guides");
        let inputs = Inputs { copies: copies.clone(), serial: self.serial, nr_epoch: nr::epoch(), reset, ..title.inputs() };
        let list = (0x1000 + 0x10 * self.serial as usize) as This;
        pending_inputs(list, Some(inputs), epoch);
        pairs::about_to_submit(title.host, &[list], GRAPHICS);
        title.sends(|list| {
            let both = [(&copies.depth, &depth_of), (&copies.vectors, &vectors_of)];
            for (to, from) in both {
                unsafe {
                    list.ResourceBarrier(&[
                        transition(to, INPUT_REST, D3D12_RESOURCE_STATE_COPY_DEST),
                        transition(from, INPUT_REST, D3D12_RESOURCE_STATE_COPY_SOURCE),
                    ]);
                    list.CopyResource(to, from);
                    list.ResourceBarrier(&[
                        transition(to, D3D12_RESOURCE_STATE_COPY_DEST, INPUT_REST),
                        transition(from, D3D12_RESOURCE_STATE_COPY_SOURCE, INPUT_REST),
                    ]);
                }
            }
            both.into_iter().flat_map(|(to, from)| [to.clone(), from.clone()]).collect()
        });
        submitted(&[list]);
    }

    fn shows(&mut self) -> bool {
        turns::next_frame();
        let (title, n) = (&mut self.title, self.n);
        let (host, size) = (title.host, title.size);
        let queue = own_queue::compute_made().filter(|_| self.holds);
        title.gated += 1;
        if let Some(queue) = queue {
            queue.holds_until(&title.gate, title.gated);
        }
        let shown = title.shown[n as usize % 2].clone();
        let neural = nr::present(host, &shown, size, FORMAT);
        let made = neural.is_some();
        let enhanced = nr::candy::present(host, &shown, neural, size, FORMAT);
        let answer = enhanced.as_ref().and_then(|enhanced| enhanced.after.clone());
        let picture = enhanced.as_ref().map_or(&shown, |enhanced| &enhanced.picture).clone();
        let over: Vec<Over> = Some((&self.plane, FORMAT)).into_iter().filter(|_| self.with_a_plane).collect();
        let mut trace = trace::Frame::begin(n.into(), size, FORMAT.0, 0);
        let window = Layout::whole(size);
        self.generated = present(host, &title.chain, (&picture, answer.as_ref()), &over, size, window, (FORMAT, FORMAT), &mut trace);
        if !self.generated {
            if let Some((fence, value)) = &answer {
                host.queue_after(GRAPHICS, fence, *value);
            }
            let screen = self.screen.clone();
            title.sends(|list| {
                let (read, unread) = bracket(&picture, ACCESS_COPY_SOURCE);
                record_textures(list, &read);
                unsafe {
                    list.ResourceBarrier(&[transition(&screen, PICTURE_REST, D3D12_RESOURCE_STATE_COPY_DEST)]);
                    list.CopyResource(&screen, &picture.texture);
                    list.ResourceBarrier(&[transition(&screen, D3D12_RESOURCE_STATE_COPY_DEST, PICTURE_REST)]);
                }
                record_textures(list, &unread);
                vec![screen, picture.texture.clone()]
            });
        }
        self.held = queue.is_some() && self.generated && answer.is_some() && !late::is_refused();
        if !self.held {
            self.goes_on();
        }
        made
    }

    fn goes_on(&self) {
        unsafe { self.title.gate.Signal(self.title.gated) }.expect("the compute queue goes on");
    }

    fn ends_the_last(&mut self) {
        self.title.landed();
        if std::mem::take(&mut self.held) {
            let made = held(&PRESENTING).as_ref().is_some_and(finished);
            assert!(!made, "before picture {}: DLSS 5 was held back, and the generated picture that follows it was made", self.n);
            self.beside += 1;
            self.goes_on();
        }
    }

    fn told(&mut self) {
        let Some(n) = self.tells.take() else { return };
        let read = if self.generated {
            self.title.settled();
            let pictures = held(&PRESENTING).as_ref().and_then(|p| p.pictures.clone()).expect("the pictures");
            let over = pictures.over.first().map(|(plane, _)| (plane.clone(), OVER_REST));
            let two = [&pictures.kept, &pictures.generated[0]].map(|picture| (picture.clone(), PICTURE_REST));
            two.into_iter().chain(over).collect()
        } else {
            vec![(self.screen.clone(), PICTURE_REST)]
        };
        let digests: Vec<String> = self.digests(&read).iter().map(|digest| format!("{digest:016x}")).collect();
        println!("picture {n:03}: {} {}", if self.generated { "generated" } else { "the title's" }, digests.join(" "));
    }

    fn digests(&mut self, read: &[(ID3D12Resource, D3D12_RESOURCE_STATES)]) -> Vec<u64> {
        let source = D3D12_RESOURCE_STATE_COPY_SOURCE;
        let device = &self.title.host.device.clone();
        let copies: Vec<_> =
            read.iter().map(|(p, _)| snaps::read_back_buffer(device, &crate::host::desc_of(p)).expect("a copy")).collect();
        self.title.sends(|list| {
            for ((picture, rest), (copy, place)) in read.iter().zip(&copies) {
                unsafe {
                    if *rest != PICTURE_REST {
                        list.ResourceBarrier(&[transition(picture, *rest, source)]);
                    }
                    snaps::record_copy(list, picture, copy, *place);
                    if *rest != PICTURE_REST {
                        list.ResourceBarrier(&[transition(picture, source, *rest)]);
                    }
                }
            }
            read.iter().map(|(picture, _)| picture.clone()).collect()
        });
        self.title.landed();
        let of_a_copy = |(copy, place): &(ID3D12Resource, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)| unsafe {
            let mut at = std::ptr::null_mut();
            copy.Map(0, None, Some(&mut at)).expect("mapped");
            let mut hasher = DefaultHasher::new();
            for row in 0..place.Footprint.Height {
                let row = at.byte_add((row * place.Footprint.RowPitch) as usize).cast::<u8>();
                hasher.write(std::slice::from_raw_parts(row, 4 * place.Footprint.Width as usize));
            }
            hasher.finish()
        };
        copies.iter().map(of_a_copy).collect()
    }

    fn frame(&mut self, reset: bool, tells: bool) -> bool {
        self.draws(reset);
        self.ends_the_last();
        self.told();
        let enhanced = self.shows();
        self.tells = tells.then_some(self.n);
        enhanced
    }

    fn until_in_use(&mut self, enhanced: bool, generated: bool) {
        self.holds = false;
        let (mut seen, host, size) = (0, self.title.host, self.title.size);
        let since = Instant::now();
        while seen < IN_USE {
            assert!(since.elapsed() < STUCK / 3, "in use: {:?}, {:?}, {:?}", nr::report(), offered(), nr::serves(host, size));
            let shown = self.frame(true, false);
            let as_asked = shown == enhanced && self.generated == generated && (!enhanced || nr::serves(host, size));
            seen = if as_asked { seen + 1 } else { 0 };
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn chapter(&mut self, name: &str, choices: Choices, generates: bool) {
        nr::choose(choices);
        ask(u32::from(generates));
        self.until_in_use(choices.mode != Mode::Off, generates);
        self.told_apart(name, EACH);
    }

    fn told_apart(&mut self, name: &str, frames: u32) {
        println!("== {name}, {:?}", nr::report());
        self.chapters += 1;
        (self.n, self.holds) = (100 * self.chapters, true);
        for at in 0..frames {
            self.frame(at == 0, true);
        }
        self.ends_the_last();
        self.told();
    }

    fn resizes(&mut self, size: [u32; 2]) {
        self.ends_the_last();
        before_resize();
        PresentQueue::for_test(self.title.host).idle();
        let [width, height] = size;
        unsafe { self.title.chain.raw.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)) }
            .expect("nothing holds its buffers");
        let made = |size, format, state| texture(&flat(size, format), state).expect("a texture");
        let title = &mut self.title;
        (title.size, title.render) = (size, size.map(|side| side / 2));
        title.shown = std::array::from_fn(|_| Arc::new(HostTexture::own(made(size, FORMAT, COMMON), COMMON.0 as u32)));
        self.guides = [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT].map(|format| made(title.render, format, INPUT_REST));
        self.plane = Arc::new(HostTexture::own(made(size, FORMAT, COMMON), COMMON.0 as u32));
        self.screen = made(size, FORMAT, PICTURE_REST);
    }
}

static LEFT: AtomicBool = AtomicBool::new(false);

fn leaves() -> ! {
    LEFT.store(true, Release);
    loop {
        std::thread::park();
    }
}

fn closes_in_the_middle(played: Played) {
    let held_back = played.held;
    std::thread::spawn(|| -> () { crate::host::exit_with_gpu_idle(leaves) });
    std::thread::sleep(Duration::from_millis(300));
    assert!(!held_back || !LEFT.load(Acquire), "the game closed before DLSS 5 had ended");
    played.goes_on();
    until("the game closed", || LEFT.load(Acquire).then_some(()));
    unsafe { played.title.host.device.GetDeviceRemovedReason() }.expect("the card is still there");
    let faults = said::faults();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    std::mem::forget(played);
}

fn folder() -> PathBuf {
    std::env::temp_dir().join(format!("coroq-nr-beside-{}", std::process::id()))
}

fn plays() {
    crate::platform::scheduled_for_test();
    ngx::takes_the_place_of_nvidias();
    std::fs::create_dir_all(folder()).expect("a folder");
    nr::begin_run(folder().join("session"), "test");
    let host = card();
    if std::env::var_os(TURNS).is_some() {
        crate::overlay::bench::a_flight_for_test();
    }
    let story = std::env::var(STORY).unwrap_or_default();
    if story == NO_MODEL {
        ngx::no_model_on_compute();
    }
    set_camera_source(|| None);
    dlss::ask_upscaler(Some(dlss::DLSS));
    dlss::taken_for_test(dlss::DLSS);
    ask_generator(Some(1));
    prepare().iter().for_each(|line| println!("{line}"));
    assert!(can(Generator::Dlss), "{:?}", offered_by(Generator::Dlss));
    let mut played = Played::new(host, SIZE);
    if std::env::var_os(CANDY).is_some() {
        nr::candy::ask([(nr::candy::ENABLED, 1.0)]);
    }
    nr::choose(ON);
    ask(1);
    played.until_in_use(true, true);
    if story == MODEL_REFUSED {
        ngx::refuses_after(2, true);
    } else if story == GENERATION_REFUSED {
        ngx::refuses_after(2, false);
    }
    for _ in 0..2 * IN_USE {
        played.frame(true, false);
    }
    played.until_in_use(true, true);
    played.told_apart("DLSS 5 and a generated picture", ONE_BY_ONE);
    played.holds = false;
    for left in (0..IN_A_HURRY).rev() {
        played.frame(false, left == 0);
    }
    played.with_a_plane = false;
    played.chapter("no plane over the picture", ON, true);
    played.with_a_plane = true;
    played.chapter("without DLSS 5", Choices::DEFAULT, true);
    played.chapter("half the working size", Choices { scale: 0.5, ..ON }, true);
    played.holds = false;
    nr::choose(Choices { mode: Mode::Auto, ..Choices::DEFAULT });
    for _ in 0..4 * IN_USE {
        played.frame(false, false);
    }
    played.chapter("two passes", Choices { passes: 2, ..ON }, true);
    played.chapter("without a generated picture", ON, false);
    played.chapter("with it again", ON, true);
    played.resizes(SMALLER);
    played.chapter("a smaller window", ON, true);
    println!("beside: {} pictures, {:?} evaluated", played.beside, ngx::evaluated());
    played.holds = true;
    played.frame(false, false);
    closes_in_the_middle(played);
    let _ = std::fs::remove_dir_all(folder());
}

#[test]
#[ignore = "plays DLSS 5 and DLSS frame generation on the software card with a stand-in for NVIDIA's models, some minutes"]
fn dlss_5_beside_the_title_makes_the_pictures_of_the_graphics_queue() {
    if std::env::var_os(CHILD).is_some() {
        return plays();
    }
    let test = "dlss_5_beside_the_title_makes_the_pictures_of_the_graphics_queue";
    let arms: [(&str, &[(&str, &str)]); 7] = [
        ("0", &[]),
        ("1", &[]),
        ("1", &[(TURNS, "COROQ_NR_ASYNC:2f")]),
        ("1", &[(WAIT_SWITCH, "1"), ("COROQ_D3D12_GBV", "states")]),
        ("1", &[(STORY, NO_MODEL)]),
        ("1", &[(STORY, MODEL_REFUSED)]),
        ("1", &[(STORY, GENERATION_REFUSED)]),
    ];
    let seen = arms.map(|(on, more)| {
        let more = [&[(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (ASYNC, on)][..], more].concat();
        let (said, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", &more);
        let lines = |start: &str| said.lines().filter(|line| line.starts_with(start)).map(str::to_owned).collect::<Vec<_>>();
        (more, ended_well, lines("picture "), lines("beside: "))
    });
    let told = ONE_BY_ONE + 1 + 7 * EACH;
    assert_eq!(seen[0].2.len(), told as usize);
    for (more, ended_well, pictures, beside) in &seen {
        println!("{more:?}: {ended_well}, {beside:?}");
        assert!(ended_well, "{more:?}");
        assert_eq!(pictures, &seen[0].2, "{more:?}");
    }
    let beside = seen.each_ref().map(|(.., beside)| beside[0].split(' ').nth(1).and_then(|n| n.parse::<u32>().ok()).expect("a count"));
    if std::env::var_os(CANDY).is_some() {
        return assert_eq!(beside, [0; 7]);
    }
    let whole = ONE_BY_ONE + 5 * EACH;
    assert_eq!([beside[0], beside[1], beside[3], beside[4], beside[5], beside[6]], [0, whole, whole, 0, 0, 0]);
    assert!((1..whole).contains(&beside[2]), "{}", beside[2]);
}
