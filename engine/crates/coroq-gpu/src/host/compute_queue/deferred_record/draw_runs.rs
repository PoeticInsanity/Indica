// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{ID3D12CommandSignature, ID3D12Resource};
use windows::core::Interface;

use super::{Arg, Chunk, Command, Pipe, root_arguments};
use crate::submission::draw::{Execution, draw_stride};

const VIEWS: u8 = 1;
const BUFFERS: u8 = 2;
const TABLES: u8 = 4;
const FIXED: u8 = 8;
const PIPELINE: u8 = 16;

const NEXT_RECORD: usize = 0;
const NOTHING: usize = 1;
const ROOTS: usize = 2;
const INPUTS: usize = 3;
const LISTS: usize = 4;
const STATES: usize = 5;
const PIPELINES: usize = 6;
const FIRST: usize = 7;
const STEPS: usize = 8;

const LENGTHS: [(u32, &str); 5] = [(1, "of 1"), (3, "of 2 to 3"), (7, "of 4 to 7"), (15, "of 8 to 15"), (u32::MAX, "of 16 or more")];

fn asked(value: Option<&str>, measured: bool) -> bool {
    match value.map(str::trim) {
        Some("0" | "off" | "false") => false,
        Some("1" | "on" | "true") => true,
        _ => measured,
    }
}

#[inline]
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("COROQ_DRAW_RUNS").ok().as_deref(), crate::diag::card_time::measured());
        if on {
            tracing::info!(
                "the draws of the recorded lists are counted by what is set between one and the next, a line every five seconds \
                 (COROQ_DRAW_RUNS: 1 on, 0 off, with COROQ_GPU_PROFILE or COROQ_CARD_TIMES by default)"
            );
        }
        on
    })
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Counts {
    steps: [u64; STEPS],
    indirect: u64,
    views: u64,
    words: u64,
    runs: [u64; LENGTHS.len()],
    drawn: [u64; LENGTHS.len()],
}

#[derive(Default)]
struct Look {
    counts: Counts,
    changed: Option<u8>,
    views: u64,
    words: u64,
    next: Option<(usize, usize, u64)>,
    run: u32,
}

fn step(changed: Option<u8>, next_record: bool) -> usize {
    match changed {
        None => FIRST,
        Some(0) if next_record => NEXT_RECORD,
        Some(0) => NOTHING,
        Some(c) if c & PIPELINE != 0 => PIPELINES,
        Some(c) if c & FIXED != 0 => STATES,
        Some(c) if c & TABLES != 0 => LISTS,
        Some(c) if c & BUFFERS != 0 => INPUTS,
        Some(_) => ROOTS,
    }
}

impl Look {
    fn set(&mut self, what: u8) {
        if let Some(changed) = &mut self.changed {
            *changed |= what;
        }
    }

    fn end_run(&mut self) {
        if self.run > 0 {
            let at = LENGTHS.iter().position(|&(most, _)| self.run <= most).unwrap_or(LENGTHS.len() - 1);
            self.counts.runs[at] += 1;
            self.counts.drawn[at] += u64::from(self.run);
        }
        self.run = 0;
    }

    fn stop(&mut self) {
        self.end_run();
        (self.changed, self.next) = (None, None);
        (self.views, self.words) = (0, 0);
    }

    fn draw(&mut self, record: Option<((usize, usize, u64), u64)>) {
        let next_record = record.is_some_and(|(at, _)| self.next == Some(at));
        let step = step(self.changed, next_record);
        self.counts.steps[step] += 1;
        self.counts.indirect += u64::from(record.is_some());
        if step <= INPUTS {
            self.run += 1;
            self.counts.views += self.views;
            self.counts.words += self.words;
        } else {
            self.end_run();
            self.run = 1;
        }
        self.next = record.map(|((signature, records, at), stride)| (signature, records, at + stride));
        self.changed = Some(0);
        (self.views, self.words) = (0, 0);
    }

    fn indirect(
        &mut self,
        signature: &ID3D12CommandSignature,
        records: &ID3D12Resource,
        runs: Option<&[Execution]>,
        stride: impl Fn(usize) -> Option<u32>,
    ) {
        let signature = signature.as_raw() as usize;
        let one = if let Some([run]) = runs { run.one_record() } else { None };
        match (one, stride(signature)) {
            (Some(at), Some(stride)) => self.draw(Some(((signature, records.as_raw() as usize, at), u64::from(stride)))),
            _ => self.stop(),
        }
    }

    fn command(&mut self, command: &Command, chunk: &Chunk, stride: impl Fn(usize) -> Option<u32>) {
        match command {
            Command::View(Pipe::Compute, ..)
            | Command::Constants(Pipe::Compute, ..)
            | Command::Arguments(Pipe::Compute, _)
            | Command::Word(Pipe::Compute, ..)
            | Command::Root(Pipe::Compute, _) => {}
            Command::View(Pipe::Graphics, Arg::Table, ..) => self.set(TABLES),
            Command::View(Pipe::Graphics, ..) => {
                self.views += 1;
                self.set(VIEWS);
            }
            Command::Constants(Pipe::Graphics, _, span, _) => {
                self.words += u64::from(span.count);
                self.set(VIEWS);
            }
            Command::Arguments(Pipe::Graphics, span) => {
                let told = root_arguments::told(chunk.items(*span));
                self.views += told.views;
                self.words += told.constants;
                if told.tables > 0 {
                    self.set(TABLES);
                }
                if told.views + told.constants > 0 {
                    self.set(VIEWS);
                }
            }
            Command::Word(Pipe::Graphics, ..) => {
                self.words += 1;
                self.set(VIEWS);
            }
            Command::VertexBuffers(..) | Command::IndexBuffer(_) => self.set(BUFFERS),
            Command::Topology(_)
            | Command::Viewports(_)
            | Command::Scissors(_)
            | Command::BlendFactor(_)
            | Command::StencilRef(_)
            | Command::DepthBounds(..)
            | Command::ShadingRate(_) => self.set(FIXED),
            Command::Root(Pipe::Graphics, _) | Command::Pipeline(_) | Command::OwnPipeline(_) => self.set(PIPELINE),
            Command::Draw(..) | Command::DrawIndexed(..) => self.draw(None),
            Command::Indirect(signature, records, count, run) => {
                self.indirect(signature, records, count.is_none().then(|| chunk.items(*run)), stride);
            }
            Command::IndirectKept(signature, records, count, run) => {
                self.indirect(signature, records, count.is_none().then(|| chunk.items(*run)), stride);
            }
            Command::Heaps(_)
            | Command::InlineHeaps(..)
            | Command::Dispatch(..)
            | Command::Mesh(..)
            | Command::Global(_)
            | Command::Barriers(_)
            | Command::Copy(..)
            | Command::Transition(..)
            | Command::Targets(_)
            | Command::LeftOut(_)
            | Command::Marker(_)
            | Command::Call(_) => self.stop(),
            Command::Apart(_) | Command::Reach(_) | Command::Mark(_) | Command::Named(..) | Command::Twins(_) => {}
        }
    }
}

struct Sums {
    steps: [AtomicU64; STEPS],
    indirect: AtomicU64,
    views: AtomicU64,
    words: AtomicU64,
    runs: [AtomicU64; LENGTHS.len()],
    drawn: [AtomicU64; LENGTHS.len()],
}

static SUMS: Sums = Sums {
    steps: [const { AtomicU64::new(0) }; STEPS],
    indirect: AtomicU64::new(0),
    views: AtomicU64::new(0),
    words: AtomicU64::new(0),
    runs: [const { AtomicU64::new(0) }; LENGTHS.len()],
    drawn: [const { AtomicU64::new(0) }; LENGTHS.len()],
};

impl Sums {
    fn add(&self, counts: &Counts) {
        let add = |sums: &[AtomicU64], counts: &[u64]| {
            for (sum, count) in sums.iter().zip(counts).filter(|(_, count)| **count > 0) {
                sum.fetch_add(*count, Relaxed);
            }
        };
        add(&self.steps, &counts.steps);
        add(&self.runs, &counts.runs);
        add(&self.drawn, &counts.drawn);
        add(std::slice::from_ref(&self.indirect), &[counts.indirect]);
        add(std::slice::from_ref(&self.views), &[counts.views]);
        add(std::slice::from_ref(&self.words), &[counts.words]);
    }

    fn take(&self) -> Counts {
        let take = |sum: &AtomicU64| sum.swap(0, Relaxed);
        Counts {
            steps: std::array::from_fn(|i| take(&self.steps[i])),
            indirect: take(&self.indirect),
            views: take(&self.views),
            words: take(&self.words),
            runs: std::array::from_fn(|i| take(&self.runs[i])),
            drawn: std::array::from_fn(|i| take(&self.drawn[i])),
        }
    }
}

fn look(chunk: &Chunk, stride: impl Fn(usize) -> Option<u32>) -> Counts {
    let mut look = Look::default();
    for command in &chunk.commands {
        look.command(command, chunk, &stride);
    }
    look.stop();
    look.counts
}

#[cold]
pub(super) fn count(chunk: &Chunk) {
    SUMS.add(&look(chunk, draw_stride));
}

fn text(counts: &Counts, frames: f64) -> String {
    let per = |n: u64| format!("{:.1}", n as f64 / frames);
    let all: u64 = counts.steps.iter().sum();
    let behind = counts.steps[..=INPUTS].iter().sum::<u64>().max(1) as f64;
    let runs: Vec<String> = LENGTHS
        .iter()
        .enumerate()
        .map(|(i, (_, name))| format!("{name} {} ({})", per(counts.runs[i]), per(counts.drawn[i])))
        .collect();
    format!(
        "{} draws, {} of them an indirect one of one record; behind the draw before, with nothing set between the two {} (and {} \
         that take the next record of the same buffer), with root views or constants alone {}, vertex or index buffers too {}, \
         descriptor tables too {}, fixed states too {}, another pipeline {}; behind other work or first of a piece {}; {:.1} root \
         views and {:.1} constants set on average before a draw of the first four kinds; runs of draws of these kinds (their \
         draws): {}",
        per(all),
        per(counts.indirect),
        per(counts.steps[NOTHING]),
        per(counts.steps[NEXT_RECORD]),
        per(counts.steps[ROOTS]),
        per(counts.steps[INPUTS]),
        per(counts.steps[LISTS]),
        per(counts.steps[STATES]),
        per(counts.steps[PIPELINES]),
        per(counts.steps[FIRST]),
        counts.views as f64 / behind,
        counts.words as f64 / behind,
        runs.join(", "),
    )
}

pub(crate) fn report() {
    static SINCE: AtomicU64 = AtomicU64::new(0);
    if !on() {
        return;
    }
    let now = crate::submission::frame::current();
    let frames = now.saturating_sub(SINCE.swap(now, Relaxed)).max(1);
    let counts = SUMS.take();
    if counts.steps.iter().sum::<u64>() > 0 {
        tracing::info!("the draws' runs (COROQ_DRAW_RUNS), per frame over {frames} frames: {}", text(&counts, frames as f64));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(commands: Vec<Command>) -> Chunk {
        Chunk { commands, ..Chunk::default() }
    }

    fn counted(commands: Vec<Command>) -> Counts {
        look(&chunk(commands), |_| None)
    }

    fn draw() -> Command {
        Command::DrawIndexed(3, 1, 0, 0, 0)
    }

    fn view(kind: Arg) -> Command {
        Command::View(Pipe::Graphics, kind, 1, 2)
    }

    #[test]
    fn it_follows_the_measures_unless_told() {
        assert!(asked(None, true) && !asked(None, false));
        assert!(asked(Some(" 1 "), false) && !asked(Some("0"), true));
        assert!(asked(Some(""), true));
    }

    #[test]
    fn a_draw_is_named_by_the_most_that_was_set_before_it() {
        let counts = counted(vec![
            draw(),
            draw(),
            view(Arg::Cbv),
            Command::Word(Pipe::Graphics, 0, 1, 2),
            draw(),
            view(Arg::Srv),
            Command::VertexBuffers(0, super::super::Span { from: 0, count: 0 }),
            draw(),
            view(Arg::Table),
            draw(),
            view(Arg::Table),
            Command::StencilRef(1),
            draw(),
            Command::View(Pipe::Compute, Arg::Table, 0, 0),
            Command::Dispatch(1, 1, 1),
            draw(),
        ]);
        let mut steps = [0; STEPS];
        for at in [FIRST, NOTHING, ROOTS, INPUTS, LISTS, STATES, FIRST] {
            steps[at] += 1;
        }
        assert_eq!(counts.steps, steps);
        assert_eq!((counts.views, counts.words, counts.indirect), (2, 1, 0));
        assert_eq!(counts.runs, [3, 0, 1, 0, 0]);
        assert_eq!(counts.drawn, [3, 0, 4, 0, 0]);
    }

    #[test]
    fn arguments_recorded_together_count_as_they_did_alone() {
        use crate::host::compute_queue::RootArguments;
        let alone = counted(vec![
            draw(),
            view(Arg::Cbv),
            view(Arg::Srv),
            Command::Constants(Pipe::Graphics, 3, super::super::Span { from: 0, count: 5 }, 0),
            draw(),
            view(Arg::Uav),
            draw(),
            view(Arg::Table),
            view(Arg::Cbv),
            draw(),
        ]);
        let mut chunk = Chunk::default();
        let mut together = |set: &dyn Fn(&mut RootArguments)| {
            let mut arguments = RootArguments::default();
            set(&mut arguments);
            let command = chunk.arguments(Pipe::Graphics, &arguments);
            chunk.commands.extend([draw(), command]);
        };
        together(&|a| {
            a.view(Arg::Cbv, 1, 2);
            a.view(Arg::Srv, 2, 3);
            a.constants(3, &[1, 2, 3, 4, 5], 0);
        });
        together(&|a| a.view(Arg::Uav, 4, 5));
        together(&|a| {
            a.view(Arg::Table, 5, 6);
            a.view(Arg::Cbv, 1, 9);
        });
        chunk.commands.push(draw());
        let counts = look(&chunk, |_| None);
        assert_eq!(counts, alone);
        assert_eq!((counts.views, counts.words, counts.steps[LISTS]), (3, 5, 1));
    }

    #[test]
    fn the_next_record_is_told_from_any_other() {
        let mut look = Look::default();
        for at in [100, 120, 160, 180] {
            look.draw(Some(((1, 2, at), 20)));
        }
        look.draw(Some(((1, 3, 200), 20)));
        look.draw(None);
        look.draw(Some(((1, 3, 220), 20)));
        look.stop();
        assert_eq!(look.counts.steps[NEXT_RECORD], 2);
        assert_eq!(look.counts.steps[NOTHING], 4);
        assert_eq!(look.counts.steps[FIRST], 1);
        assert_eq!(look.counts.indirect, 6);
        assert_eq!(look.counts.drawn, [0, 0, 7, 0, 0]);
    }

    #[test]
    fn a_barrier_ends_a_run_and_what_was_set_before_it() {
        let barrier = || Command::Global(crate::submission::barriers::ORDER_ALL);
        let counts = counted(vec![draw(), view(Arg::Cbv), barrier(), draw(), barrier()]);
        assert_eq!(counts.steps[FIRST], 2);
        assert_eq!(counts.runs[0], 2);
        assert_eq!(counts.views, 0);
        let long = counted((0..40).map(|_| draw()).collect());
        assert_eq!((long.runs[4], long.drawn[4]), (1, 40));
    }

    #[test]
    fn the_sums_are_taken_once() {
        let sums = Sums {
            steps: [const { AtomicU64::new(0) }; STEPS],
            indirect: AtomicU64::new(0),
            views: AtomicU64::new(0),
            words: AtomicU64::new(0),
            runs: [const { AtomicU64::new(0) }; LENGTHS.len()],
            drawn: [const { AtomicU64::new(0) }; LENGTHS.len()],
        };
        let counts = counted(vec![draw(), draw(), view(Arg::Srv), draw()]);
        sums.add(&counts);
        sums.add(&counts);
        let taken = sums.take();
        assert_eq!(taken.steps[NOTHING], 2);
        assert_eq!(taken.drawn[1], 6);
        assert_eq!(sums.take(), Counts::default());
        let text = text(&taken, 2.0);
        assert!(text.starts_with("3.0 draws, 0.0 of them"), "{text}");
        assert!(text.contains("of 2 to 3 1.0 (3.0)"), "{text}");
    }
}
