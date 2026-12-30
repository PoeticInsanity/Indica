// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_SAMPLE_DESC,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, w};

use super::*;
use crate::host::middle::Guides;
use crate::host::present::middle::{Refused, refused as refused_now};
use crate::host::present::other_screen::tests::{THERE, trials_started};
use crate::host::present_queue::screen_elsewhere;
use crate::host::{self, Host, swap_chain_queue};
use crate::presentation::between::CameraStep;
use crate::presentation::framegen::dlssfg;
use crate::presentation::middle_image::{Stopped, held, stopped};
use crate::presentation::upscale::{dlss, ngx_for_test};
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};
use crate::textures::resource::HostTexture;

const FLOW: &str = "COROQ_MIDDLE_IMAGE";
const RAYS: &str = "COROQ_MIDDLE_IMAGE_RAYS";
pub(in crate::host) const ROLE: &str = "COROQ_TEST_OTHER_SCREEN";
const LAYER: &str = "COROQ_TEST_LAYER_SAYS";
const UNTRIED: &str = "COROQ_TEST_UNTRIED";
const VIRTUAL_SCREENS: &str = "COROQ_VIRTUAL_SCREENS";
const ITS_OWN: &str = "its own screen";
pub(in crate::host) const SIZE: [u32; 2] = [64, 48];
const REFUSES_AT: u32 = 3;

static PRESENTS: AtomicU32 = AtomicU32::new(0);
pub(in crate::host) static SCREEN: AtomicU32 = AtomicU32::new(0);
pub(in crate::host) const OWN: u32 = 1;
pub(in crate::host) const OTHER: u32 = 2;
const ANOTHER_OF_ITS_OWN: u32 = 3;

pub(in crate::host) fn refuses_for_test() -> Option<HRESULT> {
    let role = std::env::var(ROLE).unwrap_or_default();
    let refuses = matches!(role.as_str(), "refused" | "generating, refused" | "virtual, refused");
    let refuses = refuses || role == "moves, refused" && SCREEN.load(Relaxed) != OWN;
    if !refuses || swap_chain_queue().is_none() {
        return None;
    }
    (PRESENTS.fetch_add(1, Relaxed) + 1 == REFUSES_AT).then_some(DXGI_ERROR_ACCESS_DENIED)
}

pub(crate) fn shown_on_for_test() -> Option<ShownOn> {
    let role = std::env::var(ROLE).unwrap_or_default();
    if role == ITS_OWN {
        return Some(ShownOn::default());
    }
    if role.starts_with("moves") {
        return Some(ShownOn { on_another_card: SCREEN.load(Relaxed) == OTHER, is_virtual: false });
    }
    role.starts_with("virtual").then(|| ShownOn { on_another_card: role.ends_with("as before"), is_virtual: true })
}

pub(in crate::host) fn screen_for_test() -> Option<isize> {
    Some(SCREEN.load(Relaxed)).filter(|&screen| screen != 0).map(|screen| screen as isize)
}

pub(super) fn untried_for_test() -> bool {
    std::env::var(UNTRIED).is_ok_and(|value| value == "1")
}

pub(in crate::host) fn without_stand_ins() -> bool {
    std::env::var(ROLE).is_ok_and(|role| role == "no copies")
}

#[test]
fn what_windows_answers_is_told_apart() {
    for (code, meant) in [
        (HRESULT(0), Answer::Taken),
        (DXGI_STATUS_OCCLUDED, Answer::NotNow),
        (DXGI_ERROR_WAS_STILL_DRAWING, Answer::NotNow),
        (DXGI_ERROR_ACCESS_DENIED, Answer::Refused),
        (DXGI_ERROR_INVALID_CALL, Answer::Refused),
        (DXGI_ERROR_DEVICE_REMOVED, Answer::CardLost),
        (DXGI_ERROR_DEVICE_HUNG, Answer::CardLost),
    ] {
        assert_eq!(answer(code), meant, "{code:?}");
    }
    assert_eq!([None, Some(""), Some("0"), Some(" 1 "), Some("1")].map(on_by), [false, false, false, true, true]);
}

pub(in crate::host) fn a_folder(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("coroq-other-screen-{what}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    dir
}

fn hidden() -> HWND {
    let [width, height] = SIZE.map(|side| side as i32);
    let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    unsafe { CreateWindowExW(style, w!("STATIC"), w!(""), WS_POPUP, 0, 0, width, height, None, None, None, None) }.expect("a hidden window")
}

fn a_picture(host: &Host) -> Arc<HostTexture> {
    a_picture_of(host, SIZE)
}

fn a_texture(host: &Host, size: [u32; 2], format: DXGI_FORMAT, rest: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = crate::host::present::picture_desc(size, format, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
    let mut made = None::<ID3D12Resource>;
    unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, rest, None, &mut made) }.expect("a texture");
    made.expect("a texture")
}

pub(in crate::host) fn a_picture_of(host: &Host, size: [u32; 2]) -> Arc<HostTexture> {
    let rest = D3D12_RESOURCE_STATE_COMMON;
    Arc::new(HostTexture::own(a_texture(host, size, DXGI_FORMAT_R8G8B8A8_UNORM, rest), rest.0 as u32))
}

pub(in crate::host) struct Player {
    pub(in crate::host) host: &'static Host,
    pub(in crate::host) picture: Arc<HostTexture>,
    frame: u64,
}

impl Player {
    pub(in crate::host) fn on_its_own_screen() -> Player {
        coroq_base::logging::init_session().expect("a log");
        host::install_warp();
        crate::presentation::window::game_for_test(hidden());
        let host = host::host().expect("the software card");
        Player { host, picture: a_picture(host), frame: 0 }
    }

    pub(in crate::host) fn plays(&mut self) -> (bool, bool) {
        self.frame += 1;
        let whole = self.host.present(&self.picture, &[], self.frame).is_some();
        let extra = self.host.present_middle(&self.picture, &[], self.frame, &Guides::for_test(CameraStep::NONE));
        (whole, extra)
    }
}

fn a_failure_on_a_lost_card_is_reported() {
    let as_before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        as_before(why);
        if let Some(host) = host::made()
            && unsafe { host.device.GetDeviceRemovedReason() }.is_err()
        {
            host::fail(format_args!("the test ends on a lost card"));
        }
    }));
}

fn kept_away(is_virtual: bool) -> (Option<Refused>, Option<Stopped>, Option<&'static str>) {
    if is_virtual {
        (Some(Refused::Queue), Some(Stopped::VirtualScreen), Some("virtual_screen"))
    } else {
        (Some(Refused::Queue), Some(Stopped::OtherCardsScreen), Some("screen"))
    }
}

fn a_session(role: &str) {
    coroq_base::logging::init_session().expect("a log");
    a_failure_on_a_lost_card_is_reported();
    if !role.ends_with("moved") {
        try_other_screen(Default::default);
    }
    let generating = role.starts_with("generating");
    if generating {
        crate::platform::scheduled_for_test();
        ngx_for_test::takes_the_place_of_nvidias();
        ngx_for_test::offers_to_generate(1);
    }
    if std::env::var_os("COROQ_ADAPTER").is_none() {
        host::install_warp();
    }
    let window = hidden();
    crate::presentation::window::game_for_test(window);
    let host = host::host().expect("a card");
    if generating {
        dlssfg::set_camera_source(|| None);
        dlss::ask_upscaler(Some(dlss::DLSS));
        dlss::taken_for_test(dlss::DLSS);
        dlssfg::ask_generator(Some(1));
        dlssfg::ask(1);
        dlssfg::prepare().iter().for_each(|line| println!("{line}"));
    }
    let of_the_card = unsafe { host.device.GetAdapterLuid() };
    let is_virtual = role.starts_with("virtual");
    let place = host::adapter::shown_on(window, of_the_card);
    let on_another_card = !is_virtual || role.ends_with("as before");
    assert_eq!(place, ShownOn { on_another_card, is_virtual }, "the software card has no screen of its own");
    let dir = title_log_dir().expect("a folder");
    let word = || notes::read(dir, PAIR.get()?.as_deref()?);
    let noted = || word().is_some_and(|word| word != Word::Took);
    let mut player = Player { host, picture: a_picture(host), frame: 0 };
    match role {
        "opens" | "opens again" | "virtual" | "virtual, tried" => {
            assert_eq!(trials_started(), u32::from(matches!(role, "opens" | "virtual, tried")), "tried once");
            for step in 1..=ENOUGH {
                assert_eq!(player.plays(), (true, true), "step {step}: {:?}", refused_now());
                assert!(swap_chain_queue().is_some());
                assert_eq!(noted(), 2 * step < ENOUGH, "step {step}");
            }
            assert_eq!((refused_now(), stopped(), held()), (None, None, None));
        }
        "refused" | "virtual, refused" => {
            assert_eq!(player.plays(), (true, true), "the first two images");
            let (_, extra) = player.plays();
            assert!(!extra && gives_up() && noted(), "the third one is refused");
            for step in 3..=12 {
                assert_eq!(player.plays(), (true, false), "step {step}, from the graphics queue");
                assert!(swap_chain_queue().is_none() && !gives_up());
            }
            assert_eq!((refused_now(), stopped(), held()), kept_away(is_virtual));
            assert_eq!(word(), Some(Word::Refused), "the next starts know");
        }
        "virtual, stops" | "virtual, stops again" => {
            for step in 1..=3 {
                assert_eq!(player.plays(), (true, true), "step {step}: {:?}", refused_now());
            }
            assert_eq!(word(), Some(if role.ends_with("again") { Word::Playing } else { Word::PlayingOnce }));
            host::idle();
            println!("{role}: as it should, and no word of its end");
            return;
        }
        "generating, refused" => {
            let refused_at = (1..=6).find(|_| {
                player.plays();
                gives_up()
            });
            assert!(refused_at.is_some() && noted() && dlssfg::running().is_some(), "refused with a generator on that swap chain");
            for step in 1..=12 {
                assert!(player.plays().0, "step {step} after the refusal is shown, from the graphics queue");
                assert!(swap_chain_queue().is_none() && !gives_up());
            }
            assert!(dlssfg::running().is_some(), "generation goes on with the next swap chain");
        }
        "lost" => {
            assert_eq!(player.plays(), (true, true), "before the loss");
            unsafe { host.device.cast::<ID3D12Device5>().expect("a device that can be removed").RemoveDevice() };
            panic!("the card is gone");
        }
        "no copies" => {
            assert_eq!(player.plays(), (false, false), "the first image has nowhere to be drawn");
            assert!(gives_up() && !noted(), "nothing Windows refused");
            for step in 2..=5 {
                assert_eq!(player.plays(), (true, false), "step {step}, from the graphics queue");
                assert!(swap_chain_queue().is_none() && !gives_up());
            }
            assert_eq!((refused_now(), stopped(), held()), (Some(Refused::Queue), Some(Stopped::OtherCardsScreen), Some("screen")));
        }
        "not taken" | "kept" | "not started" | "no memory" | "moved" | "off" | "virtual, kept" | "virtual, moved"
        | "virtual, as before" => {
            assert_eq!(trials_started(), u32::from(matches!(role, "not taken" | "no memory")), "tried once");
            for step in 1..=4 {
                assert_eq!(player.plays(), (true, false), "step {step}");
                assert!(swap_chain_queue().is_none());
            }
            let told = if role == "moved" { (Some(Refused::Queue), Some(Stopped::NextStart), None) } else { kept_away(is_virtual) };
            assert_eq!((refused_now(), stopped(), held()), told);
            assert_eq!(noted(), role.ends_with("kept") || role == "not taken");
            assert!(unsafe { host.device.GetDeviceRemovedReason() }.is_ok(), "nothing of it reaches the game's card");
        }
        "without" => {
            for step in 1..=4 {
                assert_eq!(player.plays(), (true, false), "step {step}");
                assert!(swap_chain_queue().is_none());
            }
            assert_eq!((held(), noted()), (None, false), "Indica Flow can be turned on");
        }
        _ => unreachable!("{role}"),
    }
    ends_well();
    assert_eq!(noted(), ["refused", "kept", "not taken"].iter().any(|end| role.ends_with(end)));
    host::idle();
    std::thread::sleep(Duration::from_millis(50));
    println!("{role}: as it should");
}

fn a_chain(window: HWND, queue: &ID3D12CommandQueue) -> IDXGISwapChain3 {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: SIZE[0],
        Height: SIZE[1],
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 3,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        ..Default::default()
    };
    unsafe {
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        factory.CreateSwapChainForHwnd(queue, window, &desc, None, None).expect("a swap chain").cast().expect("a swap chain")
    }
}

fn a_queue(device: &ID3D12Device) -> ID3D12CommandQueue {
    let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
    unsafe { device.CreateCommandQueue(&desc) }.expect("a queue")
}

fn who_writes(role: &str) {
    if std::env::var_os("COROQ_ADAPTER").is_none() {
        host::install_warp();
    }
    let device = &host::host().expect("a card").device;
    let window = hidden();
    let (shows, other) = (a_queue(device), a_queue(device));
    let writes = if role == "by the other queue" { &other } else { &shows };
    let chain = a_chain(window, &shows);
    let picture = a_picture(host::host().expect("a card"));
    let mut fences = Vec::new();
    for step in 1..=REFUSES_AT {
        let (allocator, list): (ID3D12CommandAllocator, ID3D12GraphicsCommandList) = unsafe {
            let allocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
            let list = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("a list");
            (allocator, list)
        };
        let (rest, taken) = (D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_DEST);
        let result = unsafe {
            let back: ID3D12Resource = chain.GetBuffer(chain.GetCurrentBackBufferIndex()).expect("a buffer");
            list.ResourceBarrier(&[host::transition(&back, rest, taken)]);
            list.CopyResource(&back, &picture.texture);
            list.ResourceBarrier(&[host::transition(&back, taken, rest)]);
            list.Close().expect("closed");
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            writes.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            let _ = writes.Signal(&fence, 1);
            let _ = shows.Wait(&fence, 1);
            let result = chain.Present(0, DXGI_PRESENT(0));
            let _ = shows.Signal(&fence, 2);
            let _ = fence.SetEventOnCompletion(2, windows::Win32::Foundation::HANDLE::default());
            fences.push((fence, allocator, list));
            result
        };
        let card = unsafe { device.GetDeviceRemovedReason() };
        let card = card.err().map_or(0, |lost| lost.code().0 as u32);
        println!("{role}: image {step}: Present {:#010x}, the card {card:#010x}", result.0 as u32);
        if card != 0 {
            break;
        }
    }
    println!("{role}: as it should");
}

#[test]
fn a_buffer_is_written_by_the_queue_that_shows_it() {
    const NAME: &str = "a_buffer_is_written_by_the_queue_that_shows_it";
    if is_the_child() {
        return who_writes(&std::env::var(ROLE).expect("a role"));
    }
    for (role, denied) in [("by its own queue", false), ("by the other queue", true)] {
        for layer in ["1", "0"] {
            let dir = a_folder("writes");
            let told = plays(NAME, role, &dir, &[("COROQ_D3D12_DEBUG", layer)]);
            assert_eq!(told.contains("the card 0x887a002b"), denied, "{role}: {told}");
            assert_eq!(told.contains(&format!("image {REFUSES_AT}: Present 0x00000000, the card 0x00000000")), !denied, "{role}: {told}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

fn plays(name: &str, role: &str, dir: &std::path::Path, more: &[(&str, &str)]) -> String {
    let output = runs(name, role, dir, more);
    let told = [&output.stdout, &output.stderr].map(|out| String::from_utf8_lossy(out).into_owned());
    assert!(output.status.success() && told[0].contains("as it should"), "{role}: {}\n{}\n{}", output.status, told[0], told[1]);
    let [told, _] = told;
    told.lines().filter(|line| line.contains(role)).for_each(|line| println!("{line}"));
    told
}

fn runs(name: &str, role: &str, dir: &std::path::Path, more: &[(&str, &str)]) -> std::process::Output {
    let mut child = a_process_for(module_path!(), name, std::env::var_os("COROQ_ADAPTER").is_none());
    child.env("COROQ_LOG_DIR", dir).env(ROLE, role).env(FLOW, "1").env(RAYS, "1");
    child.env(SWITCH, std::env::var(SWITCH).as_deref().unwrap_or("1")).envs(more.iter().copied());
    child.output().expect("a process")
}

fn written(dir: &std::path::Path) -> String {
    let mut told = String::new();
    for entry in std::fs::read_dir(dir).expect("a folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            told.push_str(&written(&path));
        } else {
            told.push_str(&String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()));
        }
    }
    told
}

#[test]
fn a_loss_leaves_what_the_card_was_at() {
    let dir = a_folder("lost");
    let output = runs("coroq_flow_is_shown_on_the_screen_of_another_card", "lost", &dir, &[("COROQ_D3D12_DRED", "1")]);
    let told = written(&dir);
    assert!(!output.status.success(), "{}", output.status);
    assert!(told.contains("device removal: DRED") && told.contains("device removed: "), "{told}");
    assert!(told.contains("where Windows copies the pictures: the swap chain presents from a queue of its own"), "{told}");
    let _ = std::fs::remove_dir_all(&dir);
}

pub(in crate::host) fn a_player_s_process(module: &str, name: &str, dir: &std::path::Path) -> std::process::Command {
    let mut child = a_process_for(module, name, true);
    child.env("COROQ_LOG_DIR", dir).env(ROLE, ITS_OWN).env(FLOW, "1").env(RAYS, "1");
    child.env("COROQ_D3D12_DEBUG", "1").env(LAYER, dir.join("layer.txt"));
    child
}

pub(in crate::host) fn faults(file: &std::path::Path) -> Vec<String> {
    let lines = std::fs::read_to_string(file).unwrap_or_default();
    let fault = |line: &str| matches!(line.split('\t').nth(4), Some("0" | "1"));
    lines.lines().filter(|line| fault(line)).map(str::to_owned).collect()
}

#[test]
fn coroq_flow_is_shown_on_the_screen_of_another_card() {
    const NAME: &str = "coroq_flow_is_shown_on_the_screen_of_another_card";
    if is_the_child() {
        return a_session(&std::env::var(ROLE).expect("a role"));
    }
    let dir = a_folder("sessions");
    let layer = dir.join("layer.txt");
    let checked = [("COROQ_D3D12_DEBUG", "1"), (LAYER, layer.to_str().expect("a path"))];
    plays(NAME, "opens", &dir, &checked);
    assert_eq!(faults(&layer), Vec::<String>::new(), "each queue writes its own buffers");
    plays(NAME, "opens again", &dir, &[]);
    plays(NAME, "off", &dir, &[(SWITCH, "0")]);
    plays(NAME, "without", &dir, &[(FLOW, "0")]);
    plays(NAME, "no copies", &dir, &[]);
    plays(NAME, "refused", &dir, &[]);
    plays(NAME, "kept", &dir, &[]);
    let _ = std::fs::remove_dir_all(&dir);
}

fn a_window_that_moves(role: &str) {
    coroq_base::logging::init_session().expect("a log");
    a_failure_on_a_lost_card_is_reported();
    let goes_out = role == "moves, refused";
    SCREEN.store(if goes_out { OWN } else { OTHER }, Relaxed);
    let generating = role == "moves, generating";
    if generating {
        crate::platform::scheduled_for_test();
        ngx_for_test::takes_the_place_of_nvidias();
        ngx_for_test::offers_to_generate(1);
    }
    let mut player = Player::on_its_own_screen();
    if generating {
        dlssfg::set_camera_source(|| None);
        dlss::ask_upscaler(Some(dlss::DLSS));
        dlss::taken_for_test(dlss::DLSS);
        dlssfg::ask_generator(Some(1));
        dlssfg::ask(1);
        dlssfg::prepare().iter().for_each(|line| println!("{line}"));
    }
    let mut goes_to = |screen: u32| {
        SCREEN.store(screen, Relaxed);
        let since = Instant::now();
        let mut before = Vec::new();
        while since.elapsed() < Duration::from_millis(1_400) {
            if generating {
                let host = player.host;
                let guides = |rest| [DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT].map(|format| a_texture(host, SIZE, format, rest));
                dlssfg::given_a_picture_for_test(SIZE, guides);
            }
            assert!(player.plays().0, "{role}: every image of the game is shown while the window moves");
            before.push((since.elapsed(), swap_chain_queue().is_some()));
            std::thread::sleep(Duration::from_millis(5));
        }
        let changed = before.iter().find(|(_, own)| *own != before[0].1).map(|&(at, _)| at);
        (changed, player.plays().1, refused_now())
    };
    let away = Some(Refused::Queue);
    match role {
        "moves" | "moves, generating" => {
            assert_eq!(goes_to(OTHER), (None, false, away), "it starts on the screen of another card");
            if generating {
                let shown = dlssfg::presented_for_test();
                assert!(shown > 20, "what is generated there leaves from the graphics queue: {shown}");
            }
            let (changed, extra, refused) = goes_to(OWN);
            assert!(changed.is_some_and(|at| at >= Duration::from_secs(1)), "made again after a second there: {changed:?}");
            assert!(!screen_elsewhere() && !GOES.load(Relaxed));
            if generating {
                assert!(dlssfg::running().is_some(), "generation goes on with the next swap chain");
                let so_far = dlssfg::presented_for_test();
                assert_eq!(goes_to(OWN).0, None, "it stays there");
                let shown = dlssfg::presented_for_test() - so_far;
                assert!(shown > 20, "and what it shows leaves from the queue that came: {shown}");
            } else {
                assert_eq!((extra, refused, stopped(), held()), (true, None, None, None));
            }
        }
        "moves, refused" => {
            assert_eq!(goes_to(OWN), (None, true, None), "it starts on its own screen");
            PRESENTS.store(0, Relaxed);
            let (changed, extra, refused) = goes_to(OTHER);
            assert!(changed.is_some() && !extra && refused == away, "Windows refuses the third image there: {changed:?}, {refused:?}");
            assert_eq!(stopped(), Some(Stopped::OtherCardsScreen));
            let (changed, extra, refused) = goes_to(OWN);
            assert!(changed.is_some_and(|at| at >= Duration::from_secs(1)) && extra, "back on its own screen: {changed:?}");
            assert_eq!((refused, stopped(), held()), (None, None, None));
            PRESENTS.store(0, Relaxed);
            let (changed, extra, refused) = goes_to(ANOTHER_OF_ITS_OWN);
            assert!(changed.is_some_and(|at| at < Duration::from_secs(1)), "refused on its way to another screen of this card: {changed:?}");
            assert_eq!((extra, refused, stopped(), held()), (true, None, None, None), "it is there again after a second");
        }
        "moves, off" => {
            assert_eq!(goes_to(OTHER), (None, false, away));
            assert_eq!(goes_to(OWN), (None, false, away), "as at the start of the game");
        }
        _ => unreachable!("{role}"),
    }
    host::idle();
    println!("{role}: as it should");
}

#[test]
fn coroq_flow_comes_with_the_window_to_a_screen_that_takes_it() {
    const NAME: &str = "coroq_flow_comes_with_the_window_to_a_screen_that_takes_it";
    if is_the_child() {
        return a_window_that_moves(&std::env::var(ROLE).expect("a role"));
    }
    let dir = a_folder("moves");
    let layer = dir.join("layer.txt");
    let checked = [("COROQ_D3D12_DEBUG", "1"), (LAYER, layer.to_str().expect("a path")), (SWITCH, "0")];
    plays(NAME, "moves", &dir, &checked);
    plays(NAME, "moves, refused", &dir, &checked);
    assert_eq!(faults(&layer), Vec::<String>::new(), "each queue writes its own buffers");
    plays(NAME, "moves, generating", &dir, &[(SWITCH, "0")]);
    plays(NAME, "moves, off", &dir, &[(SWITCH, "0"), ("COROQ_PRESENT_QUEUE_FOLLOWS", "0")]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_refusal_lets_go_of_what_generates() {
    let dir = a_folder("generating");
    plays("coroq_flow_is_shown_on_the_screen_of_another_card", "generating, refused", &dir, &[]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_images_are_tried_before_the_game() {
    const NAME: &str = "coroq_flow_is_shown_on_the_screen_of_another_card";
    for there in ["refuses", "loses", "silent", "ends"] {
        let dir = a_folder(there);
        plays(NAME, "not taken", &dir, &[(THERE, there)]);
        plays(NAME, "kept", &dir, &[]);
        let _ = std::fs::remove_dir_all(&dir);
    }
    let dir = a_folder("not-tried");
    plays(NAME, "not started", &dir, &[(THERE, "absent")]);
    plays(NAME, "no memory", &dir, &[(THERE, "no memory")]);
    plays(NAME, "moved", &dir, &[]);
    plays(NAME, "opens", &dir, &[]);
    let _ = std::fs::remove_dir_all(&dir);
    let dir = a_folder("virtual-tried");
    let counted = (VIRTUAL_SCREENS, "1");
    plays(NAME, "virtual, moved", &dir, &[counted]);
    plays(NAME, "virtual, tried", &dir, &[counted]);
    plays(NAME, "virtual", &dir, &[counted]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_virtual_screen_is_left_alone_after_two_starts_in_a_row_that_end_early() {
    const NAME: &str = "coroq_flow_is_shown_on_the_screen_of_another_card";
    let starts = ["virtual, tried", "virtual, stops", "virtual", "virtual, stops", "virtual, stops again", "virtual, kept"];
    for (counted, starts) in [("0", &starts[1..]), ("1", &starts[..])] {
        let dir = a_folder("virtual-stops");
        for role in starts {
            plays(NAME, role, &dir, &[(VIRTUAL_SCREENS, counted)]);
        }
        assert!(written(&dir).contains("the game ended before Windows had taken the first images that way"), "the log says why");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_virtual_screen_has_the_same_way_back() {
    const NAME: &str = "coroq_flow_is_shown_on_the_screen_of_another_card";
    let dir = a_folder("virtual");
    for switch in ["1", "0"] {
        plays(NAME, "virtual", &dir, &[(SWITCH, switch)]);
    }
    plays(NAME, "virtual, refused", &dir, &[]);
    plays(NAME, "virtual, kept", &dir, &[]);
    let _ = std::fs::remove_dir_all(&dir);
    let dir = a_folder("virtual-before");
    plays(NAME, "virtual, as before", &dir, &[]);
    let _ = std::fs::remove_dir_all(&dir);
}
