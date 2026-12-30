// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST, ID3D12Resource};
use windows::core::Interface;

use super::{Chunk, Command};
use crate::diag::turns::Turns;
use crate::submission::barriers::GlobalBarrier;

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_COPY_ROWS";
const LONGEST: usize = 64;

pub(crate) fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked_of(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the game's copies of buffers on the card: {} (COROQ_COPY_ROWS: on by default, 0 off)",
            if on {
                "those that follow one another and touch no byte of each other share one wait before them and one after"
            } else {
                "the whole card waits before and after each"
            }
        );
        on
    })
}

fn asked_of(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0" | "off" | "false"))
}

pub(super) fn on() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    asked() && TURNS.on()
}

#[derive(Clone, Copy)]
pub(crate) struct Copied<'a> {
    pub(crate) to: (&'a ID3D12Resource, u64),
    pub(crate) from: (&'a ID3D12Resource, u64),
    pub(crate) title: [u64; 2],
    pub(crate) bytes: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Answer {
    Joins,
    Begins,
    Meets,
}

fn same(a: &ID3D12Resource, b: &ID3D12Resource) -> bool {
    a.as_raw() == b.as_raw()
}

fn clear([a, of_a]: [u64; 2], [b, of_b]: [u64; 2]) -> bool {
    a.saturating_add(of_a) <= b || b.saturating_add(of_b) <= a
}

impl Copied<'_> {
    fn within_a_buffer(&self) -> bool {
        same(self.to.0, self.from.0)
    }

    fn apart_on_the_card(&self, done: &Command) -> bool {
        let Command::Copy(to, at, from, _, bytes) = done else { return false };
        !same(to, self.from.0)
            && !same(from, self.to.0)
            && (!same(to, self.to.0) || clear([*at, *bytes], [self.to.1, self.bytes]))
    }

    fn apart_for_the_title(&self, [to, from, bytes]: [u64; 3]) -> bool {
        let [written, read] = self.title.map(|at| [at, self.bytes]);
        clear([to, bytes], written) && clear([to, bytes], read) && clear([from, bytes], written)
    }
}

struct Tail {
    copies: Range<usize>,
    put_back: Range<usize>,
}

fn puts_back(command: &Command) -> bool {
    matches!(command, Command::Transition(_, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON))
}

fn tail(commands: &[Command], after: GlobalBarrier) -> Option<Tail> {
    let (last, rest) = commands.split_last()?;
    if !matches!(last, Command::Global(wait) if *wait == after) {
        return None;
    }
    let since = |end: usize, of: fn(&Command) -> bool| rest[..end].iter().rposition(|c| !of(c)).map_or(0, |at| at + 1);
    let end = since(rest.len(), puts_back);
    let first = since(end, |c| matches!(c, Command::Copy(..)));
    (first < end && end < rest.len()).then_some(Tail { copies: first..end, put_back: end..rest.len() })
}

#[derive(Default)]
pub(super) struct Row {
    title: Vec<[u64; 3]>,
}

impl Row {
    pub(super) fn begins(&mut self, copy: &Copied) {
        self.title.clear();
        self.notes(copy);
    }

    fn notes(&mut self, copy: &Copied) {
        let [to, from] = copy.title;
        self.title.push([to, from, copy.bytes]);
    }

    pub(super) fn takes(&mut self, open: &mut Chunk, copy: &Copied, after: GlobalBarrier) -> Answer {
        let Some(Tail { copies, put_back }) = tail(&open.commands, after) else { return Answer::Begins };
        if copies.len() != self.title.len() || copies.len() >= LONGEST {
            return Answer::Begins;
        }
        let apart = !copy.within_a_buffer()
            && open.commands[copies.clone()].iter().all(|done| copy.apart_on_the_card(done))
            && self.title.iter().all(|&done| copy.apart_for_the_title(done));
        if !apart {
            return Answer::Meets;
        }
        let ((to, at), (from, first)) = (copy.to, copy.from);
        let written_before = |c: &Command| matches!(c, Command::Transition(buffer, ..) if same(buffer, to));
        if !open.commands[put_back].iter().any(written_before) {
            let put_back = Command::Transition(to.clone(), D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON);
            open.commands.insert(copies.end, put_back);
        }
        open.commands.insert(copies.end, Command::Copy(to.clone(), at, from.clone(), first, copy.bytes));
        self.notes(copy);
        Answer::Joins
    }
}

static ANSWERS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn count(answer: Answer) {
    ANSWERS[answer as usize].fetch_add(1, Relaxed);
}

#[cfg(test)]
pub(crate) fn answered() -> [u64; 3] {
    ANSWERS.each_ref().map(|c| c.swap(0, Relaxed))
}

pub(crate) fn second(frames: f64) {
    const LINE_EVERY: u64 = 5;
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static FRAMES: AtomicU64 = AtomicU64::new(0);
    if !asked() {
        return;
    }
    FRAMES.fetch_add(frames as u64, Relaxed);
    if !(CALLS.fetch_add(1, Relaxed) + 1).is_multiple_of(LINE_EVERY) {
        return;
    }
    let frames = FRAMES.swap(0, Relaxed);
    let [joined, begun, met] = ANSWERS.each_ref().map(|c| c.swap(0, Relaxed));
    if joined + begun + met > 0 {
        tracing::info!(
            target: "coroq_gpu::host",
            "copies in rows, {frames} images: {} copies of the game's buffers on the card while rows are on, {joined} \
             joined the row of the copy before them and wait no more, {met} began a row since they touch what the one \
             before them does, {begun} since something else came first",
            joined + begun + met,
        );
    }
}
