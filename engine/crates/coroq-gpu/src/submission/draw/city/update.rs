// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Barrier, Mutex};
use std::thread::Scope;
use std::time::Instant;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{CreateSemaphoreW, INFINITE, ReleaseSemaphore, WaitForSingleObject};

use super::super::title_for_test::Dice;

const LINKS: usize = 250;
const BESIDE: usize = 600;
const SPREAD: [(f64, f64); 7] =
    [(0.0, 0.5), (0.25, 1.0), (0.5, 19.0), (0.75, 106.0), (0.9, 331.0), (0.99, 2045.0), (1.0, 2500.0)];
const SHORTER: f64 = 0.9;
const LINK_MICROS: f64 = 54.0;
const REFUSED: u32 = 3;
const SORTED: usize = 64;
const FAR: usize = 1 << 17;
const MIXED: u64 = 0x9E37_79B9_7F4A_7C15;

fn micros(part: f64) -> f64 {
    let k = SPREAD.iter().rposition(|&(at, _)| at <= part).unwrap_or(0).min(SPREAD.len() - 2);
    let ((from, short), (to, long)) = (SPREAD[k], SPREAD[k + 1]);
    short * (long / short).powf((part - from) / (to - from))
}

struct Tasks {
    links: Vec<usize>,
    beside: Vec<Vec<usize>>,
}

impl Tasks {
    fn new(percent: usize) -> Tasks {
        let mut dice = Dice(MIXED);
        let mut part = || (dice.roll() >> 11) as f64 / (1u64 << 53) as f64;
        let steps = |micros: f64| ((micros * percent as f64 / 100.0) as usize).max(1);
        let links = (0..LINKS).map(|_| steps(micros(part() * SHORTER))).collect();
        let mut beside = vec![Vec::new(); LINKS];
        for k in 0..BESIDE {
            let link = k * LINKS / BESIDE;
            beside[link].push(steps(micros(part()).min((LINKS - link) as f64 * LINK_MICROS * SHORTER)));
        }
        Tasks { links, beside }
    }
}

#[derive(Default)]
struct Graph {
    link: Option<usize>,
    last: Option<usize>,
    beside: VecDeque<usize>,
    running: usize,
    over: bool,
    begun: Option<Instant>,
    took: f64,
}

impl Graph {
    fn opens(&mut self, link: usize, tasks: &Tasks) -> usize {
        self.link = Some(link);
        self.beside.extend(&tasks.beside[link]);
        1 + tasks.beside[link].len()
    }

    fn done(&self) -> bool {
        self.link.is_none() && self.beside.is_empty() && self.running == 0
    }
}

struct Bell(HANDLE);

unsafe impl Send for Bell {}
unsafe impl Sync for Bell {}

impl Bell {
    fn new() -> Bell {
        Bell(unsafe { CreateSemaphoreW(std::ptr::null(), 0, i32::MAX, std::ptr::null()) })
    }

    fn rings(&self, times: usize) {
        unsafe { ReleaseSemaphore(self.0, times as i32, std::ptr::null_mut()) };
    }

    fn waits(&self) {
        unsafe { WaitForSingleObject(self.0, INFINITE) };
    }
}

impl Drop for Bell {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub(super) struct Update {
    threads: usize,
    tasks: Tasks,
    ended: Barrier,
    graph: Mutex<Graph>,
    more: Bell,
}

struct Own {
    mixed: [u32; SORTED],
    far: Vec<[u64; 8]>,
    at: usize,
}

impl Own {
    fn new(thread: usize) -> Own {
        let mut dice = Dice(MIXED.wrapping_mul(thread as u64 + 1));
        Own { mixed: std::array::from_fn(|_| dice.roll() as u32), far: vec![[0; 8]; FAR], at: thread }
    }

    fn works(&mut self, steps: usize) {
        for _ in 0..steps {
            let mut sorted = self.mixed;
            sorted.sort_unstable();
            self.at = (self.at.wrapping_mul(5) + 4099 + self.far[self.at][0] as usize) % FAR;
            self.far[self.at][1] ^= u64::from(sorted[self.at % SORTED]);
            self.mixed[self.at % SORTED] ^= self.at as u32;
        }
    }
}

impl Update {
    pub(super) fn new() -> Update {
        let threads = super::number("COROQ_TEST_CITY_UPDATE", 0);
        Update {
            threads,
            tasks: Tasks::new(super::number("COROQ_TEST_CITY_UPDATE_PERCENT", 100)),
            ended: Barrier::new(threads + 1),
            graph: Mutex::default(),
            more: Bell::new(),
        }
    }

    fn works(&self, thread: usize) {
        super::record::settle_beside();
        super::record::runs_at("COROQ_TEST_CITY_UPDATE_AT");
        let mut own = Own::new(thread);
        let mut refused = 0;
        loop {
            self.more.waits();
            let mut graph = self.graph.lock().unwrap();
            if graph.over {
                break;
            }
            if graph.done() {
                drop(graph);
                self.ended.wait();
                self.ended.wait();
                continue;
            }
            let link = graph.link.filter(|_| graph.last != Some(thread) || refused >= REFUSED);
            if link.is_some() {
                graph.link = None;
            }
            let Some(steps) = link.map(|link| self.tasks.links[link]).or_else(|| graph.beside.pop_front()) else {
                drop(graph);
                refused += 1;
                self.more.rings(1);
                std::thread::yield_now();
                continue;
            };
            refused = 0;
            graph.running += 1;
            drop(graph);
            own.works(steps);
            let mut graph = self.graph.lock().unwrap();
            graph.running -= 1;
            let mut rings = 0;
            if let Some(next) = link.map(|link| link + 1).filter(|&next| next < LINKS) {
                graph.last = Some(thread);
                rings = graph.opens(next, &self.tasks);
            }
            if graph.done() {
                graph.took = graph.begun.map_or(0.0, |at| at.elapsed().as_secs_f64() * 1e3);
                rings = self.threads;
            }
            drop(graph);
            if rings > 0 {
                self.more.rings(rings);
            }
        }
    }

    pub(super) fn begin<'s>(&'s self, scope: &'s Scope<'s, '_>) {
        for thread in 0..self.threads {
            std::thread::Builder::new()
                .name(format!("title: updates {}", thread + 1))
                .spawn_scoped(scope, move || self.works(thread))
                .expect("a thread of the update");
        }
    }

    pub(super) fn starts(&self) {
        if self.threads > 0 {
            let mut graph = self.graph.lock().unwrap();
            graph.last = None;
            graph.begun = Some(Instant::now());
            self.more.rings(graph.opens(0, &self.tasks));
        }
    }

    pub(super) fn ends(&self) -> f64 {
        self.ended.wait();
        let mut graph = self.graph.lock().unwrap();
        graph.begun = None;
        let took = graph.took;
        drop(graph);
        self.ended.wait();
        took
    }

    pub(super) fn end(&self) {
        self.graph.lock().unwrap().over = true;
        self.more.rings(self.threads);
    }
}
