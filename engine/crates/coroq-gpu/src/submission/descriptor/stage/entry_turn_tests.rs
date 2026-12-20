// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn numbered_in_checks_both_ends_without_overflow() {
    for (base, slots) in [(10, 7), (10, 0), (u32::MAX - 5, 6)] {
        for index in [0, base - 1, base, base + 1, 16, 17, 18, u32::MAX] {
            let old = index.checked_sub(base).filter(|&n| n < slots).map(|n| n as usize);
            assert_eq!(numbered_in(base, slots, index), old);
        }
    }
}

#[test]
fn a_poisoned_entry_lock_is_taken() {
    let e = Entry::default();
    assert!(
        std::panic::catch_unwind(|| {
            let _held = e.kept.lock().unwrap();
            panic!("maker unwound");
        })
        .is_err()
    );
    assert!(matches!(entry_turn(&e, 1, None), EntryTurn::Held(_)));
}

#[test]
fn a_busy_entry_gives_a_direct_view_and_publishes_nothing() {
    let view = View::Shader(0x5100, None);
    let [i, generation] = crate::submission::descriptor::words_for(view.clone());
    let e = TABLE.entry(i).unwrap();
    let before = moved();
    let key = e.key.load(Acquire);
    let held = e.kept.lock().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            assert!(matches!(take_kept(i, generation), Got::Direct(v) if v == view));
        });
    });
    assert!(held.is_none());
    assert!(e.view.load(Acquire).is_null());
    assert_eq!(e.key.load(Acquire), key);
    assert_eq!(moved(), before);
    assert!(matches!(busy_entry(Some(View::Constant(1, 2))), Got::Other(_)));
}

#[test]
fn a_released_view_is_gone_not_direct() {
    let [i, generation] = crate::submission::descriptor::words_for(View::Shader(0x5177, None));
    crate::submission::descriptor::forget(0x5177);
    let _held = TABLE.entry(i).unwrap().kept.lock().unwrap();
    assert!(matches!(take_kept(i, generation), Got::Gone));
}

#[test]
fn the_prefetched_view_equals_the_locked_one() {
    let [i, generation] = crate::submission::descriptor::words_for(View::Shader(0x5188, None));
    let prefetched = view_at(i, generation).unwrap();
    {
        let _held = TABLE.entry(i).unwrap().kept.lock().unwrap();
        assert_eq!(Some(prefetched), view_at(i, generation));
    }
    crate::submission::descriptor::forget(0x5188);
    assert!(view_at(i, generation).is_none());
    assert!(matches!(take_kept(i, generation), Got::Gone));
}
