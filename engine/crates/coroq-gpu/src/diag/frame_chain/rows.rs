// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Write;
use std::path::Path;

use super::names::Role;
use super::track::{Event, What};

const MOST_BYTES: usize = 3 << 30;

pub(super) struct Rows {
    out: std::io::BufWriter<std::fs::File>,
    hz: f64,
    zero: Option<i64>,
    roles: Vec<Role>,
    line: Vec<u8>,
    written: usize,
}

fn cycles_a_second() -> u64 {
    let tsc = || unsafe { core::arch::x86_64::_rdtsc() };
    let (from, began) = (tsc(), std::time::Instant::now());
    std::thread::sleep(std::time::Duration::from_millis(20));
    let cycles = tsc().wrapping_sub(from);
    (cycles as f64 / began.elapsed().as_secs_f64()) as u64
}

impl Rows {
    pub(super) fn create(path: &Path) -> Option<Rows> {
        match std::fs::File::create(path) {
            Ok(file) => {
                let mut rows = Rows::new(file);
                rows.put(format_args!("frame_chain,1,cycles_hz,{}", cycles_a_second()));
                Some(rows)
            }
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "frame chain: no file; the lines alone (COROQ_FRAME_CHAIN)");
                None
            }
        }
    }

    fn new(file: std::fs::File) -> Rows {
        Rows {
            out: std::io::BufWriter::with_capacity(1 << 20, file),
            hz: super::frequency() as f64,
            zero: None,
            roles: Vec::new(),
            line: Vec::new(),
            written: 0,
        }
    }

    fn put(&mut self, row: std::fmt::Arguments) {
        self.line.clear();
        let _ = writeln!(self.line, "{row}");
        if self.written + self.line.len() > MOST_BYTES {
            if self.written < MOST_BYTES {
                self.written = MOST_BYTES;
                tracing::warn!("frame chain: the file has reached {} MiB, nothing more goes there", MOST_BYTES >> 20);
            }
            return;
        }
        self.written += self.line.len();
        let _ = self.out.write_all(&self.line);
    }

    pub(super) fn event(&mut self, thread: usize, e: &Event) {
        let zero = *self.zero.get_or_insert(e.from);
        let hz = self.hz;
        let us = |at: i64| (at - zero) as f64 * 1e6 / hz;
        let (from, to) = (us(e.from), us(e.to));
        let (kind, id, part) = (e.name.kind, e.name.id, e.name.part);
        match e.what {
            What::Ran => self.put(format_args!("ran,{thread},{kind:?},{id},{part},{from:.1},{to:.1},{}", e.key)),
            What::Waited => self.put(format_args!("waited,{thread},{kind:?},{from:.1},{to:.1},{:x}", e.key)),
            What::Woke => self.put(format_args!("woke,{thread},{from:.1},{:x}", e.key)),
            What::Queued => self.put(format_args!("queued,{thread},{id},{part},{from:.1},{}", e.key)),
            What::Sent => self.put(format_args!("sent,{thread},{from:.1}")),
            What::Holds => self.put(format_args!("holds,{from:.1},{id},{part},{}", e.key)),
            What::Card => self.put(format_args!("card,{part},{id},{:.1},{from:.1},{to:.1}", us(e.key as i64))),
            What::Job => {
                let (function, before) = (e.key as u32, (e.key >> 32) as f64 * 1e6 / hz);
                self.put(format_args!("job,{thread},{function:x},{from:.1},{to:.1},{id},{before:.1}"));
            }
            What::Step => self.put(format_args!("step,{thread},{:x},{from:.1},{to:.1}", e.key)),
            What::Worked => self.put(format_args!("worked,{thread},{from:.1},{id},{}", e.key)),
        }
    }

    pub(super) fn threads(&mut self, threads: impl Iterator<Item = (Role, u32)>) {
        for (n, (role, thread)) in threads.enumerate() {
            if self.roles.get(n) == Some(&role) {
                continue;
            }
            match self.roles.get_mut(n) {
                Some(known) => *known = role,
                None => self.roles.push(role),
            }
            self.put(format_args!("thread,{n},{role:?},{thread}"));
        }
        if let (Some(zero), Ok(unix)) = (self.zero, std::time::SystemTime::UNIX_EPOCH.elapsed()) {
            let counter = super::counter();
            let us = (counter - zero) as f64 * 1e6 / self.hz;
            let cycles = unsafe { core::arch::x86_64::_rdtsc() };
            self.put(format_args!("clock,{us:.1},{},{cycles},{counter}", unix.as_millis()));
        }
        let _ = self.out.flush();
    }
}
