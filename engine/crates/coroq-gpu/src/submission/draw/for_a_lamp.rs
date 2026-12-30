// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;

use coroq_shader::emit::{SLOT_STRIDES, SLOT_VIEW_ADDRESSES};
use coroq_shader::{ResourceType, RootType, UsedResource};

use super::{Root, State};
use crate::device::object::This;
use crate::host::HostList;
use crate::host::middle::Once;
use crate::host::middle::by_lamp::{self, Look, Place, Reading, Tells, Why};
use crate::pipeline::Translated;
use crate::pipeline::host::HostPipeline;
use crate::submission::descriptor::host::placed_texture;
use crate::submission::descriptor::{View, bytes_in, read_record, recorded_view};
use crate::textures::resource::made_side;

const THE_CARD_MAY_WRITE: u32 = 0x7;
const CONSTANTS_AT_MOST: u64 = 0x1_0000;
const CONSTANTS_APART: u64 = 0x100;
const ENTRY_DWORDS: u32 = 8;

fn place((at, len): (u64, u64)) -> Reading {
    Reading::Bytes((at, at.saturating_add(len)))
}

fn seen_through(view: View, tells: Tells<'_>) -> Result<(), Why> {
    let view = placed_texture(&view).unwrap_or(view);
    let View::Shader(texture, _) = view else { return Err(Why::Written) };
    let (copy, _) = made_side(texture as This).ok_or(Why::Written)?;
    match () {
        () if copy.flags() & THE_CARD_MAY_WRITE == 0 => Ok(()),
        () if by_lamp::is_followed(&copy) => {
            tells(Reading::Map(Arc::as_ptr(&copy) as usize));
            Ok(())
        }
        () => {
            by_lamp::say_what_is_written(&copy);
            Err(Why::Written)
        }
    }
}

fn entry(at: u64, look: Look, tells: Tells<'_>) -> Result<(), Why> {
    let words = read_record::<8>(at);
    if let Some(bytes) = bytes_in(&words) {
        tells(place(bytes));
        return Ok(());
    }
    if words == [0; 8] || look == Look::AtWhatGoesOn {
        return Ok(());
    }
    seen_through(recorded_view(&words).ok_or(Why::Unread)?, tells)
}

fn says_all_it_reads(made: &Translated) -> bool {
    let constants = made.host.constant_reads.iter().map(|&(slot, dword, ..)| (slot, dword / ENTRY_DWORDS));
    says_all(&made.used, made.host.slot_views.iter().copied().chain(constants))
}

fn picks_by_a_number(root_srvs: &[u8]) -> bool {
    [SLOT_STRIDES, SLOT_VIEW_ADDRESSES].iter().any(|slot| root_srvs.contains(slot))
}

fn says_all(used: &[UsedResource], mut reads: impl Iterator<Item = (u8, u32)>) -> bool {
    let is_said = |(slot, entry): (u8, u32)| {
        let mut tables = used.iter().filter(|used| used.root == RootType::Table);
        tables.any(|used| used.slot == slot && used.table_offset_dwords / ENTRY_DWORDS == entry)
    };
    reads.all(is_said)
}

impl State {
    pub(super) fn drawn_for_a_lamp<'a>(
        &self, list: &'a HostList, p: &HostPipeline, map: usize, arguments: &[Place],
    ) -> Option<Once<'a>> {
        let viewport = match self.viewports.as_slice() {
            [port] => Some([port.TopLeftX, port.TopLeftY, port.Width, port.Height]),
            _ => None,
        };
        by_lamp::drawn(list, (map as This, viewport), &p.stages, |look, tells| {
            if self.targets.iter().any(|&target| target != 0) {
                return Err(Why::Program);
            }
            arguments.iter().for_each(|&place| tells(Reading::Bytes(place)));
            let slots = p.inputs.iter().filter_map(|input| self.vertex.get(input.slot as usize));
            slots.for_each(|view| tells(place((view.address, view.size.into()))));
            tells(place((self.index.address, self.index.size.into())));
            self.tells_what_it_reads(p, false, look, tells)
        })
    }

    pub(super) fn launched_for_the_lamps<'a>(&self, list: &'a HostList, p: &HostPipeline) -> Option<Once<'a>> {
        let stage = p.stages.first().filter(|_| p.stages.len() == 1 && list.is_noted() && by_lamp::asked())?;
        by_lamp::launched(list, stage, || self.unordered_textures(true), |look, tells| self.tells_what_it_reads(p, true, look, tells))
    }

    fn tells_what_it_reads(&self, p: &HostPipeline, compute: bool, look: Look, tells: Tells<'_>) -> Result<(), Why> {
        let goes_on = |said: Result<(), Why>, tells: Tells<'_>| match said {
            Err(Why::Unread) if look == Look::AtWhatGoesOn => {
                tells(Reading::NotAllSaid);
                Ok(())
            }
            said => said,
        };
        for stage in &p.stages {
            let made = stage.translated();
            let picks_only_what_to_draw = look == Look::AtWhatGoesOn && by_lamp::picks_only_what_to_draw(stage);
            let picks = !picks_only_what_to_draw && picks_by_a_number(&made.host.root_srvs);
            let by_index = picks || !made.host.root_indexed_views.is_empty() || !says_all_it_reads(made);
            if stage.plan.memory || stage.plan.structures || by_index {
                goes_on(Err(Why::Unread), tells)?;
            }
            for used in &made.used {
                let said = self.tells_a_read(used, compute, look, tells);
                goes_on(said, tells)?;
            }
        }
        Ok(())
    }

    fn tells_a_read(&self, used: &UsedResource, compute: bool, look: Look, tells: Tells<'_>) -> Result<(), Why> {
        let root = || self.roots_ref(compute).get(usize::from(used.slot));
        match (used.root, used.kind) {
            (_, ResourceType::Sampler) | (RootType::Constants | RootType::ImmediateSampler | RootType::SamplerHeap, _) => Ok(()),
            (_, ResourceType::Uav) => if compute { Ok(()) } else { Err(Why::Written) },
            (RootType::Descriptor, _) => match root() {
                Some(&Root::View(0, _)) => Ok(()),
                Some(&Root::View(at, 0)) if used.kind == ResourceType::Cbv => {
                    tells(place((at, if look == Look::AtWhatGoesOn { CONSTANTS_APART } else { CONSTANTS_AT_MOST })));
                    Ok(())
                }
                Some(&Root::View(at, len)) if len != 0 => {
                    tells(place((at, len)));
                    Ok(())
                }
                Some(&Root::View(at, 0)) if look == Look::AtWhatGoesOn => {
                    tells(place((at, CONSTANTS_APART)));
                    Err(Why::Unread)
                }
                _ => Err(Why::Unread),
            },
            (RootType::Table, _) => match root() {
                Some(&Root::Table(table)) => entry(table + u64::from(used.table_offset_dwords) * 4, look, tells),
                _ => Err(Why::Unread),
            },
            _ => Err(Why::Unread),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_reads_a_view_it_does_not_say_or_any_of_a_table_is_found() {
        let used = |root: RootType, slot: u8, entry: u32| UsedResource {
            kind: ResourceType::Srv,
            root,
            table_offset_dwords: entry * ENTRY_DWORDS,
            lower_bound: 0,
            stride: 0,
            dwords: 8,
            user_data: 0,
            slot,
        };
        let said = [used(RootType::Table, 1, 7), used(RootType::Table, 2, 0), used(RootType::Descriptor, 3, 0)];
        let all = |reads: &[(u8, u32)]| says_all(&said, reads.iter().copied());
        assert!(all(&[]) && all(&[(1, 7), (2, 0)]));
        assert!(!all(&[(1, 7), (1, 8)]) && !all(&[(3, 0)]));
        assert!(!all(&[(1, coroq_shader::emit::EVERY_ENTRY)]));
    }

    #[test]
    fn a_program_that_picks_a_buffer_of_the_heap_by_a_number_is_found() {
        use coroq_shader::emit::{SLOT_SHIFTS, SLOT_TABLES};
        assert!(!picks_by_a_number(&[]) && !picks_by_a_number(&[0, 7, SLOT_TABLES, SLOT_SHIFTS]));
        assert!([SLOT_STRIDES, SLOT_VIEW_ADDRESSES].iter().all(|&slot| picks_by_a_number(&[3, SLOT_TABLES, slot])));
    }
}
