// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::array::from_fn;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32_UINT};
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_UNSUPPORTED;

use super::fog::rests::Followed;
use super::still::{self, Word};
use super::{compiled, far, lock, panes};
use crate::diag::turns::Turns;
use crate::host::capabilities::{loads_from, loads_from_any_texture_it_writes};
use crate::host::compute_queue::first_bind;
use crate::host::{Host, HostList, retire, root_param_constants, root_param_descriptor, root_signature_from_params};
use crate::memory::host_pools::{self, Pool};
use crate::presentation::between::Sight;
use crate::presentation::middle_image;
use crate::presentation::upscale::middle_motion::{Rows, over_pixels};
use crate::presentation::upscale::rr::hit::{self, Taken};
use crate::submission::barriers::{
    ACCESS_COPY_SOURCE, ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_COMPUTE_SHADING, SYNC_COPY, record_global, record_textures,
};
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::made_at;
use crate::submission::draw::Execution;

pub(super) const GROUP: u32 = 8;
const TURNS: u32 = 32;
const TOLD: u64 = 256;
pub(super) const WORDS: usize = 49;
const ROOMS: usize = 2;
const MOST_LAUNCHES: usize = 8;
const MOST_SEEN: usize = 4;
const FIRST_SEEN: u32 = 3;
const EACH: u32 = 0;
pub(super) const EACH_WORDS: usize = 5;
const FIRST_GROUP: u32 = 2;

const ORDER: GlobalBarrier = GlobalBarrier { sync: [SYNC_COMPUTE_SHADING; 2], access: [ACCESS_UNORDERED_ACCESS; 2] };
const COUNTED: GlobalBarrier =
    GlobalBarrier { sync: [SYNC_COMPUTE_SHADING, SYNC_COPY], access: [ACCESS_UNORDERED_ACCESS, ACCESS_COPY_SOURCE] };
const GOES_ON: GlobalBarrier =
    GlobalBarrier { sync: [SYNC_COPY, SYNC_COMPUTE_SHADING], access: [ACCESS_COPY_SOURCE, ACCESS_UNORDERED_ACCESS] };

pub(super) const IN_THE_MIDDLE: D3D12_PREDICATION_OP = D3D12_PREDICATION_OP_EQUAL_ZERO;
pub(super) const IN_THE_TITLE_S: D3D12_PREDICATION_OP = D3D12_PREDICATION_OP_NOT_EQUAL_ZERO;

pub(super) const EYE: u64 = 84;

pub(crate) type Place = (usize, u64);
pub(super) type Part = (usize, D3D12_PREDICATION_OP);

#[derive(Clone, Copy, Debug)]
pub(crate) struct Places {
    pub(crate) seen: &'static [(Place, u64)],
    pub(crate) reads: &'static [Place],
    pub(crate) writes: &'static [Place],
}

pub(crate) struct Views {
    pub(crate) seen: Vec<u64>,
    pub(crate) reads: Vec<View>,
    pub(crate) writes: Vec<View>,
    pub(crate) read: Vec<[u32; 3]>,
    pub(crate) written: Vec<[u32; 3]>,
    pub(crate) formats: Vec<u32>,
    pub(crate) onto: Vec<usize>,
}

#[derive(Clone, Copy)]
pub(crate) struct Launched<'a> {
    pub(crate) signature: &'static ID3D12CommandSignature,
    pub(crate) run: Execution,
    pub(crate) sizes: &'a ID3D12Resource,
}

#[derive(Clone, Copy)]
pub(super) enum Groups<'a> {
    Of([u32; 3]),
    AsTheTitleS(Launched<'a>),
}

pub(super) struct Told {
    signature: &'static ID3D12CommandSignature,
    run: Execution,
    sizes: ID3D12Resource,
}

unsafe impl Send for Told {}

impl Launched<'_> {
    pub(super) fn told(self) -> Told {
        Told { signature: self.signature, run: self.run.counted_at(EACH, FIRST_GROUP), sizes: self.sizes.clone() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::host) struct Recorded<const N: usize> {
    pub(super) launches: [u32; N],
    onto: Option<(u64, [u32; 2])>,
    side_by_side: Option<bool>,
    apart: bool,
}

impl<const N: usize> Default for Recorded<N> {
    fn default() -> Self {
        Recorded { launches: [0; N], onto: None, side_by_side: None, apart: false }
    }
}

impl<const N: usize> Recorded<N> {
    pub(super) fn one(launch: usize, onto: Option<(u64, [u32; 2])>) -> Self {
        Recorded { launches: from_fn(|n| u32::from(n == launch)), onto, ..Recorded::default() }
    }

    pub(super) fn kept_as(self, Written { side_by_side, moved, .. }: Written) -> Self {
        Recorded { side_by_side: Some(side_by_side), apart: self.apart || moved, ..self }
    }

    pub(super) fn with(self, other: Self) -> Self {
        Recorded {
            launches: from_fn(|n| self.launches[n] + other.launches[n]),
            onto: self.onto.or(other.onto),
            side_by_side: self.side_by_side.or(other.side_by_side),
            apart: self.apart || other.apart || differ(self.onto, other.onto) || differ(self.side_by_side, other.side_by_side),
        }
    }

    pub(super) fn and_apart_if(self, apart: bool) -> Self {
        Recorded { apart: self.apart || apart, ..self }
    }

    pub(super) fn whole(self) -> bool {
        self.launches == [1; N] && self.is_of_one_place()
    }

    pub(super) fn is_of_one_place(self) -> bool {
        !self.apart
    }
}

fn differ<T: PartialEq>(one: Option<T>, other: Option<T>) -> bool {
    one.zip(other).is_some_and(|(one, other)| one != other)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Written {
    pub(super) at: u64,
    pub(super) side_by_side: bool,
    pub(super) moved: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::host) struct CarriedOver {
    pub(super) light: Recorded<2>,
    pub(super) fog: Recorded<3>,
    pub(super) panes: Recorded<4>,
    pub(super) far: Recorded<{ far::FOLLOWED }>,
    pub(super) resting: Followed,
}

impl CarriedOver {
    pub(in crate::host) fn with(self, other: CarriedOver) -> CarriedOver {
        CarriedOver {
            light: self.light.with(other.light),
            fog: self.fog.with(other.fog),
            panes: self.panes.with(other.panes),
            far: far::one_after_the_other(self.far, other.far),
            resting: self.resting.with(other.resting),
        }
    }

    pub(super) fn whole(self) -> still::Carries {
        still::Carries {
            light: self.light.whole(),
            fog: self.fog.whole(),
            panes: panes::whole(self.panes),
            far: far::whole(self.far),
        }
    }
}

const AT_ONCE: &str = "COROQ_MIDDLE_IMAGE_READS_AT_ONCE";
const SIDE_BY_SIDE: &str = "COROQ_MIDDLE_IMAGE_SIDE_BY_SIDE";

const NEVER_LAID: u8 = 0;

static SIDE_BY_SIDE_TURNS: Turns = Turns::of(SIDE_BY_SIDE);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reads {
    OneByOne,
    AtOnce,
    SideBySide,
}

fn at_once_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = middle_image::brings(AT_ONCE);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: the light and the fog carried over into it ask for all they need of the points around at \
             once, and no longer for one thing after the other ({AT_ONCE}: off unless 1)"
        );
        on
    })
}

fn side_by_side_asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = middle_image::brings(SIDE_BY_SIDE);
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: what is kept of a point for the light and the fog carried over into it lies side by side and is \
             read in one go, and the points that have to look around for what they need are done after the others \
             ({SIDE_BY_SIDE}: off unless 1)"
        );
        on
    })
}

fn only_side_by_side() -> bool {
    side_by_side_asked() && !SIDE_BY_SIDE_TURNS.takes_turns()
}

pub(super) fn reads() -> Reads {
    static AT_ONCE_TURNS: Turns = Turns::of(AT_ONCE);
    if side_by_side_asked() && SIDE_BY_SIDE_TURNS.on() {
        Reads::SideBySide
    } else if at_once_asked() && AT_ONCE_TURNS.on() {
        Reads::AtOnce
    } else {
        Reads::OneByOne
    }
}

pub(super) fn left_aside_words([width, height]: [u32; 2]) -> u64 {
    2 * u64::from(width.div_ceil(GROUP)) * u64::from(height.div_ceil(GROUP))
}

pub(super) fn left_aside_room(size: [u32; 2]) -> u64 {
    if side_by_side_asked() { left_aside_words(size) } else { 0 }
}

pub(super) struct Program {
    part: &'static str,
    source: &'static str,
    with_the_engine: &'static [u8],
    reads: Reads,
}

impl Program {
    pub(super) const fn of(part: &'static str, source: &'static str, with_the_engine: &'static [u8]) -> Program {
        Program { part, source, with_the_engine, reads: Reads::OneByOne }
    }

    pub(super) const fn at_once(part: &'static str, source: &'static str) -> Program {
        Program { part, source, with_the_engine: &[], reads: Reads::AtOnce }
    }

    pub(super) const fn side_by_side(part: &'static str, source: &'static str, with_the_engine: &'static [u8]) -> Program {
        Program { part, source, with_the_engine, reads: Reads::SideBySide }
    }

    #[cfg(test)]
    pub(super) fn with_the_engine_for_test(&self) -> Option<(String, &'static [u8], String)> {
        let form = match self.reads {
            Reads::OneByOne => "",
            Reads::AtOnce => return None,
            Reads::SideBySide if self.source.starts_with("#define LOOKS_AROUND 1") => "_around",
            Reads::SideBySide => "_side_by_side",
        };
        Some((format!("{form}.{}", self.part), self.with_the_engine, self.whole_source()))
    }

    fn whole_source(&self) -> String {
        format!("#define {} 1\n{}", self.part, self.source)
    }
}

pub(super) struct Shape {
    pub(super) what: &'static str,
    pub(super) programs: &'static [Program],
    pub(super) launches: u32,
    pub(super) reads: u32,
    pub(super) writes: u32,
    pub(super) seen: u32,
    pub(super) loads: &'static [DXGI_FORMAT],
}

impl Shape {
    fn kept(&self) -> u32 {
        self.reads + self.writes
    }

    fn other(&self) -> u32 {
        self.kept() + 1
    }

    fn views(&self) -> u32 {
        self.other() + 1
    }

    fn sets(&self) -> u32 {
        TURNS * self.launches
    }

    pub(super) fn takes(&self, reads: Reads, only_side_by_side: bool) -> bool {
        match reads {
            Reads::OneByOne => !only_side_by_side || self.programs.iter().all(|program| program.reads != Reads::SideBySide),
            Reads::AtOnce => !only_side_by_side && at_once_asked(),
            Reads::SideBySide => side_by_side_asked(),
        }
    }

    fn may_run_on(&self, device: &ID3D12Device) -> bool {
        loads_from_any_texture_it_writes(device) && self.loads.iter().all(|&format| loads_from(device, format))
    }

    #[cfg(test)]
    pub(super) fn all_read(&self, parts: &[Part], reads: Reads) -> bool {
        parts.iter().all(|&(part, _)| self.programs[part].reads == reads)
    }

    #[cfg(test)]
    pub(super) fn both_alike(&self, one_by_one: &[Part], at_once: &[Part]) -> bool {
        let of = |&(part, only): &Part| (self.programs[part].part, only);
        let left_as_it_was = one_by_one.iter().all(|&(part, _)| self.programs[part].reads == Reads::OneByOne);
        left_as_it_was && one_by_one != at_once && one_by_one.iter().map(of).eq(at_once.iter().map(of))
    }
}

struct Kept {
    buffer: ID3D12Resource,
    size: u64,
}

unsafe impl Send for Kept {}

pub(super) struct Passes {
    shape: Shape,
    asked: AtomicBool,
    made: OnceLock<Option<Pass>>,
    rooms: Mutex<[Option<Kept>; ROOMS]>,
    laid: [AtomicU8; MOST_LAUNCHES],
    left: AtomicU64,
    at_once: AtomicU64,
    aside: AtomicU64,
    why: Mutex<Vec<&'static str>>,
}

pub(super) struct Made<'a> {
    pub(super) launch: u32,
    pub(super) parts: &'static [Part],
    pub(super) each: [u32; EACH_WORDS],
    pub(super) groups: Groups<'a>,
    pub(super) room: usize,
    pub(super) words: u64,
    pub(super) other: Option<usize>,
    pub(super) views: &'a Views,
    pub(super) beside: Option<Beside>,
    pub(super) tally: Option<Tally>,
}

pub(super) struct Tally {
    pub(super) onto: ID3D12Resource,
    pub(super) from: u64,
    pub(super) bytes: u64,
}

pub(super) struct Beside {
    pub(super) at: u32,
    pub(super) reach: Option<Taken>,
}

impl Passes {
    pub(super) const fn of(shape: Shape) -> Passes {
        Passes {
            shape,
            asked: AtomicBool::new(false),
            made: OnceLock::new(),
            rooms: Mutex::new([const { None }; ROOMS]),
            laid: [const { AtomicU8::new(NEVER_LAID) }; MOST_LAUNCHES],
            left: AtomicU64::new(0),
            at_once: AtomicU64::new(0),
            aside: AtomicU64::new(0),
            why: Mutex::new(Vec::new()),
        }
    }

    #[cfg(test)]
    pub(super) fn shape(&'static self) -> &'static Shape {
        &self.shape
    }

    fn pass(&'static self) -> Option<&'static Pass> {
        let make = move || {
            let made = crate::host::host().and_then(|host| {
                let refused = |e: &windows::core::Error| {
                    let what = self.shape.what;
                    tracing::warn!(target: "coroq_gpu::host", "the image in the middle: {what} is made again in it ({e})");
                };
                if !self.shape.may_run_on(&host.device) {
                    refused(&DXGI_ERROR_UNSUPPORTED.into());
                    return None;
                }
                let takes = |reads| self.shape.takes(reads, only_side_by_side());
                Pass::on(&self.shape, takes, &host.device, host.uav_buffer(Pool::Bind, TOLD)?).inspect_err(refused).ok()
            });
            _ = self.made.set(made);
        };
        if !self.asked.swap(true, Ordering::Relaxed) {
            let aside = || std::thread::Builder::new().name("coroq-middle-carries".into()).spawn(make);
            if cfg!(test) || aside().is_err() {
                make();
            }
        }
        self.made.get()?.as_ref()
    }

    fn room(&self, host: &Host, room: usize, size: u64) -> Option<ID3D12Resource> {
        let kept = &mut lock(&self.rooms)[room];
        if kept.as_ref().is_none_or(|kept| kept.size < size) {
            let made = Kept { buffer: host.uav_buffer(Pool::Copies, size)?, size };
            kept.replace(made).into_iter().for_each(|old| retire(old.buffer));
        }
        kept.as_ref().map(|kept| kept.buffer.clone())
    }

    pub(super) fn record(
        &'static self, list: &HostList, word: Option<Word>, made: Made<'_>, said: &'static str,
    ) -> Result<Written, &'static str> {
        let Made { launch, parts, each, groups, room, words, other, views, beside, tally } = made;
        let Views { seen, reads, writes, onto: carried, .. } = views;
        let host = crate::host::host().ok_or("there is no card")?;
        let pass = self.pass().ok_or("its passes are not made")?;
        let word = word.ok_or("there is no word to run it by")?;
        let kept = self.room(host, room, 4 * words).ok_or("there is no room for what it keeps")?;
        let set = pass.next_set(launch);
        pass.sees_kept(set, &kept, words);
        let other = other.and_then(|room| lock(&self.rooms)[room].as_ref().map(|other| (other.buffer.clone(), other.size / 4)));
        pass.sees_the_other(set, other.as_ref().map(|(other, words)| (other, *words)));
        for (view, at) in reads.iter().zip(0..).chain(writes.iter().zip(self.shape.reads..)) {
            list.keep(&made_at(view, pass.place(set, at)).ok_or("one of the title's views could not be made")?);
        }
        for at in writes.len() as u32..self.shape.writes {
            pass.writes_nothing(set, self.shape.reads + at);
        }
        let reach = beside.and_then(|Beside { at, reach }| {
            hit::written_by(&pass.device, reach.as_ref(), pass.place(set, self.shape.reads + at));
            reach.inspect(|reach| reach.stays_with(list))
        });
        list.keep(&pass.views);
        list.keep(&kept);
        other.iter().for_each(|(other, _)| list.keep(other));
        tally.iter().for_each(|tally| list.keep(&tally.onto));
        let onto = unsafe { kept.GetGPUVirtualAddress() };
        let mut through = [seen.first().copied().unwrap_or_default(); MOST_SEEN];
        debug_assert!(seen.len() <= self.shape.seen as usize);
        through[..seen.len()].copy_from_slice(seen);
        let is = |form| u64::from(parts.iter().any(|&(part, _)| self.shape.programs[part].reads == form));
        self.at_once.fetch_add(is(Reads::AtOnce), Ordering::Relaxed);
        self.aside.fetch_add(is(Reads::SideBySide), Ordering::Relaxed);
        let side_by_side = is(Reads::SideBySide) > 0;
        let laid = 1 + u8::from(side_by_side);
        let moved = ![NEVER_LAID, laid].contains(&self.laid[launch as usize].swap(laid, Ordering::Relaxed));
        crate::diag::card_time::own(list, said);
        let (groups, told) = match groups {
            Groups::Of(groups) => (groups, None),
            Groups::AsTheTitleS(launched) => ([0; 3], Some(launched.told())),
        };
        list.list.call(move |list| {
            let turned = |to_write| reach.iter().for_each(|reach| record_textures(list, &[reach.turned(to_write)]));
            turned(true);
            record_global(list, ORDER);
            pass.begins(list, set, &through, each);
            for &(part, only) in parts {
                unsafe { list.SetPredication(word.buffer(), word.offset(), only) };
                match &told {
                    Some(told) => pass.runs_as_told(list, part, told),
                    None => pass.runs(list, part, groups),
                }
                record_global(list, ORDER);
            }
            if let Some(Tally { onto, from, bytes }) = &tally {
                record_global(list, COUNTED);
                unsafe { list.CopyBufferRegion(onto, 0, &kept, *from, *bytes) };
                record_global(list, GOES_ON);
            }
            unsafe { list.SetPredication(None::<&ID3D12Resource>, 0, D3D12_PREDICATION_OP_EQUAL_ZERO) };
            turned(false);
        });
        list.follows_what_is_carried(carried);
        Ok(Written { at: onto, side_by_side, moved })
    }

    pub(super) fn not_followed(&self, why: &'static str) {
        self.left.fetch_add(1, Ordering::Relaxed);
        let mut said = lock(&self.why);
        if !said.contains(&why) {
            said.push(why);
            let what = self.shape.what;
            tracing::info!(
                target: "coroq_gpu::host",
                why,
                "the image in the middle: one of the launches of {what} is not followed (said once for each reason)"
            );
        }
    }

    pub(super) fn taken(&self) -> String {
        let said = |launches: &AtomicU64, how: &str| match launches.swap(0, Ordering::Relaxed) {
            0 => String::new(),
            launches => format!(" ({launches} launches {how})"),
        };
        let at_once = said(&self.at_once, "read all they need at once") + &said(&self.aside, "read a point side by side");
        match self.left.swap(0, Ordering::Relaxed) {
            0 => at_once,
            left => format!("{at_once} ({left} launches not followed: {})", lock(&self.why).join("; ")),
        }
    }

    pub(super) fn told_to(&'static self) -> Option<&'static ID3D12Resource> {
        self.made.get()?.as_ref().map(|pass| &pass.told)
    }
}

pub(super) struct Pass {
    pub(super) device: ID3D12Device,
    shape: &'static Shape,
    root: ID3D12RootSignature,
    programs: Vec<Option<ID3D12PipelineState>>,
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    told: ID3D12Resource,
}

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

fn table(register: D3D12_DESCRIPTOR_RANGE_TYPE, count: u32, from: u32) -> D3D12_DESCRIPTOR_RANGE {
    D3D12_DESCRIPTOR_RANGE { RangeType: register, NumDescriptors: count, OffsetInDescriptorsFromTableStart: from, ..Default::default() }
}

impl Pass {
    pub(super) fn on(
        shape: &'static Shape, takes: impl Fn(Reads) -> bool, device: &ID3D12Device, told: ID3D12Resource,
    ) -> windows::core::Result<Pass> {
        let written = shape.views() - shape.reads;
        let ranges = [table(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, shape.reads, 0), table(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, written, shape.reads)];
        let mut parameters = vec![
            root_param_constants(1, EACH_WORDS as u32),
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_CBV, 0),
        ];
        parameters.extend((0..shape.seen).map(|n| root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, shape.reads + n)));
        let root = root_signature_from_params(device, &parameters)?;
        let program = |program: &Program| -> windows::core::Result<ID3D12PipelineState> {
            let code = compiled::code(program.with_the_engine, &program.whole_source())?;
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: unsafe { std::mem::transmute_copy(&root) },
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            unsafe { device.CreateComputePipelineState(&desc) }.map(first_bind::born)
        };
        let wanted = |of: &Program| takes(of.reads).then(|| program(of)).transpose();
        let programs = shape.programs.iter().map(wanted).collect::<Result<_, _>>()?;
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        let views: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: shape.sets() * shape.views(),
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }?;
        host_pools::descriptor_heap(device, &views);
        let (cpu, gpu) = unsafe { (views.GetCPUDescriptorHandleForHeapStart().ptr, views.GetGPUDescriptorHandleForHeapStart().ptr) };
        let step = unsafe { device.GetDescriptorHandleIncrementSize(kind) };
        let pass = Pass { device: device.clone(), shape, root, programs, views, cpu, gpu, step, next: AtomicU32::new(0), told };
        (0..shape.sets()).for_each(|set| pass.begins_empty(set));
        Ok(pass)
    }

    fn begins_empty(&self, set: u32) {
        (0..self.shape.reads).for_each(|at| self.reads_nothing(set, at));
        (self.shape.reads..self.shape.views()).for_each(|at| self.writes_nothing(set, at));
    }

    fn reads_nothing(&self, set: u32, at: u32) {
        let nothing = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
        };
        unsafe { self.device.CreateShaderResourceView(None::<&ID3D12Resource>, Some(&nothing), self.place(set, at)) };
    }

    pub(super) fn writes_nothing(&self, set: u32, at: u32) {
        let nothing = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_UINT,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let place = self.place(set, at);
        unsafe { self.device.CreateUnorderedAccessView(None::<&ID3D12Resource>, None::<&ID3D12Resource>, Some(&nothing), place) };
    }

    pub(super) fn place(&self, set: u32, at: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + ((set * self.shape.views() + at) * self.step) as usize }
    }

    pub(super) fn next_set(&self, launch: u32) -> u32 {
        (self.next.fetch_add(1, Ordering::Relaxed) % TURNS) * self.shape.launches + launch
    }

    pub(super) fn sees_kept(&self, set: u32, kept: &ID3D12Resource, words: u64) {
        self.sees_words(set, self.shape.kept(), kept, words);
    }

    pub(super) fn sees_the_other(&self, set: u32, other: Option<(&ID3D12Resource, u64)>) {
        match other {
            Some((other, words)) => self.sees_words(set, self.shape.other(), other, words),
            None => self.writes_nothing(set, self.shape.other()),
        }
    }

    fn sees_words(&self, set: u32, at: u32, kept: &ID3D12Resource, words: u64) {
        let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_UAV { NumElements: words as u32, Flags: D3D12_BUFFER_UAV_FLAG_RAW, ..Default::default() },
            },
        };
        let place = self.place(set, at);
        unsafe { self.device.CreateUnorderedAccessView(kept, None::<&ID3D12Resource>, Some(&view), place) };
    }

    pub(super) fn begins(&self, list: &ID3D12GraphicsCommandList, set: u32, seen: &[u64], each: [u32; EACH_WORDS]) {
        let table = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.gpu + u64::from(set * self.shape.views() * self.step) };
        unsafe {
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetComputeRoot32BitConstants(EACH, EACH_WORDS as u32, each.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, table);
            list.SetComputeRootConstantBufferView(2, self.told.GetGPUVirtualAddress());
            for (&at, place) in seen.iter().zip(FIRST_SEEN..FIRST_SEEN + self.shape.seen) {
                list.SetComputeRootShaderResourceView(place, at);
            }
        }
    }

    fn is_set(&self, list: &ID3D12GraphicsCommandList, part: usize) -> bool {
        let program = self.programs[part].as_ref();
        debug_assert!(program.is_some(), "part {part} was not asked for");
        program.inspect(|program| first_bind::set(list, program)).is_some()
    }

    pub(super) fn runs(&self, list: &ID3D12GraphicsCommandList, part: usize, [across, down, deep]: [u32; 3]) {
        if self.is_set(list, part) {
            unsafe { list.Dispatch(across, down, deep) };
        }
    }

    pub(super) fn runs_as_told(&self, list: &ID3D12GraphicsCommandList7, part: usize, told: &Told) {
        if self.is_set(list, part) {
            told.run.record(list, told.signature, &told.sizes, None);
        }
    }
}

pub(super) fn through(Sight { lens, to_title, title_scale, axes, .. }: &Sight) -> [Rows; 2] {
    let ([wide, high], [right, up]) = (*title_scale, lens.off);
    let seen = [[0.5 * wide, 0.0, -0.5 * (1.0 - right)], [0.0, -0.5 * high, -0.5 * (1.0 + up)], [0.0, 0.0, -1.0]];
    let gaze = [[2.0 / wide, 0.0, 0.0], [0.0, -2.0 / high, 0.0], [(right - 1.0) / wide, (1.0 + up) / high, -1.0]];
    let along = |part: &[f64; 3], of: [f64; 3]| (0..3).map(|n| part[n] * of[n]).sum::<f64>();
    let each = |k: usize| from_fn(|n| axes[n][k]);
    let seen = seen.map(|part| from_fn(|k| along(&part, if k < 3 { each(k) } else { to_title.moved })));
    let gaze = from_fn(|k| from_fn(|n| along(gaze.get(n).unwrap_or(&to_title.moved), each(k))));
    [seen, gaze]
}

pub(super) fn told(sight: &Sight, share: f32) -> Vec<u8> {
    let Sight { lens, to_title, to_former, title_scale, former_scale, .. } = sight;
    let [seen, gaze] = through(sight);
    let rows = [over_pixels(lens, [1; 2], to_title, *title_scale), over_pixels(lens, [1; 2], to_former, *former_scale), seen, gaze];
    let words: Vec<f32> = rows.as_flattened().as_flattened().iter().map(|&cell| cell as f32).chain([share]).collect();
    debug_assert_eq!(words.len(), WORDS);
    words.into_iter().flat_map(f32::to_le_bytes).collect()
}
