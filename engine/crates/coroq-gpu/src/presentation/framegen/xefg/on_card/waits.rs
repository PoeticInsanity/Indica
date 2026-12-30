// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::WaitForSingleObject;

use super::behind::Way;
use super::*;

const ASKED: u32 = 3;
const MORE: u32 = 8;
const NEVER_MORE_THAN: u32 = 20;
const NONE_COMES_MS: u32 = 50;
const NO_LONGER: Duration = Duration::from_millis(600);
const ALONE_FOR: usize = 12;

struct Played {
    chain: IDXGISwapChain3,
    wait: HANDLE,
}

impl Played {
    fn new(more: impl FnOnce(&mut DXGI_SWAP_CHAIN_DESC1)) -> Played {
        let host = crate::host::host().expect("a Direct3D 12 device");
        let (factory, window, mut desc) = a_window_for();
        more(&mut desc);
        let chain = {
            let _under = behind::under(&factory, host.graphics().0, Way::WithTheMiddle).expect("the factory's calls");
            unsafe { factory.CreateSwapChainForHwnd(host.graphics().0, window, &desc, None, None) }.expect("a swap chain")
        };
        let chain: IDXGISwapChain3 = chain.cast().expect("a swap chain");
        let wait = unsafe { chain.GetFrameLatencyWaitableObject() };
        assert!(!wait.is_invalid());
        Played { chain, wait }
    }

    fn takes_all(&self) -> u32 {
        (0..NEVER_MORE_THAN).take_while(|_| unsafe { WaitForSingleObject(self.wait, NONE_COMES_MS) } == WAIT_OBJECT_0).count() as u32
    }

    fn may_wait(&self) -> u32 {
        let taken = self.takes_all();
        if taken < NEVER_MORE_THAN {
            let latency = unsafe { self.chain.GetMaximumFrameLatency() }.expect("its latency");
            for latency in [latency + taken, latency] {
                unsafe { self.chain.SetMaximumFrameLatency(latency) }.expect("given back");
            }
        }
        taken
    }

    fn settled(&self) {
        let host = crate::host::host().expect("a Direct3D 12 device");
        unsafe {
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            host.graphics().0.Signal(&fence, 1).expect("signalled");
            fence.SetEventOnCompletion(1, Default::default()).expect("done");
        }
    }

    fn buffers(&self) -> u32 {
        unsafe { self.chain.GetDesc1() }.expect("its form").BufferCount
    }

    fn presents(&self, place: Place, times: usize) {
        for _ in 0..times {
            behind::begins(0, place);
            assert_eq!(unsafe { WaitForSingleObject(self.wait, 2000) }, WAIT_OBJECT_0, "Windows never let another one in");
            unsafe { self.chain.Present(0, DXGI_PRESENT(0)) }.ok().expect("presented");
        }
    }

    fn resized(&self) {
        self.settled();
        let flags = DXGI_SWAP_CHAIN_FLAG(unsafe { self.chain.GetDesc1() }.expect("its form").Flags as i32);
        unsafe { self.chain.ResizeBuffers(ASKED, SIZE[0], SIZE[1], DXGI_FORMAT_UNKNOWN, flags) }.expect("made again");
    }
}

fn plays(its_own: u32) -> Vec<[u32; 3]> {
    let played = Played::new(|desc| {
        (desc.BufferCount, desc.Flags) = (ASKED, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32);
    });
    if its_own > 1 {
        unsafe { played.chain.SetMaximumFrameLatency(its_own) }.expect("as Intel's runtime does once the chain is made");
    }
    let mut seen = Vec::new();
    let mut sees = || {
        let lacks = behind::lacks_buffers();
        seen.push([played.may_wait(), played.buffers(), lacks.into()]);
    };
    sees();
    for _ in 0..2 {
        played.presents(Place::First, 1);
        played.presents(Place::Second, 1);
        sees();
        played.resized();
        sees();
        std::thread::sleep(NO_LONGER);
        played.presents(Place::Alone, ALONE_FOR);
        sees();
    }
    played.resized();
    sees();
    seen
}

const ROUNDS: [(u32, u32, bool); 8] =
    [(0, 3, false), (1, 3, false), (1, 7, false), (2, 1, false), (6, 7, false), (0, 5, true), (2, 7, true), (6, 7, true)];

fn gives_back() -> Vec<[u32; 2]> {
    let played = Played::new(|desc| {
        (desc.BufferCount, desc.Flags) = (ASKED, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32);
    });
    let lets = |latency| unsafe { played.chain.SetMaximumFrameLatency(latency) }.expect("set");
    let presented = || unsafe { played.chain.GetLastPresentCount() }.expect("how many it was given");
    let mut seen = vec![[played.takes_all(), presented()]];
    lets(MORE);
    seen.push([played.takes_all(), presented()]);
    for (pictures, taken, made_again) in ROUNDS {
        let before = presented();
        for n in 0..pictures {
            behind::begins(0, Place::Alone);
            unsafe { played.chain.Present(1, DXGI_PRESENT(0)) }.ok().expect("presented");
            if n + 1 < pictures {
                lets(MORE - 1);
                lets(MORE);
                assert_eq!(unsafe { WaitForSingleObject(played.wait, 2000) }, WAIT_OBJECT_0, "the one given back");
            }
        }
        lets(MORE - taken);
        if made_again {
            played.resized();
        }
        lets(MORE);
        played.settled();
        std::thread::sleep(Duration::from_millis(250));
        seen.push([played.takes_all(), presented() - before]);
    }
    seen
}

fn seen_by_the_child(name: &str, more: &[(&str, &str)]) -> String {
    let said = as_the_child(name, more);
    said.lines().find_map(|line| line.split_once("seen ").map(|(_, seen)| seen.to_owned())).unwrap_or(said)
}

fn as_the_child(name: &str, more: &[(&str, &str)]) -> String {
    let mut test = a_process_for(module_path!(), name, true);
    let output = test.envs(more.iter().copied()).output().expect("a process of its own");
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{}\n{said}\n{}", output.status, String::from_utf8_lossy(&output.stderr));
    said
}

#[test]
fn more_pictures_wait_for_the_screen_only_while_an_image_in_the_middle_follows() {
    const NAME: &str = "more_pictures_wait_for_the_screen_only_while_an_image_in_the_middle_follows";
    const ITS_OWN: &str = "COROQ_TEST_XESS_LATENCY";
    if is_the_child() {
        return println!("seen {:?}", plays(number(ITS_OWN, 1)));
    }
    let told_with = |word: &str, room: &str, its_own: &str| {
        seen_by_the_child(NAME, &[("COROQ_MIDDLE_IMAGE", word), ("COROQ_XEFG_MIDDLE_ROOM", room), (ITS_OWN, its_own)])
    };
    let told = |word: &str, room: &str| told_with(word, room, "1");
    let with = |own: u32, before: u32, after: u32| {
        let left = own.min(ASKED - 1);
        let first = [[own, before, 0], [MORE, before, u32::from(before < MORE)], [MORE, MORE, 0], [left, MORE, 0]];
        let again = [[MORE, MORE, 0], [MORE, MORE, 0], [left, MORE, 0], [left, after, 0]];
        format!("{:?}", [first, again].concat())
    };
    let of = |before, after| with(1, before, after);
    assert_eq!(told("auto", "1"), of(ASKED, ASKED), "on Auto, which does without it beside XeSS");
    assert_eq!(told_with("auto", "1", "3"), with(3, ASKED, ASKED), "as many as its own buffers let wait before, one being shown");
    assert_eq!(told("1", "1"), of(MORE, MORE), "where the player wants it always");
    let before = format!("{:?}", [[NEVER_MORE_THAN, MORE, 0]; 8]);
    assert_eq!(told("auto", "0"), before, "turned off, as many as there are buffers from the start");
}

fn asked_for(reaches_the_chain: bool) -> [u32; 4] {
    let played = Played::new(|desc| {
        (desc.BufferCount, desc.Flags) = (ASKED, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32);
    });
    let mut times = 0;
    for _ in 0..6 {
        played.presents(Place::First, 1);
        played.presents(Place::Second, 1);
        let lacks = behind::lacks_buffers();
        if lacks {
            times += 1;
            behind::asks_for_buffers(lacks, || {
                if reaches_the_chain {
                    played.resized();
                }
            });
        }
    }
    let before = played.buffers();
    behind::asks_for_buffers(behind::lacks_buffers(), || played.resized());
    [times, before, played.buffers(), behind::lacks_buffers().into()]
}

#[test]
fn windows_gives_back_as_many_as_a_lower_latency_leaves_out_and_loses_no_picture() {
    const NAME: &str = "windows_gives_back_as_many_as_a_lower_latency_leaves_out_and_loses_no_picture";
    if is_the_child() {
        return println!("seen {:?}", gives_back());
    }
    let seen = seen_by_the_child(NAME, &[("COROQ_MIDDLE_IMAGE", "auto"), ("COROQ_XEFG_MIDDLE_ROOM", "1")]);
    let rounds = ROUNDS.map(|(pictures, taken, _)| [pictures + taken, pictures]);
    let expected = format!("{:?}", [&[[1, 0], [MORE - 1, 0]][..], &rounds[..]].concat());
    assert_eq!(seen, expected, "each picture frees its place once, whatever comes between, and what was taken comes back");
}

#[test]
fn more_buffers_are_asked_for_once_even_where_the_runtime_makes_none() {
    const NAME: &str = "more_buffers_are_asked_for_once_even_where_the_runtime_makes_none";
    const REACHES: &str = "COROQ_TEST_XESS_REACHES_THE_CHAIN";
    if is_the_child() {
        return println!("seen {:?}", asked_for(number(REACHES, 1u32) == 1));
    }
    let told = |reaches: &str| {
        seen_by_the_child(NAME, &[("COROQ_MIDDLE_IMAGE", "auto"), ("COROQ_XEFG_MIDDLE_ROOM", "1"), (REACHES, reaches)])
    };
    let seen = ["1", "0"].map(told);
    let kept = format!("{:?}", [1, ASKED, MORE, 0]);
    assert_eq!(seen, [format!("{:?}", [1, MORE, MORE, 0]), kept], "times asked, buffers after that, then with another size, still wanted");
}

fn on_a_slow_screen(refresh: Duration) {
    let host = crate::host::host().expect("a Direct3D 12 device");
    let mut title = Title::new(&host.device);
    chain::is_slow(refresh);
    let (proxy, asked) = a_chain_for(&host.device, &title.queue);
    let proxy = ManuallyDrop::new(proxy.expect("Intel's swap chain"));
    let rt = RUNTIME.get().and_then(|rt| rt.as_ref().ok()).expect("Intel's runtime");
    let scene = &world::SCENES[0];
    let given: Vec<Given> = (0..FRAMES).map(|n| title.given(scene.drawn(n as f32))).collect();
    title.landed();
    let (mut last, frames) = (1 << 30, number("COROQ_TEST_XESS_SPEED", 14usize));
    let mut plays = |title: &mut Title, what: &str, count: u32, middle: Option<Number>| -> u32 {
        let leg = Leg { scene, count, pace: Pace { every: None, load_ms: 0.0 }, middle };
        chain::slow_ones();
        let played = play(rt, title, &proxy, &given, &leg, &mut last, Look::Speed(frames));
        let [pictures, waits, most, at_the_end, waited] = chain::slow_ones();
        println!(
            "SLOW {what}: {pictures} pictures, {waits} waits; {most} wait for the screen at the most, {at_the_end} past the first half; each \
             for {waited} refreshes in tenths; {:.1} ms a frame, refused sleeps {}; {} buffers",
            played.a_frame_ms,
            played.awake,
            chain::kept().buffers()
        );
        at_the_end
    };
    let made_again = |title: &mut Title| {
        let lacks = behind::lacks_buffers();
        title.landed();
        title.lists.clear();
        let form = unsafe { proxy.GetDesc1() }.expect("its form");
        let flags = DXGI_SWAP_CHAIN_FLAG(form.Flags as i32);
        let mut still = false;
        let told = behind::asks_for_buffers(lacks, || {
            let told = unsafe { proxy.ResizeBuffers(asked, form.Width, form.Height, form.Format, flags) };
            still = behind::lacks_buffers();
            told
        });
        let there = chain::kept().buffers();
        println!("  SLOW made again at the same size, more wanted: {lacks}; {told:?}, {there} buffers, still wanted: {still}");
        assert!(!behind::lacks_buffers(), "not asked for at each image");
    };
    plays(&mut title, "without generation", 0, None);
    let alone = plays(&mut title, "at 2x", 1, None);
    made_again(&mut title);
    plays(&mut title, "at 2x with an image in the middle", 1, Some(Number::Later));
    if behind::lacks_buffers() {
        made_again(&mut title);
        plays(&mut title, "at 2x with an image in the middle, after that", 1, Some(Number::Later));
    }
    let left = plays(&mut title, "at 2x once it no longer follows", 1, None);
    assert!(alone.max(left) <= 2, "they pile up before the screen: {alone} at 2x, {left} once no image in the middle follows");
    assert_eq!(left, alone, "the runtime has its own places back");
    unsafe { host.device.GetDeviceRemovedReason() }.expect("the card is still there");
    println!("over");
}

#[test]
#[ignore = "runs Intel's frame generation of the package on the software card, before a made-up screen that takes one picture in COROQ_TEST_XESS_SLOW_MS"]
fn pictures_do_not_pile_up_before_a_slow_screen() {
    const NAME: &str = "pictures_do_not_pile_up_before_a_slow_screen";
    if is_the_child() {
        let _ = tracing::subscriber::set_global_default(world::Said);
        on_a_slow_screen(Duration::from_millis(number("COROQ_TEST_XESS_SLOW_MS", 400)));
        let _ = std::io::Write::flush(&mut std::io::stdout());
        unsafe { TerminateProcess(GetCurrentProcess(), 0) }.expect("the end");
    }
    let xess = [("COROQ_FRAME_GENERATOR", "xess"), ("COROQ_XESS_SWAPCHAIN", "1"), ("COROQ_XEFG_MFG", "0")];
    let said = as_the_child(NAME, &xess);
    println!("{said}");
    assert!(said.contains("over"));
}
