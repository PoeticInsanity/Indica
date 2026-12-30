// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{
    AtomicBool, AtomicU8, AtomicU32, AtomicU64,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMPUTE_PIPELINE_STATE_DESC, D3D12_SHADER_BYTECODE, ID3D12PipelineState, ID3D12RootSignature,
};
use windows::core::Interface;

use crate::host::compute_queue::first_bind;
use crate::pipeline::host::HostPipeline;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Off,
    Sun,
    Both,
}

impl Mode {
    fn of(value: Option<&str>) -> Mode {
        match value.map(str::trim) {
            None => Mode::Off,
            Some(v) if v.is_empty() || v == "0" || ["off", "false", "no"].iter().any(|w| v.eq_ignore_ascii_case(w)) => {
                Mode::Off
            }
            Some(v) if v.eq_ignore_ascii_case("sun") => Mode::Sun,
            Some(_) => Mode::Both,
        }
    }

    pub(crate) fn covers(self, group: Group) -> bool {
        match self {
            Mode::Off => false,
            Mode::Sun => group == Group::Sun,
            Mode::Both => true,
        }
    }
}

pub(crate) fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = Mode::of(std::env::var("COROQ_RAW_SHADOWS").ok().as_deref());
        let what = match mode {
            Mode::Off => "as the title makes them (COROQ_RAW_SHADOWS: off when not set; sun; 1 for the sun's and the lamps')",
            Mode::Sun => "the sun's raw while Ray Reconstruction upscales, the lamps' as before (COROQ_RAW_SHADOWS=sun)",
            Mode::Both => {
                "the sun's and the lamps' raw while Ray Reconstruction upscales, as before otherwise (COROQ_RAW_SHADOWS)"
            }
        };
        tracing::info!("raw shadows: {what}");
        mode
    })
}

fn sun_leaf_shadows_of(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some(v) if v == "0" || v.eq_ignore_ascii_case("off"))
}

pub(crate) fn sun_leaf_shadows() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = sun_leaf_shadows_of(std::env::var("COROQ_SUN_LEAF_SHADOWS").ok().as_deref());
        tracing::info!(
            on,
            "raw sun shadows: near shadow foliage alpha-tested by its vertex UVs, else committed solid \
             (COROQ_SUN_LEAF_SHADOWS)"
        );
        on
    })
}

fn note_sun_leaf_active() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        tracing::info!("raw sun shadows: vertex-UV alpha testing of near shadow foliage in use (COROQ_SUN_LEAF_SHADOWS)");
    });
}

static ARMED: AtomicBool = AtomicBool::new(false);
static LAST_FRAME: AtomicU64 = AtomicU64::new(0);

#[inline(always)]
pub(crate) fn armed() -> bool {
    ARMED.load(Relaxed)
}

pub(crate) fn took(by_rr: bool) {
    LAST_FRAME.store(if by_rr { crate::submission::frame::current().max(1) } else { 0 }, Relaxed);
    if by_rr && !ARMED.load(Relaxed) && mode() != Mode::Off {
        ARMED.store(true, Relaxed);
        tracing::info!("raw shadows: Ray Reconstruction upscales, the raw programs are made as they are bound");
    }
}

pub(crate) fn stopped() {
    LAST_FRAME.store(0, Relaxed);
}

fn cleans() -> bool {
    use crate::presentation::upscale::rr;
    rr::watching() && {
        let seen = rr::gbuffer_seen();
        goes_on(
            crate::submission::frame::current(),
            LAST_FRAME.load(Relaxed),
            seen.map(|(frame, _)| frame),
            seen.map_or(0, |(_, limit)| limit),
        )
    }
}

fn goes_on(now: u64, last: u64, bound: Option<u64>, limit: u64) -> bool {
    let within = |frame: u64, limit: u64| now.saturating_sub(frame) <= limit;
    last != 0 && within(last, 2) && bound.is_some_and(|frame| within(frame, limit))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Group {
    Sun,
    Lamps,
}

const SUN: [(&str, Part); 5] = [
    ("ffd9788ba9fec033", Part::Trace),
    ("693d1d787d4a22eb", Part::Trace),
    ("7ec122fc9eedf367", Part::Trace),
    ("c256ba4a5ae07ebe", Part::First),
    ("58eaf4a171102e0a", Part::Last),
];

const SUN_BLURS: u8 = 1 << 3 | 1 << 4;

const SUN_EXTRA: [(&str, Part); 1] = [("7f2808ba4a8ce8ad", Part::Skip)];

const LAMPS: [(&str, Part); 6] = [
    ("96ccb14ef981fd85", Part::Trace),
    ("0e64f14fae060d04", Part::Trace),
    ("002e93a6cc2aa355", Part::Trace),
    ("dbdbf36298727135", Part::Trace),
    ("b1eb5db361c10621", Part::SkipLast),
    ("c07823591d4c66c0", Part::Last),
];

const LAMPS_EXTRA: [(&str, Part); 5] = [
    ("07c93bfb77fecebb", Part::Packed),
    ("2818f3c910f74e70", Part::Skip),
    ("03546d9c50d82518", Part::Skip),
    ("2f0101814913d7df", Part::Skip),
    ("16a299aaa23d8bfb", Part::SkipAfter),
];

impl Group {
    pub(crate) const ALL: [Group; 2] = [Group::Sun, Group::Lamps];

    fn programs(self) -> &'static [(&'static str, Part)] {
        match self {
            Group::Sun => &SUN,
            Group::Lamps => &LAMPS,
        }
    }

    fn extras(self) -> &'static [(&'static str, Part)] {
        match self {
            Group::Sun => &SUN_EXTRA,
            Group::Lamps => &LAMPS_EXTRA,
        }
    }

    pub(crate) fn hashes(self) -> impl Iterator<Item = &'static str> {
        self.programs().iter().map(|&(hash, _)| hash)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Group::Sun => "sun shadows",
            Group::Lamps => "lamp shadows",
        }
    }

    fn run(self) -> &'static Run {
        &RUN[self as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Trace,
    Packed,
    Skip,
    First,
    SkipLast,
    Last,
    SkipAfter,
}

impl Part {
    fn skippable(self) -> bool {
        matches!(self, Part::Skip | Part::SkipLast | Part::SkipAfter)
    }

    fn of(hash: &str) -> Option<(Group, Part, u8)> {
        Group::ALL.into_iter().find_map(|group| {
            if let Some(at) = group.programs().iter().position(|&(program, _)| program == hash) {
                return Some((group, group.programs()[at].1, 1 << at));
            }
            group.extras().iter().find(|&&(program, _)| program == hash).map(|&(_, part)| (group, part, 0))
        })
    }
}

#[cfg(test)]
fn all(group: Group) -> u8 {
    (1 << group.programs().len()) - 1
}

struct Run {
    made: AtomicU8,
    pending: AtomicU32,
    refused: AtomicBool,
    last: AtomicU8,
    blur_skip: AtomicU8,
    changes: AtomicU64,
}

impl Run {
    const fn new() -> Run {
        Run {
            made: AtomicU8::new(0),
            pending: AtomicU32::new(0),
            refused: AtomicBool::new(false),
            last: AtomicU8::new(0),
            blur_skip: AtomicU8::new(0),
            changes: AtomicU64::new(0),
        }
    }

    fn encode_state(raw: bool, skip_post: bool) -> u8 {
        match (raw, skip_post) {
            (false, _) => AS_BEFORE,
            (true, true) => RAW,
            (true, false) => RAW_PACKED,
        }
    }

    fn decode_state(code: u8) -> (bool, bool) {
        match code {
            RAW => (true, true),
            RAW_PACKED => (true, false),
            _ => (false, false),
        }
    }

    fn pin_blur(&self, raw: bool, skip_post: bool) {
        self.blur_skip.store(Self::encode_state(raw, skip_post), Release);
    }

    fn clear_blur(&self) {
        self.blur_skip.store(0, Release);
    }

    fn last_for(&self, part: Part) -> (bool, bool) {
        if part == Part::Last {
            let pinned = self.blur_skip.load(Acquire);
            if pinned != 0 {
                return Self::decode_state(pinned);
            }
        }
        Self::decode_state(self.last.load(Relaxed))
    }

    fn record_build(&self, bit: u8, ok: bool) {
        if ok {
            self.made.fetch_or(bit, Release);
        } else {
            self.refused.store(true, Release);
        }
    }

    fn allowed(&self, group: Group) -> bool {
        !self.refused.load(Acquire) && self.pending.load(Acquire) == 0 && ready(group, self.made.load(Acquire))
    }
}

static RUN: [Run; 2] = [Run::new(), Run::new()];
const AS_BEFORE: u8 = 1;
const RAW: u8 = 2;
const RAW_PACKED: u8 = 3;

fn ready(group: Group, made: u8) -> bool {
    match group {
        Group::Sun => made & SUN_BLURS == SUN_BLURS,
        Group::Lamps => true,
    }
}

#[derive(Clone)]
pub(crate) struct Made {
    pub(crate) pso: ID3D12PipelineState,
}

unsafe impl Send for Made {}
unsafe impl Sync for Made {}

pub(crate) struct Program {
    hash: &'static str,
    group: Group,
    part: Part,
    bit: u8,
    raw: OnceLock<Made>,
}

impl Program {
    pub(crate) fn is_sun_trace(&self) -> bool {
        self.group == Group::Sun && self.part == Part::Trace
    }
}

struct Entry {
    hash: &'static str,
    root: ID3D12RootSignature,
    program: Arc<Program>,
}

unsafe impl Send for Entry {}

static PROGRAMS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

pub(crate) fn program(p: &HostPipeline) -> Option<Arc<Program>> {
    let stage = p.stages.first()?;
    let (group, part, bit) = Part::of(&stage.shader.hash)?;
    if !mode().covers(group) || !crate::pipeline::shader_replace::raw_ready(group) {
        return None;
    }
    let hash = group.programs().iter().chain(group.extras()).find(|&&(h, _)| h == stage.shader.hash)?.0;
    let mut programs = PROGRAMS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = programs.iter().find(|e| e.hash == hash && e.root == p.root) {
        return Some(entry.program.clone());
    }
    let program = Arc::new(Program { hash, group, part, bit, raw: OnceLock::new() });
    programs.push(Entry { hash, root: p.root.clone(), program: program.clone() });
    if bit == 0 {
        return Some(program);
    }
    let run = group.run();
    run.pending.fetch_add(1, AcqRel);
    drop(programs);
    let t = stage.translated();
    match crate::pipeline::shader_replace::raw_code(hash, &t.host, t.replaced) {
        Ok(None) => {
            run.record_build(bit, true);
            run.pending.fetch_sub(1, AcqRel);
        }
        Err(why) => refuse(&program, hash, &why),
        Ok(Some(code)) => {
            let root = SendRoot(p.root.clone());
            let made = program.clone();
            let spawned = std::thread::Builder::new().name(format!("coroq-raw-shadows-{hash}")).spawn(move || {
                let root = root;
                match make(&root.0, code) {
                    Ok(pso) => {
                        let _ = made.raw.set(Made { pso });
                        let run = made.group.run();
                        run.record_build(made.bit, true);
                        run.pending.fetch_sub(1, AcqRel);
                        tracing::info!(hash, "{}: raw pipeline made", made.group.name());
                    }
                    Err(e) => refuse(&made, hash, &e.to_string()),
                }
            });
            if let Err(e) = spawned {
                refuse(&program, hash, &format!("no thread to make it on ({e})"));
            }
        }
    }
    Some(program)
}

struct SendRoot(ID3D12RootSignature);

unsafe impl Send for SendRoot {}

fn refuse(program: &Program, hash: &str, why: &str) {
    let run = program.group.run();
    run.record_build(program.bit, false);
    run.pending.fetch_sub(1, AcqRel);
    tracing::warn!(hash, "{}: never raw in this run, a program for that is not usable: {why}", program.group.name());
}

fn make(root: &ID3D12RootSignature, code: &[u8]) -> windows::core::Result<ID3D12PipelineState> {
    let host = crate::host::host().ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))?;
    let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
        pRootSignature: unsafe { std::mem::transmute_copy(root) },
        CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
        ..Default::default()
    };
    unsafe { host.device.CreateComputePipelineState(&desc) }.map(first_bind::born)
}

#[derive(Default)]
pub(crate) struct Chains {
    sun: Chain,
    lamps: Chain,
    seen: Option<(usize, Option<Arc<Program>>)>,
}

#[derive(Default)]
pub(crate) struct Bound {
    pub(crate) pso: Option<Made>,
    pub(crate) leaf: bool,
}

impl Chains {
    fn program_of(&mut self, p: &HostPipeline) -> Option<Arc<Program>> {
        let pso = p.pso.as_raw() as usize;
        if let Some((at, program)) = &self.seen
            && *at == pso
            && program.as_ref().is_none_or(|program| p.stages.first().is_some_and(|s| s.shader.hash == program.hash))
        {
            return program.clone();
        }
        let program = program(p);
        self.seen = Some((pso, program.clone()));
        program
    }

    pub(crate) fn skip_pipeline(&mut self, p: &HostPipeline) -> bool {
        self.program_of(p).is_some_and(|program| self.skip(&program))
    }

    pub(crate) fn bind_pipeline(&mut self, p: &HostPipeline) -> Bound {
        let Some(program) = self.program_of(p) else { return Bound::default() };
        let pso = self.pipeline(&program);
        let leaf = pso.is_some() && program.is_sun_trace();
        if leaf && sun_leaf_shadows() {
            note_sun_leaf_active();
        }
        Bound { pso, leaf }
    }

    fn skip(&mut self, program: &Program) -> bool {
        self.skip_with(program.group, program.part, program.group.run())
    }

    fn skip_with(&mut self, group: Group, part: Part, run: &Run) -> bool {
        self.try_skip(group, part, |_| run.last_for(part))
    }

    fn try_skip(&mut self, group: Group, part: Part, last: impl FnOnce(Group) -> (bool, bool)) -> bool {
        let chain = match group {
            Group::Sun => &mut self.sun,
            Group::Lamps => &mut self.lamps,
        };
        let (next, skipped) = chain.try_skip(part, || last(group));
        *chain = next;
        skipped
    }

    fn pipeline(&mut self, program: &Program) -> Option<Made> {
        let raw = self.step_with(program.group, program.part, program.group.run(), decide);
        if raw { program.raw.get().cloned() } else { None }
    }

    fn step_with(&mut self, group: Group, part: Part, run: &Run, decide_fn: impl FnOnce(Group, bool) -> bool) -> bool {
        let skip_post = part != Part::Packed;
        let raw = self.step(group, part, |group| decide_fn(group, skip_post), |_| run.last_for(part));
        if part == Part::Packed && raw {
            let _ = run.last.compare_exchange(RAW, RAW_PACKED, Relaxed, Relaxed);
        }
        if part == Part::First {
            let chain = match group {
                Group::Sun => &self.sun,
                Group::Lamps => &self.lamps,
            };
            let skip_post = match *chain {
                Chain::Runs { skip_post, .. } | Chain::Over { skip_post, .. } => skip_post,
                Chain::Before => false,
            };
            run.pin_blur(raw, skip_post);
        } else if part == Part::Last {
            run.clear_blur();
        }
        raw
    }

    fn step(
        &mut self,
        group: Group,
        part: Part,
        decide: impl FnOnce(Group) -> bool,
        last: impl FnOnce(Group) -> (bool, bool),
    ) -> bool {
        let chain = match group {
            Group::Sun => &mut self.sun,
            Group::Lamps => &mut self.lamps,
        };
        let (next, raw) = chain.step(part, || decide(group), || last(group));
        *chain = next;
        raw
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Chain {
    #[default]
    Before,
    Runs {
        raw: bool,
        skip_post: bool,
    },
    Over {
        raw: bool,
        skip_post: bool,
    },
}

impl Chain {
    fn try_skip(self, part: Part, last: impl FnOnce() -> (bool, bool)) -> (Chain, bool) {
        if !part.skippable() {
            return (self, false);
        }
        let (raw, skip_post) = match (self, part) {
            (Chain::Runs { raw, skip_post }, _) => (raw, skip_post),
            (Chain::Over { raw, skip_post }, Part::SkipLast | Part::SkipAfter) => (raw, skip_post),
            (Chain::Before | Chain::Over { .. }, _) => last(),
        };
        if !(raw && skip_post) {
            return (self, false);
        }
        let next = if matches!(part, Part::SkipLast | Part::SkipAfter) {
            Chain::Over { raw: true, skip_post: true }
        } else {
            Chain::Runs { raw: true, skip_post: true }
        };
        (next, true)
    }

    fn step(self, part: Part, decide: impl FnOnce() -> bool, last: impl FnOnce() -> (bool, bool)) -> (Chain, bool) {
        let (raw, skip_post) = match (self, part) {
            (Chain::Runs { raw, .. }, Part::Packed) => (raw, false),
            (_, Part::Packed) => (decide(), false),
            (Chain::Runs { raw, skip_post }, _) => (raw, skip_post),
            (Chain::Over { raw, skip_post }, Part::Last | Part::SkipLast | Part::SkipAfter) => (raw, skip_post),
            (_, Part::Trace) => (decide(), true),
            (_, Part::Skip | Part::First | Part::SkipLast | Part::Last | Part::SkipAfter) => last(),
        };
        let next = if matches!(part, Part::Last | Part::SkipLast | Part::SkipAfter) {
            Chain::Over { raw, skip_post }
        } else {
            Chain::Runs { raw, skip_post }
        };
        (next, raw)
    }
}

fn decide(group: Group, skip_post: bool) -> bool {
    let run = group.run();
    let raw = run.allowed(group) && cleans();
    let now = Run::encode_state(raw, skip_post);
    let prev = run.last.swap(now, Relaxed);
    if prev == 0 || (prev != AS_BEFORE) != raw {
        let changes = run.changes.fetch_add(1, Relaxed) + 1;
        if changes <= 10 || changes.is_multiple_of(100) {
            let way = if raw { "raw, Ray Reconstruction cleans them" } else { "as before" };
            tracing::info!(changes, "{}: {way}", group.name());
        }
    }
    raw
}

#[cfg(test)]
mod tests {
    use super::{Chain, Chains, Group, Mode, Part, Run, SUN_BLURS, all, goes_on, ready, sun_leaf_shadows_of};

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Action {
        Skipped,
        Run(bool),
    }

    fn run_dispatch(parts: &[Part], answers: &[bool], last: (bool, bool)) -> Vec<Action> {
        let mut answers = answers.iter();
        let mut chain = Chain::default();
        let went = parts
            .iter()
            .map(|&part| {
                let (next, skipped) = chain.try_skip(part, || last);
                chain = next;
                if skipped {
                    return Action::Skipped;
                }
                let (next, raw) = chain.step(part, || *answers.next().expect("asked once a chain"), || last);
                chain = next;
                Action::Run(raw)
            })
            .collect();
        assert!(answers.next().is_none(), "every answer was asked for");
        went
    }

    #[test]
    fn the_programs_have_their_groups_parts_and_a_bit_each() {
        use Part::{First, Last, Packed, Skip, SkipAfter, SkipLast, Trace};
        let sun = ["ffd9788ba9fec033", "693d1d787d4a22eb", "7ec122fc9eedf367", "c256ba4a5ae07ebe", "58eaf4a171102e0a"];
        let lamps =
            ["96ccb14ef981fd85", "0e64f14fae060d04", "002e93a6cc2aa355", "dbdbf36298727135", "b1eb5db361c10621", "c07823591d4c66c0"];
        let of = |hashes: &[&str], group: Group| {
            let found: Vec<_> = hashes.iter().map(|hash| Part::of(hash).expect("one of the group's")).collect();
            assert!(found.iter().all(|&(g, _, _)| g == group), "{group:?}");
            assert_eq!(found.iter().fold(0u8, |bits, &(_, _, bit)| bits | bit), all(group));
            assert_eq!(found.iter().map(|(_, _, bit)| bit.count_ones()).sum::<u32>() as usize, hashes.len());
            assert_eq!(Group::hashes(group).collect::<Vec<_>>(), hashes);
            found.into_iter().map(|(_, part, _)| part).collect::<Vec<_>>()
        };
        assert_eq!(of(&sun, Group::Sun), [Trace, Trace, Trace, First, Last]);
        assert_eq!(of(&lamps, Group::Lamps), [Trace, Trace, Trace, Trace, SkipLast, Last]);
        assert_eq!((all(Group::Sun), all(Group::Lamps)), (0x1f, 0x3f));
        assert_eq!(SUN_BLURS, Part::of(sun[3]).unwrap().2 | Part::of(sun[4]).unwrap().2);
        let extras = [
            ("7f2808ba4a8ce8ad", Group::Sun, Skip),
            ("07c93bfb77fecebb", Group::Lamps, Packed),
            ("2818f3c910f74e70", Group::Lamps, Skip),
            ("03546d9c50d82518", Group::Lamps, Skip),
            ("2f0101814913d7df", Group::Lamps, Skip),
            ("16a299aaa23d8bfb", Group::Lamps, SkipAfter),
        ];
        let all_raw: Vec<_> = Group::ALL.into_iter().flat_map(Group::hashes).collect();
        for (hash, group, part) in extras {
            assert_eq!(Part::of(hash), Some((group, part, 0)), "{hash}");
            assert!(!all_raw.contains(&hash), "{hash}");
        }
        assert!(Part::of("191ecaed66eea3b1").is_none());
    }

    #[test]
    fn the_sun_waits_for_its_two_blurs_and_the_lamps_for_none() {
        for made in [0x1f, 0x18, 0x19, 0x1e] {
            assert!(ready(Group::Sun, made), "{made:#x}");
        }
        for made in [0, 0x07, 0x0f, 0x17, 0x0b] {
            assert!(!ready(Group::Sun, made), "{made:#x}");
        }
        for made in [0, 0x01, 0x0f, 0x2f, 0x3f] {
            assert!(ready(Group::Lamps, made), "{made:#x}");
        }
    }

    #[test]
    fn refused_or_pending_programs_hold_their_group_as_before() {
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        let sun = Run::new();
        sun.record_build(1, true);
        assert!(!sun.allowed(Group::Sun));
        sun.record_build(SUN_BLURS, true);
        assert!(sun.allowed(Group::Sun));
        sun.pending.fetch_add(1, AcqRel);
        assert!(!sun.allowed(Group::Sun));
        sun.pending.fetch_sub(1, AcqRel);
        assert!(sun.allowed(Group::Sun));
        sun.record_build(1 << 2, false);
        assert_eq!(sun.made.load(Acquire), 0x19);
        assert!(!sun.allowed(Group::Sun));
        let lamps = Run::new();
        assert!(lamps.allowed(Group::Lamps));
        lamps.record_build(1 << 2, false);
        assert_eq!(lamps.made.load(Acquire), 0);
        assert!(!lamps.allowed(Group::Lamps));
    }

    #[test]
    fn sun_chain_skips_dilate_and_runs_raw_blurs_when_raw() {
        use Action::{Run, Skipped};
        use Part::{First, Last, Skip, Trace};
        let frame = [Trace, Trace, Trace, Skip, Skip, Skip, First, Last];
        assert_eq!(
            run_dispatch(&frame, &[true], (false, false)),
            [Run(true), Run(true), Run(true), Skipped, Skipped, Skipped, Run(true), Run(true)]
        );
        assert_eq!(run_dispatch(&frame, &[false], (true, true)), [Run(false); 8]);
        let two = [Trace, Skip, First, Last, Last, Trace, Skip, First, Last];
        assert_eq!(
            run_dispatch(&two, &[true, false], (false, false)),
            [Run(true), Skipped, Run(true), Run(true), Run(true), Run(false), Run(false), Run(false), Run(false)]
        );
    }

    #[test]
    fn lamps_unpacked_chain_skips_all_seven_post_passes_when_raw() {
        use Action::{Run, Skipped};
        use Part::{Skip, SkipAfter, SkipLast, Trace};
        let frame = [Trace, Trace, Trace, Trace, Skip, Skip, Skip, Skip, Skip, SkipLast, SkipAfter];
        assert_eq!(
            run_dispatch(&frame, &[true], (false, false)),
            [Run(true), Run(true), Run(true), Run(true), Skipped, Skipped, Skipped, Skipped, Skipped, Skipped, Skipped]
        );
        assert_eq!(run_dispatch(&frame, &[false], (true, true)), [Run(false); 11]);
        let two = [Trace, Skip, SkipLast, SkipAfter, Trace, Skip, SkipLast, SkipAfter];
        assert_eq!(
            run_dispatch(&two, &[true, false], (false, false)),
            [Run(true), Skipped, Skipped, Skipped, Run(false), Run(false), Run(false), Run(false)]
        );
    }

    #[test]
    fn both_groups_raw_skip_ten_passes_a_frame_and_thin_two() {
        use Part::{First, Last, Skip, SkipAfter, SkipLast, Trace};
        let sun = [Trace, Skip, Skip, Skip, First, Last];
        let lamps = [Trace, Skip, Skip, Skip, Skip, Skip, SkipLast, SkipAfter];
        let went = |parts: &[Part]| run_dispatch(parts, &[true], (false, false));
        let count = |parts: &[Part], what: Action| went(parts).iter().filter(|&&a| a == what).count();
        assert_eq!(count(&sun, Action::Skipped) + count(&lamps, Action::Skipped), 10);
        assert_eq!(went(&sun)[4..], [Action::Run(true), Action::Run(true)]);
    }

    #[test]
    fn packed_sentinel_disables_post_pass_skipping_while_keeping_c0782359_raw() {
        use Action::Run;
        use Part::{Last, Packed, Skip, SkipAfter, SkipLast, Trace};
        let packed = [Packed, Skip, Skip, Skip, Skip, Skip, Last, SkipAfter];
        assert_eq!(run_dispatch(&packed, &[true], (true, true)), [Run(true); 8]);
        assert_eq!(run_dispatch(&packed, &[false], (true, true)), [Run(false); 8]);
        let mixed = [Trace, Packed, Skip, SkipLast, Last, SkipAfter];
        assert_eq!(run_dispatch(&mixed, &[true], (false, false)), [Run(true); 6]);
    }

    #[test]
    fn split_list_post_passes_follow_last_chain_state() {
        use Action::{Run, Skipped};
        use Part::{First, Last, Skip, SkipAfter, SkipLast, Trace};
        assert_eq!(run_dispatch(&[Skip, First, Last], &[], (true, true)), [Skipped, Run(true), Run(true)]);
        assert_eq!(run_dispatch(&[SkipLast, SkipAfter], &[], (true, true)), [Skipped; 2]);
        assert_eq!(run_dispatch(&[SkipAfter], &[], (true, true)), [Skipped]);
        assert_eq!(
            run_dispatch(&[First, Last, Trace, First, Last], &[false], (true, true)),
            [Run(true), Run(true), Run(false), Run(false), Run(false)]
        );
        assert_eq!(run_dispatch(&[Skip, First, Last], &[], (false, false)), [Run(false); 3]);
        assert_eq!(run_dispatch(&[SkipLast, SkipAfter], &[], (false, false)), [Run(false); 2]);
        assert_eq!(run_dispatch(&[SkipAfter], &[], (false, false)), [Run(false)]);
        assert_eq!(run_dispatch(&[Skip, Last, SkipAfter], &[], (true, false)), [Run(true); 3]);
    }

    #[test]
    fn the_sun_and_the_lamps_chain_apart() {
        use Action::{Run, Skipped};
        use Part::{First, Last, Skip, SkipAfter, SkipLast, Trace};
        let mut chains = Chains::default();
        let mut asked = Vec::new();
        let mut dispatch = |group, part| {
            if chains.try_skip(group, part, |_| panic!("every post-pass follows a trace")) {
                return Skipped;
            }
            let raw = chains.step(
                group,
                part,
                |group| {
                    asked.push(group);
                    group == Group::Sun
                },
                |_| panic!("every post-pass follows a trace"),
            );
            Run(raw)
        };
        let went = [
            dispatch(Group::Sun, Trace),
            dispatch(Group::Lamps, Trace),
            dispatch(Group::Sun, Skip),
            dispatch(Group::Lamps, Skip),
            dispatch(Group::Sun, First),
            dispatch(Group::Lamps, SkipLast),
            dispatch(Group::Sun, Last),
            dispatch(Group::Lamps, SkipAfter),
        ];
        assert_eq!(went, [Run(true), Run(false), Skipped, Run(false), Run(true), Run(false), Run(true), Run(false)]);
        assert_eq!(asked, [Group::Sun, Group::Lamps]);
    }

    #[test]
    fn coroq_raw_shadows_names_the_groups() {
        for (value, mode) in [
            (None, Mode::Off),
            (Some(""), Mode::Off),
            (Some("false"), Mode::Off),
            (Some("no"), Mode::Off),
            (Some("1"), Mode::Both),
            (Some("both"), Mode::Both),
            (Some("on"), Mode::Both),
            (Some("lamps"), Mode::Both),
            (Some("0"), Mode::Off),
            (Some(" 0 "), Mode::Off),
            (Some("off"), Mode::Off),
            (Some("OFF"), Mode::Off),
            (Some("sun"), Mode::Sun),
            (Some("Sun "), Mode::Sun),
        ] {
            assert_eq!(Mode::of(value), mode, "{value:?}");
        }
        let covered = |mode: Mode| Group::ALL.map(|group| mode.covers(group));
        assert_eq!(covered(Mode::Off), [false, false]);
        assert_eq!(covered(Mode::Sun), [true, false]);
        assert_eq!(covered(Mode::Both), [true, true]);
    }

    #[test]
    fn coroq_sun_leaf_shadows_parses_env_values() {
        for (value, expected) in [
            (None, true),
            (Some(""), true),
            (Some("1"), true),
            (Some("on"), true),
            (Some("true"), true),
            (Some("0"), false),
            (Some(" 0 "), false),
            (Some("off"), false),
            (Some("OFF"), false),
            (Some(" Off "), false),
        ] {
            assert_eq!(sun_leaf_shadows_of(value), expected, "{value:?}");
        }
    }

    #[test]
    fn raw_input_waits_for_a_frame_by_ray_reconstruction_and_a_fresh_gbuffer() {
        assert!(goes_on(100, 99, Some(100), 3));
        assert!(!goes_on(100, 0, Some(100), 3));
        assert!(!goes_on(100, 0, None, 3));
        assert!(goes_on(100, 98, Some(100), 3) && !goes_on(100, 97, Some(100), 3));
        assert!(goes_on(100, 99, Some(97), 3) && !goes_on(100, 99, Some(96), 3));
        assert!(!goes_on(100, 99, None, 3));
        assert!(goes_on(100, 101, Some(101), 3));
    }

    #[test]
    fn split_list_rr_toggle_between_sun_blur_x_and_y_keeps_raw_decision_pinned() {
        use Action::{Run as ActRun, Skipped};
        use Part::{First, Last, Trace};
        use std::sync::atomic::Ordering::Relaxed;
        let dispatch = |chains: &mut Chains, run: &Run, part: Part, rr_on: bool| -> Action {
            if chains.skip_with(Group::Sun, part, run) {
                return Skipped;
            }
            let raw = chains.step_with(Group::Sun, part, run, |_, skip_post| {
                run.last.store(Run::encode_state(rr_on, skip_post), Relaxed);
                rr_on
            });
            ActRun(raw)
        };
        let run = Run::new();
        let mut list1 = Chains::default();
        let mut list2 = Chains::default();
        assert_eq!(dispatch(&mut list1, &run, Trace, true), ActRun(true));
        assert_eq!(dispatch(&mut list1, &run, First, true), ActRun(true));
        run.last.store(super::AS_BEFORE, Relaxed);
        assert_eq!(dispatch(&mut list2, &run, Last, false), ActRun(true));
        assert_eq!(run.blur_skip.load(Relaxed), 0);
        let mut list3 = Chains::default();
        let mut list4 = Chains::default();
        assert_eq!(dispatch(&mut list3, &run, Trace, false), ActRun(false));
        assert_eq!(dispatch(&mut list3, &run, First, false), ActRun(false));
        run.last.store(super::RAW, Relaxed);
        assert_eq!(dispatch(&mut list4, &run, Last, true), ActRun(false));
        assert_eq!(run.blur_skip.load(Relaxed), 0);
    }
}
