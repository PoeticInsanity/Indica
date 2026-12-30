// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_shader::RootType;
use coroq_shader::emit::{HostShader, SLOT_FAULTS, SLOT_MEMORY, USER_MEMORY_BASE};

use super::super::super::host::HostPipeline;
use super::super::super::{Shader, amd};
use super::super::Pending;
use super::{Lot, NO_RAY, NOTHING_HIT, Program, bindings_are_named, made_beside, runs, title_of, titles_of};
use crate::raytracing::absent::in_a_room;
use crate::raytracing::structures::rays_off;

pub(super) static LOT: Lot = Lot::of("COROQ_RT_ABSENT_REFLECTIONS", false);
pub(super) static ROOMS: Lot = Lot::of("COROQ_RT_ABSENT_ROOMS", false);

pub(super) static IN_A_ROOM: OnceLock<HostPipeline> = OnceLock::new();

const LINE_EVERY: Duration = Duration::from_secs(60);

pub(super) fn chosen(asked: Option<&str>, rays_off: bool, unasked: bool) -> bool {
    rays_off
        && match asked.map(str::trim) {
            Some("0") => false,
            Some("1") => true,
            _ => unasked,
        }
}

pub(super) fn rooms_unasked(held_back: bool, lost: bool) -> bool {
    !held_back && !lost
}

static WANTED: OnceLock<bool> = OnceLock::new();

pub(super) fn in_use() -> Option<&'static str> {
    (WANTED.get() == Some(&true) || IN_A_ROOM.get().is_some()).then_some(NO_RAY.hash)
}

pub(super) fn wanted() -> bool {
    if let Some(&wanted) = WANTED.get() {
        return wanted;
    }
    if crate::host::made().is_none() {
        return false;
    }
    *WANTED.get_or_init(|| {
        let (rays_off, held_back, lost) = (rays_off(), amd::skip_walk(), crate::host::our_shaders_rest());
        let asked = std::env::var(LOT.switch).ok();
        let wanted = bindings_are_named() && chosen(asked.as_deref(), rays_off, held_back && !lost);
        if lost && !wanted && bindings_are_named() && chosen(asked.as_deref(), rays_off, held_back) {
            crate::host::our_shaders_gave_way();
        }
        if wanted || (rays_off && held_back) {
            tracing::info!(
                on = wanted,
                held_back,
                lost,
                "reflections without ray tracing: {} ({}: when not set, on the Radeon cards where the title's program that sends \
                 the rays is held back, save in the session after a card lost while our programs ran; 1 on every card, 0 on none)",
                if wanted {
                    "a program of our own answers for each ray that it hit nothing, so that the title reflects the sky"
                } else {
                    "the title's program that sends the rays is held back, so what is not found on the screen reflects nothing"
                },
                LOT.switch
            );
        }
        wanted
    })
}

pub(super) fn rooms_go_without() -> bool {
    static WITHOUT: OnceLock<bool> = OnceLock::new();
    if let Some(&without) = WITHOUT.get() {
        return without;
    }
    if crate::host::made().is_none() {
        return false;
    }
    *WITHOUT.get_or_init(|| {
        let (rays_off, held_back, lost) = (rays_off(), amd::skip_walk(), crate::host::our_shaders_rest());
        let asked = std::env::var(ROOMS.switch).ok();
        let after = |lost: bool| {
            let unasked = wanted() || ROOMS.turns.takes_turns() || rooms_unasked(held_back, lost);
            bindings_are_named() && chosen(asked.as_deref(), rays_off, unasked)
        };
        let without = after(lost);
        if !without && after(false) {
            crate::host::our_shaders_gave_way();
        }
        if rays_off {
            tracing::info!(
                on = without,
                held_back,
                lost,
                "reflections without ray tracing: in a room, {} ({}: when not set, on every card, but not in the session after a \
                 card lost while our programs ran, nor where the title's program that sends the rays is held back and ours does \
                 not answer; 1 on every card, 0 on none)",
                if without {
                    "a point whose reflection is not found on the screen is left without a ray, so it reflects no sky"
                } else {
                    "a point whose reflection is not found on the screen reflects the sky, as outdoors"
                },
                ROOMS.switch
            );
        }
        without
    })
}

pub(super) fn makes_the_one_for_rooms(shader: &Arc<Shader>) {
    if shader.hash != NO_RAY.hash || !rooms_go_without() || IN_A_ROOM.get().is_some() {
        return;
    }
    let since = Instant::now();
    match made_beside(title_of(shader).unwrap_or(shader), &NO_RAY) {
        Ok(made) => {
            let _ = IN_A_ROOM.set(made);
            let ms = since.elapsed().as_millis() as u64;
            tracing::info!(hash = NO_RAY.hash, ms, "pipelines: the form for rooms of our own program is ready");
        }
        Err(why) => tracing::warn!(hash = NO_RAY.hash, %why, "pipelines: no form for rooms, the sky shows in them as outdoors"),
    }
}

pub(super) fn is(program: &Program) -> bool {
    program.hash == NOTHING_HIT.hash
}

pub(super) fn reads_no_memory(host: &mut HostShader) {
    host.root_srvs.retain(|&slot| slot != SLOT_MEMORY);
    host.root_uavs.retain(|&slot| slot != SLOT_FAULTS);
    host.user_data.retain(|word| word.root != RootType::Other(USER_MEMORY_BASE));
}

pub(super) fn of_this_turn<'a>(p: &'a Pending, made: &'a HostPipeline) -> Option<&'a HostPipeline> {
    let [stage] = made.stages.as_slice() else { return None };
    let without = rooms_go_without();
    if !made.compute || !(without || wanted()) || stage.shader.hash != NOTHING_HIT.hash {
        return None;
    }
    let outdoors = if LOT.turns.on() || !runs(made) { made } else { titles_of(p, made).unwrap_or(made) };
    let in_a_room = if without && in_a_room() && ROOMS.turns.on() { IN_A_ROOM.get() } else { None };
    if p.finished() {
        count(match in_a_room {
            Some(_) => Launch::InARoom,
            None if runs(outdoors) => Launch::Ours,
            None => Launch::Titles,
        });
    }
    Some(in_a_room.unwrap_or(outdoors))
}

#[derive(Clone, Copy)]
enum Launch {
    Titles,
    Ours,
    InARoom,
}

const LAUNCHES: usize = Launch::InARoom as usize + 1;

fn count(launch: Launch) {
    static TIMES: [AtomicU64; LAUNCHES] = [const { AtomicU64::new(0) }; LAUNCHES];
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    TIMES[launch as usize].fetch_add(1, Relaxed);
    let Ok(mut said) = SAID.try_lock() else { return };
    if said.is_some_and(|said| said.elapsed() < LINE_EVERY) {
        return;
    }
    *said = Some(Instant::now());
    let [titles, ours, in_a_room] = TIMES.each_ref().map(|times| times.swap(0, Relaxed));
    tracing::info!(
        ours,
        titles,
        in_a_room,
        "reflections without ray tracing: times our own program answered that the rays hit nothing, times that was left to the \
         title's ({}=0: always), and times the points were left without a ray, in a room ({}=0: never)",
        LOT.switch,
        ROOMS.switch
    );
}
