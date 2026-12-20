// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::ResourceType;

use super::super::super::tables::Lasts;
use super::super::Seen;
use super::{StagedMemo, StagedScope};

fn memo() -> StagedMemo {
    StagedMemo { enabled: true, ..Default::default() }
}

#[test]
fn staged_memo_invalidates_on_scope_changes_and_epoch_wrap() {
    let mut memo = memo();
    let scope = StagedScope { heap_key: 1, list_id: 2, live_serial: 3, moved: 4, seq: 5, published: 6 };
    let mut seen = Seen::default();
    seen.named.set(2);
    let key = StagedMemo::key(&crate::submission::descriptor::Record { generation: 3, i: 11, carried: [0; 5] });
    assert_eq!(key, (3 << 32) | 11);
    let mut hit = |memo: &StagedMemo, key, region| {
        memo.repeat(key, region, &mut seen, true, Some(11), |_, n, texture| {
            assert_eq!(n, 2);
            assert!(!texture);
            Some(Lasts::Counts)
        })
        .map(|(e, _)| (e.slot, e.shape, e.bias()))
    };
    for changed in [
        StagedScope { heap_key: 7, ..scope },
        StagedScope { list_id: 7, ..scope },
        StagedScope { live_serial: 7, ..scope },
        StagedScope { moved: 7, ..scope },
        StagedScope { seq: 7, ..scope },
        StagedScope { published: 7, ..scope },
    ] {
        memo.sync(scope);
        memo.insert(key, 12, false, 11, 12);
        memo.sync(scope);
        assert_eq!(hit(&memo, key, (10, 3)), Some((12, 11, 12)));
        assert_eq!(hit(&memo, key, (10, 2)), None);
        assert_eq!(hit(&memo, key, (13, 3)), None);
        memo.sync(changed);
        assert_eq!(hit(&memo, key, (10, 3)), None);
        assert!(memo.entries[StagedMemo::index(key)].iter().any(|e| e.key == key));
    }
    memo.insert(key, 12, false, 10, 0);
    assert_eq!(hit(&memo, key, (10, 3)), None);
    memo.epoch = 1;
    memo.insert(key, 12, false, 11, 12);
    memo.epoch = u16::MAX;
    memo.observe_move(99);
    assert_eq!(memo.epoch, 1);
    assert_eq!(hit(&memo, key, (10, 3)), None);
    memo.insert(0, 12, false, 11, 0);
    assert_eq!(hit(&memo, 0, (10, 3)), None);
    let mut collisions = (1..).filter(|&k| k != key && StagedMemo::index(k) == StagedMemo::index(key));
    memo.insert(key, 12, false, 11, 12);
    memo.insert(collisions.next().unwrap(), 12, false, 11, 0);
    assert_eq!(hit(&memo, key, (10, 3)), Some((12, 11, 12)));
    memo.insert(collisions.next().unwrap(), 12, false, 11, 0);
    memo.insert(collisions.next().unwrap(), 12, false, 11, 0);
    assert_eq!(hit(&memo, key, (10, 3)), None);
}

#[test]
fn staged_memo_respects_seen_ready_and_does_not_skip_readable() {
    let mut memo = memo();
    let mut seen = Seen::default();
    let mut readable_calls = 0;
    let mut bind = |memo: &StagedMemo, seen: &mut Seen, kind, read, invalidate| {
        let result = memo.repeat(42, (10, 4), seen, read, None, |seen, n, texture| {
            seen.ready_with(n, kind, texture, |seen| {
                if invalidate {
                    seen.clear_readiness();
                }
            })
        });
        if result.is_none() && read {
            readable_calls += 1;
        }
        result.map(|(_, lasts)| lasts)
    };
    memo.insert(42, 12, true, 2, 0);
    seen.texture.set(2);
    assert!(bind(&memo, &mut seen, ResourceType::Srv, true, false) == None);
    seen.named.set(2);
    assert!(bind(&memo, &mut seen, ResourceType::Srv, true, false) == Some(Some(Lasts::Counts)));
    assert!(bind(&memo, &mut seen, ResourceType::Uav, true, false) == None);
    assert!(bind(&memo, &mut seen, ResourceType::Srv, true, true) == None);
    assert!(bind(&memo, &mut seen, ResourceType::Srv, false, false) == Some(None));
    memo.insert(42, 12, false, 11, 4);
    seen.read.set(2);
    assert!(bind(&memo, &mut seen, ResourceType::Srv, true, false) == Some(Some(Lasts::Counts)));
    assert!(bind(&memo, &mut seen, ResourceType::Srv, true, true) == None);
    seen.object_read.set(2);
    assert!(bind(&memo, &mut seen, ResourceType::Srv, true, false) == Some(Some(Lasts::Opening)));
    seen.object_read.clear();
    assert!(bind(&memo, &mut seen, ResourceType::Srv, true, false) == None);
    assert_eq!(readable_calls, 5);
}

#[test]
fn read_entry_memo_requires_matching_slot_and_ready() {
    let mut memo = memo();
    let mut seen = Seen::default();
    seen.named.set(2);
    memo.insert(42, 12, true, 0, 0);
    let read = |seen: &mut Seen, word| {
        memo.read_again(42, (10, 3), word, seen, |s, n, texture| s.ready_with(n, ResourceType::Srv, texture, |_| {}))
    };
    assert!(read(&mut seen, 12) == None);
    seen.texture.set(2);
    assert!(read(&mut seen, 12) == Some((true, Lasts::Counts)));
    assert!(read(&mut seen, 11) == None);
    seen.clear_readiness();
    assert!(read(&mut seen, 12) == None);
}
