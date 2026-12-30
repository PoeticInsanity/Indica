// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList;
use windows::core::Interface;

const BYTES: u32 = 1;

#[inline(always)]
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PASS_NAMES").is_ok_and(|v| v.trim() == "1");
        if on {
            let lists = if super::takes_times() { "directly, as their times are taken too" } else { "as without names" };
            tracing::info!(
                "the card's passes are named in the lists, for a tool that reads the card's counters; the lists are written \
                 {lists} (COROQ_PASS_NAMES=1)"
            );
        }
        on
    })
}

pub(super) fn text(scope: Option<&str>, name: &str) -> Vec<u8> {
    let said = format!("{} / {name}", scope.unwrap_or("no phase named"));
    said.bytes().filter(|b| *b != 0).chain([0]).collect()
}

#[cfg(test)]
pub(crate) static TURNED: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

pub(crate) fn turns(list: &ID3D12GraphicsCommandList, ends: bool, name: Option<&[u8]>) {
    #[cfg(test)]
    for (counted, turned) in TURNED.iter().zip([name.is_some(), ends]) {
        counted.fetch_add(u64::from(turned), std::sync::atomic::Ordering::Relaxed);
    }
    if ends {
        unsafe { list.EndEvent() };
    }
    if let Some(name) = name {
        unsafe { list.BeginEvent(BYTES, Some(name.as_ptr().cast()), name.len() as u32) };
    }
}

#[cfg(test)]
pub(super) fn begins(list: &ID3D12GraphicsCommandList, scope: Option<&str>, name: &str) {
    turns(list, false, Some(&text(scope, name)));
}

#[cfg(test)]
pub(super) fn ends(list: &ID3D12GraphicsCommandList) {
    turns(list, true, None);
}

struct Ours {
    list: usize,
    split: bool,
}

thread_local! {
    static OURS: RefCell<Vec<Ours>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn opens(list: &ID3D12GraphicsCommandList, name: &str) {
    let at = list.as_raw() as usize;
    OURS.with_borrow_mut(|ours| {
        ours.retain(|one| one.list != at);
        ours.push(Ours { list: at, split: false });
    });
    turns(list, false, Some(&text(None, name)));
}

pub(super) fn splits(list: &ID3D12GraphicsCommandList, name: &str) -> bool {
    let at = list.as_raw() as usize;
    let first = OURS.with_borrow_mut(|ours| {
        ours.iter_mut().find(|one| one.list == at).is_some_and(|one| !std::mem::replace(&mut one.split, true))
    });
    if first {
        turns(list, true, Some(&text(None, name)));
    }
    first
}

pub(super) fn closes(list: &ID3D12GraphicsCommandList) {
    let at = list.as_raw() as usize;
    let open = OURS.with_borrow_mut(|ours| {
        let place = ours.iter().position(|one| one.list == at);
        place.map(|place| ours.swap_remove(place)).is_some()
    });
    if open {
        turns(list, true, None);
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D12::{D3D12_COMMAND_LIST_TYPE_DIRECT, ID3D12CommandAllocator};

    use super::*;

    #[test]
    fn a_name_says_its_phase_and_ends_with_one_zero() {
        assert_eq!(text(Some("phase 67: scenery"), "draws"), b"phase 67: scenery / draws\0");
        assert_eq!(text(None, "a\0b"), b"no phase named / ab\0");
    }

    #[test]
    fn a_list_of_ours_is_named_from_its_opening_to_its_end_and_split_once() {
        let device = crate::host::software_device();
        let list: ID3D12GraphicsCommandList = unsafe {
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list")
        };
        let there = |list: usize| OURS.with_borrow(|ours| ours.iter().any(|one| one.list == list));
        let at = list.as_raw() as usize;
        closes(&list);
        opens(&list, "layer: one");
        assert!(there(at));
        assert!(splits(&list, "layer: two"));
        assert!(!splits(&list, "layer: three"));
        closes(&list);
        assert!(!there(at));
        assert!(!splits(&list, "layer: four"), "a list that was closed");
        unsafe { list.Close() }.expect("each name that begins ends");
    }
}
