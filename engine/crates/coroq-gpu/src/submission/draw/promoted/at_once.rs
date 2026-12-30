// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, OnceLock};

use crate::diag::refresh_asks::Who;
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::memory::shadow::Shadow;
use crate::submission::descriptor::{Record, constants_in, is_view, read_record, stage as staged};
use crate::submission::tablefill::{self, N};

use super::super::roots::Arg;
use super::super::sheet::StageReads;
use super::super::{Root, State};
use super::roots::{bytes_read, fixed_read_padding};
use super::sources::hold_fed;
use super::{Keys, ViewCtx, shift_bits};

const SWITCH: &str = "COROQ_PROMOTED_AT_ONCE";
static TURNS: Turns = Turns::of(SWITCH);

#[cfg(test)]
thread_local! {
    pub(in crate::submission::draw) static GIVEN_AT_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn given_at_once() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var(SWITCH).map_or(cfg!(test), |value| value.trim() == "1");
        tracing::info!(
            on,
            "promoted bindings: {} ({SWITCH}{})",
            if on {
                "constants and bytes of the copied heap are given from their records in one loop, and nothing is kept for \
                 the next bind of a stage"
            } else {
                "constants and bytes of the copied heap are looked for one by one, and kept for the next bind of a stage"
            },
            if on { "" } else { "=1: given from their records in one loop" }
        );
        on
    })
}

#[inline]
pub(super) fn on_now() -> bool {
    #[cfg(test)]
    if !GIVEN_AT_ONCE.get() {
        return false;
    }
    given_at_once() && TURNS.on()
}

struct Fed {
    copy: &'static Arc<Shadow>,
    from: u64,
    to: u64,
    gpu: u64,
    offset: u64,
    read: Option<(u64, u64, Who)>,
}

impl Fed {
    fn now() -> Option<Self> {
        let (copy, (from, to)) = crate::memory::fed_heap::copy_and_range()?;
        let (gpu, offset, to) = (copy.gpu(from), copy.offset(from), to.min(from + copy.left(from)));
        copy.fed().then_some(Fed { copy, from, to, gpu, offset, read: None })
    }

    #[inline]
    fn bytes(&mut self, (at, len): (u64, u32), need: u64) -> Option<(u64, u32)> {
        let there = at >= self.from && at.saturating_add(need) <= self.to;
        if !there || u64::from(len) < need || !at.is_multiple_of(4) {
            return None;
        }
        self.read.get_or_insert((at, need, Who::TableSrv));
        let within = at - self.from;
        let bias = (self.offset + within) & 15;
        Some((self.gpu + within - bias, bias as u32))
    }

    #[inline]
    fn constants(&mut self, (address, size): (u64, u32)) -> Option<u64> {
        let there = address >= self.from && address.saturating_add(u64::from(size).next_multiple_of(256)) <= self.to;
        if !there || size == 0 {
            return None;
        }
        let gpu = self.gpu + (address - self.from);
        if !gpu.is_multiple_of(256) {
            return None;
        }
        self.read.get_or_insert((address, size.into(), Who::TableCbv));
        Some(gpu)
    }

    fn settle(self, list: &HostList) {
        if let Some((at, len, who)) = self.read {
            hold_fed(list, self.copy, at, len, who);
        }
    }
}

impl State {
    #[inline]
    fn record_there(&self, compute: bool, slot: u8, entry: u32) -> Option<[u32; 8]> {
        let Some(&Root::Table(table)) = self.roots_ref(compute).get(usize::from(slot)) else {
            return None;
        };
        let words = read_record::<8>(table.wrapping_add(u64::from(entry) * 32));
        is_view(&words).then_some(words)
    }

    pub(super) fn promoted_at_once(
        &mut self,
        list: &HostList,
        stage: StageReads<'_>,
        compute: bool,
        ctx: Option<ViewCtx>,
        keys: Keys,
    ) -> Option<u32> {
        let mut fed = Fed::now();
        let (mut shifts, mut at_once, mut apart) = (0u32, 0, 0);
        for &(shift_idx, slot, entry, max_bytes, param) in stage.promoted_srvs() {
            let given = self
                .record_there(compute, slot, entry)
                .and_then(|words| staged::carried_bytes(&Record::of(&words)))
                .and_then(|carried| fed.as_mut()?.bytes(carried, bytes_read(max_bytes)));
            let (gpu, bias) = match given {
                Some(given) => {
                    at_once += 1;
                    given
                }
                None => {
                    apart += 1;
                    self.prepare_buffer_caches(keys);
                    self.promoted_srv_gpu(list, compute, slot, entry, max_bytes, &mut true)?
                }
            };
            shifts |= shift_bits(shift_idx, bias);
            self.set_read(list, compute, stage, (param, Arg::Srv, gpu));
        }
        if let Some(ctx) = ctx {
            self.places_now(list, ctx, compute, stage.promoted_slots());
            self.resolve_promoted_views(list, stage, compute, ctx, keys, &mut None, &mut shifts)?;
        }
        let bounded = coroq_shader::emit::promoted_cbv_bounds();
        for (k, &(slot, entry, param)) in stage.promoted_cbvs().iter().enumerate() {
            let read_end = stage.promoted_cbv_ends().get(k).copied().unwrap_or(0);
            let given = self
                .record_there(compute, slot, entry)
                .and_then(|words| constants_in(&words))
                .filter(|&(_, size)| !bounded || fixed_read_padding(read_end, size).is_none())
                .and_then(|constants| fed.as_mut()?.constants(constants));
            let gpu = match given {
                Some(gpu) => {
                    at_once += 1;
                    gpu
                }
                None => {
                    apart += 1;
                    self.prepare_buffer_caches(keys);
                    let Some(gpu) = self.promoted_cbv_gpu(list, compute, (slot, entry, read_end), &mut true) else {
                        once!("draw: dropped, a promoted constant view found no zero buffer to read");
                        return None;
                    };
                    gpu
                }
            };
            self.set_read(list, compute, stage, (param, Arg::Cbv, gpu));
        }
        if let Some(fed) = fed {
            fed.settle(list);
        }
        if tablefill::counting() {
            tablefill::add(N::StagesAtOnce, 1);
            tablefill::add(N::GivenAtOnce, at_once);
            tablefill::add(N::GivenApart, apart);
        }
        Some(shifts)
    }
}
