// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::super::Hook;
use super::{Player, released, words};
use crate::device::object::This;
use crate::diag::card_time;
use crate::memory::shadow::{self, recorded as copies};
use crate::memory::streamed::card_pieces::{self, recorded as pieces};
use crate::memory::{buffer_objects, fed_heap, finals, regions};
use crate::raytracing::structures::{self, recorded as shapes};
use crate::submission::list::notes;
use crate::submission::{descriptor, tablefill};
use crate::textures::events::recorded as streamed;
use crate::textures::mips::recorded as handles;

const ROOT_ARGUMENTS: std::ops::RangeInclusive<usize> = 35..=46;

pub(super) fn takes_root_arguments(slot: usize) -> bool {
    ROOT_ARGUMENTS.contains(&slot)
}

pub(super) fn takes_an_address(slot: usize) -> bool {
    (41..=46).contains(&slot)
}

impl Player {
    fn hook_bytes(&self, n: usize) -> &'static [u8] {
        let (from, len) = self.program.bytes_of(n);
        if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(from, len) } }
    }

    pub(super) fn sky_from(&self, n: usize) {
        if let Some(share) = self.program.sky_from(n) {
            crate::raytracing::absent::share_again(share);
        }
    }

    pub(super) fn rings_known(&self) {
        let rewritten = self.program.steps.iter().filter(|step| matches!(step.what, super::Do::Hook(Hook::TakenWritten)));
        rewritten.for_each(|step| shadow::taken_ring_made(step.words[0] as usize));
    }

    pub(super) fn before_root_argument(&mut self, thread: u16) {
        for (n, layout) in self.fills.remove(&thread).unwrap_or_default() {
            let step = &self.program.steps[n];
            let [a, b, c, ..] = step.words;
            match step.what {
                super::Do::Hook(Hook::TableFilled) => tablefill::filled(a, layout),
                _ => crate::device::root_size::learned(a != 0, b, c),
            }
        }
    }

    pub(super) fn hooked(&mut self, n: usize, hook: Hook) -> bool {
        let step = &self.program.steps[n];
        let [a, b, c, d, e, f, g, ..] = step.words;
        let bytes = self.hook_bytes(n);
        match hook {
            Hook::Reserved => regions::reserved(a as usize, b as usize, c as u32, d, e as u32, f != 0),
            Hook::TableFilled => {
                let (thread, of_the_title) = (step.thread, Instant::now());
                let (slots, layout) = bytes.split_at(bytes.len().min(c as usize));
                if !self.program.is_photographed(n) {
                    descriptor::recorded::slots_again(a, slots);
                }
                let layout = tablefill::recorded::kept(b, layout);
                self.turns.took(of_the_title.elapsed());
                self.fills.entry(thread).or_default().push((n, layout));
            }
            Hook::RootLearned => self.fills.entry(step.thread).or_default().push((n, 0)),
            Hook::ObjectGone => {
                if let Some(live) = self.program.gone(n) {
                    released(live as This);
                }
            }
            Hook::Registered => copies::registered([a, b, c, d, e, f, g]),
            Hook::ObjectLetGo => match copies::object_at(a) {
                Some(object) => shadow::let_go_object(&object),
                None => return false,
            },
            Hook::ObjectLocked => match copies::object_at(a) {
                Some(object) => buffer_objects::lock_opened(&object),
                None => return false,
            },
            Hook::ObjectWritten => match copies::object_at(a) {
                Some(object) => {
                    buffer_objects::lock_closing(&object);
                    shadow::object_written(&object);
                }
                None => return false,
            },
            Hook::BytesChanged => shadow::object_bytes_changed(a as usize, b as usize),
            Hook::TakenWritten => return shadow::taken_written(a).is_some(),
            Hook::TakenLetGo => {
                shadow::let_go_taken(a);
                regions::untake(a as usize);
            }
            Hook::HeapWritten => fed_heap::recorded::written_again(a, b, c),
            Hook::CardsOwn => fed_heap::recorded::owned_again(&words(bytes)),
            Hook::PieceMade => return pieces::made_again([a, b, c, d, e, f, g]),
            Hook::PieceFilled => return bytes.is_empty() || pieces::filled_again(a, b, bytes),
            Hook::PieceGone => card_pieces::unmade(a),
            Hook::Final => finals::made_again([a, b, c, d]),
            Hook::FinalEnded => finals::ended_again([a, b]),
            Hook::FinalOriginEnded => finals::origin_ended_again([a, b]),
            Hook::HandleView => {
                descriptor::recorded::give(Some(b));
                handles::viewed_again(a, bytes.as_ptr());
                descriptor::recorded::give(None);
            }
            Hook::SlotFreed if b == 0 => descriptor::view_slot_freeing(a),
            Hook::SlotFreed => descriptor::view_slot_freed(a),
            Hook::TextureShown => return streamed::stand(&words(bytes), &self.streamed)[2] == 0,
            Hook::TextureLeft => streamed::range_left(a, b),
            Hook::Landed | Hook::Seen => {}
            Hook::Phase => {
                let name = std::str::from_utf8(bytes).ok().filter(|name| !name.is_empty());
                self.doing.entry(step.thread).or_default().phase = name;
                card_time::name_guest_phase(name);
                notes::recorded_in(name);
            }
            Hook::Skinning => {
                self.doing.entry(step.thread).or_default().skinning = a != 0;
                crate::host::arc::overlap::in_skinning(a != 0);
            }
            Hook::Unlocking => {
                self.doing.entry(step.thread).or_default().unlocking = a as u8;
                crate::textures::events::unlocking(Some(a as u8));
            }
            Hook::VideoPlane => streamed::plane_filled_again([a, b, c, d]),
            Hook::SkyShare => self.sky_from(n + 1),
            Hook::TextureReady => {
                if let Some(hosted) = self.streamed.get(&a) {
                    streamed::ready_again(hosted, true);
                }
            }
            Hook::StructuresBuilt => match self.program.live_list(n) {
                Some(list) => return shapes::built_again(list as usize, b != 0, c as u32, bytes),
                None => return false,
            },
            Hook::StructureCopied => match self.program.live_list(n) {
                Some(list) => structures::copy_structure(list as usize, b, c, d as u32),
                None => return false,
            },
            Hook::StructuresEnded => shapes::ended_again(a, b),
        }
        true
    }
}
