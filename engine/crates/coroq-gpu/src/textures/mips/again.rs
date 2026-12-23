// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Condvar, Mutex, Once, PoisonError};
use std::time::Duration;

use super::{Buffer, Hosted, Memory, Mips};
use crate::memory::ask_again::Refusal;
use crate::textures::events::Maker;

pub type ReadAgain = Box<dyn FnOnce(*mut u8) + Send + Sync>;

const EVERY: Duration = Duration::from_millis(50);

pub(super) enum Want {
    Levels { change: u64, offset: u64, len: usize, reads: Vec<(usize, ReadAgain)> },
    Loaded { at: usize, len: usize },
}

pub(super) struct Parked {
    pub(super) handle: u64,
    pub(super) want: Want,
    pub(super) refusal: Refusal,
}

static PARKED: Mutex<Vec<Parked>> = Mutex::new(Vec::new());
static CAME: Condvar = Condvar::new();

pub(super) fn park(parked: Parked) {
    static STARTED: Once = Once::new();
    PARKED.lock().unwrap_or_else(PoisonError::into_inner).push(parked);
    CAME.notify_one();
    STARTED.call_once(|| {
        if let Err(e) = std::thread::Builder::new().name("coroq-mip-again".to_owned()).spawn(run) {
            tracing::error!(error = %e, "textures: no thread to read again the levels refused for want of memory");
        }
    });
}

fn run() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    let mut waiting = Vec::new();
    loop {
        if !waiting.is_empty() {
            std::thread::sleep(EVERY);
        }
        {
            let mut came = PARKED.lock().unwrap_or_else(PoisonError::into_inner);
            while waiting.is_empty() && came.is_empty() {
                came = CAME.wait(came).unwrap_or_else(PoisonError::into_inner);
            }
            waiting.append(&mut came);
        }
        let textures = super::with_mips_read(|m| waiting.iter().map(|p| texture_of(m, p)).collect());
        waiting = pass(waiting, textures, look, ask);
    }
}

fn texture_of(m: &Mips, p: &Parked) -> Option<Arc<Hosted>> {
    let r = super::record_ref(m, p.handle).ok()?;
    match p.want {
        Want::Levels { change, .. } => r.changes.iter().find(|c| c.id == change && !c.given_up)?.hosted.clone(),
        Want::Loaded { .. } => r.shown.as_ref().map(|s| s.2.clone()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Waits,
    Ready,
    Never,
}

fn look(hosted: &Arc<Hosted>) -> Look {
    if hosted.waits(Maker::Thread) {
        Look::Waits
    } else if hosted.unmade() {
        Look::Never
    } else {
        Look::Ready
    }
}

fn pass<T>(
    waiting: Vec<Parked>,
    textures: Vec<Option<T>>,
    look: impl Fn(&T) -> Look,
    mut ask: impl FnMut(Parked, T) -> Option<Parked>,
) -> Vec<Parked> {
    let mut left = Vec::new();
    for (p, texture) in waiting.into_iter().zip(textures) {
        let Some(texture) = texture else { continue };
        match look(&texture) {
            Look::Ready if p.refusal.asks() => left.extend(ask(p, texture)),
            Look::Waits | Look::Ready => left.push(p),
            Look::Never => super::never_read(&p),
        }
    }
    left
}

fn ask(p: Parked, hosted: Arc<Hosted>) -> Option<Parked> {
    let Parked { handle, want, refusal } = p;
    let refused = |want, refusal: Refusal| {
        refusal.refused(true);
        Some(Parked { handle, want, refusal })
    };
    match want {
        Want::Levels { change, offset, len, reads } => {
            let Some(memory) = Memory::tried(len) else {
                return refused(Want::Levels { change, offset, len, reads }, refusal);
            };
            let at = memory.at;
            super::with_mips(|m| m.expect(Buffer::new(handle, Some(change), offset, memory, Some(refusal))));
            for (from, read) in reads {
                read(unsafe { at.add(from) });
            }
        }
        Want::Loaded { at, len } if super::loaded_again(handle, at, len, &hosted) => refusal.met(),
        want => return refused(want, refusal),
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use super::super::{Change, Hold, Kind, Outcome, PieceMasks, Range, Record, Whole, insert, land, late, record, set_apart};
    use super::*;
    use crate::memory::ask_again::Of;

    const LEN: usize = 8;

    fn change(id: u64) -> Change {
        Change {
            id,
            first: 0,
            new: (0, 1),
            shape: None,
            hosted: Some(Hosted::unallocated_handle()),
            open: 1,
            parked: 0,
            given_up: false,
            issued: true,
            done: PieceMasks::new(),
            sent: Default::default(),
            name: None,
            found: false,
        }
    }

    fn streamed(changes: impl IntoIterator<Item = Change>) -> (Mips, u64) {
        let mut m = Mips::default();
        let range = Range {
            kind: Kind::InPlace,
            texinfo: 0,
            class: 0,
            desc: [0; 14],
            first: 0,
            size: LEN as u64,
            cpu_read: false,
            shifted: false,
            content: None,
        };
        let handle = insert(&mut m, Record {
            range,
            key: [0; 14],
            shown: None,
            shown_name: None,
            shown_whole: false,
            target: 0,
            changes: VecDeque::from_iter(changes),
            next_change: 0,
            cpu_slices: BTreeMap::new(),
            cpu_image: None,
            loaded: None,
        });
        (m, handle)
    }

    fn expect(m: &mut Mips, handle: u64, refusal: Option<Refusal>) -> Arc<Memory> {
        let memory = Memory::of(vec![0; LEN]);
        let mut buffer = Buffer::new(handle, Some(0), 0, memory.clone(), refusal);
        buffer.again = Some(Vec::new());
        m.buffers.insert(memory.at as usize, buffer);
        memory
    }

    fn half(m: &mut Mips, handle: u64, memory: &Arc<Memory>, from: usize, outcome: Outcome, again: bool) -> Option<Whole> {
        let hold = Hold { memory: memory.clone(), from, len: LEN / 2, read: late::Read::new(handle, Some(0)) };
        super::super::BUFFERS.fetch_add(1, Relaxed);
        let whole = land(m, &hold, outcome, again.then(|| Box::new(|_: *mut u8| {}) as ReadAgain));
        if m.buffers.contains_key(&(memory.at as usize)) {
            super::super::BUFFERS.fetch_sub(1, Relaxed);
        }
        whole
    }

    fn open(m: &mut Mips, handle: u64) -> Vec<(u64, u32, bool)> {
        record(m, handle).ok().unwrap().changes.iter().map(|c| (c.id, c.open, c.waited_for())).collect()
    }

    #[test]
    fn levels_whose_read_is_refused_wait_apart_and_keep_their_place() {
        let (mut m, handle) = streamed([change(0), change(1)]);
        let memory = expect(&mut m, handle, None);
        assert!(half(&mut m, handle, &memory, 0, Outcome::Read, true).is_none());
        let Some(Whole::Short(b, 0)) = half(&mut m, handle, &memory, LEN / 2, Outcome::Short, true) else {
            panic!("the refused read was given up")
        };
        assert_eq!(b.again.map(|reads| reads.iter().map(|r| r.0).collect()), Some(vec![0, LEN / 2]));
        assert_eq!(open(&mut m, handle), [(0, 1, true), (1, 1, true)]);
        assert!(set_apart(&mut m, handle, 0));
        assert_eq!(open(&mut m, handle), [(0, 1, false), (1, 1, true)]);

        let memory = expect(&mut m, handle, Some(Refusal::none(Of::Contents)));
        assert!(half(&mut m, handle, &memory, LEN / 2, Outcome::Read, true).is_none());
        assert_eq!(open(&mut m, handle), [(0, 1, false), (1, 1, true)]);
        assert!(half(&mut m, handle, &memory, 0, Outcome::Lost, true).is_none());
        assert_eq!(open(&mut m, handle), [(1, 1, true)]);
    }

    #[test]
    fn a_read_that_failed_or_cannot_be_made_again_is_not_waited_for() {
        for (first, second, again) in [(Outcome::Short, Outcome::Lost, true), (Outcome::Short, Outcome::Read, false)] {
            let (mut m, handle) = streamed([change(0)]);
            let memory = expect(&mut m, handle, None);
            assert!(half(&mut m, handle, &memory, 0, first, true).is_none());
            assert!(half(&mut m, handle, &memory, LEN / 2, second, again).is_none());
            assert!(open(&mut m, handle).is_empty());
        }
    }

    #[test]
    fn levels_given_up_leave_their_place_whenever_their_read_comes_back() {
        let (mut m, handle) = streamed([change(0), change(1)]);
        assert!(set_apart(&mut m, handle, 0));
        record(&mut m, handle).ok().unwrap().changes[0].give_up();
        assert_eq!(open(&mut m, handle), [(0, 0, false), (1, 1, true)]);
        let memory = expect(&mut m, handle, Some(Refusal::none(Of::Contents)));
        assert!(half(&mut m, handle, &memory, 0, Outcome::Read, true).is_none());
        assert!(half(&mut m, handle, &memory, LEN / 2, Outcome::Short, true).is_none());
        assert_eq!(open(&mut m, handle), [(0, 0, false), (1, 1, true)]);

        let (mut m, handle) = streamed([change(0), change(1)]);
        record(&mut m, handle).ok().unwrap().changes[0].give_up();
        assert!(!set_apart(&mut m, handle, 0));
        assert_eq!(open(&mut m, handle), [(1, 1, true)]);
        assert!(!set_apart(&mut m, handle, 0) && !set_apart(&mut m, 0, 1));
    }

    #[test]
    fn a_pass_asks_what_is_still_wanted_and_ready_and_keeps_the_rest() {
        let asked = Arc::new(AtomicU32::new(0));
        let parked = |change| {
            let asked = asked.clone();
            let read = move |_: *mut u8| {
                asked.fetch_add(1, Relaxed);
            };
            let reads: Vec<(usize, ReadAgain)> = vec![(0, Box::new(read))];
            Parked {
                handle: 0,
                want: Want::Levels { change, offset: 0, len: LEN, reads },
                refusal: Refusal::none(Of::Contents),
            }
        };
        let changes = |all: &[Parked]| {
            let change = |p: &Parked| match p.want {
                Want::Levels { change, .. } => change,
                Want::Loaded { .. } => u64::MAX,
            };
            all.iter().map(change).collect::<Vec<_>>()
        };
        let waiting = (0..5).map(parked).collect();
        let textures = vec![None, Some(Look::Waits), Some(Look::Ready), Some(Look::Never), Some(Look::Ready)];
        let left = pass(waiting, textures, |t| *t, |p, _| {
            if changes(std::slice::from_ref(&p)) == [4] {
                return Some(p);
            }
            if let Want::Levels { reads, .. } = p.want {
                reads.into_iter().for_each(|(_, read)| read(std::ptr::null_mut()));
            }
            None
        });
        assert_eq!((changes(&left), asked.load(Relaxed)), (vec![1, 4], 1));
    }

    #[test]
    fn a_read_with_no_memory_has_an_address_of_its_own_and_nothing_behind_it() {
        let (a, b) = (Memory::reserved(3 << 20).unwrap(), Memory::reserved(1).unwrap());
        assert!(!a.at.is_null() && a.at != b.at && a.len == 3 << 20);
        let hold = |memory: &Arc<Memory>| Hold { memory: memory.clone(), from: 0, len: 1, read: late::Read::new(0, None) };
        assert!(hold(&a).has_no_memory() && !hold(&Memory::of(vec![0; LEN])).has_no_memory());
        assert_eq!(Outcome::of(Err(0x8007_000E_u32 as i32)), Outcome::Short);
        assert_eq!(Outcome::of(Err(0x8007_0026_u32 as i32)), Outcome::Lost);
        assert_eq!(Outcome::of(Ok(())), Outcome::Read);
    }
}
