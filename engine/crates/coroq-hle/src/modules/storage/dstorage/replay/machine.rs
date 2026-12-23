// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug)]
pub(super) struct Disk {
    pub(super) name: &'static str,
    pub(super) answers_us: u64,
    pub(super) bytes_per_us: u64,
}

pub(super) const NVME: Disk = Disk { name: "nvme", answers_us: 90, bytes_per_us: 3_000 };
pub(super) const SATA: Disk = Disk { name: "sata", answers_us: 160, bytes_per_us: 480 };
pub(super) const SLOW: Disk = Disk { name: "slow", answers_us: 400, bytes_per_us: 200 };
pub(super) const HELD: Disk = Disk { name: "held", answers_us: 10, bytes_per_us: 20_000 };
pub(super) const RECORDED: Disk = Disk { name: "own ", answers_us: 0, bytes_per_us: 0 };

pub(super) struct Drive {
    disk: Disk,
    free_at: u64,
}

impl Drive {
    pub(super) fn new(disk: Disk) -> Drive {
        Drive { disk, free_at: 0 }
    }

    pub(super) fn read(&mut self, now: u64, bytes: u64, recorded_us: u64) -> u64 {
        if self.disk.bytes_per_us == 0 {
            return now + recorded_us;
        }
        self.free_at = self.free_at.max(now) + bytes.div_ceil(self.disk.bytes_per_us);
        self.free_at + self.disk.answers_us
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Processor {
    pub(super) cores: usize,
    pub(super) threads: usize,
    pub(super) speed: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Taken {
    pub(super) held_off_ns: f64,
    pub(super) slowed_ns: f64,
    pub(super) worked_ns: f64,
}

const SECOND_THREAD: f64 = 0.3;
const QUANTUM_NS: f64 = 30e6;
const SHORTEST_NS: f64 = 1.0;

struct Thread {
    priority: i32,
    worker: bool,
    left: f64,
    quantum: f64,
}

pub(super) struct Processors {
    processor: Processor,
    now: f64,
    threads: Vec<Thread>,
    running: Vec<usize>,
    ready: VecDeque<usize>,
    pub(super) taken: Taken,
}

impl Processors {
    pub(super) fn new(processor: Processor) -> Processors {
        Processors {
            processor,
            now: 0.0,
            threads: Vec::new(),
            running: Vec::new(),
            ready: VecDeque::new(),
            taken: Taken::default(),
        }
    }

    pub(super) fn thread(&mut self, priority: i32, worker: bool) -> usize {
        self.threads.push(Thread { priority, worker, left: 0.0, quantum: QUANTUM_NS });
        self.threads.len() - 1
    }

    fn rate(&self, busy: usize) -> f64 {
        let paired = busy.saturating_sub(self.processor.cores);
        let whole = (busy - paired) as f64 + paired as f64 * SECOND_THREAD;
        self.processor.speed * whole / busy.max(1) as f64
    }

    fn highest_ready(&self) -> i32 {
        self.ready.iter().map(|&id| self.threads[id].priority).max().unwrap_or(i32::MIN)
    }

    fn step(&self) -> Option<f64> {
        let (rate, highest) = (self.rate(self.running.len()), self.highest_ready());
        self.running
            .iter()
            .map(|&id| {
                let thread = &self.threads[id];
                let turn = if highest >= thread.priority { thread.quantum } else { f64::INFINITY };
                (thread.left / rate).min(turn).max(SHORTEST_NS)
            })
            .min_by(f64::total_cmp)
    }

    pub(super) fn next(&self) -> Option<u64> {
        Some(((self.now + self.step()?) / 1e3 - 1e-6).ceil() as u64)
    }

    fn admit(&mut self) {
        while !self.ready.is_empty() {
            let highest = self.highest_ready();
            let at = self.ready.iter().position(|&id| self.threads[id].priority == highest).unwrap();
            if self.running.len() == self.processor.threads {
                let least = (0..self.running.len()).min_by_key(|&i| self.threads[self.running[i]].priority).unwrap();
                if self.threads[self.running[least]].priority >= highest {
                    return;
                }
                let chosen = self.ready.remove(at).unwrap();
                let put_off = std::mem::replace(&mut self.running[least], chosen);
                self.ready.push_front(put_off);
            } else {
                let chosen = self.ready.remove(at).unwrap();
                self.running.push(chosen);
            }
        }
    }

    fn count_what_is_taken(&mut self, step: f64) {
        let workers = self.running.iter().filter(|&&id| self.threads[id].worker).count();
        if workers == 0 {
            return;
        }
        let of_the_title = self.running.len() - workers;
        let kept_waiting = self.ready.iter().filter(|&&id| !self.threads[id].worker).count();
        self.taken.held_off_ns += step * kept_waiting.min(workers) as f64;
        self.taken.worked_ns += step * workers as f64;
        if of_the_title > 0 {
            let slower = 1.0 - self.rate(self.running.len()) / self.rate(of_the_title);
            self.taken.slowed_ns += step * of_the_title as f64 * slower;
        }
    }

    pub(super) fn advance(&mut self, to_us: u64) -> Vec<usize> {
        let to = to_us as f64 * 1e3;
        let mut done = Vec::new();
        while self.now < to && done.is_empty() {
            let step = self.step().map_or(to - self.now, |step| step.min(to - self.now));
            let (rate, highest) = (self.rate(self.running.len()), self.highest_ready());
            self.count_what_is_taken(step);
            self.now += step;
            let (threads, ready) = (&mut self.threads, &mut self.ready);
            self.running.retain(|&id| {
                let thread = &mut threads[id];
                thread.left -= step * rate;
                thread.quantum -= step;
                let (over, turned) = (thread.left <= SHORTEST_NS, thread.quantum <= SHORTEST_NS);
                if over || turned {
                    thread.quantum = QUANTUM_NS;
                }
                if over {
                    done.push(id);
                } else if turned && highest >= thread.priority {
                    ready.push_back(id);
                } else {
                    return true;
                }
                false
            });
            self.admit();
        }
        done
    }

    pub(super) fn run(&mut self, thread: usize, work_us: f64) {
        self.threads[thread].left = (work_us * 1e3).max(SHORTEST_NS);
        self.ready.push_back(thread);
        self.admit();
    }

    pub(super) fn prioritize(&mut self, thread: usize, priority: i32) {
        self.threads[thread].priority = priority;
        self.admit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Processor = Processor { cores: 1, threads: 1, speed: 1.0 };

    fn finish(processors: &mut Processors) -> Vec<(u64, usize)> {
        let mut ends = Vec::new();
        while let Some(next) = processors.next() {
            ends.extend(processors.advance(next).into_iter().map(|thread| (next, thread)));
        }
        ends
    }

    #[test]
    fn equal_threads_take_turns_and_a_higher_one_goes_first() {
        let mut one = Processors::new(ONE);
        let (a, b, high) = (one.thread(0, false), one.thread(0, false), one.thread(1, true));
        one.run(a, 40_000.0);
        one.run(b, 10_000.0);
        assert!(one.advance(5_000).is_empty());
        assert_eq!(one.taken.held_off_ns, 0.0);
        one.run(high, 1_000.0);
        assert_eq!(finish(&mut one), [(6_000, high), (41_000, b), (51_000, a)]);
        assert_eq!((one.taken.held_off_ns, one.taken.worked_ns), (1e6, 1e6));
    }

    #[test]
    fn a_lower_worker_holds_no_thread_of_the_title_off() {
        let mut one = Processors::new(ONE);
        let (title, worker) = (one.thread(0, false), one.thread(-1, true));
        one.run(worker, 2_000.0);
        assert!(one.advance(1_000).is_empty());
        one.run(title, 5_000.0);
        assert_eq!(finish(&mut one), [(6_000, title), (7_000, worker)]);
        assert_eq!((one.taken.held_off_ns, one.taken.slowed_ns), (0.0, 0.0));
    }

    #[test]
    fn a_second_thread_of_a_core_adds_a_third_and_slows_the_first() {
        let mut pair = Processors::new(Processor { cores: 1, threads: 2, speed: 1.0 });
        let (title, worker) = (pair.thread(0, false), pair.thread(-1, true));
        pair.run(title, 650.0);
        pair.run(worker, 650.0);
        assert_eq!(finish(&mut pair).last().unwrap().0, 1_000);
        assert!((pair.taken.slowed_ns - 350e3).abs() < 1.0);
    }

    #[test]
    fn a_disk_answers_after_its_wait_and_moves_one_read_at_a_time() {
        let mut drive = Drive::new(SATA);
        assert_eq!([0, 0, 1_000].map(|now| drive.read(now, 48_000, 7)), [260, 360, 1_260]);
        assert_eq!(Drive::new(RECORDED).read(10, 48_000, 7), 17);
    }
}
