// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use super::host::GraphicsState;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on_from(std::env::var_os("COROQ_PIPELINE_STATE_SHARE").as_deref()))
}

fn on_from(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_none_or(|v| v != "0")
}

static STATES: Table = Table::new();

pub(crate) fn open() -> Window<'static> {
    if on() { STATES.open() } else { Window(None) }
}

pub(crate) fn share(identity: &[u8], build: impl FnOnce() -> GraphicsState) -> Arc<GraphicsState> {
    STATES.share(identity, build)
}

pub(super) fn described(state: &Arc<GraphicsState>) -> Arc<str> {
    STATES.described(state)
}

struct Table(Mutex<Option<Open>>);

#[derive(Default)]
struct Open {
    windows: usize,
    asked: u64,
    states: HashMap<Box<[u8]>, Kept>,
    described: HashMap<usize, Arc<str>>,
}

struct Kept(Arc<GraphicsState>);

unsafe impl Send for Kept {}

#[must_use = "the window closes when dropped"]
pub(crate) struct Window<'a>(Option<&'a Table>);

impl Drop for Window<'_> {
    fn drop(&mut self) {
        if let Some(table) = self.0 {
            table.close();
        }
    }
}

impl Table {
    const fn new() -> Table {
        Table(Mutex::new(None))
    }

    fn open(&self) -> Window<'_> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(Open::default).windows += 1;
        Window(Some(self))
    }

    fn close(&self) {
        let closed = {
            let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(table) = open.as_mut() else { return };
            table.windows -= 1;
            if table.windows > 0 {
                return;
            }
            open.take()
        };
        if let Some(closed) = closed
            && closed.asked > 0
        {
            tracing::info!(
                asked = closed.asked,
                distinct = closed.states.len(),
                "pipelines: graphics states shared while the list was read (COROQ_PIPELINE_STATE_SHARE)"
            );
        }
    }

    #[allow(clippy::arc_with_non_send_sync)]
    fn share(&self, identity: &[u8], build: impl FnOnce() -> GraphicsState) -> Arc<GraphicsState> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(table) = open.as_mut() else {
            drop(open);
            return Arc::new(build());
        };
        table.asked += 1;
        if let Some(kept) = table.states.get(identity) {
            return kept.0.clone();
        }
        let state = Arc::new(build());
        table.described.insert(Arc::as_ptr(&state) as usize, state.describe().into());
        table.states.insert(identity.into(), Kept(state.clone()));
        state
    }

    fn described(&self, state: &Arc<GraphicsState>) -> Arc<str> {
        let open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = open.as_ref().and_then(|table| table.described.get(&(Arc::as_ptr(state) as usize)).cloned());
        drop(open);
        known.unwrap_or_else(|| state.describe().into())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{containers, make};
    use super::*;

    const SAMPLE_MASK: u32 = 9;

    fn of_mask(mask: u32) -> GraphicsState {
        let subobject = [SAMPLE_MASK, mask];
        let mut state = GraphicsState::default();
        assert!(unsafe { state.read(SAMPLE_MASK, subobject.as_ptr().cast()) });
        state
    }

    #[test]
    fn a_shared_state_is_described_once_and_in_its_own_words() {
        let table = Table::new();
        let outside = Arc::new(of_mask(7));
        let window = table.open();
        let shared: Vec<_> = (0..40u32).map(|i| table.share(&(i % 4).to_le_bytes(), || of_mask(i % 4))).collect();
        for (i, state) in shared.iter().enumerate() {
            assert_eq!(*table.described(state), state.describe());
            assert!(Arc::ptr_eq(&table.described(state), &table.described(&shared[i % 4])), "described again");
        }
        assert_ne!(table.described(&shared[0]), table.described(&shared[1]));
        assert_eq!(*table.described(&outside), outside.describe());
        drop(window);
        let _again = table.open();
        let other = table.share(&0u32.to_le_bytes(), || of_mask(9));
        for state in shared.iter().chain([&outside, &other]) {
            assert_eq!(*table.described(state), state.describe(), "of an earlier window, of none, of this one");
        }
    }

    #[test]
    fn a_pipeline_has_the_same_key_whether_its_state_is_shared_or_not() {
        let programs = || vec![containers::shader("vertex", b"a program"), containers::shader("pixel", b"another")];
        let _window = open();
        for mask in 0..3 {
            let state = share(&[mask as u8, 0xa5], || of_mask(mask));
            let names = programs();
            let key = make::key_of(names.iter().map(|s| (s.stage, s.hash.as_str())), Some(&of_mask(mask)));
            for state in [state, Arc::new(of_mask(mask))] {
                assert_eq!(make::Pending::new(programs(), Some(state)).key(), key);
            }
        }
        let bare = programs();
        assert_eq!(make::Pending::new(programs(), None).key(), make::key_of(bare.iter().map(|s| (s.stage, s.hash.as_str())), None));
    }
}
