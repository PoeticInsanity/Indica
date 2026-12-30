use super::folded::{FoldLog, Folded};
use super::recording::Recording;
use super::root_arguments::{self, RootArguments};
use super::*;
use crate::host::arc::commands;
use crate::host::lists::{KeptByList, Lent};
use crate::host::vendor_profile::{self, Lever};
use crate::submission::barriers::coalesce::{self, Held};
use crate::submission::barriers::origins::{self, Joins, Taken};
use crate::submission::barriers::stages;
use crate::submission::barriers::{GlobalBarrier, TextureBarrier};
use crate::submission::draw::Execution;
use crate::submission::record_workers;
use std::collections::VecDeque;
use std::panic::Location;
use std::cell::UnsafeCell;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, MutexGuard};
use windows::core::Interface;

pub(in crate::host) mod again;
pub(crate) mod behind;
pub(crate) mod beside_present;
pub(crate) mod constant_rows;
pub(crate) mod copy_rows;
pub(crate) mod depth_first;
pub(super) mod draw_runs;
pub(crate) mod first_bind;
pub(crate) mod launch_runs;
mod ordered;
pub(crate) mod put_back;
mod spares;
#[cfg(test)]
mod tests;

type Call = Box<dyn Fn(&ID3D12GraphicsCommandList7) + Send>;

const UNICODE_MARKER: u32 = 0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pipe {
    Graphics,
    Compute,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arg {
    Srv,
    Cbv,
    Uav,
    Table,
}

#[derive(Clone, Copy)]
pub(super) struct Span {
    from: u32,
    count: u32,
}

pub(super) enum Command {
    Heaps(Vec<Option<ID3D12DescriptorHeap>>),
    InlineHeaps([Option<ID3D12DescriptorHeap>; 2], usize),
    Root(Pipe, Lent<ID3D12RootSignature>),
    Pipeline(Lent<ID3D12PipelineState>),
    OwnPipeline(ID3D12PipelineState),
    View(Pipe, Arg, u32, u64),
    Constants(Pipe, u32, Span, u32),
    Arguments(Pipe, Span),
    Word(Pipe, u32, u32, u32),
    Dispatch(u32, u32, u32),
    Draw(u32, u32, u32, u32),
    DrawIndexed(u32, u32, u32, i32, u32),
    Mesh(u32, u32, u32),
    Topology(i32),
    VertexBuffers(u32, Span),
    IndexBuffer(D3D12_INDEX_BUFFER_VIEW),
    Viewports(Span),
    Scissors(Span),
    BlendFactor(Option<[f32; 4]>),
    StencilRef(u32),
    DepthBounds(f32, f32),
    ShadingRate(u32),
    LeftOut(Option<crate::host::middle::Word>),
    Apart(Option<crate::host::middle::Word>),
    Reach(Span),
    Global(GlobalBarrier),
    Barriers(Box<Held>),
    Copy(ID3D12Resource, u64, ID3D12Resource, u64, u64),
    Transition(ID3D12Resource, D3D12_RESOURCE_STATES, D3D12_RESOURCE_STATES),
    Targets(Box<TargetSet>),
    Mark(depth_first::Mark),
    Twins(Arc<depth_first::Twins>),
    Indirect(&'static ID3D12CommandSignature, ID3D12Resource, Option<ID3D12Resource>, Span),
    IndirectKept(&'static ID3D12CommandSignature, Lent<ID3D12Resource>, Option<Lent<ID3D12Resource>>, Span),
    Marker(Span),
    Named(bool, Option<Span>),
    Call(Call),
}

const _: () = assert!(size_of::<Command>() <= 48);

impl Command {
    fn heaps(heaps: &[Option<ID3D12DescriptorHeap>], inline: bool) -> Self {
        if inline && heaps.len() <= 2 {
            let mut pair = [None, None];
            pair[..heaps.len()].clone_from_slice(heaps);
            Self::InlineHeaps(pair, heaps.len())
        } else {
            Self::Heaps(heaps.to_vec())
        }
    }

    pub(super) fn work(&self) -> u8 {
        use super::recording::work;
        match self {
            Command::Heaps(_)
            | Command::InlineHeaps(..)
            | Command::Root(..)
            | Command::Pipeline(_)
            | Command::OwnPipeline(_)
            | Command::View(..)
            | Command::Constants(..)
            | Command::Arguments(..)
            | Command::Word(..)
            | Command::Topology(_)
            | Command::VertexBuffers(..)
            | Command::IndexBuffer(_)
            | Command::Viewports(_)
            | Command::Scissors(_)
            | Command::BlendFactor(_)
            | Command::StencilRef(_)
            | Command::DepthBounds(..)
            | Command::ShadingRate(_)
            | Command::LeftOut(_)
            | Command::Apart(_)
            | Command::Reach(_)
            | Command::Mark(_)
            | Command::Named(..)
            | Command::Twins(_) => 0,
            Command::Dispatch(..) | Command::Draw(..) | Command::DrawIndexed(..) | Command::Mesh(..) => work::DRAW,
            Command::Copy(..) => work::COPY,
            Command::Global(_) | Command::Barriers(_) | Command::Transition(..) => work::BARRIER,
            Command::Indirect(..)
            | Command::IndirectKept(..)
            | Command::Targets(_)
            | Command::Marker(_)
            | Command::Call(_) => work::OTHER,
        }
    }

    pub(super) fn can_be_left_out(&self) -> bool {
        use Command::*;
        matches!(
            self,
            Dispatch(..)
                | Draw(..)
                | DrawIndexed(..)
                | Mesh(..)
                | Copy(..)
                | Indirect(..)
                | IndirectKept(..)
                | Marker(_)
                | Call(_)
        )
    }
}

#[derive(Default)]
pub(super) struct Chunk {
    commands: Vec<Command>,
    data: Vec<u64>,
    together: usize,
    names: usize,
    marked: bool,
}

impl Chunk {
    fn fresh(lean: bool) -> Self {
        spares::take().unwrap_or_else(|| {
            if lean {
                Chunk { commands: Vec::with_capacity(record_workers::chunk()), ..Chunk::default() }
            } else {
                Chunk::default()
            }
        })
    }

    fn calls(&self) -> usize {
        self.commands.len() + self.together - self.names
    }

    fn last_but_names(&self) -> Option<usize> {
        self.commands.iter().rposition(|command| !matches!(command, Command::Named(..)))
    }

    fn named(&mut self, ends: bool, name: Option<&[u8]>) -> Command {
        self.names += 1;
        Command::Named(ends, name.map(|name| self.stash(name)))
    }

    fn ends(&self) -> bool {
        self.calls() >= record_workers::chunk()
            && !self
                .last_but_names()
                .is_some_and(|at| matches!(self.commands[at], Command::Global(_) | Command::Barriers(_) | Command::Reach(_)))
    }

    pub(super) fn put(&mut self, command: Command) {
        self.commands.push(command);
    }

    fn arguments(&mut self, pipe: Pipe, arguments: &RootArguments) -> Command {
        self.together += arguments.count() - 1;
        Command::Arguments(pipe, self.stash(arguments.words()))
    }

    pub(super) fn stash<T: Copy>(&mut self, items: &[T]) -> Span {
        const { assert!(align_of::<T>() <= 8) };
        let from = self.data.len();
        let bytes = size_of_val(items);
        self.data.resize(from + bytes.div_ceil(8), 0);
        unsafe {
            std::ptr::copy_nonoverlapping(items.as_ptr().cast::<u8>(), self.data.as_mut_ptr().add(from).cast::<u8>(), bytes)
        };
        Span { from: from as u32, count: items.len() as u32 }
    }

    fn items<T: Copy>(&self, span: Span) -> &[T] {
        unsafe { std::slice::from_raw_parts(self.data.as_ptr().add(span.from as usize).cast::<T>(), span.count as usize) }
    }

    fn issue(&self, list: &ID3D12GraphicsCommandList7) {
        if draw_runs::on() {
            draw_runs::count(self);
        }
        let mut written = put_back::Written::default();
        for (at, command) in self.commands.iter().enumerate() {
            if !written.left_to_the_wait(command, &self.commands[at + 1..]) && !written.given_back(command, list) {
                self.issue_one(command, list);
            }
        }
    }

    fn issue_one(&self, command: &Command, l: &ID3D12GraphicsCommandList7) {
        use Command::*;
        unsafe {
            match command {
                Heaps(heaps) => l.SetDescriptorHeaps(heaps),
                InlineHeaps(heaps, n) => l.SetDescriptorHeaps(&heaps[..*n]),
                Root(Pipe::Compute, root) => l.SetComputeRootSignature(&**root),
                Root(Pipe::Graphics, root) => l.SetGraphicsRootSignature(&**root),
                Pipeline(pso) => first_bind::set(l, pso),
                OwnPipeline(pso) => first_bind::set(l, pso),
                View(pipe, kind, p, v) => match (pipe, kind) {
                    (Pipe::Compute, Arg::Srv) => l.SetComputeRootShaderResourceView(*p, *v),
                    (Pipe::Compute, Arg::Cbv) => l.SetComputeRootConstantBufferView(*p, *v),
                    (Pipe::Compute, Arg::Uav) => l.SetComputeRootUnorderedAccessView(*p, *v),
                    (Pipe::Compute, Arg::Table) => {
                        l.SetComputeRootDescriptorTable(*p, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: *v })
                    }
                    (Pipe::Graphics, Arg::Srv) => l.SetGraphicsRootShaderResourceView(*p, *v),
                    (Pipe::Graphics, Arg::Cbv) => l.SetGraphicsRootConstantBufferView(*p, *v),
                    (Pipe::Graphics, Arg::Uav) => l.SetGraphicsRootUnorderedAccessView(*p, *v),
                    (Pipe::Graphics, Arg::Table) => {
                        l.SetGraphicsRootDescriptorTable(*p, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: *v })
                    }
                },
                Constants(pipe, p, span, at) => {
                    let words = self.items::<u32>(*span);
                    match pipe {
                        Pipe::Compute => l.SetComputeRoot32BitConstants(*p, words.len() as u32, words.as_ptr().cast(), *at),
                        Pipe::Graphics => l.SetGraphicsRoot32BitConstants(*p, words.len() as u32, words.as_ptr().cast(), *at),
                    }
                }
                Arguments(pipe, span) => root_arguments::issue(self.items(*span), *pipe, l),
                Word(Pipe::Compute, p, v, at) => l.SetComputeRoot32BitConstant(*p, *v, *at),
                Word(Pipe::Graphics, p, v, at) => l.SetGraphicsRoot32BitConstant(*p, *v, *at),
                Dispatch(x, y, z) => l.Dispatch(*x, *y, *z),
                Draw(count, instances, first, first_instance) => l.DrawInstanced(*count, *instances, *first, *first_instance),
                DrawIndexed(count, instances, first, base, first_instance) => {
                    l.DrawIndexedInstanced(*count, *instances, *first, *base, *first_instance)
                }
                Mesh(x, y, z) => l.DispatchMesh(*x, *y, *z),
                Topology(t) => l.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(*t)),
                VertexBuffers(start, span) => l.IASetVertexBuffers(*start, Some(self.items::<D3D12_VERTEX_BUFFER_VIEW>(*span))),
                IndexBuffer(view) => l.IASetIndexBuffer(Some(view)),
                Viewports(span) => l.RSSetViewports(self.items::<D3D12_VIEWPORT>(*span)),
                Scissors(span) => l.RSSetScissorRects(self.items::<windows::Win32::Foundation::RECT>(*span)),
                BlendFactor(factor) => l.OMSetBlendFactor(factor.as_ref()),
                StencilRef(reference) => l.OMSetStencilRef(*reference),
                DepthBounds(min, max) => l.OMSetDepthBounds(*min, *max),
                ShadingRate(rate) => super::rate::issue(l, *rate),
                LeftOut(word) => super::left_out::issue(l, *word),
                Global(barrier) => crate::submission::barriers::record_global(l, *barrier),
                Barriers(b) => b.record(l),
                Copy(dst, at, src, from, len) => l.CopyBufferRegion(dst, *at, src, *from, *len),
                Transition(resource, before, after) => {
                    l.ResourceBarrier(&[crate::host::transition(resource, *before, *after)])
                }
                Indirect(signature, records, count, run) => {
                    for run in self.items::<Execution>(*run) {
                        run.record(l, signature, records, count.as_ref());
                    }
                }
                IndirectKept(signature, records, count, run) => {
                    for run in self.items::<Execution>(*run) {
                        run.record(l, signature, records, count.as_deref());
                    }
                }
                Targets(set) => set.record(l),
                Marker(text) => {
                    let text = self.items::<u16>(*text);
                    l.SetMarker(UNICODE_MARKER, Some(text.as_ptr().cast()), 2 * text.len() as u32);
                }
                Named(ends, name) => crate::diag::card_time::named::turns(l, *ends, name.map(|name| self.items(name))),
                Apart(_) | Reach(_) | Mark(_) | Twins(_) => {}
                Call(call) => call(l),
            }
        }
    }

    fn clear(&mut self) {
        self.commands.clear();
        self.data.clear();
        self.together = 0;
        self.names = 0;
        self.marked = false;
    }

    fn merge_barriers(&mut self, globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
        let Some(at) = self.last_but_names() else { return false };
        let last = &mut self.commands[at];
        let prior = match last {
            Command::Barriers(held) => return held.merge(globals, textures),
            Command::Global(prior) => *prior,
            _ => return false,
        };
        let mut held = Held::new(&[prior], &[]);
        if !held.merge(globals, textures) {
            return false;
        }
        *last = Command::Barriers(Box::new(held));
        true
    }

    fn leave_wait(&mut self, at: usize) -> Joins {
        let Some((wait, later)) = self.commands.get_mut(at..).and_then(<[Command]>::split_first_mut) else {
            return Joins::BarrierBetween;
        };
        if !matches!(wait, Command::Global(_)) {
            return Joins::BarrierBetween;
        }
        match later.iter().fold(0, |all, command| all | command.work()) {
            0 => {
                *wait = Command::Barriers(Box::default());
                Joins::Yes
            }
            super::recording::work::BARRIER => Joins::BarrierBetween,
            _ => Joins::WorkBetween,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Mode {
    #[default]
    Direct,
    Capturing,
    Held,
    Closing,
    Unopened,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hand {
    Packet,
    Rest,
    Close,
}

#[derive(Default)]
struct Front {
    mode: Mode,
    open: Chunk,
    captured: u64,
    native: u32,
    keeps_open: bool,
    wakes_at: usize,
    fold: FoldLog,
    run: Option<Box<depth_first::Ahead>>,
    wait: Option<usize>,
    apart: again::Apart,
    row: copy_rows::Row,
    constants: Option<Arc<constant_rows::Row>>,
    launches: Option<launch_runs::Last>,
}

pub(super) fn deferred_lean() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_DEFERRED_LEAN").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "deferred recording: a captured command takes the stream's front {} and writes the recording's shared \
             flags {} (COROQ_DEFERRED_LEAN)",
            if on { "with one atomic exchange, given back with a plain store," } else { "under a mutex" },
            if on { "only where they change" } else { "each time" }
        );
        on
    })
}

#[repr(align(64))]
struct FrontCell {
    lean: bool,
    taken: AtomicBool,
    lock: Mutex<()>,
    front: UnsafeCell<Front>,
}

impl FrontCell {
    fn new() -> Self {
        Self { lean: deferred_lean(), taken: AtomicBool::new(false), lock: Mutex::new(()), front: UnsafeCell::default() }
    }

    #[inline]
    fn take(&self) -> FrontGuard<'_> {
        if !self.lean {
            let held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            return FrontGuard { cell: self, held: Some(held) };
        }
        if self
            .taken
            .compare_exchange(false, true, std::sync::atomic::Ordering::Acquire, std::sync::atomic::Ordering::Relaxed)
            .is_err()
        {
            self.take_waiting();
        }
        FrontGuard { cell: self, held: None }
    }

    #[cold]
    fn take_waiting(&self) {
        use std::sync::atomic::Ordering::{Acquire, Relaxed};
        let mut round = 0u32;
        loop {
            while self.taken.load(Relaxed) {
                if round < 64 {
                    std::hint::spin_loop();
                } else if round < 256 {
                    std::thread::yield_now();
                } else {
                    std::thread::sleep(std::time::Duration::from_micros(50));
                }
                round = round.saturating_add(1);
            }
            if self.taken.compare_exchange_weak(false, true, Acquire, Relaxed).is_ok() {
                return;
            }
        }
    }
}

struct FrontGuard<'a> {
    cell: &'a FrontCell,
    held: Option<MutexGuard<'a, ()>>,
}

impl std::ops::Deref for FrontGuard<'_> {
    type Target = Front;

    fn deref(&self) -> &Front {
        unsafe { &*self.cell.front.get() }
    }
}

impl std::ops::DerefMut for FrontGuard<'_> {
    fn deref_mut(&mut self) -> &mut Front {
        unsafe { &mut *self.cell.front.get() }
    }
}

impl Drop for FrontGuard<'_> {
    fn drop(&mut self) {
        if self.held.is_none() {
            self.cell.taken.store(false, std::sync::atomic::Ordering::Release);
        }
    }
}

fn note_fold(fold: &mut FoldLog, command: &Command) {
    if !fold.open() {
        return;
    }
    match command.folded() {
        Some(barrier) => fold.push(barrier),
        None if command.work() == 0 => {}
        None => fold.lose(),
    }
}

#[derive(Default)]
enum Close {
    #[default]
    None,
    Asked,
    Done(windows::core::Result<()>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Owner {
    busy: bool,
    draining: bool,
}

impl Owner {
    pub(super) fn handed(&mut self) -> bool {
        let start = !self.busy;
        self.busy = true;
        start
    }

    pub(super) fn worker_takes(&mut self) -> bool {
        let take = self.busy && !self.draining;
        self.draining |= take;
        take
    }

    pub(super) fn waiter_takes(&mut self, helps: bool) -> bool {
        let take = helps && self.busy && !self.draining;
        self.draining |= take;
        take
    }

    pub(super) fn waiter_alone(&mut self) -> bool {
        let alone = !self.busy;
        if alone {
            *self = Owner { busy: true, draining: true };
        }
        alone
    }

    pub(super) fn drained(&mut self) {
        *self = Self::default();
    }

    pub(super) fn busy(self) -> bool {
        self.busy
    }
}

pub(crate) fn helps() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        helps_of(
            std::env::var(Lever::SubmitHelps.switch()).ok().as_deref(),
            vendor_profile::vendor(),
        )
    })
}

pub(super) fn helps_of(value: Option<&str>, vendor: u32) -> bool {
    vendor_profile::state(Lever::SubmitHelps, value, vendor) == Some(true)
}

pub(crate) fn work_first(waiting: &[(usize, bool, usize)]) -> Vec<usize> {
    let mut order: Vec<(usize, bool, usize)> = waiting.iter().copied().filter(|&(_, _, n)| n > 0).collect();
    order.sort_by_key(|&(at, compute, n)| (std::cmp::Reverse(record_workers::work_key(compute, n)), at));
    order.into_iter().map(|(at, _, _)| at).collect()
}

#[derive(Default)]
struct Back {
    opening: Option<Box<dyn FnOnce() + Send>>,
    queued: VecDeque<Chunk>,
    owner: Owner,
    drainer: Option<usize>,
    close: Close,
    closed: Option<Box<dyn FnOnce() + Send>>,
    retained: Vec<Chunk>,
    spare: Vec<Chunk>,
    own: Option<Arc<again::Own>>,
    writes_it: bool,
}

impl Back {
    fn left(&self) -> bool {
        !self.queued.is_empty() || matches!(self.close, Close::Asked)
    }

    fn restock(&mut self, emptied: &mut Vec<Chunk>) {
        let room = SPARE_CHUNKS.saturating_sub(self.spare.len()).min(emptied.len());
        self.spare.extend(emptied.drain(..room));
    }
}

const SPARE_CHUNKS: usize = 4;

pub(super) struct Stream {
    list: ID3D12GraphicsCommandList7,
    front: FrontCell,
    back: Mutex<Back>,
    run: Mutex<depth_first::Run>,
    running: std::sync::atomic::AtomicBool,
    order: Mutex<ordered::Run>,
    ordered: std::sync::atomic::AtomicBool,
    idle: Condvar,
    sensitive: std::sync::atomic::AtomicBool,
    shown: std::sync::atomic::AtomicBool,
    failed: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    fail_next: std::sync::atomic::AtomicBool,
}

unsafe impl Send for Stream {}
unsafe impl Sync for Stream {}

impl Stream {
    pub(super) fn new(list: ID3D12GraphicsCommandList7) -> Arc<Self> {
        Arc::new(Self {
            list,
            front: FrontCell::new(),
            back: Mutex::default(),
            run: Mutex::default(),
            running: std::sync::atomic::AtomicBool::new(false),
            order: Mutex::default(),
            ordered: std::sync::atomic::AtomicBool::new(false),
            idle: Condvar::new(),
            sensitive: std::sync::atomic::AtomicBool::new(false),
            shown: std::sync::atomic::AtomicBool::new(false),
            failed: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            fail_next: std::sync::atomic::AtomicBool::new(false),
        })
    }

    fn front(&self) -> FrontGuard<'_> {
        self.front.take()
    }

    #[inline]
    pub(super) fn lean(&self) -> bool {
        self.front.lean
    }

    fn back(&self) -> MutexGuard<'_, Back> {
        self.back.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait_idle<'a>(&'a self, mut back: MutexGuard<'a, Back>) -> MutexGuard<'a, Back> {
        loop {
            if back.left() && back.owner.waiter_alone() {
                if matches!(back.close, Close::Asked) {
                    behind::tally::add(behind::tally::IN_PLACE);
                }
                self.drain_taken(back);
                back = self.back();
                continue;
            }
            if !back.owner.busy() {
                return back;
            }
            if back.owner.waiter_takes(helps()) {
                record_workers::helped();
                self.drain_taken(back);
                back = self.back();
                continue;
            }
            if let Some(slot) = back.drainer
                && record_workers::demand_priority()
            {
                record_workers::raise_drainer(slot);
            }
            back = self.idle.wait(back).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub(super) fn tag(self: &Arc<Self>) -> usize {
        Arc::as_ptr(self) as *const () as usize
    }

    pub(super) fn waiting_commands(&self) -> usize {
        let back = self.back();
        if back.owner.busy && !back.owner.draining {
            back.queued.iter().map(Chunk::calls).sum::<usize>().max(1)
        } else {
            0
        }
    }

    pub(super) fn help(&self) {
        let mut back = self.back();
        if back.owner.waiter_takes(helps()) {
            record_workers::helped();
            self.drain_taken(back);
        }
    }

    pub(super) fn open_late(&self, opening: Box<dyn FnOnce() + Send>) {
        let mut front = self.front();
        self.start(&mut front);
        self.back().opening = Some(opening);
    }

    fn open_now(&self) {
        let opening = self.back().opening.take();
        if let Some(opening) = opening {
            opening();
        }
    }

    fn start(&self, front: &mut Front) {
        self.settle(front);
        front.mode = Mode::Capturing;
        front.captured = 0;
        front.native = 0;
        front.wakes_at = record_workers::packets_to_wake();
        front.open.clear();
        front.fold.begin();
        front.run = None;
        front.wait = None;
        front.constants = None;
        front.launches = None;
        front.apart = again::Apart::NotYet;
    }

    pub(super) fn begin(&self) {
        let mut front = self.front();
        self.start(&mut front);
        self.shown.store(false, std::sync::atomic::Ordering::Relaxed);
        self.sensitive.store(false, std::sync::atomic::Ordering::Relaxed);
        self.order_begins(crate::host::pass_order::now());
        record_workers::begun();
    }

    fn order_begins(&self, way: crate::host::pass_order::Way) {
        let ordered = way != crate::host::pass_order::Way::Title;
        self.ordered.store(ordered, std::sync::atomic::Ordering::Relaxed);
        if ordered {
            self.order().begins(way);
        }
    }

    fn order(&self) -> MutexGuard<'_, ordered::Run> {
        self.order.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn ordered(&self) -> bool {
        self.ordered.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(super) fn capturing(&self) -> bool {
        let front = self.front();
        front.mode == Mode::Capturing && front.native == 0
    }

    pub(super) fn mark_sensitive(&self) {
        if !self.sensitive.swap(true, std::sync::atomic::Ordering::Relaxed) {
            record_workers::kept_on_title();
        }
    }

    pub(super) fn mark_shown(&self) {
        if !self.shown.swap(true, std::sync::atomic::Ordering::Relaxed) {
            record_workers::shown_in_packets();
        }
    }

    pub(super) fn capture(self: &Arc<Self>, make: impl FnOnce(&mut Chunk) -> Command) -> bool {
        let mut front = self.front();
        if front.mode != Mode::Capturing || front.native > 0 {
            return false;
        }
        let command = make(&mut front.open);
        self.push(&mut front, command);
        true
    }

    #[cfg(test)]
    pub(super) fn capture_barriers(self: &Arc<Self>, globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
        self.takes_barriers(globals, textures) != Taken::Refused
    }

    pub(super) fn takes_barriers(self: &Arc<Self>, globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> Taken {
        let mut front = self.front();
        if front.mode != Mode::Capturing || front.native > 0 {
            return Taken::Refused;
        }
        if front.open.merge_barriers(globals, textures) {
            if front.fold.open() {
                front.fold.push(Folded::Batch(Held::new(globals, textures)));
            }
            return Taken::Merged;
        }
        let command = match (globals, textures) {
            ([global], []) => Command::Global(*global),
            _ => Command::Barriers(Box::new(Held::new(globals, textures))),
        };
        self.push(&mut front, command);
        Taken::Alone
    }

    pub(super) fn capture_name(self: &Arc<Self>, ends: bool, name: Option<&[u8]>) -> bool {
        self.capture(|chunk| chunk.named(ends, name))
    }

    pub(super) fn reach_wanted(&self) -> bool {
        self.ordered() || crate::submission::draw::reach::measured()
    }

    pub(super) fn ends_launch(&self) {
        let mut front = self.front();
        let last = front.open.commands.len().checked_sub(1);
        front.wait = last.filter(|&at| matches!(front.open.commands[at], Command::Global(_)));
    }

    #[cfg(test)]
    pub(super) fn joins_launch(&self) -> bool {
        self.how_a_launch_joins() == Joins::Yes
    }

    pub(super) fn how_a_launch_joins(&self) -> Joins {
        let mut front = self.front();
        if front.mode != Mode::Capturing || front.native > 0 {
            front.wait = None;
            return Joins::WrittenInPlace;
        }
        let Some(at) = front.wait.take() else { return Joins::First };
        front.open.leave_wait(at)
    }

    pub(super) fn copy_joins(&self, copy: &copy_rows::Copied, after: GlobalBarrier) -> bool {
        let mut front = self.front();
        if front.mode != Mode::Capturing || front.native > 0 || front.run.is_some() {
            return false;
        }
        let Front { open, row, captured, .. } = &mut *front;
        let answer = row.takes(open, copy, after);
        copy_rows::count(answer);
        let joins = answer == copy_rows::Answer::Joins;
        *captured += u64::from(joins);
        joins
    }

    pub(super) fn copy_begins(&self, copy: &copy_rows::Copied) {
        self.front().row.begins(copy);
    }

    pub(super) fn constants_begin(&self, row: &Arc<constant_rows::Row>) -> bool {
        let mut front = self.front();
        let there = front.mode == Mode::Capturing
            && front.native == 0
            && front.open.last_but_names().is_some_and(|at| matches!(front.open.commands[at], Command::Call(_)));
        front.constants = there.then(|| Arc::clone(row));
        there
    }

    pub(super) fn constants_join(&self, copied: constant_rows::Copied) -> Result<(), constant_rows::Copied> {
        let front = self.front();
        match &front.constants {
            Some(row) if front.mode == Mode::Capturing && front.native == 0 => row.takes(copied),
            _ => Err(copied),
        }
    }

    pub(super) fn run_begins(&self) {
        let mut front = self.front();
        front.run = Some(Box::new(depth_first::Ahead::from(front.open.commands.len())));
    }

    pub(super) fn run_takes(&self, twins: &depth_first::Twins) -> bool {
        let mut front = self.front();
        let Front { open, run, .. } = &mut *front;
        run.take_if(|run| !run.takes(open, twins));
        run.is_some()
    }

    fn push(self: &Arc<Self>, front: &mut Front, command: Command) {
        note_fold(&mut front.fold, &command);
        front.captured += u64::from(!matches!(command, Command::Named(..)));
        front.open.commands.push(command);
        if front.open.ends() {
            self.hand(front, Hand::Packet);
        }
    }

    fn hand(self: &Arc<Self>, front: &mut Front, how: Hand) {
        front.run.take_if(|run| !run.leaves(&front.open));
        front.wait = None;
        front.constants = None;
        let start = {
            let mut back = self.back();
            let next = back.spare.pop().unwrap_or_else(|| Chunk::fresh(self.front.lean));
            let chunk = std::mem::replace(&mut front.open, next);
            if !chunk.commands.is_empty() {
                back.queued.push_back(chunk);
            } else {
                back.spare.push(chunk);
            }
            if how == Hand::Close {
                back.close = Close::Asked;
            }
            let enough = how != Hand::Packet || back.queued.len() >= front.wakes_at;
            enough && back.left() && back.owner.handed()
        };
        if start {
            let stream = Arc::clone(self);
            let tag = Arc::as_ptr(self) as *const () as usize;
            record_workers::streams().run_tagged(tag, move || stream.drain());
        }
    }

    fn drain(&self) {
        let mut back = self.back();
        if back.owner.worker_takes() {
            self.drain_taken(back);
            record_workers::drain_ended();
        }
    }

    fn drain_taken<'a>(&'a self, mut back: MutexGuard<'a, Back>) {
        let on_worker = record_workers::on_stream_worker();
        back.drainer = if on_worker { record_workers::worker_slot() } else { None };
        if let Some(opening) = back.opening.take() {
            drop(back);
            opening();
            back = self.back();
        }
        let mut done = Vec::new();
        loop {
            if let Some(chunk) = back.queued.pop_front() {
                drop(back);
                let started = std::time::Instant::now();
                let calls = chunk.calls();
                let issued = self.issue(chunk, &mut done);
                if on_worker {
                    record_workers::issued(calls, started);
                } else {
                    record_workers::inline(calls);
                }
                back = self.back();
                issued.into_iter().chain(done.drain(..)).for_each(|chunk| Self::keep(&mut back, chunk));
                continue;
            }
            if matches!(back.close, Close::Asked) {
                drop(back);
                self.finish_run(false, &mut done);
                let result = unsafe { self.list.Close() };
                #[cfg(test)]
                let result = if self.fail_next.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    Err(windows::Win32::Foundation::E_OUTOFMEMORY.into())
                } else {
                    result
                };
                back = self.back();
                done.drain(..).for_each(|chunk| Self::keep(&mut back, chunk));
                if result.is_ok()
                    && let Some(closed) = back.closed.take()
                {
                    closed();
                }
                back.close = Close::Done(result);
                continue;
            }
            back.owner.drained();
            back.drainer = None;
            drop(back);
            self.idle.notify_all();
            return;
        }
    }

    fn issue(&self, chunk: Chunk, done: &mut Vec<Chunk>) -> Option<Chunk> {
        let marked = chunk.marked || self.running.load(std::sync::atomic::Ordering::Relaxed);
        if self.ordered() {
            let mut order = self.order();
            if !marked {
                order.take(chunk, &self.list, done);
                return None;
            }
            order.finish(true, &self.list, done);
        }
        if !marked {
            chunk.issue(&self.list);
            return Some(chunk);
        }
        let mut run = self.run.lock().unwrap_or_else(|e| e.into_inner());
        run.take(chunk, &self.list, done);
        self.running.store(run.open(), std::sync::atomic::Ordering::Relaxed);
        None
    }

    fn finish_run(&self, goes_on: bool, done: &mut Vec<Chunk>) {
        if self.ordered() {
            self.order().finish(goes_on, &self.list, done);
        }
        if self.running.load(std::sync::atomic::Ordering::Relaxed) {
            self.running.store(false, std::sync::atomic::Ordering::Relaxed);
            self.run.lock().unwrap_or_else(|e| e.into_inner()).finish(goes_on, &self.list, done);
        }
    }

    fn keep(back: &mut Back, mut chunk: Chunk) {
        if record_workers::keep_objects() {
            back.retained.push(chunk);
        } else {
            chunk.clear();
            back.spare.push(chunk);
        }
    }

    fn sync(&self, front: &mut Front) -> std::time::Duration {
        let started = std::time::Instant::now();
        let mut back = self.wait_idle(self.back());
        let next = back.spare.pop().unwrap_or_else(|| Chunk::fresh(self.front.lean));
        drop(back);
        self.open_now();
        front.run = None;
        front.wait = None;
        front.constants = None;
        front.apart.written_past();
        let chunk = std::mem::replace(&mut front.open, next);
        let mut done = Vec::new();
        let issued = if chunk.commands.is_empty() {
            Some(chunk)
        } else {
            let calls = chunk.calls();
            let issued = self.issue(chunk, &mut done);
            record_workers::inline(calls);
            issued
        };
        self.finish_run(true, &mut done);
        let mut back = self.back();
        issued.into_iter().chain(done).for_each(|chunk| Self::keep(&mut back, chunk));
        drop(back);
        record_workers::synced(started)
    }

    fn settle(&self, front: &mut Front) {
        self.ends(front);
        if front.mode == Mode::Closing {
            drop(self.wait_idle(self.back()));
        }
    }

    pub(super) fn native(&self, site: &'static Location<'static>) {
        let mut front = self.front();
        match front.mode {
            Mode::Capturing if front.native == 0 => {
                let took = self.sync(&mut front);
                front.mode = Mode::Direct;
                front.fold.lose();
                record_workers::fallback(site, front.captured, took);
            }
            Mode::Held | Mode::Closing => self.settle(&mut front),
            _ => {}
        }
    }

    pub(super) fn enter_native(&self, site: &'static Location<'static>) -> bool {
        let mut front = self.front();
        match front.mode {
            Mode::Capturing => {
                if front.native == 0 {
                    let took = self.sync(&mut front);
                    record_workers::native_section(site, took);
                }
                front.native += 1;
                front.fold.lose();
                true
            }
            Mode::Held | Mode::Closing => {
                self.settle(&mut front);
                false
            }
            Mode::Direct | Mode::Unopened => false,
        }
    }

    pub(super) fn leave_native(&self) {
        let mut front = self.front();
        front.native = front.native.saturating_sub(1);
    }

    #[cfg(test)]
    pub(super) fn close(self: &Arc<Self>, closed: Option<Box<dyn FnOnce() + Send>>) -> bool {
        self.closes(closed, false)
    }

    pub(super) fn closes(self: &Arc<Self>, closed: Option<Box<dyn FnOnce() + Send>>, may_be_held: bool) -> bool {
        let mut front = self.front();
        if front.mode != Mode::Capturing || front.native > 0 {
            return false;
        }
        if front.captured == 0 {
            if self.back().opening.is_none() {
                if !front.open.commands.is_empty() {
                    self.sync(&mut front);
                }
                front.mode = Mode::Direct;
                return false;
            }
            front.open.clear();
            self.back().closed = closed;
            front.mode = Mode::Unopened;
            return true;
        }
        self.back().closed = closed;
        front.mode = if may_be_held && self.waits_for_what_follows(&mut front) {
            Mode::Held
        } else {
            self.hand(&mut front, Hand::Close);
            Mode::Closing
        };
        record_workers::closed_deferred();
        true
    }

    pub(super) fn join(&self) -> bool {
        let mut front = self.front();
        self.ends(&mut front);
        match front.mode {
            Mode::Closing => {
                let closed = std::mem::take(&mut self.wait_idle(self.back()).close);
                front.mode = Mode::Direct;
                if let Close::Done(Err(e)) = closed {
                    self.did_not_close(&e);
                }
                true
            }
            Mode::Unopened => {
                self.open_now();
                match unsafe { self.list.Close() } {
                    Ok(()) => {
                        let closed = self.back().closed.take();
                        if let Some(closed) = closed {
                            closed();
                        }
                    }
                    Err(e) => self.did_not_close(&e),
                }
                front.mode = Mode::Direct;
                true
            }
            Mode::Capturing if front.native == 0 => {
                self.sync(&mut front);
                front.mode = Mode::Direct;
                false
            }
            _ => false,
        }
    }

    pub(super) fn unopened(&self) -> bool {
        self.front().is_unopened()
    }

    fn did_not_close(&self, e: &windows::core::Error) {
        if !crate::host::close_refused(e, "a deferred command list") {
            crate::host::fail_hr(e.code(), format_args!("a deferred command list did not close ({e})"));
        }
        self.failed.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn stays_unopened(&self) {
        let mut front = self.front();
        if front.is_unopened() {
            front.mode = Mode::Direct;
            let mut back = self.back();
            back.opening = None;
            back.closed = None;
            crate::host::lists::late_open::never_opened();
        }
    }

    pub(super) fn failed(&self) -> bool {
        self.failed.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(super) fn folded(&self) -> Option<Vec<Folded>> {
        self.front().fold.items().map(<[Folded]>::to_vec)
    }

    pub(super) fn foldable(&self) -> bool {
        self.front().fold.items().is_some()
    }

    pub(super) fn clear(&self) {
        self.stays_unopened();
        self.join();
        {
            let mut front = self.front();
            front.fold.lose();
            front.open.clear();
        }
        self.failed.store(false, std::sync::atomic::Ordering::Relaxed);
        let mut emptied = std::mem::take(&mut self.not_written_again(self.back()).retained);
        emptied.iter_mut().for_each(Chunk::clear);
        self.back().restock(&mut emptied);
        spares::give(&mut emptied);
        emptied.clear();
        if crate::submission::recycling::enabled() && emptied.capacity() <= 64 {
            let mut back = self.back();
            if back.retained.is_empty() {
                back.retained = emptied;
            }
        }
    }

    pub(super) fn quiesce(&self) {
        let mut front = self.front();
        if !front.is_unopened() {
            self.ends(&mut front);
        }
        drop(self.not_written_again(self.wait_idle(self.back())));
    }
}

pub(crate) struct NativeSection<'a> {
    stream: Option<&'a Arc<Stream>>,
}

impl<'a> NativeSection<'a> {
    pub(super) fn enter(stream: Option<&'a Arc<Stream>>, site: &'static Location<'static>) -> Self {
        Self { stream: stream.filter(|s| s.enter_native(site)) }
    }
}

impl Drop for NativeSection<'_> {
    fn drop(&mut self) {
        if let Some(stream) = self.stream {
            stream.leave_native();
        }
    }
}

#[derive(Default)]
pub(crate) struct TargetSet {
    pub(crate) colours: Vec<(Option<ID3D12Resource>, Option<D3D12_RENDER_TARGET_VIEW_DESC>)>,
    pub(crate) depth: Option<(ID3D12Resource, Option<D3D12_DEPTH_STENCIL_VIEW_DESC>)>,
}

impl TargetSet {
    fn writes_depth(&self) -> bool {
        self.depth.as_ref().is_some_and(|(_, desc)| desc.is_none_or(|desc| desc.Flags == D3D12_DSV_FLAG_NONE))
    }

    fn record_depth(&self, l: &ID3D12GraphicsCommandList) {
        let Some(host) = crate::host::host() else { return };
        let dsv = self.depth.as_ref().map(|(resource, desc)| host.dsv(resource, desc.as_ref()));
        unsafe { l.OMSetRenderTargets(0, None, false, dsv.as_ref().map(std::ptr::from_ref)) };
    }

    pub(crate) fn record(&self, l: &ID3D12GraphicsCommandList) {
        let Some(host) = crate::host::host() else { return };
        let mut rtvs = [D3D12_CPU_DESCRIPTOR_HANDLE::default(); D3D12_SIMULTANEOUS_RENDER_TARGET_COUNT as usize];
        let count = self.colours.len().min(rtvs.len());
        for (slot, (resource, desc)) in self.colours.iter().take(count).enumerate() {
            rtvs[slot] = host.rtv(slot as u32, resource.as_ref(), desc.as_ref());
        }
        let dsv = self.depth.as_ref().map(|(resource, desc)| host.dsv(resource, desc.as_ref()));
        unsafe {
            l.OMSetRenderTargets(
                count as u32,
                (count > 0).then_some(rtvs.as_ptr()),
                false,
                dsv.as_ref().map(std::ptr::from_ref),
            )
        };
    }
}

impl Recording<ID3D12GraphicsCommandList> {
    #[track_caller]
    pub(crate) fn set_heaps(&self, heaps: &[Option<ID3D12DescriptorHeap>], inline: bool) {
        self.spend(commands::HEAPS);
        self.mirror(false, |_| Command::heaps(heaps, inline), |l| unsafe { l.SetDescriptorHeaps(heaps) });
    }

    #[track_caller]
    pub(crate) fn set_compute_root(&self, root: KeptByList<ID3D12RootSignature>) {
        self.mirror(false, |_| Command::Root(Pipe::Compute, root.lent()), |l| unsafe {
            l.SetComputeRootSignature(root.object())
        });
    }

    #[track_caller]
    pub(crate) fn set_compute_srv(&self, p: u32, v: u64) {
        self.mirror(false, |_| Command::View(Pipe::Compute, Arg::Srv, p, v), |l| unsafe {
            l.SetComputeRootShaderResourceView(p, v)
        });
    }

    #[track_caller]
    pub(crate) fn set_compute_cbv(&self, p: u32, v: u64) {
        self.mirror(false, |_| Command::View(Pipe::Compute, Arg::Cbv, p, v), |l| unsafe {
            l.SetComputeRootConstantBufferView(p, v)
        });
    }

    #[track_caller]
    pub(crate) fn set_compute_uav(&self, p: u32, v: u64) {
        self.mirror(false, |_| Command::View(Pipe::Compute, Arg::Uav, p, v), |l| unsafe {
            l.SetComputeRootUnorderedAccessView(p, v)
        });
    }

    #[track_caller]
    pub(crate) fn set_compute_table(&self, p: u32, v: u64) {
        if !self.capture(|_| Command::View(Pipe::Compute, Arg::Table, p, v)) {
            unsafe {
                self.here().SetComputeRootDescriptorTable(p, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: v })
            };
        }
    }

    #[track_caller]
    pub(crate) fn set_compute_constants(&self, p: u32, words: &[u32], at: u32) {
        self.mirror(false, |c| Command::Constants(Pipe::Compute, p, c.stash(words), at), |l| unsafe {
            l.SetComputeRoot32BitConstants(p, words.len() as u32, words.as_ptr().cast(), at)
        });
    }

    #[track_caller]
    pub(crate) fn set_compute_word(&self, p: u32, value: u32, at: u32) {
        self.mirror(false, |_| Command::Word(Pipe::Compute, p, value, at), |l| unsafe {
            l.SetComputeRoot32BitConstant(p, value, at)
        });
    }

    #[track_caller]
    pub(crate) fn root_arguments(&self, compute: bool, arguments: &RootArguments) {
        let pipe = if compute { Pipe::Compute } else { Pipe::Graphics };
        let hold = |chunk: &mut Chunk| chunk.arguments(pipe, arguments);
        let issue = |l: &ID3D12GraphicsCommandList| root_arguments::issue(arguments.words(), pipe, l);
        if !compute {
            if !self.capture_wide(hold) {
                issue(self.raw_kept(Location::caller()));
            }
        } else if arguments.tables() {
            if !self.capture(hold) {
                issue(self.here());
            }
        } else {
            self.mirror(false, hold, issue);
        }
    }

    #[track_caller]
    pub(crate) fn dispatch_groups(&self, x: u32, y: u32, z: u32) {
        self.spend(commands::WORK);
        self.notes().work(stages::DISPATCHED, false);
        self.park_mesh();
        self.mirror(true, |_| Command::Dispatch(x, y, z), |l| unsafe { l.Dispatch(x, y, z) });
    }

    #[track_caller]
    pub(crate) fn copy_buffer(
        &self,
        dst: &ID3D12Resource,
        at: u64,
        src: &ID3D12Resource,
        from: u64,
        bytes: u64,
    ) {
        self.spend(commands::COPY);
        self.notes().work(stages::COPIED, true);
        self.park_mesh();
        if !self.capture(|_| Command::Copy(dst.clone(), at, src.clone(), from, bytes)) {
            unsafe { self.here().CopyBufferRegion(dst, at, src, from, bytes) };
        }
    }

    pub(crate) fn copy_joins(&self, copy: &copy_rows::Copied, after: GlobalBarrier) -> bool {
        if !copy_rows::on() || !self.capture_in_row(copy, after) {
            return false;
        }
        self.spend(commands::COPY);
        self.notes().work(stages::COPIED, true);
        true
    }

    pub(crate) fn copy_begins(&self, copy: &copy_rows::Copied) {
        self.row_begins(copy);
    }

    #[track_caller]
    pub(crate) fn transition_buffer(
        &self,
        resource: &ID3D12Resource,
        before: D3D12_RESOURCE_STATES,
        after: D3D12_RESOURCE_STATES,
    ) {
        self.spend(commands::STATE);
        self.notes().barrier();
        let _kept = self.keep_contents();
        self.park_mesh();
        if !self.capture(|_| Command::Transition(resource.clone(), before, after)) {
            unsafe { self.here().ResourceBarrier(&[crate::host::transition(resource, before, after)]) };
        }
    }

    #[track_caller]
    pub(crate) fn set_graphics_root(&self, root: KeptByList<ID3D12RootSignature>) {
        if !self.capture_wide(|_| Command::Root(Pipe::Graphics, root.lent())) {
            unsafe { self.raw_kept(Location::caller()).SetGraphicsRootSignature(root.object()) };
        }
    }

    #[track_caller]
    pub(crate) fn set_graphics_view(&self, kind: Arg, p: u32, v: u64) {
        if !self.capture_wide(|_| Command::View(Pipe::Graphics, kind, p, v)) {
            let l = self.raw_kept(Location::caller());
            unsafe {
                match kind {
                    Arg::Srv => l.SetGraphicsRootShaderResourceView(p, v),
                    Arg::Cbv => l.SetGraphicsRootConstantBufferView(p, v),
                    Arg::Uav => l.SetGraphicsRootUnorderedAccessView(p, v),
                    Arg::Table => l.SetGraphicsRootDescriptorTable(p, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: v }),
                }
            }
        }
    }

    #[track_caller]
    pub(crate) fn set_graphics_constants(&self, p: u32, words: &[u32], at: u32) {
        if !self.capture_wide(|c| Command::Constants(Pipe::Graphics, p, c.stash(words), at)) {
            unsafe { self.raw_kept(Location::caller()).SetGraphicsRoot32BitConstants(p, words.len() as u32, words.as_ptr().cast(), at) };
        }
    }

    #[track_caller]
    pub(crate) fn set_graphics_word(&self, p: u32, value: u32, at: u32) {
        if !self.capture_wide(|_| Command::Word(Pipe::Graphics, p, value, at)) {
            unsafe { self.raw_kept(Location::caller()).SetGraphicsRoot32BitConstant(p, value, at) };
        }
    }

    #[track_caller]
    pub(crate) fn graphics_pipeline(&self, pso: KeptByList<ID3D12PipelineState>) {
        self.park_mesh();
        self.graphics_pipeline_kept(pso);
    }

    #[track_caller]
    fn graphics_pipeline_kept(&self, pso: KeptByList<ID3D12PipelineState>) {
        if !self.capture_wide(|_| Command::Pipeline(pso.lent())) {
            let list = self.raw_kept(Location::caller());
            first_bind::set(list, pso.object());
        }
    }

    #[track_caller]
    pub(crate) fn mesh_pipeline(&self, pso: KeptByList<ID3D12PipelineState>) {
        self.spend(commands::MESH_PIPELINE);
        self.graphics_pipeline_kept(pso);
        self.mesh_bound(pso.object());
    }

    #[track_caller]
    pub(crate) fn topology(&self, topology: i32) {
        if self.on_compute() {
            return;
        }
        self.spend(commands::STATE);
        if !self.capture_wide(|_| Command::Topology(topology)) {
            unsafe {
                self.raw_kept(Location::caller())
                    .IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(topology))
            };
        }
    }

    #[track_caller]
    pub(crate) fn vertex_buffers(&self, start: u32, views: &[D3D12_VERTEX_BUFFER_VIEW]) {
        if !self.capture_wide(|c| Command::VertexBuffers(start, c.stash(views))) {
            unsafe { self.raw_kept(Location::caller()).IASetVertexBuffers(start, Some(views)) };
        }
    }

    #[track_caller]
    pub(crate) fn index_buffer(&self, view: &D3D12_INDEX_BUFFER_VIEW) {
        if !self.capture_wide(|_| Command::IndexBuffer(*view)) {
            unsafe { self.raw_kept(Location::caller()).IASetIndexBuffer(Some(view)) };
        }
    }

    #[track_caller]
    pub(crate) fn viewports(&self, viewports: &[D3D12_VIEWPORT]) {
        if self.on_compute() {
            return;
        }
        self.spend(commands::STATE);
        if !self.capture_wide(|c| Command::Viewports(c.stash(viewports))) {
            unsafe { self.raw_kept(Location::caller()).RSSetViewports(viewports) };
        }
    }

    #[track_caller]
    pub(crate) fn scissors(&self, rects: &[windows::Win32::Foundation::RECT]) {
        if self.on_compute() {
            return;
        }
        self.spend(commands::STATE);
        if !self.capture_wide(|c| Command::Scissors(c.stash(rects))) {
            unsafe { self.raw_kept(Location::caller()).RSSetScissorRects(rects) };
        }
    }

    #[track_caller]
    pub(crate) fn blend_factor(&self, factor: Option<&[f32; 4]>) {
        if self.on_compute() {
            return;
        }
        self.spend(commands::STATE);
        if !self.capture_wide(|_| Command::BlendFactor(factor.copied())) {
            unsafe { self.raw_kept(Location::caller()).OMSetBlendFactor(factor) };
        }
    }

    #[track_caller]
    pub(crate) fn stencil_ref(&self, reference: u32) {
        if self.on_compute() {
            return;
        }
        self.spend(commands::STATE);
        if !self.capture_wide(|_| Command::StencilRef(reference)) {
            unsafe { self.raw_kept(Location::caller()).OMSetStencilRef(reference) };
        }
    }

    #[track_caller]
    pub(crate) fn depth_bounds(&self, min: f32, max: f32) {
        if self.on_compute() {
            return;
        }
        self.spend(commands::STATE);
        if !self.capture_wide(|_| Command::DepthBounds(min, max)) {
            unsafe { self.seven(Location::caller()).OMSetDepthBounds(min, max) };
        }
    }

    #[track_caller]
    pub(crate) fn draw(&self, count: u32, instances: u32, first: u32, first_instance: u32) {
        self.spend(commands::WORK);
        self.notes().work(stages::DRAWN, false);
        self.park_mesh();
        if !self.capture_wide(|_| Command::Draw(count, instances, first, first_instance)) {
            unsafe { self.here().DrawInstanced(count, instances, first, first_instance) };
        }
    }

    #[track_caller]
    pub(crate) fn draw_indexed(&self, count: u32, instances: u32, first: u32, base: i32, first_instance: u32) {
        self.spend(commands::WORK);
        self.notes().work(stages::DRAWN, false);
        self.park_mesh();
        if !self.capture_wide(|_| Command::DrawIndexed(count, instances, first, base, first_instance)) {
            unsafe { self.here().DrawIndexedInstanced(count, instances, first, base, first_instance) };
        }
    }

    #[track_caller]
    pub(crate) fn dispatch_mesh(&self, x: u32, y: u32, z: u32) {
        self.spend(commands::WORK);
        self.notes().work(stages::DRAWN, false);
        self.mesh_ready();
        if !self.capture_wide(|_| Command::Mesh(x, y, z)) {
            unsafe { self.seven(Location::caller()).DispatchMesh(x, y, z) };
        }
    }

    #[track_caller]
    pub(crate) fn targets(&self, set: TargetSet) -> bool {
        if self.on_compute() {
            return false;
        }
        self.spend(commands::TARGETS);
        self.guard_sensitive(
            set.colours.iter().filter_map(|(r, _)| r.as_ref()).chain(set.depth.as_ref().map(|(r, _)| r)).map(Interface::as_raw),
        );
        let mut set = Some(set);
        let captured = self.capture_wide(|_| Command::Targets(Box::new(set.take().expect("target set"))));
        if !captured && let Some(set) = set {
            set.record(self.raw_kept(Location::caller()));
        }
        captured
    }

    pub(crate) fn depth_first_from_here(&self, mark: impl FnOnce() -> depth_first::Mark) -> bool {
        let marked = self.capture_wide(|chunk| {
            chunk.marked = true;
            Command::Mark(mark())
        });
        if marked {
            self.run_begins();
        }
        marked
    }

    pub(crate) fn twins(&self, twins: Arc<depth_first::Twins>) {
        self.capture_wide(|_| Command::Twins(twins));
    }

    #[track_caller]
    pub(crate) fn barriers(&self, globals: &[GlobalBarrier], textures: &[TextureBarrier]) {
        if globals.is_empty() && textures.is_empty() {
            return;
        }
        self.spend(commands::barriers(globals.len() + textures.len()));
        self.notes().barriers(globals);
        use crate::submission::barriers::twin_scope;
        if textures
            .iter()
            .any(|t| twin_scope::discards(t.layout, t.flags))
        {
            self.contents_may_change();
        }
        let _kept = self.keep_contents();
        if let Some(trace) = &self.finish
            && let Some(last) = textures.last()
        {
            trace.texture(last.layout, last.sub);
        }
        self.park_mesh();
        self.guard_sensitive(
            textures.iter().filter(|t| crate::submission::sensitive::writes_layout(t.layout[1], t.access[1])).map(|t| t.resource),
        );
        coalesce::tally::add(coalesce::tally::ASKED, 1);
        if coalesce::list_on() {
            let taken = self.capture_barriers(true, globals, textures);
            if origins::on() && stages::waits(globals, textures) {
                origins::note(Location::caller(), taken);
            }
            if taken == Taken::Refused {
                self.queue_barriers(Location::caller(), globals, textures);
            }
            return;
        }
        if !self.capture_wide(|_| Command::Barriers(Box::new(Held::new(globals, textures)))) {
            crate::submission::barriers::record_groups(self.seven(Location::caller()), globals, textures);
        }
    }

    #[track_caller]
    pub(crate) fn resource_barriers(&self, barriers: &[D3D12_RESOURCE_BARRIER]) {
        if barriers.is_empty() {
            return;
        }
        self.spend(commands::barriers(barriers.len()));
        self.notes().barrier();
        self.park_mesh();
        self.guard_sensitive(barriers.iter().map(|b| unsafe {
            match b.Type {
                D3D12_RESOURCE_BARRIER_TYPE_TRANSITION if crate::submission::sensitive::writes_state(b.Anonymous.Transition.StateAfter) => {
                    (*b.Anonymous.Transition.pResource).as_ref()
                }
                D3D12_RESOURCE_BARRIER_TYPE_TRANSITION => None,
                D3D12_RESOURCE_BARRIER_TYPE_ALIASING => (*b.Anonymous.Aliasing.pResourceAfter).as_ref(),
                _ => (*b.Anonymous.UAV.pResource).as_ref(),
            }
            .map_or(std::ptr::null_mut(), Interface::as_raw)
        }));
        let captured = self.capture_wide(|_| {
            let owned = OwnedBarriers::new(barriers);
            Command::Call(Box::new(move |l| unsafe { l.ResourceBarrier(&owned.barriers) }))
        });
        if !captured {
            unsafe { self.here().ResourceBarrier(barriers) };
        }
    }

    #[track_caller]
    pub(crate) unsafe fn copy_texture(
        &self,
        dst: *const D3D12_TEXTURE_COPY_LOCATION,
        [x, y, z]: [u32; 3],
        src: *const D3D12_TEXTURE_COPY_LOCATION,
        area: Option<*const D3D12_BOX>,
    ) {
        self.spend(commands::COPY);
        self.notes().work(stages::COPIED, true);
        self.park_mesh();
        self.guard_sensitive(unsafe { [(*dst).pResource.as_ref().map_or(std::ptr::null_mut(), Interface::as_raw)] });
        let captured = self.capture_wide(|_| {
            let copy = unsafe { OwnedCopy::new(dst, [x, y, z], src, area) };
            Command::Call(Box::new(move |l| copy.record(l)))
        });
        if !captured {
            unsafe { self.here().CopyTextureRegion(dst, x, y, z, src, area) };
        }
    }

    #[track_caller]
    pub(crate) fn call(&self, call: impl Fn(&ID3D12GraphicsCommandList7) + Send + 'static) {
        self.spend(commands::WORK);
        self.park_mesh();
        self.notes().call();
        let mut call = Some(call);
        let captured = self.capture_wide(|_| Command::Call(Box::new(call.take().expect("call"))));
        if !captured && let Some(call) = call {
            call(self.seven(Location::caller()));
        }
    }

    #[track_caller]
    pub(crate) fn execute_indirect(
        &self,
        mesh: bool,
        signature: &'static ID3D12CommandSignature,
        records: &ID3D12Resource,
        count: Option<&ID3D12Resource>,
        run: Execution,
    ) {
        self.before_indirect(mesh);
        if !self.capture_wide(|c| Command::Indirect(signature, records.clone(), count.cloned(), c.stash(&[run]))) {
            run.record(self.seven(Location::caller()), signature, records, count);
        }
    }

    #[track_caller]
    pub(crate) fn execute_indirect_kept(
        &self,
        mesh: bool,
        signature: &'static ID3D12CommandSignature,
        records: KeptByList<ID3D12Resource>,
        count: Option<KeptByList<ID3D12Resource>>,
        run: Execution,
    ) {
        self.before_indirect(mesh);
        let lent = |c: &mut Chunk| {
            Command::IndirectKept(signature, records.lent(), count.map(KeptByList::lent), c.stash(&[run]))
        };
        if !self.capture_wide(lent) {
            run.record(self.seven(Location::caller()), signature, records.object(), count.map(KeptByList::object));
        }
    }

    fn before_indirect(&self, mesh: bool) {
        self.spend(commands::WORK);
        if mesh {
            self.mesh_ready();
        } else {
            self.park_mesh();
        }
        self.notes().call();
    }

    #[track_caller]
    pub(crate) fn marker(&self, text: Vec<u16>) {
        self.spend(commands::STATE);
        let _kept = self.keep_contents();
        self.mirror_wide(
            false,
            |chunk| Command::Marker(chunk.stash(&text)),
            |l| unsafe { l.SetMarker(UNICODE_MARKER, Some(text.as_ptr().cast()), 2 * text.len() as u32) },
        );
    }

    #[track_caller]
    pub(crate) fn transition(&self, resource: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) {
        self.spend(commands::STATE);
        self.notes().barrier();
        let _kept = self.keep_contents();
        self.park_mesh();
        if !self.capture_wide(|_| Command::Transition(resource.clone(), before, after)) {
            unsafe { self.here().ResourceBarrier(&[crate::host::transition(resource, before, after)]) };
        }
    }
}

struct OwnedBarriers {
    barriers: Vec<D3D12_RESOURCE_BARRIER>,
    _pins: Vec<ID3D12Resource>,
}

unsafe impl Send for OwnedBarriers {}

impl OwnedBarriers {
    fn new(barriers: &[D3D12_RESOURCE_BARRIER]) -> Self {
        let mut pins = Vec::with_capacity(barriers.len());
        let mut copies = Vec::with_capacity(barriers.len());
        for barrier in barriers {
            unsafe {
                match barrier.Type {
                    D3D12_RESOURCE_BARRIER_TYPE_TRANSITION => {
                        pins.extend((*barrier.Anonymous.Transition.pResource).clone());
                    }
                    D3D12_RESOURCE_BARRIER_TYPE_ALIASING => {
                        let aliasing = &barrier.Anonymous.Aliasing;
                        pins.extend((*aliasing.pResourceBefore).clone());
                        pins.extend((*aliasing.pResourceAfter).clone());
                    }
                    _ => pins.extend((*barrier.Anonymous.UAV.pResource).clone()),
                }
                copies.push(std::ptr::read(barrier));
            }
        }
        Self { barriers: copies, _pins: pins }
    }
}

struct OwnedCopy {
    dst: D3D12_TEXTURE_COPY_LOCATION,
    src: D3D12_TEXTURE_COPY_LOCATION,
    at: [u32; 3],
    area: Option<D3D12_BOX>,
    _pins: [Option<ID3D12Resource>; 2],
}

unsafe impl Send for OwnedCopy {}

impl OwnedCopy {
    unsafe fn new(
        dst: *const D3D12_TEXTURE_COPY_LOCATION,
        at: [u32; 3],
        src: *const D3D12_TEXTURE_COPY_LOCATION,
        area: Option<*const D3D12_BOX>,
    ) -> Self {
        unsafe {
            let (dst, src) = (std::ptr::read(dst), std::ptr::read(src));
            let pins = [(*dst.pResource).clone(), (*src.pResource).clone()];
            Self { dst, src, at, area: area.map(|b| *b), _pins: pins }
        }
    }

    fn record(&self, l: &ID3D12GraphicsCommandList7) {
        let [x, y, z] = self.at;
        unsafe { l.CopyTextureRegion(&self.dst, x, y, z, &self.src, self.area.as_ref().map(std::ptr::from_ref)) };
    }
}
