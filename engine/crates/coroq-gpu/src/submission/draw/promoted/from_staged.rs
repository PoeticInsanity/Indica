// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::ResourceType;

use crate::host::HostList;
use crate::submission::descriptor::Record;
use crate::submission::descriptor::host::promoted::{Place, RAW_BUFFER, UAV_SHAPE};
use crate::submission::descriptor::stage::{self, Got, Taken};

use super::super::State;
use super::super::readable::Readiness;
use super::ViewCtx;
use super::by_place::{Shown, Spec};
use super::views::{Fit, fit};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
struct Asks {
    kind: ResourceType,
    base: u8,
    raw: bool,
}

impl Asks {
    fn of(encoded_shape: u8, kind: ResourceType) -> Self {
        let uav = kind == ResourceType::Uav;
        Asks {
            kind,
            base: if uav { encoded_shape & 0x3F | UAV_SHAPE } else { encoded_shape & 0x7F },
            raw: encoded_shape & 0x3F == RAW_BUFFER,
        }
    }

    fn uav(self) -> bool {
        self.kind == ResourceType::Uav
    }

    fn fit(self, shape: u8) -> Option<Fit> {
        Some(fit(self.base, shape, self.uav(), self.raw)).filter(|fit| matches!(fit, Fit::As | Fit::RawOver))
    }

    fn shown_by(self, taken: &Taken) -> Option<Fit> {
        let look = taken.look();
        (look.plain && look.shape != 0).then(|| self.fit(look.shape)).flatten()
    }
}

pub(super) struct Entry {
    pub(super) place: Option<Place>,
    pub(super) index: u32,
    pub(super) bias: u32,
    pub(super) steady: Option<Readiness>,
}

impl State {
    fn staged_for(&mut self, r: &Record, words: &[u32; 8], asks: Asks) -> Option<(Taken, Fit)> {
        if let Some(taken) = stage::shown(r, &self.live) {
            let fit = asks.shown_by(&taken)?;
            return Some((taken, fit));
        }
        if !stage::has_entry(r) {
            return None;
        }
        let view = crate::submission::descriptor::recorded_view(words)?;
        let shape = self.record_shape(r, &view);
        let fit = asks.fit(shape)?;
        match stage::take(r, &self.live) {
            Got::Staged(taken) if taken.look().plain => Some((taken, fit)),
            _ => None,
        }
    }

    pub(super) fn bundle_entry(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        words: &[u32; 8],
        (encoded_shape, kind): (u8, ResourceType),
        slot: u32,
    ) -> Option<Entry> {
        let asks = Asks::of(encoded_shape, kind);
        let r = crate::submission::descriptor::staged_words(*words)?;
        let raw_srv = asks.raw && !asks.uav();
        if raw_srv && stage::carried_bytes(&r).is_some() {
            return None;
        }
        let (taken, fit) = self.staged_for(&r, words, asks)?;
        if raw_srv || fit == Fit::RawOver {
            match self.raw_view_over(list, ctx, slot, taken.view(), kind, Some(&taken)) {
                Some((bias, steady)) => return Some(Entry { place: None, index: slot, bias, steady }),
                None if fit == Fit::RawOver => return None,
                None => {}
            }
        }
        let look = taken.look();
        let place = Place::copy(taken.source()?, look.shift, look.address);
        let bias = if asks.raw { u32::from(ctx.host.slot_shift(taken.index())) } else { 0 };
        let steady = self.staged_readable(list, kind, &r, &taken);
        Some(Entry { place: Some(place), index: taken.index(), bias, steady })
    }

    pub(super) fn single_from_staged(
        &mut self,
        list: &HostList,
        ctx: ViewCtx,
        r: &Record,
        (spec, kind): (Spec, ResourceType),
        steady_out: &mut bool,
    ) -> Option<(u32, u32)> {
        let asks = Asks::of(spec.2, kind);
        let taken = stage::shown(r, &self.live)?;
        if asks.shown_by(&taken)? != Fit::As {
            return None;
        }
        let slot = taken.index();
        let bias = if asks.raw { u32::from(ctx.host.slot_shift(slot)) } else { 0 };
        let now = self.asked_now(list);
        match self.staged_readable(list, kind, r, &taken) {
            Some(ready) if !asks.uav() => {
                if let Some(from) = taken.source() {
                    let look = taken.look();
                    let shown = Shown { place: Place::copy(from, look.shift, look.address), slot, bias };
                    self.promoted.by_place.learn(spec, r.words(), shown, ready, now);
                }
            }
            _ => *steady_out = false,
        }
        Some((slot, bias))
    }
}
