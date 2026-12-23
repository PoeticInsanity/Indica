// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::ledger::{self, Written};
use crate::host::HostList;
use crate::submission::draw::State;
use crate::submission::list::rooms;

const SENT_MOST: usize = 6;

struct Sent {
    state: Mutex<Box<State>>,
    _list: HostList,
    given: Vec<(usize, Written)>,
}

thread_local! {
    static SENT: RefCell<VecDeque<Sent>> = const { RefCell::new(VecDeque::new()) };
    static LANDED: Cell<u64> = const { Cell::new(0) };
    static HELD: OnceCell<ID3D12Resource> = const { OnceCell::new() };
}

fn held<T>(what: impl FnOnce(&ID3D12Resource) -> T) -> T {
    let made = || {
        let host = crate::host::made().expect("a device");
        host.uav_buffer(crate::memory::host_pools::Pool::Bind, 256).expect("a buffer the lists hold")
    };
    HELD.with(|held| what(held.get_or_init(made)))
}

impl Sent {
    fn lands(self) -> Mutex<Box<State>> {
        let stands = self.given.iter().all(|&(at, was)| ledger::written(at) == Some(was) && was.stands());
        assert!(stands, "a view named by a list the card has not run yet is gone");
        let holds = held(crate::host::references);
        self.state.lock().unwrap().lets_go();
        assert_eq!(held(crate::host::references) + 1, holds, "a list the card has run still holds what it read");
        LANDED.set(LANDED.get() + 1);
        self.state
    }
}

pub(in crate::submission::draw) fn landed() -> u64 {
    LANDED.get()
}

pub(in crate::submission::draw) fn opened() -> State {
    let landed = SENT.with_borrow_mut(|sent| if sent.len() < SENT_MOST { None } else { sent.pop_front() });
    let state = landed.map_or_else(|| Mutex::new(rooms::bare()), Sent::lands);
    assert!(rooms::opened(&state));
    let mut state = *state.into_inner().unwrap();
    assert!(!state.is_bare());
    held(|buffer| state.hold_buffer(buffer, None));
    state
}

pub(in crate::submission::draw) fn sent(state: State, list: HostList, given: Vec<(usize, Written)>) {
    let state = Mutex::new(Box::new(state));
    let holds = held(crate::host::references);
    rooms::closed(&state);
    assert!(state.lock().unwrap().is_bare());
    assert_eq!(held(crate::host::references), holds, "a list the card has not run yet has let go of what it reads");
    SENT.with_borrow_mut(|sent| sent.push_back(Sent { state, _list: list, given }));
}
