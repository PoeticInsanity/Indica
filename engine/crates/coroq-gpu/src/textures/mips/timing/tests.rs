// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const CHANGES: u64 = 4;

fn work<T>(of: impl FnOnce() -> T) -> (T, [u64; 2]) {
    let before = [LOCKED.get(), LOOKED_AT.get()];
    let made = of();
    (made, [LOCKED.get() - before[0], LOOKED_AT.get() - before[1]])
}

fn asked(traces: &Traces, handle: u64, change: u64, first: u32) {
    let key = Key { handle, change };
    traces.lock().request(key, 0, None, first, 0).expect("a level asked for once");
}

fn resident(traces: &Traces, handle: u64, change: u64, first: u32) {
    asked(traces, handle, change, first);
    traces.resident(Key { handle, change }, 1, 1, false).0.expect("a level made resident once");
}

fn a_draws_work(textures: u64) -> [[u64; 2]; 3] {
    let traces = Traces::new();
    (0..textures).for_each(|handle| resident(&traces, handle, 0, 2));
    let (first, waited) = work(|| traces.drawn(textures / 2, 2, 7, 3));
    assert_eq!(first.expect("a first draw").draw_frame, Some(7));
    let (again, drawn) = work(|| traces.drawn(textures / 2, 2, 7, 4));
    assert!(again.is_none());
    let (other, stranger) = work(|| traces.drawn(textures + 1, 2, 7, 4));
    assert!(other.is_none());
    [waited, drawn, stranger]
}

#[test]
fn a_draw_does_the_same_work_however_many_textures_are_followed() {
    let work = [10, 1_000, FOLLOWED as u64].map(|textures| {
        let work = a_draws_work(textures);
        println!("{textures} textures followed: [locks, levels looked at] of a first draw, the next one, one of a texture not followed {work:?}");
        work
    });
    assert_eq!(work, [[[1, 1], [0, 0], [0, 0]]; 3]);
}

#[test]
fn only_the_last_levels_asked_for_are_followed() {
    let traces = Traces::new();
    let all = 3 * FOLLOWED as u64;
    (0..all).for_each(|handle| resident(&traces, handle, 0, 0));
    let registry = traces.lock();
    assert_eq!([registry.traces.len(), registry.asked.len()], [FOLLOWED; 2]);
    assert_eq!(registry.left_out, all - FOLLOWED as u64);
    drop(registry);
    assert!(traces.drawn(0, 0, 1, 2).is_none());
    assert_eq!(work(|| traces.drawn(0, 0, 1, 2)).1, [0; 2]);
    assert!(traces.drawn(all - 1, 0, 1, 2).is_some());
    let shown = traces.lock().presented(1, 5);
    assert_eq!(shown.iter().map(|trace| trace.key_handle).collect::<Vec<_>>(), [all - 1]);
    assert!(traces.lock().drawn.is_empty());
}

#[test]
fn a_level_no_draw_shows_is_not_looked_for_without_end() {
    let traces = Traces::new();
    resident(&traces, 9, 0, 3);
    let (_, looks) = work(|| (0..4 * u64::from(LOOKS_IN_VAIN)).for_each(|n| assert!(traces.drawn(9, 1, n, n).is_none())));
    assert_eq!(looks, [u64::from(LOOKS_IN_VAIN); 2]);
    assert_eq!(traces.lock().left_out, 1);
}

#[derive(Default)]
struct Walked(Vec<(Key, u32, bool, Option<u64>)>);

impl Walked {
    fn resident(&mut self, key: Key) {
        self.0.retain(|(older, _, resident, drawn)| {
            older.handle != key.handle || older.change >= key.change || !resident || drawn.is_some()
        });
        self.0.iter_mut().filter(|trace| trace.0 == key).for_each(|trace| trace.2 = true);
    }

    fn drawn(&mut self, handle: u64, first: u32, frame: u64) -> Option<Key> {
        let waits = |trace: &&mut (Key, u32, bool, Option<u64>)| {
            trace.0.handle == handle && trace.1 == first && trace.2 && trace.3.is_none()
        };
        let trace = self.0.iter_mut().filter(waits).max_by_key(|trace| trace.0.change)?;
        trace.3 = Some(frame);
        Some(trace.0)
    }

    fn presented(&mut self, frame: u64) -> Vec<Key> {
        let shown = |trace: &(Key, u32, bool, Option<u64>)| trace.3.is_some_and(|drawn| drawn <= frame);
        let keys = self.0.iter().filter(|trace| shown(trace)).map(|trace| trace.0).collect();
        self.0.retain(|trace| !shown(trace));
        keys
    }
}

#[test]
fn the_first_draws_are_those_a_walk_over_every_texture_finds() {
    let (traces, mut walked) = (Traces::new(), Walked::default());
    let mut rolled = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |n: u64| {
        rolled ^= rolled << 13;
        rolled ^= rolled >> 7;
        rolled ^= rolled << 17;
        rolled % n
    };
    let key_of = |trace: Trace| Key { handle: trace.key_handle, change: trace.key_change };
    let (mut firsts, mut shown) = (0, 0);
    for frame in 0..40_000_u64 {
        let key = Key { handle: below(24), change: below(CHANGES) };
        let first = below(3) as u32;
        match below(8) {
            0 | 1 => {
                if traces.lock().request(key, 0, None, first, frame).is_some() {
                    walked.0.push((key, first, false, None));
                }
            }
            2 => {
                let fresh = traces.resident(key, frame, 1, false).0.is_some();
                assert_eq!(fresh, walked.0.iter().any(|trace| trace.0 == key && !trace.2));
                if fresh {
                    walked.resident(key);
                }
            }
            3..=5 => {
                let told = traces.drawn(key.handle, first, frame, frame).map(key_of);
                assert_eq!(told, walked.drawn(key.handle, first, frame), "frame {frame}");
                firsts += u64::from(told.is_some());
            }
            6 => {
                let until = frame.saturating_sub(below(4));
                let mut told: Vec<Key> = traces.lock().presented(until, frame).into_iter().map(key_of).collect();
                let mut all = walked.presented(until);
                told.sort_unstable();
                all.sort_unstable();
                assert_eq!(told, all, "frame {frame}");
                shown += told.len();
            }
            _ if below(6) == 0 => {
                let gone = traces.lock().release(key.handle).len();
                let before = walked.0.len();
                walked.0.retain(|trace| trace.0.handle != key.handle);
                assert_eq!(gone, before - walked.0.len());
            }
            _ => {}
        }
    }
    println!("{firsts} first draws and {shown} first presents, the same both ways");
    assert!(firsts > 1_000 && shown > 1_000);
}
