// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{WaitForSingleObject, WaitOnAddress, WakeByAddressAll};

use super::{CARRY_OUT, EMPTY, NEXT, SIGNAL};

const QUEUES: usize = 0x9AE_9950;
const QUEUE_COUNT: usize = 0x9AE_9958;
pub(super) const MIXER: usize = 0xA92_4088;
pub(super) const THREAD_S_QUEUE: usize = 0x10DC;
pub(super) const THREAD_S_RECORDER: usize = 0x10E0;
pub(super) const RECORDER_S_QUEUE: usize = 0x28;

pub(super) const PART: usize = 0x28;
pub(super) const DATA: usize = 0x08;
pub(super) const USED: usize = 0x18;
pub(super) const IDENTITY: usize = 0xC0;
pub(super) const WRITTEN_PART: usize = 0xC8;
pub(super) const NEXT_NUMBER: usize = 0xCC;
pub(super) const PLAYED: usize = 0xD0;
pub(super) const MAIN_THREAD: u32 = 0xF0A2_44EF;
pub(super) const SOUND_THREAD: u32 = 0xC052_0AEA;

const READY: usize = 0x28;
const DATE: usize = 0x2C;
const NUMBER: usize = 0x30;

pub(super) const TICK: usize = 0x1548;
pub(super) const BUS_COUNT: usize = 0x14;
pub(super) const BUSES: usize = 0x18;
pub(super) const BUS: usize = 0x820;

const DELAY: u32 = 3;
const QUEUES_FOLLOWED: usize = 32;
const PASSES: usize = 16;
const TWO_TICKS: Duration = Duration::from_micros(10_667);
const BETWEEN_LOOKS: Duration = Duration::from_millis(100);

const ON_A_BUS: u32 = 1;
const ON_THE_MIXER: u32 = 3;
const CHANGES_EFFECTS: [u32; 5] = [1, 2, 7, 8, 9];

pub(super) fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_volatile() }
}

pub(super) fn write<T>(at: usize, value: T) {
    unsafe { (at as *mut T).write_volatile(value) };
}

fn is_ready(header: usize) -> bool {
    unsafe { &*((header + READY) as *const AtomicU8) }.load(Ordering::Acquire) & 1 != 0
}

pub(super) fn may_be_of_the_graph(order: u32) -> bool {
    let (kind, operation) = (order & 7, order >> 3 & 0xFF);
    kind < ON_THE_MIXER || (kind == ON_THE_MIXER && operation > 1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Batch {
    pub(super) queue: usize,
    pub(super) part: usize,
    pub(super) number: u32,
    pub(super) due: bool,
    pub(super) sent: u64,
    pub(super) began: u64,
    pub(super) of_the_main_thread: bool,
    pub(super) meets_the_graph: bool,
    pub(super) hurried: bool,
}

fn of_the_graph(waiting: &[Batch], sent: Range<u64>) -> Vec<Batch> {
    let graph = || waiting.iter().filter(|batch| !batch.of_the_main_thread);
    let after_an_unknown = |batch: &Batch| graph().any(|older| older.sent == 0 && older.number < batch.number);
    let mut found: Vec<Batch> =
        graph().filter(|batch| sent.contains(&batch.sent) && !after_an_unknown(batch)).copied().collect();
    found.sort_unstable_by_key(|batch| batch.sent);
    found
}

pub(super) fn it_should_follow(batch: &Batch, waiting: &[Batch]) -> Vec<Batch> {
    if batch.of_the_main_thread && batch.due { of_the_graph(waiting, 1..batch.began) } else { Vec::new() }
}

pub(super) fn next_in_order(waiting: &[Batch]) -> Option<Vec<Batch>> {
    let mut run = Vec::new();
    for batch in waiting.iter().filter(|batch| batch.of_the_main_thread && batch.due) {
        let first = if batch.meets_the_graph || batch.hurried { it_should_follow(batch, waiting) } else { Vec::new() };
        let then = if batch.hurried { of_the_graph(waiting, batch.began + 1..batch.sent) } else { Vec::new() };
        let moves_the_graph = !(first.is_empty() && then.is_empty());
        run.extend(first);
        run.push(*batch);
        run.extend(then);
        if moves_the_graph {
            return Some(run);
        }
    }
    None
}

struct Sent {
    number: AtomicU32,
    sent: AtomicU64,
    began: AtomicU64,
    hurried: AtomicU8,
}

impl Sent {
    const fn none() -> Self {
        Sent { number: AtomicU32::new(0), sent: AtomicU64::new(0), began: AtomicU64::new(0), hurried: AtomicU8::new(0) }
    }
}

struct Last {
    sent: AtomicU64,
    micros: AtomicU64,
}

pub(super) struct Sends {
    count: AtomicU64,
    last: [Last; QUEUES_FOLLOWED],
    batches: [[Sent; 2]; QUEUES_FOLLOWED],
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Known {
    sent: u64,
    began: u64,
    hurried: bool,
}

impl Sends {
    pub(super) const fn new() -> Self {
        Sends {
            count: AtomicU64::new(0),
            last: [const { Last { sent: AtomicU64::new(0), micros: AtomicU64::new(0) } }; QUEUES_FOLLOWED],
            batches: [const { [const { Sent::none() }; 2] }; QUEUES_FOLLOWED],
        }
    }

    pub(super) fn note(&self, title: &Title, index: usize, at: Duration) {
        let (Some(last), Some(parts), Some(queue)) = (self.last.get(index), self.batches.get(index), title.queue(index)) else {
            return;
        };
        let Some(batch) = parts.get(read::<u32>(queue + WRITTEN_PART) as usize) else { return };
        let sent = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        let micros = at.as_micros() as u64;
        let since = micros.saturating_sub(last.micros.swap(micros, Ordering::Relaxed));
        batch.hurried.store(u8::from(u128::from(since) < TWO_TICKS.as_micros()), Ordering::Relaxed);
        batch.began.store(last.sent.swap(sent, Ordering::Relaxed), Ordering::Relaxed);
        batch.sent.store(sent, Ordering::Relaxed);
        batch.number.store(read(queue + NEXT_NUMBER), Ordering::Release);
    }

    fn known(&self, index: usize, part: usize, number: u32) -> Known {
        self.batches
            .get(index)
            .map(|parts| &parts[part])
            .filter(|batch| batch.number.load(Ordering::Acquire) == number)
            .map_or(Known::default(), |batch| Known {
                sent: batch.sent.load(Ordering::Relaxed),
                began: batch.began.load(Ordering::Relaxed),
                hurried: batch.hurried.load(Ordering::Relaxed) != 0,
            })
    }

    pub(super) fn put_in_order(&self, title: &Title, mixer: usize) -> u64 {
        let mut early = 0;
        for _ in 0..PASSES {
            let Some(run) = next_in_order(&title.waiting(self, read(mixer + TICK))) else { break };
            for batch in &run {
                title.play(mixer, batch);
                early += u64::from(!batch.due);
            }
        }
        early
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Crossing {
    pub(super) batch: Batch,
    pub(super) bus: Option<u32>,
}

impl Crossing {
    pub(super) fn all(title: &Title, sends: &Sends, mixer: usize) -> Vec<Crossing> {
        let waiting = title.waiting(sends, read(mixer + TICK));
        let crosses = |batch: &Batch| {
            let earlier = it_should_follow(batch, &waiting);
            (!earlier.is_empty()).then(|| {
                let theirs = || earlier.iter().flat_map(|first| title.buses_changed(first));
                let bus = title.buses_changed(batch).find(|bus| theirs().any(|other| other == *bus));
                Crossing { batch: *batch, bus }
            })
        };
        waiting.iter().filter_map(crosses).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Waited {
    pub(super) took: Duration,
    pub(super) played: bool,
}

pub(super) struct Waits {
    passes: AtomicU32,
    given_up_at: AtomicU64,
}

impl Waits {
    pub(super) const fn new() -> Self {
        Waits { passes: AtomicU32::new(0), given_up_at: AtomicU64::new(u64::MAX) }
    }

    pub(super) fn the_mixer_passed(&self) {
        self.passes.fetch_add(1, Ordering::Release);
        unsafe { WakeByAddressAll(self.passes.as_ptr().cast()) };
    }

    pub(super) fn until_played(&self, header: usize, longest: Option<Duration>) -> Option<Waited> {
        let semaphore = read::<usize>(header) as HANDLE;
        let takes_a_count = || unsafe { WaitForSingleObject(semaphore, 0) } == WAIT_OBJECT_0;
        let taken = takes_a_count();
        let waited = self.while_it_is_ready(header, longest);
        if !taken && !is_ready(header) {
            takes_a_count();
        }
        waited
    }

    fn while_it_is_ready(&self, header: usize, longest: Option<Duration>) -> Option<Waited> {
        let mut seen = self.passes.load(Ordering::Acquire);
        if !is_ready(header) {
            return None;
        }
        if longest.is_some() && self.given_up_at.load(Ordering::Relaxed) == u64::from(seen) {
            return Some(Waited { took: Duration::ZERO, played: false });
        }
        let began = Instant::now();
        while is_ready(header) {
            let left = longest.map_or(BETWEEN_LOOKS, |longest| longest.saturating_sub(began.elapsed()));
            if left.is_zero() {
                break;
            }
            let passes = self.passes.as_ptr().cast();
            unsafe { WaitOnAddress(passes, (&raw const seen).cast(), size_of::<u32>(), left.as_millis() as u32 + 1) };
            seen = self.passes.load(Ordering::Acquire);
        }
        let played = !is_ready(header);
        if !played {
            self.given_up_at.store(u64::from(seen), Ordering::Relaxed);
        }
        Some(Waited { took: began.elapsed(), played })
    }
}

#[repr(C)]
struct Reader {
    part: usize,
    at: u32,
    seen: u32,
    kept: u32,
}

pub(super) struct Title {
    queues: usize,
    queue_count: usize,
    mixer: usize,
    next: usize,
    carry_out: usize,
    empty: usize,
    signal: usize,
}

impl Title {
    pub(super) fn at(base: usize) -> Self {
        Title {
            queues: base + QUEUES,
            queue_count: base + QUEUE_COUNT,
            mixer: base + MIXER,
            next: base + NEXT,
            carry_out: base + CARRY_OUT,
            empty: base + EMPTY,
            signal: base + SIGNAL,
        }
    }

    pub(super) fn this_thread_s_queue() -> usize {
        Self::queue_of(super::super::title_tls_block())
    }

    pub(super) fn queue_of(thread: usize) -> usize {
        let recorder = read::<usize>(thread + THREAD_S_RECORDER);
        let at = if recorder != 0 { recorder + RECORDER_S_QUEUE } else { thread + THREAD_S_QUEUE };
        read::<u32>(at) as usize
    }

    pub(super) fn queue(&self, index: usize) -> Option<usize> {
        let queues = read::<usize>(self.queues);
        (queues != 0 && index < usize::from(read::<u16>(self.queue_count)))
            .then(|| read::<usize>(queues + 8 * index))
            .filter(|queue| *queue != 0)
    }

    pub(super) fn bus(&self, number: u32) -> Option<usize> {
        let mixer = read::<usize>(self.mixer);
        (mixer != 0 && number < read::<u32>(mixer + BUS_COUNT))
            .then(|| read::<usize>(mixer + BUSES))
            .filter(|buses| *buses != 0)
            .map(|buses| buses + BUS * number as usize)
    }

    pub(super) fn batch_being_written(&self, index: usize) -> Option<(usize, u32)> {
        let queue = self.queue(index)?;
        let part = read::<u32>(queue + WRITTEN_PART) as usize;
        let header = (part < 2).then(|| read::<usize>(queue + PART * part)).filter(|header| *header != 0)?;
        Some((header, read(queue + NEXT_NUMBER)))
    }

    pub(super) fn batch_waited_for(&self, index: usize) -> Option<(usize, bool)> {
        let identity = self.queue(index).map(|queue| read::<u32>(queue + IDENTITY)).filter(|id| *id != SOUND_THREAD)?;
        self.batch_being_written(index).map(|(header, _)| (header, identity == MAIN_THREAD))
    }

    pub(super) fn still_waits(&self, index: usize, number: u32) -> bool {
        let Some(queue) = self.queue(index) else { return false };
        let since = |field: usize| read::<u32>(queue + field).wrapping_sub(number) as i32;
        let is_being_played = || {
            let mut headers = (0..2).map(|part| read::<usize>(queue + PART * part));
            headers.any(|header| header != 0 && read::<u32>(header + NUMBER) == number && is_ready(header))
        };
        let written = since(NEXT_NUMBER);
        written == 0 || (written > 0 && (since(PLAYED) < 0 || is_being_played()))
    }

    fn orders(&self, queue: usize, part: usize) -> impl Iterator<Item = u32> {
        let part = queue + PART * part;
        let (orders, used) = (read::<usize>(part + DATA), read::<u32>(part + USED));
        let mut at = 0;
        std::iter::from_fn(move || {
            let word = (at < used).then(|| read::<u32>(orders + at as usize)).filter(|word| word >> 22 != 0)?;
            at += word >> 22;
            Some(word)
        })
    }

    fn buses_changed(&self, batch: &Batch) -> impl Iterator<Item = u32> {
        let orders = self.queue(batch.queue).map(|queue| self.orders(queue, batch.part));
        let changes = |word: &u32| word & 7 == ON_A_BUS && CHANGES_EFFECTS.contains(&(word >> 3 & 0xFF));
        orders.into_iter().flatten().filter(changes).map(|word| word >> 11 & 0x7FF)
    }

    pub(super) fn waiting(&self, sends: &Sends, tick: u32) -> Vec<Batch> {
        let mut waiting = Vec::with_capacity(4);
        for index in 0..usize::from(read::<u16>(self.queue_count)) {
            let Some(queue) = self.queue(index) else { continue };
            let identity = read::<u32>(queue + IDENTITY);
            if identity == SOUND_THREAD {
                continue;
            }
            let of_the_main_thread = identity == MAIN_THREAD;
            let ready = |part: usize| {
                let header = read::<usize>(queue + PART * part);
                (header != 0 && is_ready(header)).then(|| {
                    let number = read(header + NUMBER);
                    let Known { sent, began, hurried } = sends.known(index, part, number);
                    let due = tick >= read::<u32>(header + DATE).wrapping_add(DELAY);
                    let meets_the_graph = of_the_main_thread && self.orders(queue, part).any(may_be_of_the_graph);
                    Batch { queue: index, part, number, due, sent, began, of_the_main_thread, meets_the_graph, hurried }
                })
            };
            let mut parts = [ready(0), ready(1)];
            parts.sort_by_key(|batch| batch.map(|batch| batch.number));
            waiting.extend(parts.into_iter().flatten());
        }
        waiting
    }

    fn play(&self, mixer: usize, batch: &Batch) {
        let next: extern "system" fn(&mut Reader) -> usize = unsafe { std::mem::transmute(self.next) };
        let carry_out: extern "system" fn(usize, usize) = unsafe { std::mem::transmute(self.carry_out) };
        let empty: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(self.empty) };
        let signal: extern "system" fn(usize, u32) = unsafe { std::mem::transmute(self.signal) };
        let Some(queue) = self.queue(batch.queue) else { return };
        let part = queue + PART * batch.part;
        let header = read::<usize>(part);
        write(queue + PLAYED, read::<u32>(header + NUMBER));
        let mut reader = Reader { part, at: 0, seen: 0, kept: 0 };
        loop {
            let order = next(&mut reader);
            if order == 0 {
                break;
            }
            carry_out(mixer, order);
        }
        empty(part, reader.kept);
        write(header + READY, 0u8);
        signal(read(header), 1);
    }
}
