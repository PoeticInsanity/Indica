// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::{Mutex, OnceLock};

use crate::submission::draw::State;

const MOST: usize = 8;
const OTHERS_MOST: usize = 32;

struct Rooms {
    rooms: Vec<Box<State>>,
    bare: Vec<Box<State>>,
}

thread_local! {
    static ROOMS: RefCell<Rooms> = const { RefCell::new(Rooms { rooms: Vec::new(), bare: Vec::new() }) };
}

static OTHERS: Mutex<Vec<Box<State>>> = Mutex::new(Vec::new());

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_LIST_ROOM_BY_THREAD").is_none_or(|v| v != "0");
        tracing::info!(
            on,
            "command lists: what a list remembers while it is recorded {} (COROQ_LIST_ROOM_BY_THREAD{})",
            if on { "is written where its thread's list before was" } else { "stays with it until the card has run it" },
            if on { "=0: stays with it until the card has run it" } else { "=0" }
        );
        on
    })
}

pub(crate) fn bare() -> Box<State> {
    let mut state = Box::<State>::default();
    state.bared(on());
    state
}

pub(crate) fn opened(state: &Mutex<Box<State>>) -> bool {
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    if !state.is_bare() {
        return false;
    }
    ROOMS.with_borrow_mut(|mine| {
        let room = mine.rooms.pop().or_else(|| OTHERS.lock().unwrap_or_else(|e| e.into_inner()).pop()).unwrap_or_default();
        let mut bare = std::mem::replace(&mut *state, room);
        bare.lets_go();
        if mine.bare.len() < MOST {
            mine.bare.push(bare);
        }
    });
    true
}

pub(crate) fn closed(state: &Mutex<Box<State>>) {
    if !on() {
        return;
    }
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    if state.is_bare() {
        return;
    }
    ROOMS.with_borrow_mut(|mine| {
        let bare = mine.bare.pop().unwrap_or_else(bare);
        let mut room = std::mem::replace(&mut *state, bare);
        room.leaves_to(&mut state);
        room.clear();
        if mine.rooms.len() < MOST {
            mine.rooms.push(room);
            return;
        }
        let mut others = OTHERS.lock().unwrap_or_else(|e| e.into_inner());
        if others.len() < OTHERS_MOST {
            others.push(room);
        }
    });
}
