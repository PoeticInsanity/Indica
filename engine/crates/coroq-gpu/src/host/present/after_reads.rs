// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use super::*;
use crate::host::present_queue::elsewhere::tests::{
    OTHER, OWN, Player, ROLE, SCREEN, SIZE, a_folder, a_picture_of, a_player_s_process, faults,
};
use crate::host::present_queue::{may_let_go, swap_chain_queue};
use crate::submission::draw::title_for_test::is_the_child;

const SWITCH: &str = "COROQ_RESIZE_AFTER_READS";
const SMALLER: [u32; 2] = [32, 24];
const ENDS_AT_LAST: Duration = Duration::from_secs(12);
const MOVES: &str = "moves";

struct Ends(ID3D12Fence);

unsafe impl Send for Ends {}

fn size_of_the_buffers(host: &Host) -> [u32; 2] {
    let presenter = host.presenter.lock().expect("the swap chain");
    let desc = unsafe { presenter.as_ref().expect("a swap chain").swap_chain.raw.GetDesc1() }.expect("its size");
    [desc.Width, desc.Height]
}

fn a_window_gets_smaller(waits: bool) {
    let mut player = Player::on_its_own_screen();
    let host = player.host;
    room::NONE_LEFT_OUT_FOR_TEST.store(true, Ordering::Relaxed);
    assert_eq!([player.plays(), player.plays()], [(true, true); 2]);
    room::NONE_LEFT_OUT_FOR_TEST.store(false, Ordering::Relaxed);
    let queue = swap_chain_queue().expect("its own queue");
    let still_reads: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    queue.wait_for(&still_reads, 1).expect("the queue waits");
    player.plays();
    let (began, ends) = (Instant::now(), Ends(still_reads.clone()));
    let at_last = std::thread::spawn(move || {
        let ends = ends;
        std::thread::sleep(ENDS_AT_LAST);
        unsafe { ends.0.Signal(1) }.expect("the end of the reads");
    });
    let _larger = std::mem::replace(&mut player.picture, a_picture_of(host, SMALLER));
    let shown = player.plays().0;
    let read = queue.completed() < queue.last();
    let size = size_of_the_buffers(host);
    let card = unsafe { host.device.GetDeviceRemovedReason() }.err().map_or(0, |lost| lost.code().0 as u32);
    println!(
        "{SWITCH}={}: after {:.1} s: shown {shown}, {size:?}, still read {read}, the card {card:#010x}",
        u8::from(waits),
        began.elapsed().as_secs_f64()
    );
    assert!(read, "the reads go on for {ENDS_AT_LAST:?}");
    assert_eq!((shown, size), if waits { (false, SIZE) } else { (true, SMALLER) });
    if waits {
        unsafe { still_reads.Signal(1) }.expect("the end of the reads");
        assert_eq!((player.plays().0, size_of_the_buffers(host)), (true, SMALLER), "the next image has the new size");
    }
    at_last.join().expect("its end");
    crate::host::idle();
    let card = unsafe { host.device.GetDeviceRemovedReason() }.err().map_or(0, |lost| lost.code().0 as u32);
    println!("{SWITCH}={}: the reads ended, the card {card:#010x}", u8::from(waits));
    println!("as it should");
}

fn an_image_the_graphics_queue_still_shows(host: &Host) -> ID3D12Fence {
    assert!(swap_chain_queue().is_none(), "the swap chain presents from the graphics queue");
    let still_reads: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    settle_now(WHY_SYNC);
    unsafe { host.graphics().0.Wait(&still_reads, 1) }.expect("the queue waits");
    let presenter = host.presenter.lock().expect("the swap chain");
    let shown = unsafe { presenter.as_ref().expect("a swap chain").swap_chain.present() };
    assert!(shown.is_ok(), "{shown:?}");
    still_reads
}

fn the_graphics_queue_shows(role: &str, waits: bool) {
    let moves = role == MOVES;
    SCREEN.store(if moves { OTHER } else { 0 }, Ordering::Relaxed);
    let mut player = Player::on_its_own_screen();
    let host = player.host;
    assert_eq!([player.plays().0, player.plays().0], [true; 2]);
    let _larger = if moves {
        SCREEN.store(OWN, Ordering::Relaxed);
        assert!(player.plays().0, "on another screen since now");
        std::thread::sleep(Duration::from_millis(1_050));
        None
    } else {
        Some(std::mem::replace(&mut player.picture, a_picture_of(host, SMALLER)))
    };
    let still_reads = an_image_the_graphics_queue_still_shows(host);
    println!("{SWITCH}={}: {role}: the image is still to be shown", u8::from(waits));
    let shown = player.plays().0;
    let before = (size_of_the_buffers(host), swap_chain_queue().is_some());
    println!("{SWITCH}={}: {role}: shown {shown}, {before:?}", u8::from(waits));
    unsafe { still_reads.Signal(1) }.expect("the end of the reads");
    if waits {
        assert_eq!((shown, before), (false, (SIZE, false)), "nothing is let go of");
        assert!(player.plays().0);
        let after = (size_of_the_buffers(host), swap_chain_queue().is_some());
        assert_eq!(after, if moves { (SIZE, true) } else { (SMALLER, false) }, "the next image finds the queue at rest");
    }
    crate::host::idle();
    println!("as it should");
}

#[test]
fn a_card_that_never_ends_is_not_waited_for_without_end() {
    let says = |finished| may_let_go(finished, "a trial");
    assert_eq!([(); 6].map(|()| says(false)), [false, false, false, false, true, false]);
    assert_eq!([true, false, false, false, false, false].map(says), [true, false, false, false, false, true]);
}

#[test]
fn what_the_graphics_queue_still_shows_is_not_let_go_of() {
    const NAME: &str = "what_the_graphics_queue_still_shows_is_not_let_go_of";
    if is_the_child() {
        return the_graphics_queue_shows(&std::env::var(ROLE).expect("a role"), std::env::var(SWITCH).as_deref() == Ok("1"));
    }
    for (role, own_queue) in [("its own screen", "0"), (MOVES, "auto")] {
        for on in ["1", "0"] {
            let dir = a_folder("still-shown");
            let mut child = a_player_s_process(module_path!(), NAME, &dir);
            child.env(ROLE, role).env("COROQ_FG_PRESENT_QUEUE", own_queue).env(SWITCH, on);
            let output = child.output().expect("a process");
            let [told, why] = [&output.stdout, &output.stderr].map(|out| String::from_utf8_lossy(out).into_owned());
            told.lines().filter(|line| line.contains(SWITCH)).for_each(|line| println!("{line}"));
            let faults = faults(&dir.join("layer.txt"));
            let all = format!("{SWITCH}={on}: {role}: {}\n{faults:?}\n{told}\n{why}", output.status);
            if on == "1" {
                assert!(output.status.success() && told.contains("as it should") && faults.is_empty(), "{all}");
            } else {
                println!("{SWITCH}={on}: {role}: the process ends by {}, {} faults told: {faults:?}", output.status, faults.len());
                let goes_on = told.contains(&format!("{role}: shown true"));
                let ended_by_the_fault = !matches!(output.status.code(), Some(0 | 101));
                let fell_before = ended_by_the_fault && !told.contains(&format!("{role}: shown "));
                assert!(told.contains("the image is still to be shown") && (goes_on || fell_before), "{all}");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[test]
fn the_buffers_change_size_once_nothing_reads_them() {
    const NAME: &str = "the_buffers_change_size_once_nothing_reads_them";
    if is_the_child() {
        return a_window_gets_smaller(std::env::var(SWITCH).as_deref() == Ok("1"));
    }
    for on in ["1", "0"] {
        let dir = a_folder("after-reads");
        let output = a_player_s_process(module_path!(), NAME, &dir).env(SWITCH, on).output().expect("a process");
        let [told, why] = [&output.stdout, &output.stderr].map(|out| String::from_utf8_lossy(out).into_owned());
        told.lines().filter(|line| line.contains(SWITCH)).for_each(|line| println!("{line}"));
        let faults = faults(&dir.join("layer.txt"));
        let all = format!("{SWITCH}={on}: {}\n{faults:?}\n{told}\n{why}", output.status);
        if on == "1" {
            assert!(told.contains("as it should") && faults.is_empty(), "{all}");
        } else {
            println!("{SWITCH}={on}: the process ends by {}, {} faults told", output.status, faults.len());
            assert!(told.contains("[32, 24], still read true"), "{all}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
