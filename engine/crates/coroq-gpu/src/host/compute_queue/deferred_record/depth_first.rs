// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::{Chunk, Command, draw_runs, first_bind};

pub(crate) mod choice;
pub(crate) mod clock;
pub(crate) mod proof;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(crate) struct Mark {
    pub(crate) twice: bool,
    pub(crate) proves: bool,
    pub(crate) tick: Option<clock::Tick>,
}

pub(crate) struct Twins {
    of: usize,
    depth: ID3D12PipelineState,
    equal: ID3D12PipelineState,
    equal_depth: ID3D12PipelineState,
    writes: u32,
    name: String,
    proof: proof::Proof,
}

unsafe impl Send for Twins {}
unsafe impl Sync for Twins {}

impl Twins {
    pub(crate) fn new(title: &ID3D12PipelineState, made: [ID3D12PipelineState; 3], writes: u32, name: &str) -> Self {
        let [depth, equal, equal_depth] = made;
        let (of, name, proof) = (title.as_raw() as usize, name.to_owned(), proof::Proof::default());
        Twins { of, depth, equal, equal_depth, writes, name, proof }
    }

    pub(crate) fn proven(&self) -> bool {
        self.proof.same()
    }

    pub(crate) fn differ(&self) -> bool {
        self.proof.other()
    }
}

pub(crate) const CUTS: [&str; 7] =
    ["another run", "a draw without twins", "other targets", "a dispatch", "a copy", "a barrier", "another call"];

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Counts {
    pub(crate) runs: u64,
    pub(crate) empty: u64,
    pub(crate) draws: u64,
    pub(crate) cut: [u64; CUTS.len()],
}

static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static CUT: [AtomicU64; CUTS.len()] = [const { AtomicU64::new(0) }; CUTS.len()];

pub(crate) fn taken() -> Counts {
    let [runs, empty, draws] = [0, 1, 2].map(|i: usize| COUNTS[i].swap(0, Relaxed));
    Counts { runs, empty, draws, cut: std::array::from_fn(|by| CUT[by].swap(0, Relaxed)) }
}

fn count(runs: [u64; 3]) {
    COUNTS.iter().zip(runs).for_each(|(all, n)| _ = all.fetch_add(n, Relaxed));
}

fn cut_by(command: &Command) -> usize {
    use Command::*;
    match command {
        Mark(_) => 0,
        command if draws(command) => 1,
        Targets(_) => 2,
        Dispatch(..) => 3,
        Copy(..) => 4,
        Global(_) | Barriers(_) | Transition(..) => 5,
        _ => 6,
    }
}

impl Command {
    fn mark(&self) -> Option<Mark> {
        if let Command::Mark(mark) = self { Some(*mark) } else { None }
    }
}

fn draws(command: &Command) -> bool {
    use Command::*;
    matches!(command, Draw(..) | DrawIndexed(..) | Mesh(..) | Indirect(..) | IndirectKept(..))
}

fn passes_once(command: &Command) -> bool {
    use Command::*;
    matches!(command, Global(_) | Barriers(_) | Transition(..) | Copy(..))
}

fn bind(pso: &ID3D12PipelineState, l: &ID3D12GraphicsCommandList7) {
    first_bind::set(l, pso);
}

#[derive(Default)]
struct Seen {
    known: Option<Arc<Twins>>,
    bound: Option<Arc<Twins>>,
    aimed: bool,
    writes: Option<u32>,
    draws: u64,
}

impl Seen {
    fn binds(&mut self, pso: &ID3D12PipelineState) {
        self.bound = self.known.clone().filter(|twins| twins.of == pso.as_raw() as usize);
    }

    fn follows(&mut self, command: &Command) {
        match command {
            Command::Twins(twins) => self.known = Some(twins.clone()),
            Command::Pipeline(pso) => self.binds(pso),
            Command::OwnPipeline(pso) => self.binds(pso),
            _ => {}
        }
    }

    fn takes(&self, twins: &Twins) -> bool {
        self.writes.is_none_or(|writes| writes == twins.writes)
    }

    fn goes_on(&mut self, command: &Command) -> bool {
        match command {
            Command::Mark(_) | Command::LeftOut(_) | Command::Apart(_) => return false,
            Command::Twins(_) | Command::Pipeline(_) | Command::OwnPipeline(_) => self.follows(command),
            Command::Targets(set) if self.draws > 0 || !set.writes_depth() => return false,
            Command::Targets(_) => self.aimed = true,
            Command::ShadingRate(rate) => return *rate == 0,
            command if draws(command) => {
                let Some(twins) = self.bound.as_ref().filter(|twins| self.aimed && self.takes(twins)) else { return false };
                self.writes = Some(twins.writes);
                self.draws += 1;
            }
            command => return command.work() == 0 || (self.draws == 0 && passes_once(command)),
        }
        true
    }
}

pub(super) struct Ahead {
    seen: Seen,
    from: usize,
}

impl Ahead {
    pub(super) fn from(from: usize) -> Self {
        Ahead { seen: Seen::default(), from }
    }

    fn goes_on(&mut self, chunk: &Chunk) -> bool {
        let from = std::mem::replace(&mut self.from, chunk.commands.len());
        chunk.commands[from..].iter().all(|command| self.seen.goes_on(command))
    }

    pub(super) fn takes(&mut self, chunk: &Chunk, twins: &Twins) -> bool {
        self.goes_on(chunk) && self.seen.takes(twins)
    }

    pub(super) fn leaves(&mut self, chunk: &Chunk) -> bool {
        let goes_on = self.goes_on(chunk);
        self.from = 0;
        goes_on
    }
}

#[derive(Default)]
pub(super) struct Run {
    chunks: Vec<Chunk>,
    from: usize,
    open: Option<Mark>,
    seen: Seen,
    title: Option<ID3D12PipelineState>,
}

impl Run {
    pub(super) fn open(&self) -> bool {
        self.open.is_some()
    }

    pub(super) fn take(&mut self, mut chunk: Chunk, l: &ID3D12GraphicsCommandList7, done: &mut Vec<Chunk>) {
        if draw_runs::on() {
            draw_runs::count(&chunk);
        }
        let mut at = 0;
        loop {
            if self.open.is_none() {
                let rest = &chunk.commands[at..];
                let mark = rest.iter().position(|c| c.mark().is_some());
                rest[..mark.unwrap_or(rest.len())].iter().for_each(|c| chunk.issue_one(c, l));
                let Some(mark) = mark else { break };
                at += mark + 1;
                (self.open, self.from) = (chunk.commands[at - 1].mark(), at);
                self.tick().into_iter().for_each(|tick| tick.begun(l));
            }
            let stop = (at..chunk.commands.len()).find(|&i| !self.goes(&chunk, &chunk.commands[i], l));
            self.chunks.push(chunk);
            let Some(stop) = stop else { return };
            let twice = self.twice();
            self.ends(stop, true, l);
            chunk = self.chunks.pop().expect("the run's last chunk");
            if twice {
                CUT[cut_by(&chunk.commands[stop])].fetch_add(1, Relaxed);
            }
            done.append(&mut self.chunks);
            at = stop;
        }
        done.push(chunk);
    }

    pub(super) fn finish(&mut self, goes_on: bool, l: &ID3D12GraphicsCommandList7, done: &mut Vec<Chunk>) {
        if !self.open() {
            return;
        }
        let stop = self.chunks.last().map_or(0, |chunk| chunk.commands.len());
        self.ends(stop, goes_on, l);
        done.append(&mut self.chunks);
    }

    fn twice(&self) -> bool {
        self.open.is_some_and(|mark| mark.twice)
    }

    fn tick(&self) -> Option<clock::Tick> {
        self.open.and_then(|mark| mark.tick)
    }

    fn goes(&mut self, chunk: &Chunk, command: &Command, l: &ID3D12GraphicsCommandList7) -> bool {
        if !self.seen.goes_on(command) {
            return false;
        }
        match command {
            Command::Pipeline(pso) => self.pipeline(pso, l),
            Command::OwnPipeline(pso) => self.pipeline(pso, l),
            Command::Targets(set) if self.twice() => set.record_depth(l),
            command => chunk.issue_one(command, l),
        }
        true
    }

    fn pipeline(&mut self, pso: &ID3D12PipelineState, l: &ID3D12GraphicsCommandList7) {
        self.title = Some(pso.clone());
        if !self.twice() {
            bind(pso, l);
        } else if let Some(twins) = &self.seen.bound {
            bind(&twins.depth, l);
        }
    }

    fn ends(&mut self, stop: usize, goes_on: bool, l: &ID3D12GraphicsCommandList7) {
        let run = std::mem::take(self);
        if run.twice() {
            run.colours(stop, l);
        }
        run.tick().into_iter().for_each(|tick| tick.ended(l));
        let looked = run.open.is_some_and(|mark| mark.proves) && run.looked_at(stop, l);
        if let Some(title) = run.title.as_ref().filter(|_| (run.twice() || looked) && goes_on) {
            bind(title, l);
        }
        self.chunks = run.chunks;
    }

    fn commands(&self, stop: usize) -> impl Iterator<Item = (&Chunk, &Command)> {
        let last = self.chunks.len().saturating_sub(1);
        self.chunks.iter().enumerate().flat_map(move |(n, chunk)| {
            let from = if n == 0 { self.from } else { 0 };
            let to = if n == last { stop } else { chunk.commands.len() };
            chunk.commands[from..to].iter().map(move |command| (chunk, command))
        })
    }

    fn drawn(&self, stop: usize) -> impl Iterator<Item = Arc<Twins>> {
        let mut seen = Seen::default();
        self.commands(stop).filter_map(move |(_, command)| {
            seen.follows(command);
            seen.bound.as_ref().filter(|_| draws(command)).cloned()
        })
    }

    fn looked_at(&self, stop: usize, l: &ID3D12GraphicsCommandList7) -> bool {
        let Some(looking) = proof::Looking::at(self.drawn(stop)) else { return false };
        for form in proof::FORMS {
            let (mut seen, mut title, mut drawn) = (Seen::default(), None, 0);
            for (chunk, command) in self.commands(stop) {
                seen.follows(command);
                match command {
                    Command::Targets(set) if form == proof::Form::Depth => set.record_depth(l),
                    Command::Targets(set) => set.record(l),
                    Command::Pipeline(pso) => title = Some(&**pso),
                    Command::OwnPipeline(pso) => title = Some(pso),
                    command if draws(command) => {
                        let of = seen.bound.as_ref().zip(title).map(|(twins, title)| match form {
                            proof::Form::Depth => &twins.equal_depth,
                            proof::Form::Equal => &twins.equal,
                            proof::Form::Title => title,
                        });
                        looking.counted(drawn, form, l, || {
                            of.into_iter().for_each(|pso| bind(pso, l));
                            chunk.issue_one(command, l);
                        });
                        drawn += 1;
                    }
                    Command::Named(..) => {}
                    command if command.work() == 0 => chunk.issue_one(command, l),
                    _ => {}
                }
            }
        }
        looking.sent(l);
        true
    }

    fn colours(&self, stop: usize, l: &ID3D12GraphicsCommandList7) {
        let drawn = self.seen.draws;
        count([1, u64::from(drawn == 0), drawn]);
        let mut seen = Seen::default();
        for (chunk, command) in self.commands(stop) {
            match command {
                Command::Targets(set) => set.record(l),
                Command::Named(..) => {}
                _ if drawn == 0 => {}
                Command::Twins(_) => seen.follows(command),
                Command::Pipeline(_) | Command::OwnPipeline(_) => {
                    seen.follows(command);
                    seen.bound.iter().for_each(|twins| bind(&twins.equal, l));
                }
                command if draws(command) || command.work() == 0 => chunk.issue_one(command, l),
                _ => {}
            }
        }
    }
}
