// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::again::{Told, Writes};
use super::{Arg, Chunk, Command, Pipe, Span, first_bind, root_arguments};
use crate::host::middle::Word;
#[cfg(test)]
use crate::host::pass_order::faults;
use crate::host::pass_order::plan::{self, MOST, Order, Pass, Shift};
use crate::host::pass_order::tally::{self, Made, Wall};
use crate::host::pass_order::{Way, proves};
use crate::submission::barriers::{DISPATCH_TO_DISPATCH, GlobalBarrier, TextureBarrier, coalesce};

#[cfg(test)]
mod tests;

const PARAMS: usize = 64;

#[derive(Clone)]
struct Words {
    param: u32,
    have: u64,
    values: [u32; PARAMS],
}

impl Words {
    fn holds(&self, other: &Words) -> bool {
        self.param == other.param
            && self.have & other.have == other.have
            && (0..PARAMS).all(|at| other.have & 1 << at == 0 || self.values[at] == other.values[at])
    }

    fn runs(&self, mut each: impl FnMut(u32, &[u32])) {
        let mut at = 0;
        while at < PARAMS {
            if self.have & 1 << at == 0 {
                at += 1;
                continue;
            }
            let from = at;
            while at < PARAMS && self.have & 1 << at != 0 {
                at += 1;
            }
            each(from as u32, &self.values[from..at]);
        }
    }
}

#[derive(Clone, Default)]
enum Program {
    #[default]
    Unknown,
    Lent(*mut c_void),
    Own(ID3D12PipelineState),
}

impl Program {
    fn raw(&self) -> *mut c_void {
        match self {
            Program::Unknown => std::ptr::null_mut(),
            Program::Lent(raw) => *raw,
            Program::Own(pso) => pso.as_raw(),
        }
    }
}

struct Side {
    root: *mut c_void,
    program: Program,
    left_out: Option<Option<Word>>,
    have: u64,
    sets: u32,
    views: [(Arg, u64, u32); PARAMS],
    words: Vec<Words>,
}

impl Clone for Side {
    fn clone(&self) -> Self {
        let mut same = Side::default();
        same.clone_from(self);
        same
    }

    fn clone_from(&mut self, other: &Self) {
        let Side { root, program, left_out, have, sets, views, words } = other;
        (self.root, self.left_out, self.have, self.sets, self.views) = (*root, *left_out, *have, *sets, *views);
        self.program.clone_from(program);
        self.words.clone_from(words);
    }
}

impl Default for Side {
    fn default() -> Self {
        Side {
            root: std::ptr::null_mut(),
            program: Program::Unknown,
            left_out: None,
            have: 0,
            sets: 0,
            views: [(Arg::Srv, 0, 0); PARAMS],
            words: Vec::new(),
        }
    }
}

fn place(word: Option<Option<Word>>) -> Option<Option<u8>> {
    word.map(|word| word.map(Word::place))
}

impl Side {
    fn begins(&mut self, root: *mut c_void) {
        if self.root != root {
            self.root = root;
            self.have = 0;
            self.words.clear();
        }
    }

    fn view(&mut self, kind: Arg, param: u32, value: u64) {
        let at = param as usize % PARAMS;
        self.sets += 1;
        self.views[at] = (kind, value, self.sets);
        self.have |= 1 << at;
    }

    fn constants(&mut self, param: u32, at: u32, values: &[u32]) {
        let k = self.words.iter().position(|w| w.param == param).unwrap_or_else(|| {
            self.words.push(Words { param, have: 0, values: [0; PARAMS] });
            self.words.len() - 1
        });
        let words = &mut self.words[k];
        for (at, &value) in (at as usize..PARAMS).zip(values) {
            words.values[at] = value;
            words.have |= 1 << at;
        }
    }

    fn tables_lost(&mut self) {
        for at in 0..PARAMS {
            if self.views[at].0 == Arg::Table {
                self.have &= !(1 << at);
            }
        }
    }

    fn follows(&mut self, chunk: &Chunk, command: &Command) -> bool {
        match command {
            Command::Root(Pipe::Compute, root) => self.begins(root.as_raw()),
            Command::View(Pipe::Compute, kind, param, value) => self.view(*kind, *param, *value),
            Command::Constants(Pipe::Compute, param, words, at) => self.constants(*param, *at, chunk.items(*words)),
            Command::Word(Pipe::Compute, param, value, at) => self.constants(*param, *at, &[*value]),
            Command::Arguments(Pipe::Compute, words) => {
                root_arguments::each(chunk.items(*words), |argument| match argument {
                    root_arguments::Argument::View(kind, param, value) => self.view(kind, param, value),
                    root_arguments::Argument::Constants(param, at, values) => self.constants(param, at, values),
                });
            }
            Command::Pipeline(pso) => self.program = Program::Lent(pso.as_raw()),
            Command::OwnPipeline(pso) => self.program = Program::Own(pso.clone()),
            Command::LeftOut(word) => self.left_out = Some(*word),
            Command::Heaps(_) | Command::InlineHeaps(..) => {
                self.tables_lost();
                return false;
            }
            _ => return false,
        }
        true
    }

    fn put(&self, now: Option<&Side>, l: &ID3D12GraphicsCommandList7) {
        #[cfg(test)]
        if now.is_some() && faults::is(faults::STATE) {
            return;
        }
        let same_root = now.filter(|now| now.root == self.root);
        if let Some(root) = unsafe { ID3D12RootSignature::from_raw_borrowed(&self.root) } {
            if same_root.is_none() {
                unsafe { l.SetComputeRootSignature(root) };
            }
            for at in (0..PARAMS).filter(|at| self.have >> at & 1 != 0) {
                let view = self.views[at];
                let held = same_root.filter(|now| now.have >> at & 1 != 0).map(|now| now.views[at]);
                #[cfg(test)]
                let held = held.map(|held| if faults::is(faults::HELD) { (held.0, held.1, view.2) } else { held });
                if held != Some(view) {
                    root_arguments::set(l, true, view.0, at as u32, view.1);
                }
            }
            for words in &self.words {
                if same_root.is_some_and(|now| now.words.iter().any(|held| held.holds(words))) {
                    continue;
                }
                words.runs(|at, values| unsafe {
                    l.SetComputeRoot32BitConstants(words.param, values.len() as u32, values.as_ptr().cast(), at);
                });
            }
        }
        let program = self.program.raw();
        if now.is_none_or(|now| now.program.raw() != program)
            && let Some(pso) = unsafe { ID3D12PipelineState::from_raw_borrowed(&program) }
        {
            first_bind::set(l, pso);
        }
        if let Some(word) = self.left_out
            && now.is_none_or(|now| place(now.left_out) != place(self.left_out))
        {
            super::super::left_out::issue(l, word);
        }
    }
}

#[derive(Clone, Copy)]
struct Known {
    arguments: bool,
    program: bool,
    left_out: bool,
}

impl Known {
    const NEW_LIST: Known = Known { arguments: false, program: false, left_out: true };
    const NOTHING: Known = Known { arguments: false, program: false, left_out: false };

    fn learns(&mut self, command: &Command) {
        match command {
            Command::Root(Pipe::Compute, _) => self.arguments = true,
            Command::Pipeline(_) | Command::OwnPipeline(_) => self.program = true,
            Command::LeftOut(_) => self.left_out = true,
            _ => {}
        }
    }
}

struct Launch {
    chunk: usize,
    at: usize,
    marker: Option<(usize, usize)>,
    touches: (usize, Span),
    section: u32,
    groups: u32,
}

pub(super) struct Run {
    way: Way,
    open: bool,
    chunks: Vec<Chunk>,
    from: usize,
    reach: Option<(usize, Span)>,
    marker: Option<(usize, usize)>,
    launches: Vec<Launch>,
    shifts: Vec<Shift>,
    changes: Vec<TextureBarrier>,
    sections: u32,
    wait: GlobalBarrier,
    title: Side,
    known: Known,
    on_the_list: bool,
    states: Vec<Side>,
    second: Option<Writes>,
    absent: bool,
    absent_first: bool,
}

unsafe impl Send for Run {}

impl Default for Run {
    fn default() -> Self {
        Run {
            way: Way::Title,
            open: false,
            chunks: Vec::new(),
            from: 0,
            reach: None,
            marker: None,
            launches: Vec::new(),
            shifts: Vec::new(),
            changes: Vec::new(),
            sections: 0,
            wait: DISPATCH_TO_DISPATCH,
            title: Side::default(),
            known: Known::NEW_LIST,
            on_the_list: true,
            states: Vec::new(),
            second: None,
            absent: false,
            absent_first: false,
        }
    }
}

fn is_absent(word: Option<Word>) -> bool {
    word.is_some_and(Word::is_always_left_out)
}

fn opens(command: &Command) -> bool {
    match command {
        Command::Reach(_) => true,
        Command::Global(barrier) => coalesce::can_move(&[*barrier], &[]),
        Command::Barriers(held) => {
            let (globals, textures) = held.parts();
            !held.is_empty() && coalesce::can_move(globals, textures)
        }
        _ => false,
    }
}

fn commands(chunks: &[Chunk], from: usize, stop: usize) -> impl Iterator<Item = ((usize, usize), &Chunk, &Command)> {
    let last = chunks.len().saturating_sub(1);
    chunks.iter().enumerate().flat_map(move |(n, chunk)| {
        let from = if n == 0 { from } else { 0 };
        let to = if n == last { stop } else { chunk.commands.len() };
        chunk.commands[from..to].iter().enumerate().map(move |(at, command)| ((n, from + at), chunk, command))
    })
}

impl Run {
    pub(super) fn begins(&mut self, way: Way) {
        self.way = way;
        self.forgets();
        (self.known, self.on_the_list, self.absent) = (Known::NEW_LIST, true, false);
        self.title.left_out = Some(None);
    }

    pub(super) fn writes_second(&mut self, chunks: &mut Vec<Chunk>, l: &ID3D12GraphicsCommandList7) -> Told {
        self.begins(self.way);
        self.second = Some(Writes::default());
        let mut done = Vec::with_capacity(chunks.len());
        for chunk in chunks.drain(..) {
            self.take(chunk, l, &mut done);
        }
        self.finish(false, l, &mut done);
        *chunks = done;
        tally::second_list();
        self.second.take().map_or_else(Told::default, |second| second.ends(l))
    }

    fn follows(&mut self, chunk: &Chunk, command: &Command) -> bool {
        let Command::Apart(word) = command else { return self.title.follows(chunk, command) };
        if self.second.is_some() {
            self.absent = is_absent(*word);
            self.title.left_out = Some(word.filter(|_| !self.absent));
        }
        true
    }

    fn issues(&mut self, chunk: &Chunk, command: &Command, l: &ID3D12GraphicsCommandList7) {
        match &mut self.second {
            Some(second) => second.takes(chunk, command, l),
            None => chunk.issue_one(command, l),
        }
    }

    fn forgets(&mut self) {
        self.title = Side { words: std::mem::take(&mut self.title.words), ..Side::default() };
        self.title.words.clear();
        (self.known, self.on_the_list) = (Known::NOTHING, false);
    }

    pub(super) fn take(&mut self, mut chunk: Chunk, l: &ID3D12GraphicsCommandList7, done: &mut Vec<Chunk>) {
        let mut at = 0;
        let launches = chunk.commands.iter().any(|command| matches!(command, Command::Reach(_)));
        loop {
            if !self.open {
                while let Some(command) = chunk.commands.get(at).filter(|command| !launches || !opens(command)) {
                    self.goes_by(&chunk, command, l);
                    at += 1;
                }
                if at == chunk.commands.len() {
                    break;
                }
                (self.open, self.from, self.absent_first) = (true, at, self.absent);
            }
            let mut stop = at..chunk.commands.len();
            let wall = stop.find_map(|at| Some((at, self.goes(&chunk, at).err()?)));
            self.chunks.push(chunk);
            let Some((stop, wall)) = wall else { return };
            self.ends(stop, wall, true, l);
            chunk = self.chunks.pop().expect("the run's last chunk");
            done.append(&mut self.chunks);
            at = stop;
        }
        done.push(chunk);
    }

    pub(super) fn finish(&mut self, goes_on: bool, l: &ID3D12GraphicsCommandList7, done: &mut Vec<Chunk>) {
        if self.open {
            let stop = self.chunks.last().map_or(0, |chunk| chunk.commands.len());
            self.ends(stop, Wall::List, goes_on, l);
            done.append(&mut self.chunks);
        }
        self.forgets();
    }

    fn goes_by(&mut self, chunk: &Chunk, command: &Command, l: &ID3D12GraphicsCommandList7) {
        self.known.learns(command);
        self.follows(chunk, command);
        match command {
            Command::Call(_) => self.on_the_list = false,
            Command::Dispatch(..) if !self.absent => tally::left(),
            _ => {}
        }
        self.issues(chunk, command, l);
    }

    fn goes(&mut self, chunk: &Chunk, at: usize) -> Result<(), Wall> {
        use Command::*;
        let command = &chunk.commands[at];
        let reach = if matches!(command, LeftOut(_) | Apart(_)) { self.reach } else { self.reach.take() };
        if self.second.is_some() {
            match command {
                Apart(word) => self.absent = is_absent(*word),
                Call(_) => {}
                command if self.absent && command.can_be_left_out() => return Ok(()),
                _ => {}
            }
        }
        match command {
            Reach(_) if self.launches.len() == MOST => return Err(Wall::Full),
            Reach(touches) => self.reach = Some((self.chunks.len(), *touches)),
            LeftOut(_) if !self.known.left_out && !self.launches.is_empty() => return Err(Wall::Unknown),
            Dispatch(x, y, z) => self.launches(reach, at, x.saturating_mul(*y).saturating_mul(*z))?,
            Indirect(..) | IndirectKept(..) => self.launches(reach, at, u32::MAX)?,
            Global(barrier) => self.waits(&[*barrier], &[])?,
            Barriers(held) => {
                let (globals, textures) = held.parts();
                self.waits(globals, textures)?;
            }
            Transition(..) => return Err(Wall::Barrier),
            Draw(..) | DrawIndexed(..) | Mesh(..) | Targets(_) | Mark(_) => return Err(Wall::Draw),
            Marker(_) => self.marker = Some((self.chunks.len(), at)),
            Copy(..) => return Err(Wall::Copy),
            Heaps(_) | InlineHeaps(..) => return Err(Wall::Heaps),
            Call(_) | Named(..) => return Err(Wall::Call),
            Root(..) | Pipeline(_) | OwnPipeline(_) | View(..) | Constants(..) | Arguments(..) | Word(..) | Topology(_)
            | VertexBuffers(..) | IndexBuffer(_) | Viewports(_) | Scissors(_) | BlendFactor(_) | StencilRef(_)
            | DepthBounds(..) | ShadingRate(_) | LeftOut(_) | Apart(_) | Twins(_) => {}
        }
        self.known.learns(command);
        Ok(())
    }

    fn launches(&mut self, reach: Option<(usize, Span)>, at: usize, groups: u32) -> Result<(), Wall> {
        let known = self.known.arguments && self.known.program;
        let touches = reach.filter(|_| known).ok_or(Wall::Unknown)?;
        let (chunk, marker) = (self.chunks.len(), self.marker.take());
        self.launches.push(Launch { chunk, at, marker, touches, section: self.sections, groups });
        Ok(())
    }

    fn waits(&mut self, globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> Result<(), Wall> {
        if !coalesce::can_move(globals, textures) {
            return Err(Wall::Barrier);
        }
        if globals.is_empty() && textures.is_empty() {
            return Ok(());
        }
        self.sections += 1;
        let named = textures.iter().map(|t| GlobalBarrier { sync: t.sync, access: t.access });
        self.wait = globals.iter().copied().chain(named).fold(self.wait, GlobalBarrier::joined);
        let behind = self.launches.len();
        self.shifts.extend(textures.iter().map(|t| Shift { texture: 1 << 63 | t.resource as u64, behind }));
        #[cfg(test)]
        if faults::is(faults::SCOPE) {
            self.changes.extend_from_slice(textures);
            return Ok(());
        }
        self.changes.extend(textures.iter().map(|texture| texture.beside_dispatches()));
        Ok(())
    }

    fn order(&self) -> Option<Order> {
        if self.sections == 0 || self.launches.len() < 2 {
            return None;
        }
        let pass = |launch: &Launch| {
            let (chunk, touches) = launch.touches;
            (chunk, touches, launch.section, launch.groups)
        };
        let passes: Vec<Pass> = self
            .launches
            .iter()
            .map(pass)
            .map(|(chunk, touches, section, groups)| Pass { touches: self.chunks[chunk].items(touches), section, groups })
            .collect();
        let met = plan::met(&passes);
        #[cfg(test)]
        let met = if faults::is(faults::SHARES) { vec![0; met.len()] } else { met };
        let mut order = plan::order(&passes, &met, &self.shifts, self.sections)?;
        if self.way == Way::TurnedRound {
            order.turned_round(&met);
        }
        #[cfg(test)]
        if faults::is(faults::LAYOUT) {
            let first = usize::from(!order.head);
            order.shifts.iter_mut().for_each(|at| *at = first);
        }
        if proves()
            && let Err(why) = plan::proof::keeps(&passes, &self.shifts, self.sections, &order)
        {
            tally::doubted(why);
            #[cfg(test)]
            if faults::is(faults::NONE) {
                panic!("{why}");
            }
            #[cfg(not(test))]
            return None;
        }
        Some(order)
    }

    fn ends(&mut self, stop: usize, wall: Wall, goes_on: bool, l: &ID3D12GraphicsCommandList7) {
        let count = self.launches.len() as u64;
        let started = (count > 1).then(Instant::now);
        let order = self.order();
        let chunks = std::mem::take(&mut self.chunks);
        self.absent = self.absent_first;
        if let Some(order) = &order {
            self.write(&chunks, order, stop, goes_on, l);
        } else {
            for (_, chunk, command) in commands(&chunks, self.from, stop) {
                self.follows(chunk, command);
                self.issues(chunk, command, l);
            }
        }
        if let Some(started) = started {
            let mut made = Made { runs: 1, passes: count, waits_before: self.sections.into(), waits: self.sections.into(), ..Made::default() };
            if let Some(order) = &order {
                (made.ordered, made.moved, made.waits) = (1, moved(order), order.waits().into());
            }
            tally::ended(wall, made, started.elapsed());
        }
        #[cfg(test)]
        let chunks = if faults::is(faults::APART) { tests::with_a_launch_across_a_mark(chunks) } else { chunks };
        self.chunks = chunks;
        (self.open, self.sections, self.wait) = (false, 0, DISPATCH_TO_DISPATCH);
        (self.reach, self.marker) = (None, None);
        self.launches.clear();
        self.shifts.clear();
        self.changes.clear();
    }

    fn write(&mut self, chunks: &[Chunk], order: &Order, stop: usize, goes_on: bool, l: &ID3D12GraphicsCommandList7) {
        let mut left = self.second.as_mut().map(|second| {
            second.lets_go(l);
            second.left()
        });
        let start = self.on_the_list.then(|| self.title.clone());
        self.states.resize_with(self.states.len().max(self.launches.len()), Side::default);
        let (mut n, mut absent) = (0, 0);
        for (at, chunk, command) in commands(chunks, self.from, stop) {
            if let (Some(left), Command::Apart(word)) = (&mut left, command) {
                *left = *word;
            }
            if self.follows(chunk, command) {
                continue;
            }
            if self.launches.get(n).is_some_and(|launch| (launch.chunk, launch.at) == at) {
                self.states[n].clone_from(&self.title);
                n += 1;
            } else if command.work() == 0 {
                chunk.issue_one(command, l);
            } else {
                absent += u64::from(command.can_be_left_out() && self.absent);
            }
        }
        if let (Some(second), Some(left)) = (&mut self.second, left) {
            second.was_written(left, absent, u64::from(self.sections.saturating_sub(order.waits())));
        }
        let steps = order.steps.len();
        let ends = [usize::from(!order.head), steps - usize::from(!order.tail)];
        let mut now = start.as_ref();
        for at in 0..=steps {
            if order.waits_at(at) {
                self.wait_at(at, ends, order, l);
            }
            for &n in order.steps.get(at).into_iter().flatten() {
                let (launch, state) = (&self.launches[n], &self.states[n]);
                state.put(now, l);
                now = Some(state);
                for (chunk, at) in launch.marker.into_iter().chain([(launch.chunk, launch.at)]) {
                    chunks[chunk].issue_one(&chunks[chunk].commands[at], l);
                }
            }
        }
        if let Some((chunk, at)) = self.marker {
            chunks[chunk].issue_one(&chunks[chunk].commands[at], l);
        }
        if goes_on {
            self.title.put(now, l);
        }
        self.on_the_list = goes_on;
    }

    fn wait_at(&self, at: usize, [first, last]: [usize; 2], order: &Order, l: &ID3D12GraphicsCommandList7) {
        #[cfg(test)]
        if faults::is(faults::WAIT) {
            return;
        }
        let (all, between) = ([self.wait], [DISPATCH_TO_DISPATCH]);
        #[cfg(test)]
        let (all, between) = match () {
            _ if faults::is(faults::ENDS) => (between, between),
            _ if faults::is(faults::RECORDS) => (all, [DISPATCH_TO_DISPATCH.but_for_the_records()]),
            _ => (all, between),
        };
        let mut changes = self.changes.iter().zip(&order.shifts).filter(|(_, shifted)| **shifted == at).peekable();
        let before: &[GlobalBarrier] = match at {
            _ if at == first => &all,
            _ if at == last => &[],
            _ => &between,
        };
        let after: &[GlobalBarrier] = if at == last && (at != first || changes.peek().is_some()) { &all } else { &[] };
        #[cfg(test)]
        let (mut before, after) = match () {
            _ if faults::is(faults::MIDDLE) && at != first && at != last => (&[][..], after),
            _ if faults::is(faults::LAST) && at == last => (&all[..], &[][..]),
            _ => (before, after),
        };
        #[cfg(not(test))]
        let mut before = before;
        let mut together: Vec<TextureBarrier> = Vec::new();
        for (change, _) in changes {
            if together.iter().any(|earlier| coalesce::overlap(earlier, change)) {
                coalesce::record_ordered(l, before, &together, 0);
                before = &[];
                together.clear();
            }
            together.push(*change);
        }
        coalesce::record_ordered(l, before, &together, 0);
        coalesce::record_ordered(l, after, &[], 0);
    }
}

fn moved(order: &Order) -> u64 {
    let mut least = usize::MAX;
    let mut moved = 0;
    for &n in order.steps.iter().flatten().rev() {
        moved += u64::from(n > least);
        least = least.min(n);
    }
    moved
}
