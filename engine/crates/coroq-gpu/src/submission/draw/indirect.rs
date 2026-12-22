// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(feature = "diagnostics")]
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_SIGNATURE_DESC, D3D12_INDIRECT_ARGUMENT_DESC, D3D12_INDIRECT_ARGUMENT_TYPE,
    ID3D12CommandSignature, ID3D12Resource, ID3D12RootSignature,
};

use crate::device::object::This;
use crate::diag::hair_trace::{Call, Dispatch};
use crate::diag::refresh_asks::{Ask, Who};
use crate::host::HostList;
use crate::pipeline::host::Named;
use crate::submission::indirect::{Bound, unwritten};

use super::memo::{Asker, ReadCopy};
use super::{RECTANGLES, State, drops};

pub(super) fn left_unbound(p: &crate::pipeline::host::HostPipeline) {
    let walks = |stage: &crate::pipeline::host::Stage| {
        stage.plan.memory || stage.plan.structures || stage.heap_structures
    };
    if !p.stages.iter().any(walks) {
        unwritten::left_out(|| p.name.clone());
    }
}

#[inline]
pub(super) fn window_cull_before(named: Named) -> Option<crate::submission::barriers::GlobalBarrier> {
    if !named.is(Named::WINDOW_CULL) {
        return None;
    }
    window_cull_prepare(crate::pipeline::window_emissives())
}

#[inline]
pub(super) fn window_cull_order(named: Named) -> Option<crate::submission::barriers::GlobalBarrier> {
    if !named.is(Named::WINDOW_CULL) {
        return None;
    }
    window_cull_barrier(crate::pipeline::window_emissives())
}

fn window_cull_prepare(enabled: bool) -> Option<crate::submission::barriers::GlobalBarrier> {
    use crate::submission::barriers::{ACCESS_COMMON, GlobalBarrier, SYNC_ALL, SYNC_COMPUTE_SHADING};

    enabled.then_some(GlobalBarrier {
        sync: [SYNC_ALL, SYNC_COMPUTE_SHADING],
        access: [ACCESS_COMMON, ACCESS_COMMON],
    })
}

fn window_cull_barrier(enabled: bool) -> Option<crate::submission::barriers::GlobalBarrier> {
    use crate::submission::barriers::{
        ACCESS_COMMON, ACCESS_UNORDERED_ACCESS, GlobalBarrier, SYNC_ALL, SYNC_COMPUTE_SHADING,
    };

    enabled.then_some(GlobalBarrier {
        sync: [SYNC_COMPUTE_SHADING, SYNC_ALL],
        access: [ACCESS_UNORDERED_ACCESS, ACCESS_COMMON],
    })
}

#[cfg(test)]
mod window_cull_tests {
    use super::*;
    use crate::submission::barriers::{ACCESS_COMMON, ACCESS_UNORDERED_ACCESS, SYNC_ALL, SYNC_COMPUTE_SHADING};

    #[test]
    fn the_window_cull_orders_its_writes_for_everything_after() {
        let barrier = window_cull_barrier(true).expect("on");
        assert_eq!(barrier.sync, [SYNC_COMPUTE_SHADING, SYNC_ALL]);
        assert_eq!(barrier.access, [ACCESS_UNORDERED_ACCESS, ACCESS_COMMON]);
        assert!(window_cull_barrier(false).is_none());
        assert!(window_cull_order(Named::default()).is_none());
        assert!(window_cull_order(Named::HAIR_RESOLVE).is_none());
    }

    #[test]
    fn the_window_cull_waits_for_everything_before() {
        let barrier = window_cull_prepare(true).expect("on");
        assert_eq!(barrier.sync, [SYNC_ALL, SYNC_COMPUTE_SHADING]);
        assert_eq!(barrier.access, [ACCESS_COMMON, ACCESS_COMMON]);
        assert!(window_cull_prepare(false).is_none());
        assert!(window_cull_before(Named::default()).is_none());
    }
}

impl State {
    pub(crate) fn clamps_in_parts(&self, kind: u32, max: u32, counted: bool) -> bool {
        const DISPATCH: u32 = 2;
        if kind != DISPATCH || max != 1 || counted || crate::pipeline::is_skipped(self.pipeline as This) {
            return false;
        }
        let doubted = unwritten::doubted();
        crate::pipeline::host_pipeline(self.pipeline as This)
            .is_some_and(|p| p.dispatch.group_base.is_some() && (doubted || !p.dispatch.bound.is_some_and(Bound::holds)))
    }

    pub(crate) fn left_out_on_purpose(&self) -> bool {
        let pipeline = self.pipeline as This;
        crate::pipeline::is_builder(pipeline) || crate::pipeline::is_skipped(pipeline)
    }

    pub(crate) fn execute_indirect(
        &mut self,
        list: &HostList,
        (kind, stride, max): (u32, u32, u32),
        arguments: u64,
        count: Option<u64>,
        buffer_start: u64,
    ) -> bool {
        const DISPATCH: u32 = 2;
        let mut hair = if kind == DISPATCH {
            Dispatch::begin(list, self.pipeline as This, Call::Indirect, [max, 0, 0])
        } else {
            Dispatch::default()
        };
        if crate::pipeline::is_skipped(self.pipeline as This) {
            self.left_out();
            #[cfg(feature = "diagnostics")]
            crate::pipeline::note_drop(self.pipeline as This);
            return false;
        }
        if crate::pipeline::is_builder(self.pipeline as This) {
            return false;
        }
        const DRAW: u32 = 0;
        const INDEXED: u32 = 1;
        const MESH: u32 = 10;
        if kind != DISPATCH && self.can_skip_draw() {
            return true;
        }
        #[cfg(feature = "diagnostics")]
        let why = |what: &str| crate::pipeline::note_why(format!("indirect kind {kind}: {what}"));
        #[cfg(not(feature = "diagnostics"))]
        let why = |_: &str| {};
        let numbers = |what: &str| {
            why(what);
            drops::because(drops::Why::Numbers)
        };
        let Some(ref p) = crate::pipeline::host_pipeline(self.pipeline as This) else {
            hair.no_pipeline();
            #[cfg(feature = "diagnostics")]
            crate::pipeline::note_drop(self.pipeline as This);
            return drops::because(drops::Why::NoPipeline);
        };
        let made_rects = !p.rects
            && kind == DRAW
            && self.topology == RECTANGLES
            && !p.inputs.iter().any(|e| !e.per_instance);
        if made_rects {
            once!("rectangles: indirect ones without vertex inputs drawn as their first triangle");
        }
        let matches_kind = match kind {
            DRAW | INDEXED => {
                (self.topology != RECTANGLES || made_rects || p.rects) && !p.compute && !p.mesh
            }
            MESH => !p.compute && p.mesh,
            DISPATCH => p.compute,
            _ => false,
        };
        if !matches_kind {
            why(&format!(
                "pipeline mismatch (compute {}, mesh {}, topology {})",
                p.compute, p.mesh, self.topology
            ));
            return drops::because(drops::Why::OtherKind);
        }
        if kind == DISPATCH && crate::presentation::upscale::raw_shadows::armed() && self.raw_chains.skip_pipeline(p) {
            return true;
        }
        let len = u64::from(stride) * u64::from(max.max(1));
        let Some(args) = self.memo.find(arguments, len, Asker::Indirect).map(|copy| ReadCopy::held(list, copy)) else {
            return numbers("arguments outside title buffers");
        };
        let counter = match count {
            Some(at) => match self.memo.find(at, 4, Asker::Indirect).map(|copy| ReadCopy::held(list, copy)) {
                Some(s) => Some((s, at)),
                None => {
                    return numbers("count outside title buffers");
                }
            },
            None => None,
        };
        let water = if kind == DISPATCH && max == 1 && count.is_none() {
            let records = super::water::Records { buffer_start, address: arguments, bytes: len };
            self.water_arguments(p, &records, args.span())
                .filter(|r| !r.needs_split || p.dispatch.group_base.is_some())
        } else {
            None
        };
        let arguments = water.as_ref().map_or(arguments, |r| r.address);
        let Some(signature) = matches!(kind, DRAW | INDEXED | DISPATCH | MESH)
            .then(|| find_signature(kind, stride))
            .flatten()
        else {
            return numbers("no host signature");
        };
        let offset = args.offset(arguments);
        let based = if kind == DISPATCH && max == 1 && count.is_none() {
            p.dispatch.group_base
        } else {
            None
        };
        let watched = unwritten::doubted().then(|| {
            unwritten::bounded();
            let phase = crate::diag::card_time::guest_phase().unwrap_or("no phase");
            list.watched_place(&p.name, phase).unwrap_or(0)
        });
        let exempt = based
            .and(p.dispatch.bound)
            .filter(|bound| watched.is_none() && bound.holds())
            .filter(|_| !water.as_ref().is_some_and(|r| r.needs_split));
        let parts = based
            .filter(|_| exempt.is_none())
            .zip(find_signature(DISPATCH, crate::submission::indirect::PART_STRIDE as u32));
        let split = crate::submission::indirect::parts();
        let (bounded, at) = {
            args.refresh(list, arguments, len, Ask::sized(Who::Indirect, len));
            crate::memory::census_paths::bound(&args, arguments, len);
            if let Some((s, at)) = &counter {
                crate::memory::census_paths::bound(s, *at, 4);
                s.refresh(list, *at, 4, Ask::sized(Who::Indirect, 4));
            }
            let ordered = crate::host::arc::before_indirect(
                counter.is_some(),
                kind == DISPATCH,
                p.stages.first().is_some_and(|stage| stage.plan.structures),
            );
            if let Some(barrier) = ordered {
                list.list7.global_barrier(barrier);
            }
            let one_d =
                p.emulated.is_none() && crate::submission::indirect::guard::one_d(p, kind, max, counter.is_some());
            let guarded = if crate::submission::indirect::guard::skipped(kind, one_d, watched) {
                None
            } else {
                #[allow(clippy::manual_map)]
                let count = match &counter {
                    Some((s, at)) => Some((&s.buffer, s.offset(*at))),
                    None => None,
                };
                crate::submission::indirect::guard::guard(
                    list,
                    (kind, stride, max),
                    (&args.buffer, offset),
                    count,
                    parts.is_some(),
                    ordered.is_some(),
                    one_d,
                    watched,
                )
            };
            let unclamped = parts.is_none() && guarded.is_none();
            if unclamped
                && watched.is_some()
                && !unwritten::may_run_unbounded()
                && crate::submission::indirect::warm_clamp()
            {
                if kind == DISPATCH {
                    left_unbound(p);
                }
                return numbers("not bounded after a dispatch that went without its program");
            }
            let bounded = if parts.is_some() {
                let flags = p.dispatch.split_flags;
                let read_by = |before: &HostList| args.refresh(before, arguments, len, Ask::sized(Who::Indirect, len));
                crate::submission::indirect::clamp_into_parts(list, (&args.buffer, offset), split, flags, watched, &read_by)
                    .map(|(scratch, at)| (std::borrow::Cow::Owned(scratch), at))
            } else if let Some((scratch, at)) = guarded {
                Some((std::borrow::Cow::Owned(scratch), at))
            } else {
                Some((std::borrow::Cow::Borrowed(&args.buffer), offset))
            };
            let Some((bounded, at)) = bounded else {
                left_unbound(p);
                return numbers("not bounded (no clamp, or arguments not 4-byte aligned)");
            };
            #[cfg(feature = "diagnostics")]
            count_group_base_dispatch(exempt, parts.is_some().then_some(p));
            #[cfg(feature = "diagnostics")]
            let checked = exempt.is_some() && unclamped && {
                let tag = p.stages.first().and_then(|s| u32::from_str_radix(s.shader.hash.get(..8)?, 16).ok());
                crate::submission::indirect::record_check(list, (&*bounded, at), tag.unwrap_or(u32::MAX))
            };
            #[cfg(not(feature = "diagnostics"))]
            let checked = false;
            if !unclamped || checked {
                self.host_pipeline = 0;
                self.host_roots[1] = 0;
            }
            (bounded, at)
        };
        let emulated = p.emulated.filter(|_| kind == MESH);
        let drawn = match emulated {
            Some(draws) => {
                let single = max == 1 && counter.is_none();
                let drawn = self.groups_drawn(list, draws, (kind, stride, max), (&bounded, at), single);
                if drawn.is_none() {
                    why("its records were not turned into draws");
                    return false;
                }
                drawn
            }
            None => None,
        };
        let ran = match kind {
            DRAW | INDEXED => self.prepare(list, kind == INDEXED),
            MESH => self.prepare_raster(list, false, true),
            DISPATCH => {
                if p.dispatch.named.is(Named::HAIR_RESOLVE) {
                    self.note_hair_tables(p);
                }
                (hair.bind(|| self.bind(list, p, true))
                    && (!self.kept_for_reconstruction(list, p) || self.bind(list, p, true)))
                    || drops::because(drops::Why::Reads)
            }
            _ => false,
        };
        if !ran {
            why("prepare failed");
            if kind == DISPATCH {
                left_unbound(p);
            }
            return false;
        }
        if kind == DISPATCH
            && p.dispatch.named.is(Named::WATCHED)
            && let Some(stage) = p.stages.first()
        {
            crate::diag::pass_watch::note_dispatch(&stage.shader.hash);
        }
        let order = p
            .stages
            .first()
            .filter(|_| kind == DISPATCH && p.dispatch.named.is(Named::FAR_GATHER))
            .map(|stage| {
                crate::raytracing::irradiance::prepare(
                    list,
                    &stage.shader.hash,
                    stage.plan.structures,
                )
            })
            .unwrap_or_default();
        if let Some(barrier) = order.before {
            list.list7.global_barrier(barrier);
        }
        if kind == DISPATCH
            && let Some(barrier) = window_cull_before(p.dispatch.named)
        {
            list.list7.global_barrier(barrier);
        }
        #[cfg(feature = "diagnostics")]
        list.note_op(|| {
            self.describe_command(format!("indirect kind {kind} max {max} at {arguments:#x}"), kind == DISPATCH)
        });
        #[cfg(not(feature = "diagnostics"))]
        list.note_program(|| self.summarize_program("indirect"));
        let count = counter.as_ref().map(|(s, at)| (&s.buffer, s.offset(*at)));
        if crate::host::indirect::enabled() {
            list.note_indirect(
                (kind, stride, max),
                (&bounded, at),
                count,
                if parts.is_some() { split } else { 0 },
            );
        }
        #[cfg(feature = "diagnostics")]
        self.dump_draw_bytes(
            list,
            Some(crate::diag::capture::ByteDumpView {
                label: "indirect arguments".to_owned(),
                address: arguments,
                len,
                note: format!("kind {kind}, {max} record(s) of {stride} bytes, as the execution reads them"),
                host: if parts.is_some() {
                    Err("clamped into the scratch buffer in parts: not read".to_owned())
                } else {
                    Ok(((*bounded).clone(), at, format!("copy {} {}", args.id(), args.placement()), len))
                },
            }),
        );
        #[cfg(feature = "diagnostics")]
        let cells = if kind == DISPATCH { None } else { self.cells_before(list) };
        #[cfg(feature = "diagnostics")]
        let recorded = self.record_pass_inputs(list, kind == DISPATCH, || {
            format!("indirect kind {kind} max {max} stride {stride} at {arguments:#x}{}", if parts.is_some() { " in parts" } else { "" })
        });
        let part_of = parts
            .as_ref()
            .map(|&((param, dword), _)| (param, dword, split));
        let signature = parts.map_or(signature, |(_, part_signature)| part_signature);
        {
            use crate::submission::barriers::stages::{DISPATCHED, DRAWN, INDIRECT};
            list.list.notes().next_call(if kind == DISPATCH { DISPATCHED | INDIRECT } else { DRAWN | INDIRECT });
        }
        #[cfg(test)]
        if crate::submission::list::missing_tests::read_instead(list, &bounded, at) {
            return true;
        }
        let count_at = count.map_or(0, |(_, at)| at);
        match (emulated, &drawn) {
            (Some(draws), Some(drawn)) => {
                self.pose_groups(list, draws);
                drawn.execute(list, (&bounded, at), count.map(|(b, _)| (b, count_at)), max);
            }
            _ => {
                let run = Execution { at, count_at, max, part_of };
                let held = matches!(bounded, std::borrow::Cow::Borrowed(_)).then_some(&args);
                execute(list, (kind == MESH, signature, run), (held, &bounded), counter.as_ref().map(|(s, _)| s));
            }
        }
        if let Some(barrier) = order.after {
            list.list7.global_barrier(barrier);
        }
        if kind == DISPATCH
            && let Some(barrier) = window_cull_order(p.dispatch.named)
        {
            list.list7.global_barrier(barrier);
        }
        if let Some((param, _, _)) = part_of {
            self.sent.forget(true, param);
        }
        if kind == DISPATCH
            && let [stage] = p.stages.as_slice()
        {
            self.light_records(list, &stage.shader.hash);
        }
        #[cfg(feature = "diagnostics")]
        crate::diag::pass_recorder::record_execution_outputs(list, recorded);
        #[cfg(feature = "diagnostics")]
        self.cells_after(list, cells);
        #[cfg(feature = "diagnostics")]
        self.note_views(list, kind == DISPATCH, Some(if parts.is_some() { None } else { Some((arguments, len)) }));
        #[cfg(feature = "diagnostics")]
        if kind == DISPATCH
            && let Some(stage) = p.stages.first()
        {
            crate::diag::capture::diffuse::dispatched(
                &stage.shader.hash,
                [max, 0, 0],
                "indirect (records at most)",
            );
        }
        if kind == DISPATCH {
            hair.recorded();
            super::count_dispatched();
        } else {
            super::count_drawn();
        }
        true
    }
}

pub(super) fn execute(
    list: &HostList,
    (mesh, signature, run): (bool, &'static ID3D12CommandSignature, Execution),
    (held, records): (Option<&ReadCopy>, &ID3D12Resource),
    count: Option<&ReadCopy>,
) {
    let kept = held.and_then(ReadCopy::kept).and_then(|records| match count {
        Some(count) => Some((records, Some(count.kept()?))),
        None => Some((records, None)),
    });
    match kept {
        Some((records, count)) => list.list.execute_indirect_kept(mesh, signature, records, count, run),
        None => list.list.execute_indirect(mesh, signature, records, count.map(|count| &count.buffer), run),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Execution {
    at: u64,
    count_at: u64,
    max: u32,
    part_of: Option<(u32, u32, u32)>,
}

impl Execution {
    #[cfg(test)]
    pub(super) fn of(at: u64, count_at: u64, max: u32) -> Self {
        Execution { at, count_at, max, part_of: None }
    }

    pub(crate) fn once(at: u64) -> Self {
        Execution { at, count_at: 0, max: 1, part_of: None }
    }

    pub(crate) fn one_record(&self) -> Option<u64> {
        (self.max == 1 && self.part_of.is_none()).then_some(self.at)
    }

    pub(super) fn whole(at: u64, count_at: u64, max: u32) -> Self {
        Self { at, count_at, max, part_of: None }
    }

    pub(crate) fn record(
        &self,
        l: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList7,
        signature: &ID3D12CommandSignature,
        records: &ID3D12Resource,
        count: Option<&ID3D12Resource>,
    ) {
        use crate::submission::indirect::{GROUPS_PER_PART, PART_STRIDE};
        unsafe {
            if let Some((param, dword, parts)) = self.part_of {
                for part in 0..parts {
                    l.SetComputeRoot32BitConstant(param, part * GROUPS_PER_PART, dword);
                    l.ExecuteIndirect(signature, 1, records, self.at + u64::from(part) * PART_STRIDE, None, 0);
                }
                l.SetComputeRoot32BitConstant(param, 0, dword);
            } else {
                l.ExecuteIndirect(signature, self.max, records, self.at, count, self.count_at);
            }
        }
    }
}

#[cfg(feature = "diagnostics")]
static UNSPLIT_DISPATCHES: [AtomicU64; Bound::KINDS] = [const { AtomicU64::new(0) }; Bound::KINDS];
#[cfg(feature = "diagnostics")]
static SPLIT_DISPATCHES: std::sync::Mutex<Option<std::collections::HashMap<String, u64>>> = std::sync::Mutex::new(None);

#[cfg(feature = "diagnostics")]
fn count_group_base_dispatch(exempt: Option<Bound>, split: Option<&crate::pipeline::host::HostPipeline>) {
    if let Some(b) = exempt {
        UNSPLIT_DISPATCHES[b as usize].fetch_add(1, Ordering::Relaxed);
    }
    if let Some(p) = split {
        let hash = p.stages.first().map_or("?", |s| s.shader.hash.as_str());
        let mut by = SPLIT_DISPATCHES.lock().unwrap_or_else(|e| e.into_inner());
        let by = by.get_or_insert_with(Default::default);
        match by.get_mut(hash) {
            Some(n) => *n += 1,
            None => {
                by.insert(hash.to_owned(), 1);
            }
        }
    }
}

#[cfg(feature = "diagnostics")]
pub(super) fn split_report(frames: f64) {
    let [cpu, writer, screen, unread, half] = [0, 1, 2, 3, 4].map(|i| UNSPLIT_DISPATCHES[i].swap(0, Ordering::Relaxed) as f64 / frames);
    let mut by: Vec<(String, u64)> =
        SPLIT_DISPATCHES.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default().into_iter().collect();
    by.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let split = by.iter().map(|(_, n)| *n).sum::<u64>() as f64 / frames;
    let most: Vec<String> = by.iter().take(16).map(|(h, n)| format!("{h} {:.1}", *n as f64 / frames)).collect();
    tracing::debug!(
        "  indirect dispatches of programs that take their first group's number, per frame: {:.1} executed as the \
         title made them ({cpu:.1} bounded by the CPU's caps, {writer:.1} by their writer's groups, {screen:.1} by \
         the screen's tiles, {half:.1} by the reflections' half size, {unread:.1} with no bound read and nothing read \
         that passes the limit); {split:.1} \
         executed in parts through our clamp pass ({} programs), by program, most first: {}",
        cpu + writer + screen + unread + half,
        by.len(),
        most.join(", "),
    );
    let asked = &crate::submission::indirect::EXEMPT_ASKED;
    let [over, largest, tag] = [0, 1, 2].map(|i| asked[i].swap(0, Ordering::Relaxed));
    tracing::debug!(
        "  indirect records executed as made that asked more than 65,535 groups in a dimension (must be 0; a \
         program that does belongs in indirect.rs OVER): {:.1} per frame; the most groups in x one asked: \
         {largest}; a program one of them was of: {}",
        over as f64 / frames,
        if over == 0 { "none".to_owned() } else { format!("{tag:08x}") },
    );
}

pub(crate) fn find_signature(kind: u32, stride: u32) -> Option<&'static ID3D12CommandSignature> {
    type SignatureList = Vec<((u32, u32), &'static ID3D12CommandSignature)>;
    thread_local! {
        static THREAD_SIGNATURES: std::cell::RefCell<SignatureList> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let mine = THREAD_SIGNATURES.with_borrow(|m| m.iter().find(|(k, _)| *k == (kind, stride)).map(|&(_, s)| s));
    if mine.is_some() {
        return mine;
    }
    let signature = make_signature(kind, stride)?;
    THREAD_SIGNATURES.with_borrow_mut(|m| m.push(((kind, stride), signature)));
    Some(signature)
}

static SHARED_SIGNATURES: std::sync::Mutex<Vec<((u32, u32), &'static ID3D12CommandSignature)>> =
    std::sync::Mutex::new(Vec::new());

pub(crate) fn draw_stride(signature: usize) -> Option<u32> {
    use windows::core::Interface;
    const DRAWS: [u32; 2] = [0, 1];
    let made = SHARED_SIGNATURES.lock().unwrap_or_else(|e| e.into_inner());
    made.iter()
        .find(|((kind, _), s)| DRAWS.contains(kind) && s.as_raw() as usize == signature)
        .map(|&((_, stride), _)| stride)
}

fn make_signature(kind: u32, stride: u32) -> Option<&'static ID3D12CommandSignature> {
    let mut made = SHARED_SIGNATURES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(_, s)) = made.iter().find(|(k, _)| *k == (kind, stride)) {
        return Some(s);
    }
    let argument = D3D12_INDIRECT_ARGUMENT_DESC {
        Type: D3D12_INDIRECT_ARGUMENT_TYPE(kind as i32),
        ..Default::default()
    };
    let desc = D3D12_COMMAND_SIGNATURE_DESC {
        ByteStride: stride,
        NumArgumentDescs: 1,
        pArgumentDescs: &argument,
        NodeMask: 0,
    };
    let mut signature: Option<ID3D12CommandSignature> = None;
    let result = unsafe {
        crate::host::host()?.device.CreateCommandSignature(
            &desc,
            None::<&ID3D12RootSignature>,
            &mut signature,
        )
    };
    if let Err(e) = result {
        once!(error = %e, kind, stride, "host command signature: refused");
        return None;
    }
    let signature: &'static ID3D12CommandSignature = Box::leak(Box::new(signature?));
    #[cfg(feature = "diagnostics")]
    crate::passes::signature(signature, kind);
    made.push(((kind, stride), signature));
    Some(signature)
}
