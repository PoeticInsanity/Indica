// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
#[cfg(feature = "diagnostics")]
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_SIGNATURE_DESC, D3D12_INDIRECT_ARGUMENT_DESC, D3D12_INDIRECT_ARGUMENT_TYPE,
    ID3D12CommandSignature, ID3D12Resource, ID3D12RootSignature,
};

use crate::device::object::This;
use crate::diag::hair_trace::{Call, Dispatch};
use crate::diag::refresh_asks::{Ask, Who};
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::host::middle::carried::Launched;
use crate::pipeline::host::{HostPipeline, Named};
use crate::raytracing::rested;
use crate::submission::indirect::emulated::DRAW_STRIDE;
use crate::submission::indirect::lists::Groups;
use crate::submission::indirect::{Bound, held, unwritten, whole};

use super::memo::{Asker, ReadCopy};
use super::rested::Rest;
use super::{RECTANGLES, State, drops};

const CULLS_TOGETHER: &str = "COROQ_WINDOW_CULLS_TOGETHER";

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

#[inline]
pub(super) fn joins_window_culls(list: &HostList) -> bool {
    window_culls_together() && list.list7.joins_launch()
}

pub(super) fn card_name(p: &HostPipeline) -> std::borrow::Cow<'static, str> {
    use crate::diag::card_time::{pipeline, pipeline_together};
    if p.dispatch.named.is(Named::WINDOW_CULL) && window_culls_together() { pipeline_together(p) } else { pipeline(p) }
}

fn window_culls_together() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(CULLS_TOGETHER);
    let on = *ON.get_or_init(|| {
        let on = std::env::var(CULLS_TOGETHER).map_or(true, |v| !matches!(v.trim(), "0" | "off"));
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "distant window culls: {} (COROQ_WINDOW_CULLS_TOGETHER: on by default, 0 off)",
            if on {
                "those the title starts one after the other run together, behind one wait and before one wait"
            } else {
                "each waits for the one before it"
            }
        );
        on
    });
    on && TURNS.on()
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
    pub(crate) fn clamps_in_parts(&self, kind: u32, max: u32, counted: bool, record: u64) -> bool {
        const DISPATCH: u32 = 2;
        if kind != DISPATCH || max != 1 || counted || crate::pipeline::is_skipped(self.pipeline as This) {
            return false;
        }
        let doubted = unwritten::doubted();
        crate::pipeline::host_pipeline(self.pipeline as This).is_some_and(|p| {
            let as_made = || p.dispatch.bound.is_some_and(Bound::holds) || whole::goes(&p, record);
            p.dispatch.group_base.is_some() && (doubted || !as_made())
        })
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
        if kind == DISPATCH {
            self.counts_for_launches(p);
        }
        let rest = if kind == DISPATCH && rested::asked() { self.at_rest(list, p, Some(arguments)) } else { None };
        let p = match &rest {
            Some(Rest::LeftOut) => return true,
            Some(Rest::With(ours)) => ours,
            Some(Rest::Over(ours, groups)) => return self.runs_over(list, ours, *groups),
            Some(Rest::FirstGroupOnly) | None => p,
        };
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
        let asked_at = arguments;
        let arguments = water.as_ref().map_or(arguments, |r| r.address);
        let (host_kind, host_stride) = if p.emulated.is_some() { (DRAW, DRAW_STRIDE) } else { (kind, stride) };
        let Some(signature) = matches!(kind, DRAW | INDEXED | DISPATCH | MESH)
            .then(|| find_signature(host_kind, host_stride))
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
        let watched = (p.emulated.is_none() && unwritten::doubted()).then(|| {
            unwritten::bounded();
            let phase = crate::diag::card_time::guest_phase().unwrap_or("no phase");
            list.watched_place(&p.name, phase).unwrap_or(0)
        });
        let as_made = watched.is_none() && !water.as_ref().is_some_and(|r| r.needs_split);
        let exempt = based.and(p.dispatch.bound).filter(|bound| as_made && bound.holds());
        let whole = as_made && based.is_some() && exempt.is_none() && whole::goes(p, arguments);
        if whole && !whole::goes_again(p, arguments) {
            crate::host::middle::not_again(list);
        }
        let parts = based
            .filter(|_| exempt.is_none() && !whole)
            .zip(find_signature(DISPATCH, crate::submission::indirect::PART_STRIDE as u32));
        let split = crate::submission::indirect::parts();
        let hold = (kind == DISPATCH && parts.is_none() && watched.is_none()).then(|| held::how(p, whole)).flatten();
        let mut in_one = hold.filter(|_| max == 1 && counter.is_none()).and_then(|how| {
            Some((how, find_signature(DISPATCH, crate::submission::indirect::PART_STRIDE as u32)?))
        });
        let watched = watched.or(hold.filter(|_| in_one.is_none()).map(|_| 0));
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
                    parts.is_some() || p.emulated.is_some(),
                    ordered.is_some(),
                    one_d,
                    watched,
                )
            };
            let held = in_one.and_then(|(how, _)| {
                let program = p.stages.first().map_or("", |stage| stage.shader.hash.as_str());
                let read_by = |before: &HostList| args.refresh(before, arguments, len, Ask::sized(Who::Indirect, len));
                let records = ((&args.buffer, offset), arguments);
                crate::submission::indirect::clamp_into_parts(list, records, held::PARTS, (how, program), None, &read_by)
            });
            in_one = in_one.filter(|_| held.is_some());
            let unclamped = parts.is_none() && guarded.is_none() && held.is_none();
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
            let mut ours = !unclamped;
            let bounded = if parts.is_some() {
                let program = p.stages.first().map_or("", |stage| stage.shader.hash.as_str());
                let how = (p.dispatch.split_flags, program);
                let read_by = |before: &HostList| args.refresh(before, arguments, len, Ask::sized(Who::Indirect, len));
                let records = ((&args.buffer, offset), arguments);
                crate::submission::indirect::clamp_into_parts(list, records, split, how, watched, &read_by).map(
                    |(scratch, at, recorded)| {
                        ours = recorded;
                        (std::borrow::Cow::Owned(scratch), at)
                    },
                )
            } else if let Some((scratch, at, recorded)) = held {
                ours = recorded;
                Some((std::borrow::Cow::Owned(scratch), at))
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
            let checked = (exempt.is_some() || whole) && unclamped && {
                let tag = p.stages.first().and_then(|s| u32::from_str_radix(s.shader.hash.get(..8)?, 16).ok());
                let most = if whole { whole::LEAST } else { crate::submission::indirect::GROUPS_PER_PART };
                list.budget().is_some_and(|budget| {
                    crate::submission::indirect::record_check(list, (&*bounded, at), budget, most, tag.unwrap_or(u32::MAX))
                })
            };
            #[cfg(not(feature = "diagnostics"))]
            let checked = false;
            let noted = based.is_some()
                && crate::submission::indirect::numbers::note(list, (&args.buffer, offset), whole::program(p), whole);
            if ours || checked || noted {
                self.host_pipeline = 0;
                self.host_roots[1] = 0;
            }
            (bounded, at)
        };
        let drawn = match p.emulated.filter(|_| kind == MESH) {
            Some(corners) => {
                let drawn = self.groups_drawn(list, (&p.name, corners), (kind, stride, max), (&bounded, at));
                if drawn.is_none() {
                    return numbers("its records were not turned into draws");
                }
                drawn
            }
            None if kind == MESH && max == 1 && counter.is_none() && watched.is_none() => {
                self.drawn_from_lists(list, p, Groups::Written(&bounded, at))
            }
            None => None,
        };
        let ran = match kind {
            _ if drawn.is_some() && p.emulated.is_none() => true,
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
        if kind == DISPATCH {
            self.pieces_go_as_far(list, p);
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
        let signature = parts.map(|(_, signature)| signature).or(in_one.map(|(_, signature)| signature)).unwrap_or(signature);
        {
            use crate::submission::barriers::stages::{DISPATCHED, DRAWN, INDIRECT};
            list.list.notes().next_call(if kind == DISPATCH { DISPATCHED | INDIRECT } else { DRAWN | INDIRECT });
        }
        let (as_mesh, signature, bounded, at) = match drawn {
            Some((signature, draws, at)) => {
                self.pose_triangles(list);
                (false, signature, std::borrow::Cow::Owned(draws), at)
            }
            None => (kind == MESH, signature, bounded, at),
        };
        #[cfg(test)]
        if crate::submission::list::missing_tests::read_instead(list, &bounded, at) {
            return true;
        }
        let run = Execution { at, count_at: count.map_or(0, |(_, at)| at), max, part_of };
        #[cfg(test)]
        if crate::submission::list::parts_tests::mark_instead(list, signature, &bounded, run) {
            return true;
        }
        if whole && in_one.is_none() {
            crate::submission::indirect::together::sent_whole();
        }
        let held = matches!(bounded, std::borrow::Cow::Borrowed(_)).then_some(&args);
        {
            let _once = if kind == DISPATCH {
                let of_a_lamp = self.launched_for_the_lamps(list, p);
                of_a_lamp.or_else(|| crate::host::middle::once(list, p.stages.first(), || self.unordered_textures(true)))
            } else {
                let counted = counter.as_ref().map_or(0, |&(_, at)| at);
                self.drawn_once(list, &[(arguments, arguments + len), (counted, counted + 4)])
            };
            if kind == DISPATCH && part_of.is_none() {
                let counted = counter.as_ref().map_or((0, 0), |&(_, at)| (at, 4));
                self.reaches(list, p, &[(arguments, len), counted]);
            }
            execute(list, (as_mesh, signature, run), (held, &bounded), counter.as_ref().map(|(s, _)| s));
            if kind == DISPATCH
                && let [stage] = p.stages.as_slice()
            {
                self.rays_follow_the_scene(list, &stage.shader.hash);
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
            let launched = counter.is_none().then_some(Launched { signature, run, sizes: &bounded });
            self.carries_over(list, &stage.shader.hash, launched);
            self.beer_follows(list, &stage.shader.hash, counter.is_some());
            self.bins_follow(list, &stage.shader.hash);
            crate::submission::indirect::bins::launched(asked_at, &stage.shader.hash);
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
            self.beer_follows_a_draw(list, counter.is_some());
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

    #[cfg(test)]
    pub(crate) fn place_and_parts(&self) -> (u64, Option<(u32, u32, u32)>) {
        (self.at, self.part_of)
    }

    pub(crate) fn once(at: u64) -> Self {
        Execution { at, count_at: 0, max: 1, part_of: None }
    }

    #[cfg(test)]
    pub(crate) fn in_parts(at: u64, parts: u32) -> Self {
        Execution { at, count_at: 0, max: 1, part_of: Some((u32::MAX, u32::MAX, parts)) }
    }

    pub(crate) fn counted_at(self, param: u32, dword: u32) -> Self {
        Execution { part_of: self.part_of.map(|(_, _, parts)| (param, dword, parts)), ..self }
    }

    pub(crate) fn one_record(&self) -> Option<u64> {
        (self.max == 1 && self.part_of.is_none()).then_some(self.at)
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
    let [cpu, writer, screen, unread, half, tiles]: [f64; Bound::KINDS] =
        std::array::from_fn(|i| UNSPLIT_DISPATCHES[i].swap(0, Ordering::Relaxed) as f64 / frames);
    let mut by: Vec<(String, u64)> =
        SPLIT_DISPATCHES.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default().into_iter().collect();
    by.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let split = by.iter().map(|(_, n)| *n).sum::<u64>() as f64 / frames;
    let most: Vec<String> = by.iter().take(16).map(|(h, n)| format!("{h} {:.1}", *n as f64 / frames)).collect();
    tracing::debug!(
        "  indirect dispatches of programs that take their first group's number, per frame: {:.1} executed as the \
         title made them ({cpu:.1} bounded by the CPU's caps, {writer:.1} by their writer's groups, {screen:.1} by \
         the screen's tiles, {half:.1} by the reflections' half size, {tiles:.1} by the render size, {unread:.1} \
         with no bound read and nothing read that passes the limit); {split:.1} \
         executed in parts through our clamp pass ({} programs), by program, most first: {}",
        cpu + writer + screen + unread + half + tiles,
        by.len(),
        most.join(", "),
    );
    let asked = &crate::submission::indirect::EXEMPT_ASKED;
    let [over, largest, tag] = [0, 1, 2].map(|i| asked[i].swap(0, Ordering::Relaxed));
    tracing::debug!(
        "  indirect records executed as made that asked more than 65,535 groups in a dimension, or, sent whole, more than \
         {} or in more than one dimension (must be 0; a program that does belongs in indirect.rs OVER): {:.1} per frame; the \
         most groups in x one asked: {largest}; a program one of them was of: {}",
        whole::LEAST,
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
