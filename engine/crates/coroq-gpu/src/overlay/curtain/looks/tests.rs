// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::{CLEAN_SCORE, EVERY, Phase, STATE, TILE, initial, record, record_in, show, wanted};
use super::*;
use crate::host::{Host, transition};
use crate::presentation::picture_looks::Form;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

const SIZE: [u32; 2] = [2560, 1440];

#[test]
fn a_look_waits_for_its_submission_and_no_longer_than_it_may() {
    let asked = Cell::new(0);
    let finished = || {
        asked.set(asked.get() + 1);
        asked.get() + 3
    };
    assert!(comes(7, MOST, finished) && asked.get() == 4);
    assert!(comes(0, Duration::ZERO, || 0));
    assert!(!comes(1, Duration::from_millis(5), || 0));
}

#[test]
fn looks_are_read_later_unless_the_switch_says_no() {
    assert!(asked(None) && asked(Some("1")));
    assert!(!asked(Some("0")) && !asked(Some(" 0 ")));
}

#[test]
fn a_look_leaves_a_generator_that_presents_by_itself_on() {
    assert!(!stops_when(true, true, true));
    assert!(stops_when(true, false, true), "the layer's own generation presents before a look is recorded");
    assert!(stops_when(false, true, true), "a look read at once is a present read back at once");
    assert!(stops_when(true, true, false), "the switch gives the former behaviour back");
}

fn picture(host: &Host, step: impl Fn(i32) -> i32) -> ID3D12Resource {
    let [width, height] = SIZE;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let views = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    unsafe {
        host.device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, None, &mut made)
            .expect("a picture");
        let picture = made.expect("a picture");
        let views: ID3D12DescriptorHeap = host.device.CreateDescriptorHeap(&views).expect("a heap of views");
        let view = views.GetCPUDescriptorHandleForHeapStart();
        host.device.CreateRenderTargetView(&picture, None, view);
        let (mut bars, mut left) = (Vec::new(), 0);
        for i in 0.. {
            let right = left + step(i);
            if i % 2 == 1 {
                bars.push(RECT { left, top: 0, right, bottom: height as i32 });
            }
            left = right;
            if left >= width as i32 {
                break;
            }
        }
        let list = host.new_list().expect("a list");
        list.list.ClearRenderTargetView(view, &[0.2, 0.2, 0.2, 1.0], None);
        list.list.ClearRenderTargetView(view, &[0.6, 0.5, 0.4, 1.0], Some(&bars));
        list.list.ResourceBarrier(&[transition(&picture, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
        list.close();
        host.execute(&[&list]);
        picture
    }
}

fn the_world_comes() {
    let now = Instant::now();
    let mut s = initial(now, 0, true);
    s.phase = Phase::Up;
    s.up_at = Some(now);
    s.game_at = Some(now);
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
    show(true);
}

fn scores() -> Vec<f32> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().expect("a state").scores.clone()
}

fn until(what: &str, done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(PAUSE);
    }
}

#[test]
fn a_look_read_later_says_what_one_read_at_once_says_and_holds_nobody() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_look_read_later_says_what_one_read_at_once_says_and_holds_nobody", true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a device");
    let ms = |began: Instant| began.elapsed().as_secs_f64() * 1e3;
    let mut said = Vec::new();
    for tiles in [true, false] {
        let picture = if tiles { picture(host, |_| TILE as i32) } else { picture(host, |i| 7 + i * i * 13 % 23) };
        let look = || {
            let list = host.new_list().expect("a list");
            let look = record(&host.device, &list.list, &picture, [0, 0, SIZE[0], SIZE[1]], SIZE).expect("a look");
            list.close();
            (list, look)
        };
        the_world_comes();
        let (list, at_once) = look();
        host.execute(&[&list]);
        let began = Instant::now();
        sent(at_once, 0);
        println!("tiles {tiles}: read at once, {:.2} ms of the presenting thread", ms(began));
        assert!(!in_flight() && scores().len() == 1);

        let gate: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        unsafe { host.graphics().0.Wait(&gate, 1) }.expect("the card waits");
        assert!(wanted(EVERY) && !wanted(EVERY + 1));
        let (list, later) = look();
        let (submission, _) = host.execute_own(&list);
        assert_ne!(submission, 0);
        let began = Instant::now();
        sent(later, submission);
        println!("tiles {tiles}: read later, {:.2} ms of the presenting thread", ms(began));
        std::thread::sleep(Duration::from_millis(30));
        assert!(in_flight() && !wanted(EVERY) && scores().len() == 1, "read before the card wrote it");
        if !tiles {
            over();
        }
        unsafe { gate.Signal(1) }.expect("the card goes on");
        until("the look is read", || !in_flight());
        let both = scores();
        assert!(both.len() == 2 && both[0] == both[1], "{both:?}");
        assert!(wanted(EVERY));
        said.push(both[0]);
    }
    assert!(reader().is_none(), "the thread goes with the curtain");
    assert!(said[0] > CLEAN_SCORE && said[0] > 2.0 * said[1], "{said:?}");
}

#[test]
fn the_whole_picture_says_what_its_rows_say() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "the_whole_picture_says_what_its_rows_say", true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a device");
    the_world_comes();
    for picture in [picture(host, |_| TILE as i32), picture(host, |i| 7 + i * i * 13 % 23)] {
        for form in [Form::Pieces, Form::Whole] {
            let look = || {
                let list = host.new_list().expect("a list");
                let look = record_in(form, &host.device, &list.list, &picture, [160, 100, 2080, 1200], [2080, 1200]);
                list.close();
                host.execute(&[&list]);
                look
            };
            let taken = look().unwrap_or_else(|| {
                std::thread::sleep(Duration::from_millis(60));
                look().expect("a look once its buffer has stood for a while")
            });
            sent(taken, 0);
        }
    }
    let said = scores();
    assert!(said.len() == 4 && said[0] == said[1] && said[2] == said[3] && said[0] > 2.0 * said[2], "{said:?}");
}

#[test]
fn a_look_of_a_fade_that_is_over_is_not_counted() {
    if !is_the_child() {
        return in_a_process_of_its_own(module_path!(), "a_look_of_a_fade_that_is_over_is_not_counted", true);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("a device");
    let picture = picture(host, |_| TILE as i32);
    the_world_comes();
    let list = host.new_list().expect("a list");
    let look = record(&host.device, &list.list, &picture, [0, 0, SIZE[0], SIZE[1]], SIZE).expect("a look");
    list.close();
    host.execute(&[&list]);
    the_world_comes();
    sent(look, 0);
    assert!(scores().is_empty());
}
