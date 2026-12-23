// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::diag::turns::Turns;

static TURNS: Turns = Turns::of("COROQ_MIP_RELEASE_APART");

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_of(std::env::var("COROQ_MIP_RELEASE_APART").ok().as_deref());
        tracing::info!(
            on,
            "mip handles: the textures the title gives back are let go {} (COROQ_MIP_RELEASE_APART=0: by the thread \
             that gives them back, one at a time, as before)",
            if on { "by a thread of their own, a few at a time" } else { "by the thread that gives them back" }
        );
        on
    })
}

fn on_of(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

const TOGETHER: usize = 8;
const MOST_LEFT: usize = 4_096;
const QUIET_US: u64 = 1_000;
const LOOK_AGAIN: Duration = Duration::from_millis(1);
const MOST_WAIT: Duration = Duration::from_millis(100);

struct Left {
    handles: Mutex<Vec<u64>>,
    count: AtomicUsize,
}

impl Left {
    fn push(&self, handle: u64) -> bool {
        let mut handles = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        handles.push(handle);
        self.count.store(handles.len(), Relaxed);
        handles.len() >= MOST_LEFT
    }

    fn take(&self) -> Vec<u64> {
        let mut handles = self.handles.lock().unwrap_or_else(|e| e.into_inner());
        self.count.store(0, Relaxed);
        std::mem::take(&mut *handles)
    }
}

static LEFT: Left = Left { handles: Mutex::new(Vec::new()), count: AtomicUsize::new(0) };

struct Title {
    at_work: AtomicU32,
    last_us: AtomicU64,
}

impl Title {
    const fn new() -> Self {
        Self { at_work: AtomicU32::new(0), last_us: AtomicU64::new(0) }
    }

    fn begins(&self) {
        self.at_work.fetch_add(1, Relaxed);
    }

    fn ends(&self, now_us: u64) {
        self.last_us.fetch_max(now_us, Relaxed);
        self.at_work.fetch_sub(1, Relaxed);
    }

    fn quiet(&self, now_us: u64) -> bool {
        self.at_work.load(Relaxed) == 0 && now_us.saturating_sub(self.last_us.load(Relaxed)) >= QUIET_US
    }
}

static TITLE: Title = Title::new();

pub struct TitleAtWork(());

impl TitleAtWork {
    pub fn begins() -> Self {
        TITLE.begins();
        Self(())
    }
}

impl Drop for TitleAtWork {
    fn drop(&mut self) {
        TITLE.ends(crate::host::now_us());
    }
}

static LET_GO: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub fn given_back(handle: u64) {
    if !on() || !TURNS.on() {
        super::release(handle);
    } else if LEFT.push(handle) {
        wake();
    }
}

pub(super) fn submission() {
    if LEFT.count.load(Relaxed) != 0 {
        wake();
    }
}

fn wake() {
    let woken = queue().is_some_and(|queue| !matches!(queue.try_send(()), Err(TrySendError::Disconnected(()))));
    if !woken {
        let_go(&LEFT.take(), || {});
    }
}

fn wait_for_the_title(until: Instant) {
    while !TITLE.quiet(crate::host::now_us()) && Instant::now() < until {
        std::thread::sleep(LOOK_AGAIN);
    }
}

fn let_go(handles: &[u64], before_some: impl Fn()) {
    for some in handles.chunks(TOGETHER) {
        before_some();
        let began = Instant::now();
        super::release_together(some);
        LET_GO[1].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    }
    LET_GO[0].fetch_add(handles.len() as u64, Relaxed);
    LET_GO[2].fetch_max(handles.len() as u64, Relaxed);
}

#[cfg(test)]
pub(super) fn let_go_by_its_thread() -> u64 {
    LET_GO[0].load(Relaxed)
}

fn queue() -> Option<&'static SyncSender<()>> {
    static QUEUE: OnceLock<Option<SyncSender<()>>> = OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let (wake, woken) = std::sync::mpsc::sync_channel::<()>(1);
            let started = std::thread::Builder::new()
                .name("coroq-mip-release".to_owned())
                .spawn(move || {
                    for () in woken {
                        let until = Instant::now() + MOST_WAIT;
                        let_go(&LEFT.take(), || wait_for_the_title(until));
                    }
                });
            match started {
                Ok(_) => Some(wake),
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "mip handles: no thread of their own for the textures given back; the submission lets them go \
                         (COROQ_MIP_RELEASE_APART)"
                    );
                    None
                }
            }
        })
        .as_ref()
}

pub(super) fn report() {
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if LET_GO[0].load(Relaxed) == 0 || said.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
            return;
        }
        *said = Some(Instant::now());
    }
    let [handles, us, most] = LET_GO.each_ref().map(|n| n.swap(0, Relaxed));
    tracing::info!(
        "mip handles: {handles} textures given back by the title let go by a thread of their own since the last line, \
         in {:.1} ms, at most {most} at once (COROQ_MIP_RELEASE_APART)",
        us as f64 / 1e3
    );
}

#[cfg(test)]
mod tests {
    use super::super::{Content, Kind, Op, Range, destination, hand_out, issued, landed, parts, read_into, take, with_mips};
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn the_switch_is_on_unless_zero() {
        assert_eq!([None, Some(""), Some("1"), Some(" 0 ")].map(on_of), [true, true, true, false]);
    }

    #[test]
    fn a_thread_is_woken_without_a_submission_only_when_many_are_left() {
        let left = Left { handles: Mutex::new(Vec::new()), count: AtomicUsize::new(0) };
        assert_eq!((0..).find(|&n| left.push(n)), Some(MOST_LEFT as u64 - 1));
        assert_eq!((left.count.load(Relaxed), left.take().len()), (MOST_LEFT, MOST_LEFT));
        assert_eq!((left.count.load(Relaxed), left.take().len()), (0, 0));
    }

    #[test]
    fn the_title_is_quiet_a_moment_after_the_last_of_its_calls() {
        let title = Title::new();
        assert!(title.quiet(QUIET_US));
        title.begins();
        title.begins();
        title.ends(5_000);
        assert!(!title.quiet(5_000 + QUIET_US));
        title.ends(4_000);
        assert!(!title.quiet(5_000 + QUIET_US - 1));
        assert!(title.quiet(5_000 + QUIET_US));
    }

    fn brought(path: u32) -> u64 {
        let desc = [3, 0, 0, 0, 64, 0, 64, 0x10001, 28, 1, 0, 1, 0, 0];
        let key = crate::textures::resource::placed_desc_key(&desc);
        let size = crate::textures::events::handle_shape(&key, 0).expect("a shape").layout().size;
        let handle = hand_out(&Range {
            kind: Kind::Whole,
            texinfo: 0x1000 * path as usize,
            class: 0,
            desc,
            first: 0,
            size,
            cpu_read: false,
            shifted: false,
            content: Some(Content { path, index: 0 }),
        });
        let at = read_into(handle, 0, size).expect("memory for the read");
        issued(handle);
        landed(destination(at as usize, size as usize), Ok(()), None);
        handle
    }

    fn sent() {
        let shows = |op| match op {
            Op::Shows { handle, change, hosted } => Some((handle, change, hosted)),
            _ => None,
        };
        let shows: Vec<_> = take().into_iter().filter_map(shows).collect();
        shows.iter().for_each(|(_, _, hosted)| hosted.set_sent(1));
        crate::textures::events::handles_sent(&shows);
    }

    #[test]
    fn textures_let_go_by_their_own_thread_leave_as_one_at_a_time() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "textures_let_go_by_their_own_thread_leave_as_one_at_a_time", true);
        }
        crate::host::install_warp_or_say_why();
        crate::host::host().expect("a device");
        let handles: Vec<u64> = (1..=24).map(brought).collect();
        sent();
        let gone = |handles: &[u64]| {
            with_mips(|m| {
                let gone = |&handle: &u64| {
                    let (index, generation) = parts(handle).unwrap();
                    let slot = &m.slots[index as usize];
                    slot.record.is_none() && slot.generation == generation + 1 && m.free.contains(&index)
                };
                (handles.iter().filter(|handle| gone(handle)).count(), m.store.kept.len())
            })
        };
        assert_eq!(gone(&handles), (0, 0));
        handles[..4].iter().for_each(|&handle| super::super::release(handle));
        assert_eq!(gone(&handles), (4, 4));
        super::super::release_together(&[handles[4], handles[0], handles[5]]);
        assert_eq!(gone(&handles), (6, 6), "one given back twice is left out");
        let at_work = TitleAtWork::begins();
        handles[6..20].iter().for_each(|&handle| given_back(handle));
        submission();
        std::thread::sleep(MOST_WAIT / 4);
        assert_eq!(gone(&handles), (6, 6), "the title is at work");
        drop(at_work);
        let began = Instant::now();
        while LET_GO[0].load(Relaxed) < 14 && began.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(LOOK_AGAIN);
        }
        assert_eq!((gone(&handles), gone(&handles[..20]).0), ((20, 20), 20));
    }
}
