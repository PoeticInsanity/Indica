// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::host::HostList;
use crate::host::middle::pieces::{self, Given, LEAST, Own};
use crate::pipeline::host::{HostPipeline, Stage};
use crate::submission::descriptor::View;
use crate::submission::tablefill::{self, CBV};

use super::State;
use super::roots::Arg;

const THE_CAMERA: u32 = 18;
const OF_THE_PIECES: (u8, u32) = (0, 6);
const BOUND_AT: usize = 256;
const ROW: usize = 16;

struct Bound {
    slot: u8,
    entry: u32,
    param: u32,
    rows: usize,
}

impl State {
    #[inline]
    pub(super) fn pieces_go_as_far(&mut self, list: &HostList, p: &HostPipeline) {
        if pieces::go_as_far()
            && let Some(stage) = p.stages.first()
            && pieces::sorts(&stage.shader.hash)
            && let Err(why) = self.sees_as_far(list, stage)
        {
            pieces::counts(Given::Refused(why));
        }
    }

    fn sees_as_far(&mut self, list: &HostList, stage: &Stage) -> Result<(), &'static str> {
        let takes_the_eye = pieces::takes_the_eye(&stage.shader.hash);
        let Bound { slot, entry, param, rows } = self.bound_camera(stage, takes_the_eye)?;
        let Some(View::Constant(address, size)) = self.view_at(true, (slot.into(), entry.into())) else {
            return Err("its view of the camera is not one of constants");
        };
        let len = u64::from(size);
        if address == 0 || size < LEAST {
            return Err("its view of the camera is shorter than the one known");
        }
        let by_the_card = crate::memory::fed_heap::card_may_have_written(address, len)
            || crate::memory::streamed::card_pieces::holds(address, len)
            || crate::memory::regions::owned(address as usize, size as usize);
        if by_the_card && !pieces::holds_a_view_looked_from(address) {
            return Err("the card may write what it sees through");
        }
        let from = ROW * rows;
        let room = (from + size as usize).next_multiple_of(BOUND_AT);
        let (_, _, gpu, to) = list.scratch_view(room as u64).ok_or("no scratch memory for its copy")?;
        unsafe {
            std::ptr::write_bytes(to, 0, from);
            std::ptr::write_bytes(to.add(from + size as usize), 0, room - from - size as usize);
        }
        let own = Own { from: address, to: to as usize + from, len: size as usize, takes_the_eye };
        list.defer_host_read(address as *const u8, own.len, move || unsafe { own.copies() });
        list.note_view_of_its_own(own);
        unsafe { self.sent.set(list, true, param, Arg::Cbv, gpu) };
        self.sent.record_held(list, true);
        self.sent.forget(true, param);
        Ok(())
    }

    fn bound_camera(&self, stage: &Stage, of_the_pieces: bool) -> Result<Bound, &'static str> {
        let shifted = |k: usize| if stage.plan.direct_rows { (self.direct_rows() >> (4 * k) & 0xF) as usize } else { 0 };
        let direct = stage.translated().host.direct_cbvs.iter().zip(&stage.direct_cbvs).enumerate();
        let direct = direct.map(|(k, (&(slot, entry, _), &param))| Bound { slot, entry, param, rows: shifted(k) });
        let promoted = stage.promoted_cbvs.iter().map(|&(slot, entry, param)| Bound { slot, entry, param, rows: 0 });
        let mut all = promoted.chain(direct);
        let known = |bound: &Bound| match of_the_pieces {
            true => (bound.slot, bound.entry) == OF_THE_PIECES,
            false => self.is_the_camera(bound.slot, bound.entry),
        };
        all.find(known).ok_or("its view of the camera is not bound by itself")
    }

    fn is_the_camera(&self, slot: u8, entry: u32) -> bool {
        static OF_THE_OBJECTS: OnceLock<(u8, u32)> = OnceLock::new();
        if let Some(known) = OF_THE_OBJECTS.get() {
            return *known == (slot, entry);
        }
        let mut found = false;
        tablefill::names(self.described(true, slot.into()), |at, class, name| {
            found |= (at, class, name) == (entry, CBV, THE_CAMERA);
        });
        found && *OF_THE_OBJECTS.get_or_init(|| (slot, entry)) == (slot, entry)
    }
}
