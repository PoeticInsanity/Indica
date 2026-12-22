// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use coroq_game::hooks::InstanceList;

const STRIDE: usize = 32;
const PERMITS: usize = 256;
const CAPACITY: usize = 47_500;

#[derive(Clone, Copy)]
struct Layout {
    add: usize,
    first: usize,
    end_at: usize,
    last: usize,
    full: usize,
}

impl Layout {
    fn checked(base: usize, size: usize, list: InstanceList) -> Option<Self> {
        let image_end = base.checked_add(size)?;
        let add = base.checked_add(list.add.rva)?;
        let first = base.checked_add(list.first)?;
        let end_at = base.checked_add(list.end_at)?;
        let span = end_at.checked_sub(first)?;
        let capacity = span / STRIDE;
        if base == 0
            || add.checked_add(list.add.entry.len())? > image_end
            || end_at.checked_add(size_of::<usize>())? > image_end
            || !first.is_multiple_of(align_of::<usize>())
            || !end_at.is_multiple_of(align_of::<AtomicUsize>())
            || !span.is_multiple_of(STRIDE)
            || capacity != CAPACITY
            || capacity <= PERMITS
        {
            return None;
        }
        let last = end_at.checked_sub(PERMITS.checked_mul(STRIDE)?)?;
        Some(Self { add, first, end_at, last, full: end_at })
    }

    fn moved_to(self, first: usize, room: usize) -> Option<Self> {
        let full = first.checked_add(room.checked_mul(STRIDE)?)?;
        let last = full.checked_sub(PERMITS * STRIDE)?;
        (first < last).then_some(Self { first, last, full, ..self })
    }

    fn check_cursor(self, end: usize) -> Result<(), Refusal> {
        let Self { first, last, full, .. } = self;
        if !(first..last).contains(&end) || !(end - first).is_multiple_of(STRIDE) {
            return Err(if (last..=full).contains(&end) && (end - last).is_multiple_of(STRIDE) {
                Refusal::Capacity
            } else {
                Refusal::Cursor
            });
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    Capacity,
    Cursor,
    Permit,
}

struct Permit<'a>(&'a AtomicUsize);

impl<'a> Permit<'a> {
    fn take(active: &'a AtomicUsize) -> Result<Self, Refusal> {
        active
            .fetch_update(Ordering::Acquire, Ordering::Relaxed, |n| n.checked_add(1).filter(|&next| next <= PERMITS))
            .map_err(|_| Refusal::Permit)?;
        Ok(Self(active))
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

fn forward(
    layout: Layout,
    active: &AtomicUsize,
    cursor: impl FnOnce() -> usize,
    original: impl FnOnce(usize) -> usize,
    instance: usize,
) -> Result<usize, Refusal> {
    let _permit = Permit::take(active)?;
    layout.check_cursor(cursor())?;
    Ok(original(instance))
}

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static LAYOUT: OnceLock<Layout> = OnceLock::new();
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static CAPACITY_SKIPS: AtomicU64 = AtomicU64::new(0);
static CURSOR_SKIPS: AtomicU64 = AtomicU64::new(0);
static PERMIT_SKIPS: AtomicU64 = AtomicU64::new(0);

fn log_due(next: &AtomicU64, now_ms: u64) -> bool {
    next.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |deadline| (now_ms >= deadline).then(|| now_ms.saturating_add(1000)))
        .is_ok()
}

fn refused(reason: Refusal) -> usize {
    let count = match reason {
        Refusal::Capacity => &CAPACITY_SKIPS,
        Refusal::Cursor => &CURSOR_SKIPS,
        Refusal::Permit => &PERMIT_SKIPS,
    };
    count.fetch_add(1, Ordering::Relaxed);
    static START: OnceLock<Instant> = OnceLock::new();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if log_due(&NEXT, START.get_or_init(Instant::now).elapsed().as_millis() as u64) {
        tracing::warn!(
            ?reason,
            full = CAPACITY_SKIPS.load(Ordering::Relaxed),
            bad_cursor = CURSOR_SKIPS.load(Ordering::Relaxed),
            permits = PERMIT_SKIPS.load(Ordering::Relaxed),
            "instance list: an append skipped"
        );
    }
    0
}

extern "system" fn add(instance: usize) -> usize {
    let trampoline = ORIGINAL.load(Ordering::Acquire);
    if trampoline == 0 {
        return 0;
    }
    let Some(&layout) = LAYOUT.get() else { return 0 };
    let original: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(trampoline) };
    forward(
        layout,
        &ACTIVE,
        || {
            unsafe { AtomicUsize::from_ptr(layout.end_at as *mut usize) }.load(Ordering::Acquire)
        },
        |arg| original(arg),
        instance,
    )
    .unwrap_or_else(refused)
}

fn wanted(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

pub(crate) fn install(blake3_hex: &str, base: usize, size_of_image: usize) {
    if !wanted(std::env::var("COROQ_INSTANCE_LIST_GUARD").ok().as_deref()) {
        return;
    }
    let Some(list) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.instance_list) else {
        tracing::warn!("instance list: no guard for this build (COROQ_INSTANCE_LIST_GUARD)");
        return;
    };
    let layout = Layout::checked(base, size_of_image, list).and_then(|layout| match super::scene_queue::moved_to() {
        Some((first, room)) => layout.moved_to(first, room),
        None => Some(layout),
    });
    let Some(layout) = layout else {
        tracing::warn!("instance list: the image's layout is not the table's; no guard");
        return;
    };
    let bytes = unsafe { std::slice::from_raw_parts(layout.add as *const u8, list.add.entry.len()) };
    if bytes != list.add.entry || LAYOUT.set(layout).is_err() {
        tracing::warn!("instance list: the append function is not the code the table names, or the guard is in already");
        return;
    }
    match unsafe { coroq_loader::detour(layout.add, list.add.entry, list.add.rip_relative, add as *const () as usize, &ORIGINAL) } {
        Ok(()) => tracing::info!("instance list: guard on, the last {PERMITS} records kept free (COROQ_INSTANCE_LIST_GUARD)"),
        Err(e) => tracing::warn!("instance list: guard not placed ({e})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
    const BASE: usize = 0x7ffd_1ea4_0000;
    const SIZE: usize = 0x957_f178;

    fn list() -> InstanceList {
        coroq_game::hooks::find_build_hooks(HASH).unwrap().instance_list.unwrap()
    }

    #[test]
    fn only_the_checked_span_and_whole_entry_are_taken() {
        let l = list();
        let layout = Layout::checked(BASE, SIZE, l).unwrap();
        assert_eq!(layout.first, 0x7ffd_27e4_bff0);
        assert_eq!(layout.last, 0x7ffd_27fb_d170);
        assert_eq!(layout.end_at, 0x7ffd_27fb_f170);
        assert_eq!((layout.last - layout.first) / STRIDE, 47_244);
        for (base, size) in [(0, SIZE), (BASE + 1, SIZE), (BASE, SIZE - 1), (usize::MAX - 7, SIZE)] {
            assert!(Layout::checked(base, size, l).is_none());
        }
        for first in [0, l.end_at + 32, l.end_at - 32, l.first + 8, l.first - 32, usize::MAX] {
            assert!(Layout::checked(BASE, SIZE, InstanceList { first, ..l }).is_none());
        }
        let mut bad = l;
        bad.end_at = usize::MAX;
        assert!(Layout::checked(BASE, SIZE, bad).is_none());
    }

    #[test]
    fn a_bad_or_full_cursor_leaves_the_instance_and_the_array_alone() {
        let layout = Layout::checked(BASE, SIZE, list()).unwrap();
        let Layout { first, last, end_at, .. } = layout;
        let active = AtomicUsize::new(0);
        for end in [0, first - 32, first - 1, first + 1, last - 1, last + 1, end_at + 32, usize::MAX, last, last + 32, end_at] {
            let cursor = AtomicUsize::new(end);
            let mut called = false;
            let result = forward(layout, &active, || cursor.load(Ordering::Relaxed), |_| {
                called = true;
                1
            }, 123);
            let expected = if [last, last + 32, end_at].contains(&end) { Refusal::Capacity } else { Refusal::Cursor };
            assert_eq!(result, Err(expected));
            assert!(!called);
            assert_eq!(active.load(Ordering::Relaxed), 0);
        }
        assert_eq!(forward(layout, &active, || first, |n| n + 1, 41), Ok(42));
        assert_eq!(forward(layout, &active, || last - STRIDE, |n| n, 7), Ok(7));
    }

    #[test]
    fn a_moved_array_is_followed_and_its_own_room_counts() {
        const HOME: usize = 0x7ffd_3000_0030;
        const ROOM: usize = 1 << 20;
        let built = Layout::checked(BASE, SIZE, list()).unwrap();
        let moved = built.moved_to(HOME, ROOM).unwrap();
        assert_eq!((moved.add, moved.end_at), (built.add, built.end_at));
        for entries in [0, 47_500, 47_501, ROOM - PERMITS - 1] {
            assert_eq!(moved.check_cursor(HOME + entries * STRIDE), Ok(()), "{entries}");
        }
        for entries in [ROOM - PERMITS, ROOM] {
            assert_eq!(moved.check_cursor(HOME + entries * STRIDE), Err(Refusal::Capacity), "{entries}");
        }
        for end in [built.first, HOME - STRIDE, HOME + 1, HOME + (ROOM + 1) * STRIDE] {
            assert_eq!(moved.check_cursor(end), Err(Refusal::Cursor), "{end:#x}");
        }
        assert!(built.moved_to(HOME, PERMITS).is_none());
        assert!(built.moved_to(usize::MAX - 64, ROOM).is_none());
    }

    #[test]
    fn permits_bound_appends_under_way() {
        let active = AtomicUsize::new(PERMITS);
        assert_eq!(Permit::take(&active).err(), Some(Refusal::Permit));
        let active = AtomicUsize::new(0);
        {
            let _held = Permit::take(&active).unwrap();
            assert_eq!(active.load(Ordering::Relaxed), 1);
        }
        assert_eq!(active.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn only_one_turns_it_on() {
        assert!(wanted(Some("1")));
        assert!(wanted(Some(" 1 ")));
        for v in [None, Some("0"), Some("on"), Some("true"), Some("")] {
            assert!(!wanted(v));
        }
    }
}
