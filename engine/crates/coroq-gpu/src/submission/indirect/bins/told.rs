// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::{Asked, KINDS, PROGRAMS, SAID, TIMES, noted};
use crate::submission::frame;

const HEADERS: usize = 256;
const HEADER: usize = 16;
const DETAILS: usize = 8;
const DETAIL: usize = 4;
const DETAILS_AT: usize = HEADERS * HEADER;
const WORDS: usize = DETAILS_AT + DETAILS * PROGRAMS * DETAIL;
const LANDED: u64 = 12;
const SAID_EVERY: u64 = 600;
const LINES: usize = 4000;
const SHOWN: usize = 8;
const ASTRAY: usize = 24;

struct Ring {
    _buffer: ID3D12Resource,
    data: usize,
    gpu: u64,
}

unsafe impl Send for Ring {}
unsafe impl Sync for Ring {}

fn ring() -> Option<&'static Ring> {
    static RING: OnceLock<Option<Ring>> = OnceLock::new();
    RING.get_or_init(|| {
        let bytes = (WORDS * 4) as u64;
        let (buffer, data) = crate::host::host()?.shared_buffer(crate::memory::host_pools::Pool::Bind, bytes)?;
        crate::host::name(&buffer, || "what was cut of the materials the rays hit".to_owned());
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        Some(Ring { _buffer: buffer, data: data as usize, gpu })
    })
    .as_ref()
}

struct Waiting {
    frame: u64,
    kind: usize,
    time: usize,
    header: usize,
    details: Option<usize>,
}

struct Told {
    next: [usize; 2],
    waiting: VecDeque<Waiting>,
    detailed: [[Option<u64>; TIMES]; KINDS],
    lines: usize,
    astray: usize,
}

static TOLD: Mutex<Told> = Mutex::new(Told {
    next: [0; 2],
    waiting: VecDeque::new(),
    detailed: [[None; TIMES]; KINDS],
    lines: 0,
    astray: 0,
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cut {
    pub(super) done: bool,
    pub(super) wrong: u32,
    pub(super) before: u32,
    pub(super) after: u32,
    pub(super) useful: u32,
    pub(super) rows: u32,
    pub(super) programs: u32,
    pub(super) cut: u32,
    pub(super) pieces: u32,
    pub(super) long: u32,
    pub(super) level: u32,
    pub(super) room: u32,
}

impl Cut {
    pub(super) fn read(word: impl Fn(usize) -> u32) -> Cut {
        Cut {
            done: word(0) == 1,
            wrong: word(1),
            before: word(2),
            after: word(3),
            useful: word(4),
            rows: word(5),
            programs: word(6),
            cut: word(7),
            pieces: word(8),
            long: word(9),
            level: word(10),
            room: word(11),
        }
    }
}

pub(super) fn room(asked: &Asked) -> Option<(u64, [u32; 2])> {
    let ring = ring()?;
    let now = frame::current();
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    told.read(ring, now);
    if told.waiting.len() == HEADERS {
        return None;
    }
    let header = told.next[0] % HEADERS;
    told.next[0] += 1;
    let due = &mut told.detailed[asked.kind][asked.time];
    let wanted = due.is_none_or(|last| now >= last + SAID_EVERY || now < last);
    let details = (wanted && told.waiting.iter().filter(|waiting| waiting.details.is_some()).count() < DETAILS).then(|| {
        told.detailed[asked.kind][asked.time] = Some(now);
        told.next[1] += 1;
        (told.next[1] - 1) % DETAILS
    });
    let details_at = details.map(|n| DETAILS_AT + n * PROGRAMS * DETAIL);
    let words = ring.data as *mut u32;
    unsafe {
        words.add(header * HEADER).write_bytes(0, HEADER);
        if let Some(at) = details_at {
            words.add(at).write_bytes(0, PROGRAMS * DETAIL);
        }
    }
    told.waiting.push_back(Waiting { frame: now, kind: asked.kind, time: asked.time, header, details });
    Some((ring.gpu, [(header * HEADER * 4) as u32, details_at.map_or(0, |at| (at * 4) as u32)]))
}

impl Told {
    fn read(&mut self, ring: &Ring, now: u64) {
        let word = |at: usize| unsafe { (ring.data as *const u32).add(at).read_volatile() };
        while let Some(waiting) = self.waiting.pop_front_if(|waiting| waiting.frame + LANDED <= now) {
            let cut = Cut::read(|n| word(waiting.header * HEADER + n));
            if !cut.done {
                continue;
            }
            let mut noted = noted();
            noted.saved(waiting.kind, waiting.time, if cut.wrong == 0 { cut.before.saturating_sub(cut.after) } else { 0 });
            if cut.wrong != 0 && self.astray < ASTRAY {
                self.astray += 1;
                tracing::warn!(target: "coroq_gpu::host", set = SAID[waiting.kind], ?cut, "materials the rays hit: a set stays as the title asks");
            }
            let Some(details) = waiting.details.filter(|_| self.lines < LINES) else { continue };
            self.lines += 1;
            let of = |place: usize| std::array::from_fn(|n| word(DETAILS_AT + (details * PROGRAMS + place) * DETAIL + n));
            let seen = &noted.kinds[waiting.kind].seen;
            let programs = seen.iter().enumerate().map(|(place, &program)| (program, of(place))).collect();
            tracing::info!(
                target: "coroq_gpu::host",
                frame = waiting.frame,
                "materials the rays hit, {} ({}), {} places taken by another program so far: {}",
                SAID[waiting.kind],
                waiting.time,
                noted.moved,
                said(&cut, programs)
            );
        }
    }
}

fn said(cut: &Cut, mut programs: Vec<(u64, [u32; 4])>) -> String {
    let mut line = format!(
        "{} groups launched as the title asks, {} once cut, {} with a point; {} lists in {} programs, {} programs cut into {} more \
         pieces of {} groups, {} places free; asked, cut and with a point, by program:",
        cut.before,
        cut.after,
        cut.useful,
        cut.rows,
        cut.programs,
        cut.cut,
        cut.pieces,
        1_u64 << cut.level.min(32),
        cut.room
    );
    programs.sort_unstable_by_key(|(program, [before, _, useful, _])| (std::cmp::Reverse(before.saturating_sub(*useful)), *program));
    for (program, [before, after, useful, _]) in programs.into_iter().take(SHOWN).filter(|(_, [before, ..])| *before != 0) {
        let _ = write!(line, " {program:016x}={before}/{after}/{useful}");
    }
    line
}
