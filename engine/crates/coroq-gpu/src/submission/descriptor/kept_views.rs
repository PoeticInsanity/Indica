// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;

use super::{View, entry_stands};

const KEPT: usize = 512;

struct Kept {
    i: u32,
    generation: u32,
    view: View,
}

thread_local! {
    static VIEWS: RefCell<Vec<Option<Kept>>> = const { RefCell::new(Vec::new()) };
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
    let _ = VIEWS.try_with(|kept| kept.borrow_mut().clear());
}

#[cfg(test)]
#[test]
fn a_kept_view_is_read_again_until_its_entry_is_given_to_another() {
    const I: u32 = (1 << 24) - 7;
    let view = View::Shader(0x70, Some([3; 10]));
    super::note_standing(I, 5);
    assert_eq!(find(I, 5), None);
    keep(I, 5, &view);
    assert_eq!(find(I, 5), Some(view.clone()));
    assert_eq!(find(I, 4), None, "a record of an earlier view");
    assert_eq!(find(I - KEPT as u32, 5), None, "another entry kept at the same place");
    super::note_standing(I, 6);
    assert_eq!(find(I, 5), None, "the entry was given back");
    assert_eq!(find(I, 6), None, "what it shows now was not read yet");
}
