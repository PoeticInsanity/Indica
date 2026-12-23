// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::{View, entry_stands};

const KEPT: usize = 512;

struct Kept {
    i: u32,
    generation: u32,
    view: View,
}

static CLEARED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Kept>>> = const { RefCell::new(Vec::new()) };
    static CLEARED_HERE: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn find(i: u32, generation: u32) -> Option<View> {
    let kept_now = |kept: &RefCell<Vec<Option<Kept>>>| {
        let kept = kept.borrow();
        let found = kept.get(i as usize % KEPT)?.as_ref()?;
        ((found.i, found.generation) == (i, generation) && entry_stands(i, generation)).then(|| found.view.clone())
    };
    VIEWS.try_with(kept_now).ok().flatten()
}

pub(super) fn keep(i: u32, generation: u32, view: &View) {
    let _ = VIEWS.try_with(|kept| {
        let mut kept = kept.borrow_mut();
        if kept.is_empty() {
            kept.resize_with(KEPT, || None);
        }
        kept[i as usize % KEPT] = Some(Kept { i, generation, view: view.clone() });
    });
}

pub(super) fn cleared() {
    CLEARED.fetch_add(1, Relaxed);
    cleared_here();
}

pub(super) fn cleared_here() {
    let cleared = CLEARED.load(Relaxed);
    if CLEARED_HERE.replace(cleared) != cleared {
        let _ = VIEWS.try_with(|kept| kept.borrow_mut().clear());
    }
}

#[cfg(test)]
fn stands(i: u32, generation: u32) {
    let _views = super::VIEWS.write().unwrap_or_else(|e| e.into_inner());
    super::note_standing(i, generation);
}

#[cfg(test)]
#[test]
fn a_kept_view_is_read_again_until_its_entry_is_given_to_another() {
    const I: u32 = (1 << 24) - 7;
    let view = View::Shader(0x70, Some([3; 10]));
    stands(I, 5);
    assert_eq!(find(I, 5), None);
    keep(I, 5, &view);
    assert_eq!(find(I, 5), Some(view.clone()));
    assert_eq!(find(I, 4), None, "a record of an earlier view");
    assert_eq!(find(I - KEPT as u32, 5), None, "another entry kept at the same place");
    stands(I, 6);
    assert_eq!(find(I, 5), None, "the entry was given back");
    assert_eq!(find(I, 6), None, "what it shows now was not read yet");
}

#[cfg(test)]
#[test]
fn the_views_another_thread_keeps_are_cleared_before_it_carries_out_more() {
    const I: u32 = (1 << 24) - 8;
    let (view, both) = (View::Shader(0x70, None), std::sync::Barrier::new(2));
    stands(I, 5);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            cleared_here();
            keep(I, 5, &view);
            both.wait();
            both.wait();
            assert_eq!(find(I, 5), Some(view.clone()));
            cleared_here();
            assert_eq!(find(I, 5), None);
        });
        both.wait();
        cleared();
        both.wait();
    });
}
