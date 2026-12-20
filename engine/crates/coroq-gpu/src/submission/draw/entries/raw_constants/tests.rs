// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{HeldBuffers, Key, RawConstants};

fn bind(raw: &mut RawConstants, key: Key, next: &mut std::ops::Range<u32>) -> Option<(u32, bool)> {
    if let Some(slot) = raw.get(&key) {
        return Some((slot, false));
    }
    let slot = next.next()?;
    raw.insert(key, slot);
    Some((slot, true))
}

#[test]
fn raw_constants_reuse_within_their_scope_and_drop_on_a_refresh_or_a_change() {
    let mut raw = RawConstants::default();
    let mut next = 9..32;
    let key = (7, 0x1004, 256, 0x8000, 64);
    raw.scope((12, 4), 2);
    assert_eq!(bind(&mut raw, key, &mut next), Some((9, true)));
    raw.scope((12, 4), 2);
    assert_eq!(bind(&mut raw, key, &mut next), Some((9, false)));
    for other in [(8, 0x1004, 256, 0x8000, 64), (7, 0x2004, 256, 0x8000, 64), (7, 0x1004, 512, 0x8000, 64), (7, 0x1004, 256, 0x8000, 128)] {
        assert!(raw.get(&other).is_none());
    }
    for (list, refresh, seq) in [(12, 5, 2), (12, 5, 3), (13, 5, 3)] {
        raw.scope((list, refresh), seq);
        assert!(raw.is_empty());
        assert!(bind(&mut raw, key, &mut next).unwrap().1);
    }
    raw.clear();
    assert!(raw.is_empty());
}

#[test]
fn a_buffer_is_held_once_among_the_last_four() {
    let mut held = HeldBuffers::default();
    let mut retained = 0;
    for id in [1, 2, 1, 3, 4, 2, 5, 1] {
        held.hold(id, || retained += 1);
    }
    assert_eq!(retained, 6);
}
