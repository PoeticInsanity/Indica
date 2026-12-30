// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{LazyLock, OnceLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

pub(super) fn ring() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("COROQ_OVERLAY_RING").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "overlay: what a picture of F9, F10, the signs or the curtain is drawn with {} (COROQ_OVERLAY_RING: on unless 0)",
            if on {
                "comes back as soon as the card has drawn it, and a few pictures' memory is all they ever take"
            } else {
                "comes back once the title has also closed the lists it has open, each picture taking memory of its own until then"
            }
        );
        on
    });
    *ON
}

fn apart() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| {
        let on = std::env::var("COROQ_OVERLAY_MEMORY_BACK").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "overlay: the memory F9, F10 and the signs no longer use goes back {} (COROQ_OVERLAY_MEMORY_BACK: on unless 0)",
            if on { "on a thread of its own" } else { "on the presenting thread, while the picture is drawn" }
        );
        on
    });
    *ON
}

struct Gone(ID3D12Resource);

unsafe impl Send for Gone {}

static BACK: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn back_since() -> [u64; 3] {
    [0, 1, 2].map(|i| BACK[i].swap(0, Relaxed))
}

fn free(gone: Gone) {
    let _step = super::step("memory given back");
    let began = Instant::now();
    drop(gone.0);
    let ns = began.elapsed().as_nanos() as u64;
    BACK[0].fetch_add(1, Relaxed);
    BACK[1].fetch_add(ns, Relaxed);
    BACK[2].fetch_max(ns, Relaxed);
}

fn thread() -> Option<&'static Sender<Gone>> {
    static THREAD: OnceLock<Option<Sender<Gone>>> = OnceLock::new();
    THREAD
        .get_or_init(|| {
            let (hand, handed) = channel::<Gone>();
            std::thread::Builder::new()
                .name("coroq-overlay".into())
                .spawn(move || handed.into_iter().for_each(free))
                .map_err(|e| tracing::warn!(error = %e, "overlay: no thread to give its memory back"))
                .ok()
                .map(|_| hand)
        })
        .as_ref()
}

pub(super) fn ready() {
    let _ = apart().then(thread);
}

pub(super) fn give_back(resource: ID3D12Resource) {
    let gone = Gone(resource);
    match apart().then(thread).flatten() {
        Some(thread) => {
            if let Err(back) = thread.send(gone) {
                free(back.0);
            }
        }
        None => free(gone),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::time::Duration;

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::core::Interface;

    use super::*;
    use crate::host::Host;
    use crate::overlay::{self, glass, menu};
    use crate::submission::draw::title_for_test::{a_process_for, in_a_process_of_its_own, is_the_child};

    const SIZE: [u32; 2] = [2560, 1440];
    const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R10G10B10A2_UNORM;
    const SHOWN_LATE: u64 = 3;

    fn screen(host: &Host) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: SIZE[0].into(),
            Height: SIZE[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let mut made = None;
        unsafe {
            let rest = D3D12_RESOURCE_STATE_COPY_DEST;
            host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, rest, None, &mut made)
        }
        .expect("a screen");
        made.expect("a screen")
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let began = Instant::now();
        while !done() {
            assert!(began.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_menu_opened_over_a_loading_keeps_to_a_few_pictures_memory() {
        const NAME: &str = "a_menu_opened_over_a_loading_keeps_to_a_few_pictures_memory";
        const SWITCH: &str = "COROQ_OVERLAY_RING";
        const BEFORE: usize = 60;
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), NAME, true);
            let before = a_process_for(module_path!(), NAME, true).env(SWITCH, "0").output().expect("a process");
            let said = String::from_utf8_lossy(&before.stdout);
            assert!(before.status.success() && said.contains("1 passed"), "{said}");
            return print!("{said}");
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        let ring = std::env::var_os(SWITCH).is_none();
        let left_open = host.new_title_list(true, false).expect("a list of the title");
        crate::host::list_fence::title_list_opened(&left_open, false);
        let screen = screen(host);
        overlay::show_menu(menu::Sheet { opening: 1, ..menu::Sheet::default() });
        let flying = RefCell::new(VecDeque::new());
        let picture = || {
            let list = host.new_list().expect("a list");
            assert!(overlay::shown());
            let kept = overlay::record(host, &list.list, &screen, FORMAT, SIZE[0], SIZE[1], false);
            let drawn = kept.is_some();
            list.close();
            host.execute_own(&list);
            kept.into_iter().for_each(overlay::sent);
            until("the card draws", || crate::host::started() <= crate::host::finished() + SHOWN_LATE);
            let mut flying = flying.borrow_mut();
            flying.push_back(list);
            if flying.len() > 2 * SHOWN_LATE as usize {
                flying.pop_front();
            }
            drawn
        };
        until("the menu opens on its glass", || picture() && glass::held()[0] != 0);
        let pictures = if ring { 700 } else { BEFORE };
        let mut most = [0; 2];
        for _ in 0..pictures {
            assert!(picture());
            let held = glass::held();
            most = [0, 1].map(|i| held[i].max(most[i]));
        }
        assert_eq!(crate::host::list_fence::title_lists_open(), 1);
        println!("{pictures} pictures of the menu: the memory of {} at most, {} MB", most[0], most[1] >> 20);
        overlay::hide();
        std::thread::sleep(glass::IDLE + Duration::from_millis(50));
        let began = Instant::now();
        assert!(!overlay::shown());
        println!("given back in {:.2} ms of the presenting thread", began.elapsed().as_secs_f64() * 1e3);
        if !ring {
            return assert!(most[0] as usize >= BEFORE, "the title's list no longer holds them: this replays nothing");
        }
        assert!(most[0] <= 4 && most[1] <= 64 << 20, "{most:?}");
        assert!(began.elapsed() < Duration::from_millis(50));
        until("the card has it all back", || glass::held() == [0; 2]);
    }

    #[test]
    fn a_glass_lent_again_waits_for_the_drawing_before_it() {
        const NAME: &str = "a_glass_lent_again_waits_for_the_drawing_before_it";
        const LENT: usize = 4;
        if !is_the_child() {
            let checked = a_process_for(module_path!(), NAME, true).env("COROQ_D3D12_DEBUG", "1").output().expect("a process");
            let said = String::from_utf8_lossy(&checked.stdout);
            assert!(checked.status.success() && said.contains("1 passed"), "{said}");
            return print!("{said}");
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a device");
        if host.device.cast::<ID3D12InfoQueue>().is_err() {
            return println!("no debug layer on this PC: the states of the glass are not checked");
        }
        let said = || {
            host.log_messages();
            crate::host::debug_layer::messages()
        };
        let screen = screen(host);
        overlay::show_menu(menu::Sheet { opening: 1, ..menu::Sheet::default() });
        let kept = RefCell::new(Vec::new());
        let drawn = |times: usize| {
            let list = host.new_list().expect("a list");
            for _ in 0..times {
                kept.borrow_mut().extend(overlay::record(host, &list.list, &screen, FORMAT, SIZE[0], SIZE[1], false));
            }
            list.close();
            list
        };
        until("the letters of the menu are drawn", || {
            host.execute(&[&drawn(1)]);
            !kept.borrow().is_empty()
        });
        host.execute(&[&drawn(2 * LENT + 1)]);
        let [one, other] = [LENT, LENT].map(drawn);
        host.execute(&[&one, &other]);
        let lists: Vec<_> = (0..2 * LENT).map(|_| drawn(1)).collect();
        lists.iter().for_each(|list| _ = host.execute_own(list));
        until("the card draws", || crate::host::finished() >= crate::host::started());
        assert_eq!(kept.borrow().len(), 1 + 2 * LENT + 1 + 2 * LENT + 2 * LENT);
        assert_eq!(glass::held()[0] as usize, LENT, "all of them lent again");
        assert_eq!(said(), 0, "messages of Direct3D's debug layer");
        let wrong = host.new_list().expect("a list");
        for to in [D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE] {
            unsafe { wrong.list.ResourceBarrier(&[crate::host::transition(&screen, D3D12_RESOURCE_STATE_COPY_DEST, to)]) };
        }
        assert_eq!(said(), 1, "the debug layer looks at nothing");
    }
}
