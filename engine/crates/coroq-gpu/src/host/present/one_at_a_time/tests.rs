// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::mpsc;

use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, IDXGISwapChain_Vtbl, IDXGISwapChain3};
use windows::core::{HRESULT, Interface};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

use super::*;
use crate::host::{Host, PresentQueue, Screen};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const QUEUE: &str = "COROQ_TEST_DRAWS_ON";
const PICTURES: u64 = 24;
const SLOW: Duration = Duration::from_millis(6);

type Present = unsafe extern "system" fn(*mut c_void, u32, DXGI_PRESENT) -> HRESULT;
type Commands = (ID3D12CommandAllocator, ID3D12GraphicsCommandList);

fn commands(device: &ID3D12Device) -> Commands {
    let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
    unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
        list.Close().expect("closed");
        (allocator, list)
    }
}

struct Program {
    windows_own: Present,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    commands: Commands,
    drawn: u64,
    not_finished: u64,
}

unsafe impl Send for Program {}

static PROGRAM: Mutex<Option<Program>> = Mutex::new(None);

impl Program {
    fn hooks(host: &Host, chain: &IDXGISwapChain3, queue: &ID3D12CommandQueue) {
        let calls: &IDXGISwapChain_Vtbl = &chain.vtable().base__.base__.base__;
        let mut program = PROGRAM.lock().expect("no program yet");
        *program = Some(Program {
            windows_own: calls.Present,
            queue: queue.clone(),
            fence: unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence"),
            commands: commands(&host.device),
            drawn: 0,
            not_finished: 0,
        });
        let slot = (&raw const calls.Present).cast_mut();
        let mut before = 0;
        unsafe {
            assert_ne!(VirtualProtect(slot.cast(), size_of::<Present>(), PAGE_READWRITE, &raw mut before), 0);
            slot.write_volatile(draws_then_presents);
            assert_ne!(VirtualProtect(slot.cast(), size_of::<Present>(), before, &raw mut before), 0);
        }
    }

    fn draws(&mut self) {
        let (allocator, list) = &self.commands;
        unsafe {
            if self.fence.GetCompletedValue() < self.drawn {
                self.not_finished += 1;
                return;
            }
            allocator.Reset().expect("its commands are over");
            list.Reset(allocator, None).expect("its list is over");
            list.Close().expect("closed");
            self.queue.ExecuteCommandLists(&[Some(list.cast().expect("a list"))]);
            self.drawn += 1;
            self.queue.Signal(&self.fence, self.drawn).expect("a signal");
        }
    }

    fn not_finished() -> u64 {
        PROGRAM.lock().expect("the program").as_ref().expect("it is there").not_finished
    }
}

unsafe extern "system" fn draws_then_presents(chain: *mut c_void, interval: u32, flags: DXGI_PRESENT) -> HRESULT {
    let windows_own = {
        let mut program = PROGRAM.lock().expect("the program");
        let program = program.as_mut().expect("it is there");
        program.draws();
        program.windows_own
    };
    unsafe { windows_own(chain, interval, flags) }
}

struct Shows {
    screen: Screen,
    queue: &'static PresentQueue,
    lists: Vec<(u64, Commands)>,
    device: ID3D12Device,
    held: Held,
}

impl Shows {
    fn new(host: &'static Host) -> Shows {
        let screen = Screen::new(host, [64, 48]);
        let (queue, device) = (PresentQueue::for_test(host), host.device.clone());
        Shows { screen, queue, lists: Vec::new(), device, held: Held::NONE }
    }

    fn one(&mut self, generating: bool) -> bool {
        let done = self.queue.completed();
        let free = self.lists.iter().position(|(sent, _)| *sent <= done);
        let (_, commands) = free.map_or_else(|| (0, commands(&self.device)), |at| self.lists.swap_remove(at));
        let sent = self.queue.run(&[], &commands.1, None).expect("a picture sent");
        self.lists.push((sent, commands));
        let apart = before(generating, None);
        let held = apart.held;
        self.adds_what_was_held();
        unsafe { self.screen.swap_chain().present() }.ok().expect("presented");
        drop(apart);
        held
    }

    fn adds_what_was_held(&mut self) {
        let held = std::mem::replace(&mut line().held, Held::NONE);
        self.held.pictures += held.pictures;
        self.held.unfinished += held.unfinished;
        self.held.waited += held.waited;
        self.held.longest = self.held.longest.max(held.longest);
    }

    fn on_a_slow_card(&mut self, slow: &ID3D12CommandQueue) {
        let gate: ID3D12Fence = unsafe { self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        let (told, works) = mpsc::channel::<u64>();
        std::thread::scope(|scope| {
            let opens = &gate;
            let card = scope.spawn(move || {
                for work in works {
                    std::thread::sleep(SLOW);
                    unsafe { opens.Signal(work) }.expect("a signal");
                }
            });
            for work in 1..=PICTURES {
                unsafe { slow.Wait(&gate, work) }.expect("the card works");
                told.send(work).expect("the card is there");
                self.one(true);
            }
            drop(told);
            card.join().expect("the card");
        });
    }
}

#[test]
fn the_switch_leaves_it_out_or_keeps_it_for_every_image() {
    let values = [None, Some(""), Some("1"), Some(" 0 "), Some("Always")].map(asked_by);
    assert_eq!(values, [Asked::AtFirst, Asked::AtFirst, Asked::AtFirst, Asked::Never, Asked::Always]);
}

#[test]
fn images_wait_for_two_seconds_from_each_start_of_frame_generation() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut when = When::new();
    let mut next = |generating: bool, ms: u64| when.next(Asked::AtFirst, generating, false, at(ms));
    assert_eq!(next(false, 0), Waits::Not, "nothing is generated yet");
    assert_eq!(next(true, 10), Waits::ForAllBefore(Why::Starts));
    for ms in (20..2010).step_by(10) {
        assert_eq!(next(ms % 20 == 0, ms), Waits::ForTheLast, "{ms}");
    }
    assert_eq!([next(true, 2010), next(false, 2011)], [Waits::Not; 2]);
    assert_eq!(next(true, 2259), Waits::Not, "a slow image is no new start");
    assert_eq!([next(false, 2500), next(true, 2509)], [Waits::Not, Waits::ForAllBefore(Why::GoesOnAgain)], "it was away");
    let mut always = When::new();
    let mut next = |generating: bool, ms: u64| always.next(Asked::Always, generating, false, at(ms));
    assert_eq!([next(false, 0), next(true, 5)], [Waits::ForTheLast, Waits::ForAllBefore(Why::Starts)]);
    assert_eq!(next(false, 9000), Waits::ForTheLast);
}

#[test]
fn images_wait_for_two_seconds_once_the_counter_closes_on_generated_ones() {
    let start = Instant::now();
    let mut when = When::new();
    let mut next = |generating: bool, panel: bool, ms: u64| {
        when.next(Asked::AtFirst, generating, panel, start + Duration::from_millis(ms))
    };
    assert_eq!([next(false, true, 0), next(false, false, 10)], [Waits::Not; 2], "nothing is generated");
    assert_eq!(next(true, true, 20), Waits::ForAllBefore(Why::Starts));
    for ms in (30..3000).step_by(10) {
        next(true, true, ms);
    }
    assert_eq!(next(true, true, 3000), Waits::Not);
    assert_eq!(next(true, false, 3010), Waits::ForAllBefore(Why::PanelClosed));
    assert_eq!([next(true, false, 3020), next(false, false, 5005)], [Waits::ForTheLast; 2]);
    assert_eq!([next(false, false, 5010), next(false, true, 5020), next(false, false, 5030)], [Waits::Not; 3], "it is off");
}

#[test]
fn the_log_names_the_program_and_why_images_wait() {
    let said = how("drawer.dll 0.9.8.0", Asked::AtFirst, Why::PanelClosed);
    assert!(said.starts_with("another program draws on our images: drawer.dll 0.9.8.0; F9 closed: for 2 s an image is"), "{said}");
    let said = how("drawer.dll 0.9.8.0", Asked::Always, Why::Starts);
    assert!(said.contains("; frame generation starts: every image is presented once"), "{said}");
}

#[test]
fn what_was_waited_is_said() {
    let mut held = Held::NONE;
    held.note(Duration::from_millis(3), true);
    held.note(Duration::from_millis(50), false);
    let said = said(held);
    assert!(said.contains("2 presented one at a time, after 53.0 ms of waits"), "{said}");
    assert!(said.ends_with("50.0 ms at the longest; 1 presented before it had finished"), "{said}");
}

fn child(on: &str, value: &str) {
    in_a_process_with(module_path!(), "a_program_that_draws_on_the_images", true, &[(QUEUE, on), (SWITCH, value)]);
}

#[test]
fn a_program_that_draws_on_the_images() {
    if !is_the_child() {
        for on in ["the window's", "the title's"] {
            for value in ["0", "1", "always"] {
                child(on, value);
            }
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the host");
    let mut shows = Shows::new(host);
    let always = asked() == Asked::Always;
    for _ in 0..8 {
        assert_eq!(shows.one(true), always, "nobody else is there");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!present_way::taken());
    let queue = match std::env::var(QUEUE).as_deref() {
        Ok("the title's") => host.graphics().0,
        _ => &shows.queue.queue,
    };
    Program::hooks(host, &shows.screen.swap_chain().raw, queue);
    let from = Instant::now();
    while !present_way::taken() {
        assert!(from.elapsed() < Duration::from_secs(20), "it was not seen");
        shows.one(false);
        std::thread::sleep(Duration::from_millis(2));
    }
    let name = std::env::current_exe().expect("this program's file");
    let name = name.file_name().and_then(|name| name.to_str()).expect("its name").to_owned();
    assert!(present_way::taker().is_some_and(|who| who.starts_with(&name)));
    std::thread::sleep(GOES_ON_AGAIN);
    shows.held = Held::NONE;
    let before = Program::not_finished();
    shows.on_a_slow_card(queue);
    let (not_finished, held) = (Program::not_finished() - before, shows.held);
    println!("on {:?} with {:?}: {not_finished} not finished, {held:?}", std::env::var(QUEUE), asked());
    if asked() == Asked::Never {
        assert_eq!(held, Held::NONE);
        assert!(not_finished >= PICTURES / 4, "the card was not behind: {not_finished}");
        return;
    }
    assert_eq!(u64::from(held.pictures), PICTURES);
    assert!(held.unfinished < held.pictures, "{held:?}");
    assert!(not_finished <= u64::from(held.unfinished), "{not_finished} for {held:?}");
    assert!(held.longest >= SLOW / 2, "{held:?}");
    let (from, most) = (Instant::now(), if always { LASTS + SLOW } else { LASTS * 10 });
    let goes_on = loop {
        std::thread::sleep(Duration::from_millis(10));
        if !shows.one(true) {
            break false;
        }
        if from.elapsed() > most {
            break true;
        }
    };
    assert_eq!(goes_on, always, "only for a time unless every image is asked for");
    std::thread::sleep(GOES_ON_AGAIN);
    assert!(shows.one(true), "it goes on again");
}
