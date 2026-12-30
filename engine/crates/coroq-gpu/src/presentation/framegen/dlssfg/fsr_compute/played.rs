// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::hash::{DefaultHasher, Hasher};
use std::process::Command;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

use super::super::camera::BREAKS_SWITCH;
use super::super::card_pace::WAIT_SWITCH;
use super::super::*;
use super::SWITCH;
use crate::diag::snaps;
use crate::host::frame_time::Origin;
use crate::host::middle::Around;
use crate::host::{PresentQueue, own_queue};
use crate::memory::host_pools::Pool;
use crate::presentation::framegen::{hudless, trace};
use crate::textures::resource::HostTexture;

mod ahead;
mod cameras;
mod cuts;
mod delay;
mod driving;
mod first;
mod first_call;
mod kept;
mod later;
mod let_go;
mod long;
mod looks;
mod menu;
mod metering;
mod middles;
mod neural;
mod photo;
mod refused;
mod said;
mod speed;
mod turned;
mod waits;

use said::TOO_LATE;

const CHILD: &str = "COROQ_TEST_FSR_QUEUES";
const SOFTWARE: &str = "COROQ_D3D12_WARP";
const CARD: &str = "COROQ_PREFERRED_PCI";

const SIZE: [u32; 2] = [640, 360];
const RENDER: [u32; 2] = [320, 180];
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const COMMON: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;

const STEP: i32 = 4;
const ONE_BY_ONE: u32 = 8;
const IN_A_HURRY: u32 = 12;
const UP_TO_THE_RESIZE: u32 = 3;
const AFTER_IT: u32 = 4;
const WITH_A_PLANE: u32 = 4;
const STUCK: Duration = Duration::from_secs(100);

fn until<T>(what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        if let Some(found) = there() {
            return found;
        }
        assert!(since.elapsed() < STUCK / 2, "{what}: not in {:?}", since.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn grain(x: i32, y: i32) -> u32 {
    let mixed = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    (mixed ^ mixed >> 15).wrapping_mul(0xC2B2_AE3D) >> 26
}

fn world(x: i32, y: i32) -> u32 {
    let (tile, fine) = (grain(x.div_euclid(40), y.div_euclid(40)), grain(x.div_euclid(4), y.div_euclid(4)));
    u32::from_le_bytes([(2 * tile + fine) as u8, (90 + tile + fine) as u8, (200 - 2 * tile + fine / 2) as u8, 255])
}

fn interface(x: i32, y: i32) -> bool {
    (20..140).contains(&x) && (20..44).contains(&y)
}

fn depth(_: i32, y: i32) -> u32 {
    (0.02 + 0.0017 * (y % 180) as f32).to_bits()
}

fn vectors(_: i32, _: i32) -> u32 {
    const HALF_OF_MINUS_2: u32 = 0xC000;
    HALF_OF_MINUS_2
}

fn noise(x: i32, y: i32) -> u32 {
    grain(x, y) * 0x0101_0101
}

fn flat([width, height]: [u32; 2], format: DXGI_FORMAT) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    }
}

type Written<'a> = (&'a ID3D12Resource, D3D12_RESOURCE_STATES, &'a dyn Fn(i32, i32) -> u32);

struct Title {
    host: &'static Host,
    size: [u32; 2],
    render: [u32; 2],
    format: DXGI_FORMAT,
    world: fn(i32, i32) -> u32,
    ticks_per_ms: f64,
    chain: SwapChain,
    fence: ID3D12Fence,
    sent: u64,
    gate: ID3D12Fence,
    gated: u64,
    shown: [Arc<HostTexture>; 2],
    plane: Arc<HostTexture>,
    apart: bool,
    stands: f32,
    copies: Arc<InputCopies>,
    lists: Vec<(u64, (ID3D12CommandAllocator, ID3D12GraphicsCommandList, Vec<ID3D12Resource>))>,
}

impl Title {
    fn new(host: &'static Host, size: [u32; 2], render: [u32; 2]) -> Title {
        Title::shown_in(host, size, render, (FORMAT, DXGI_SWAP_EFFECT_FLIP_DISCARD))
    }

    fn shown_in(host: &'static Host, size: [u32; 2], render: [u32; 2], (format, effect): (DXGI_FORMAT, DXGI_SWAP_EFFECT)) -> Title {
        let queue = PresentQueue::for_test(host);
        let chain = DXGI_SWAP_CHAIN_DESC1 {
            Width: size[0],
            Height: size[1],
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 3,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: effect,
            ..Default::default()
        };
        let made = |size, format, state| texture(&flat(size, format), state).expect("a texture");
        let (depth, vectors) = (made(render, DXGI_FORMAT_R32_FLOAT, INPUT_REST), made(render, DXGI_FORMAT_R16G16_FLOAT, INPUT_REST));
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
            let chain = factory.CreateSwapChainForComposition(&queue.queue, &chain, None).expect("a swap chain without a window");
            Title {
                host,
                size,
                render,
                format,
                world,
                ticks_per_ms: queue.queue.GetTimestampFrequency().expect("the card's clock") as f64 / 1e3,
                chain: SwapChain::for_test(chain.cast().expect("a swap chain")),
                fence: host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                sent: 0,
                gate: host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence"),
                gated: 0,
                shown: std::array::from_fn(|_| Arc::new(HostTexture::own(made(size, format, COMMON), COMMON.0 as u32))),
                plane: Arc::new(HostTexture::own(made(size, FORMAT, COMMON), COMMON.0 as u32)),
                apart: false,
                stands: 0.0,
                copies: copies_for_test(1, [depth, vectors]),
                lists: Vec::new(),
            }
        }
    }

    fn sends(&mut self, record: impl FnOnce(&ID3D12GraphicsCommandList) -> Vec<ID3D12Resource>) {
        self.sends_as(Origin::Generation, record);
    }

    fn sends_as(&mut self, origin: Origin, record: impl FnOnce(&ID3D12GraphicsCommandList) -> Vec<ID3D12Resource>) {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let (allocator, list) = unsafe {
            let allocator: ID3D12CommandAllocator = self.host.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = self.host.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            (allocator, list)
        };
        let read = record(&list);
        unsafe { list.Close() }.expect("closed");
        self.sent += 1;
        match origin {
            Origin::Generation => drop(self.host.run_for_present(&list, &self.fence, self.sent).expect("sent")),
            _ => self.host.run_over_picture(origin, &list, &self.fence, self.sent).expect("sent"),
        }
        let ended = unsafe { self.fence.GetCompletedValue() };
        self.lists.retain(|(value, _)| *value > ended);
        self.lists.push((self.sent, (allocator, list, read)));
    }

    fn writes(&mut self, written: &[Written]) {
        let host = self.host;
        self.sends(|list| {
            let fill = |&(texture, rest, texel): &Written| unsafe {
                let desc = crate::host::desc_of(texture);
                let (mut place, mut bytes) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0);
                host.device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut place), None, None, Some(&mut bytes));
                let (upload, at) = host.upload_buffer(Pool::FrameGen, bytes).expect("an upload buffer");
                for (x, y) in (0..desc.Height).flat_map(|y| (0..desc.Width as u32).map(move |x| (x, y))) {
                    at.add((y * place.Footprint.RowPitch + 4 * x) as usize).cast::<u32>().write(texel(x as i32, y as i32));
                }
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&upload),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: place },
                };
                list.ResourceBarrier(&[transition(texture, rest, D3D12_RESOURCE_STATE_COPY_DEST)]);
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                list.ResourceBarrier(&[transition(texture, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
                [upload, texture.clone()]
            };
            written.iter().flat_map(fill).collect()
        });
    }

    fn landed(&self) {
        until("the title's lists", || (unsafe { self.fence.GetCompletedValue() } >= self.sent).then_some(()));
    }

    fn inputs(&self) -> Inputs {
        let mut matrix = camera::IDENTITY;
        matrix[3][0] = self.stands;
        Inputs {
            copies: self.copies.clone(),
            render: self.render,
            vectors_size: self.render,
            vectors_scale: [1.0; 2],
            jitter: [0.0; 2],
            reset: false,
            planes: [0.1, 1000.0],
            fov: 1.0,
            depth_inverted: true,
            vectors_jittered: false,
            vectors_at_output: false,
            camera: Some(Camera {
                matrix,
                near: 0.1,
                far: 1000.0,
                fov_degrees: 1f32.to_degrees(),
                aspect: self.size[0] as f32 / self.size[1] as f32,
            }),
            warp_input: None,
            serial: 0,
            nr_epoch: 0,
        }
    }

    fn starts(&mut self) {
        asked_for_fsr();
        until("the first frame", || {
            assert!(can(Generator::Fsr), "{:?}", offered_by(Generator::Fsr));
            self.frame(0, true).then_some(())
        });
    }

    fn ends(self) {
        ask(0);
        until("frame generation off", || {
            assert!(!self.presents(0));
            held(&PRESENTING).is_none().then_some(())
        });
        let host = self.host;
        self.landed();
        PresentQueue::for_test(host).idle();
        drop(self);
        unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
        let faults = said::faults();
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }

    fn over(&self) -> Option<Over<'_>> {
        self.apart.then_some((&self.plane, FORMAT))
    }

    fn presents(&self, n: u32) -> bool {
        self.presents_among(n, Around::default())
    }

    fn presents_among(&self, n: u32, around: Around) -> bool {
        let (shown, over, size) = (&self.shown[n as usize % 2], self.over(), self.size);
        let over = over.as_slice();
        let mut trace = trace::Frame::begin(n.into(), size, self.format.0, over.len());
        trace.around = around;
        present(self.host, &self.chain, (shown, None), over, size, Layout::whole(size), (self.format, self.format), &mut trace)
    }

    fn without_interface(&self, slot: usize) -> Arc<hudless::Picture> {
        until("a picture without the interface", || {
            if let Some(p) = held(&PRESENTING).as_mut() {
                p.let_go_run();
            }
            hudless::given_for_test(&self.shown[slot].texture, self.size, self.format)
        })
    }

    fn draws(&mut self, slot: usize, bare: Option<&hudless::Picture>, place: i32, vectors: &dyn Fn(i32, i32) -> u32) {
        let (shown, plane, copies) = (self.shown[slot].clone(), self.plane.clone(), self.copies.clone());
        let (moved, within, world) = (STEP * place, bare.is_some(), self.world);
        let whole = |x, y| if within && interface(x, y) { u32::MAX } else { world(x - moved, y) };
        let alone = |x, y| if interface(x, y) { u32::MAX } else { 0 };
        let without = |x, y| world(x - moved, y);
        self.writes(&[
            (&shown.texture, COMMON, &whole),
            match bare {
                Some(bare) => (&bare.texture, hudless::REST, &without),
                None => (&plane.texture, COMMON, &alone),
            },
            (&copies.depth, INPUT_REST, &depth),
            (&copies.vectors, INPUT_REST, vectors),
        ]);
    }

    fn draws_over(&mut self, slot: usize) {
        let (shown, plane, copies) = (self.shown[slot].clone(), self.plane.clone(), self.copies.clone());
        self.writes(&[
            (&shown.texture, COMMON, &noise),
            (&plane.texture, COMMON, &noise),
            (&copies.depth, INPUT_REST, &noise),
            (&copies.vectors, INPUT_REST, &noise),
        ]);
    }

    fn holds_the_compute_queue(&mut self, title_goes_on: bool) -> bool {
        self.gated += 1;
        let beside = own_queue::compute_made().filter(|_| title_goes_on);
        beside.inspect(|queue| queue.holds_until(&self.gate, self.gated)).is_some()
    }

    fn lets_the_compute_queue_go(&self) {
        unsafe { self.gate.Signal(self.gated) }.expect("the compute queue goes on");
    }

    fn frame(&mut self, n: u32, title_goes_on: bool) -> bool {
        let slot = n as usize % 2;
        let bare = (!self.apart).then(|| self.without_interface(slot));
        self.draws(slot, bare.as_deref(), n as i32, &vectors);
        drop(bare);
        *held(&SUBMITTED) = Some(Some(self.inputs()));
        let beside = self.holds_the_compute_queue(title_goes_on);
        let generated = self.presents(n);
        if title_goes_on {
            self.draws_over(slot);
            self.landed();
            if beside && generated {
                let made = held(&PRESENTING).as_ref().is_some_and(finished);
                assert!(!made, "frame {n}: the title's next list ended first, and the generated picture was not made yet");
            }
        }
        self.lets_the_compute_queue_go();
        generated
    }

    fn settled(&self) {
        until("every picture made and shown", || {
            let presenting = held(&PRESENTING);
            let p = presenting.as_ref()?;
            (p.card.as_ref().is_some_and(|card| card.waiting.is_empty()) && finished(p)).then_some(())
        });
    }

    fn reads<const N: usize>(&mut self, pictures: &[ID3D12Resource; N]) -> [Vec<[u8; 4]>; N] {
        let device = &self.host.device;
        let copies = pictures.each_ref().map(|p| snaps::read_back_buffer(device, &crate::host::desc_of(p)).expect("a copy"));
        self.sends(|list| {
            for (picture, (copy, place)) in pictures.iter().zip(&copies) {
                unsafe { snaps::record_copy(list, picture, copy, *place) };
            }
            Vec::new()
        });
        self.landed();
        copies.map(|(copy, place)| unsafe {
            let mut at = std::ptr::null_mut();
            copy.Map(0, None, Some(&mut at)).expect("mapped");
            let texel = |x: u32, y: u32| at.byte_add((y * place.Footprint.RowPitch + 4 * x) as usize).cast::<[u8; 4]>().read();
            (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y))).map(|(x, y)| texel(x, y)).collect()
        })
    }

    fn tells(&mut self, n: u32) {
        self.settled();
        let pictures = held(&PRESENTING).as_ref().and_then(|p| p.pictures.clone()).expect("the pictures");
        let [kept, generated] = self.reads(&[&pictures.kept, &pictures.generated[0]].map(Clone::clone));
        let later: Vec<_> = pictures.generated[1..].iter().map(|picture| self.reads(std::array::from_ref(picture))).collect();
        let digest = |texels: &[[u8; 4]]| {
            let mut hasher = DefaultHasher::new();
            hasher.write(texels.as_flattened());
            hasher.finish()
        };
        let off = |texels: &[[u8; 4]], moved: i32| {
            let (mut sum, mut count) = (0u64, 0u64);
            for (at, texel) in texels.iter().enumerate() {
                let (x, y) = ((at as u32 % SIZE[0]) as i32, (at as u32 / SIZE[0]) as i32);
                if (60..SIZE[0] as i32 - 60).contains(&x) && y >= 60 {
                    let there = world(x - moved, y).to_le_bytes();
                    sum += texel[..3].iter().zip(there).map(|(&a, b)| u64::from(a.abs_diff(b))).sum::<u64>();
                    count += 3;
                }
            }
            sum as f64 / count as f64
        };
        let moved = STEP * n as i32;
        println!(
            "picture {n:02}: kept {:016x} ({:.2} off the title's), generated {:016x} ({:.2} off the one halfway, {:.2} off the title's)",
            digest(&kept),
            off(&kept, moved),
            digest(&generated),
            off(&generated, moved - STEP / 2),
            off(&generated, moved),
        );
        for (nth, [picture]) in later.iter().enumerate() {
            println!("picture {n:02}, generated {}: {:016x} ({:.2} off the title's)", nth + 2, digest(picture), off(picture, moved));
        }
    }
}

fn on_the_software_card() -> bool {
    std::env::var_os(SOFTWARE).is_some_and(|value| value == "1")
}

fn card() -> &'static Host {
    std::thread::spawn(|| {
        std::thread::sleep(STUCK);
        println!("stuck: {:?}", said::faults());
        std::process::exit(9);
    });
    said::aloud();
    let software = on_the_software_card();
    if software {
        crate::host::install_warp();
    }
    let host = crate::host::host().expect("a card");
    let (vendor, device, name) = crate::host::made_adapter().expect("a card");
    println!("on {name}");
    let asked = std::env::var(CARD).is_ok_and(|card| card == format!("{vendor:04x}:{device:04x}"));
    assert!(software || asked, "{name} is not the card asked for");
    if std::env::var_os("COROQ_D3D12_DEBUG").is_some() {
        said::by_the_debug_layers(&host.device);
    }
    host
}

fn asked_for_fsr() {
    set_camera_source(|| None);
    ask_generator(Some(2));
    ask(1);
    prepare().iter().for_each(|line| println!("{line}"));
}

fn generating_with_a_stand_in() -> Title {
    let mut title = asking_a_stand_in();
    until("the first picture", || title.frame(0, false).then_some(()));
    title
}

fn asking_a_stand_in() -> Title {
    Title::new(offered_a_stand_in(), SIZE, RENDER)
}

fn asking_a_stand_in_for(each: u32) -> Title {
    let host = offered_a_stand_in_for(each);
    Title::new(host, SIZE, RENDER)
}

fn offered_a_stand_in() -> &'static Host {
    offered_a_stand_in_for(1)
}

fn offered_a_stand_in_for(each: u32) -> &'static Host {
    use crate::presentation::upscale::{dlss, ngx_for_test};
    crate::platform::scheduled_for_test();
    ngx_for_test::takes_the_place_of_nvidias();
    ngx_for_test::offers_to_generate(each);
    let host = card();
    set_camera_source(|| None);
    dlss::ask_upscaler(Some(dlss::DLSS));
    dlss::taken_for_test(dlss::DLSS);
    ask_generator(Some(1));
    ask(each);
    prepare().iter().for_each(|line| println!("{line}"));
    assert!(can(Generator::Dlss), "{:?}", offered_by(Generator::Dlss));
    host
}

fn play() {
    let host = card();
    let mut title = Title::new(host, SIZE, RENDER);
    title.starts();
    title.tells(0);
    for n in 1..=ONE_BY_ONE {
        assert!(title.frame(n, true), "frame {n}");
        title.tells(n);
    }
    let hurried = ONE_BY_ONE + IN_A_HURRY;
    for n in ONE_BY_ONE + 1..=hurried {
        assert!(title.frame(n, false), "frame {n}");
    }
    title.tells(hurried);
    let resized = hurried + UP_TO_THE_RESIZE;
    for n in hurried + 1..=resized {
        assert!(title.frame(n, false), "frame {n}");
    }
    before_resize();
    PresentQueue::for_test(host).idle();
    let [width, height] = SIZE;
    unsafe { title.chain.raw.ResizeBuffers(0, width, height, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0)) }.expect("nothing holds its buffers");
    for n in resized + 1..=resized + AFTER_IT + WITH_A_PLANE {
        title.apart = n > resized + AFTER_IT;
        assert!(title.frame(n, true), "frame {n}");
        title.tells(n);
    }
    let on_compute = held(&PRESENTING).as_ref().expect("a presenter").side.written;
    assert_eq!(on_compute != 0, std::env::var(SWITCH).as_deref() != Ok("0"), "{on_compute}");
    title.ends();
}

fn in_a_process_of_its_own(module: &str, test: &str, queue: &str, more: &[(&str, &str)]) -> (String, bool) {
    let own = format!("{}::{test}", module.split_once("::").expect("a module").1);
    let mut child = Command::new(std::env::current_exe().expect("the tests' program"));
    child.args(["--exact", &own, "--nocapture", "--test-threads=1", "--include-ignored"]);
    child.envs([(CHILD, "1"), ("COROQ_FG_PRESENT_QUEUE", "1"), (BREAKS_SWITCH, "0"), (SWITCH, queue)]).envs(more.iter().copied());
    let since = Instant::now();
    let output = child.output().expect("a process of its own");
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    let ended_well = output.status.success() && said.contains("1 passed") && !said.contains(TOO_LATE);
    println!("== {SWITCH}={queue} {more:?}, {}, {:.1} s\n{said}", output.status, since.elapsed().as_secs_f64());
    if !ended_well {
        println!("{}", String::from_utf8_lossy(&output.stderr));
    }
    (said, ended_well)
}

fn the_same_pictures(test: &str, given: &[(&str, &str)], checked: &[(&str, &str)]) {
    let by_pictures = [given, &[(WAIT_SWITCH, "1")]].concat();
    let all = [&by_pictures, checked].concat();
    let arms = [("0", given), ("0", &by_pictures), ("1", given), ("high", given), ("1", &all)];
    let software = on_the_software_card() || given.contains(&(SOFTWARE, "1"));
    let seen = arms.map(|(queue, more)| {
        let (said, ended_well) = in_a_process_of_its_own(module_path!(), test, queue, more);
        assert!(ended_well || software, "nothing more on this card");
        (queue, more, ended_well, said.lines().filter(|line| line.starts_with("picture ")).map(str::to_owned).collect::<Vec<_>>())
    });
    assert_eq!(seen[0].3.len(), (2 + ONE_BY_ONE + AFTER_IT + WITH_A_PLANE) as usize);
    for (queue, more, ended_well, pictures) in &seen {
        assert!(ended_well, "{SWITCH}={queue} {more:?}");
        assert_eq!(pictures, &seen[0].3, "{SWITCH}={queue} {more:?}");
    }
}

#[test]
fn a_pc_without_the_debug_layer_makes_the_pictures_too() {
    if std::env::var_os(CHILD).is_some() {
        crate::host::install_warp();
        said::by_the_debug_layers(&crate::host::host().expect("a card").device);
        return assert!(said::faults().is_empty());
    }
    let test = "a_pc_without_the_debug_layer_makes_the_pictures_too";
    let (said, ended_well) = in_a_process_of_its_own(module_path!(), test, "0", &[(SOFTWARE, "1")]);
    assert!(ended_well && said.contains(said::NO_LAYER));
}

#[test]
#[ignore = "makes pictures with the FidelityFX folder of COROQ_FSR_PATH on the software card, a minute or two"]
fn the_compute_queue_makes_the_pictures_of_the_graphics_queue() {
    if std::env::var_os(CHILD).is_some() {
        return play();
    }
    let test = "the_compute_queue_makes_the_pictures_of_the_graphics_queue";
    the_same_pictures(test, &[(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1")], &[("COROQ_D3D12_GBV", "states")]);
}

#[test]
#[ignore = "the same on a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device (COROQ_D3D12_WARP=1: on the software card)"]
fn a_card_of_this_pc_makes_the_same_pictures_on_its_compute_queue() {
    if std::env::var_os(CHILD).is_some() {
        return play();
    }
    let test = "a_card_of_this_pc_makes_the_same_pictures_on_its_compute_queue";
    the_same_pictures(test, &[("COROQ_D3D12_DRED", "1"), ("COROQ_D3D12_DEBUG", "1")], &[]);
}
