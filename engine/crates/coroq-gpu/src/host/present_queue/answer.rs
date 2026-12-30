// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Mutex, PoisonError};

enum State<T> {
    Nothing,
    Timed(T),
    Taken,
    Over,
}

pub(in crate::host) struct Answer<T>(Arc<Mutex<State<T>>>);

impl<T> Answer<T> {
    pub(super) fn two_ends() -> [Answer<T>; 2] {
        let state = Arc::new(Mutex::new(State::Nothing));
        [Answer(state.clone()), Answer(state)]
    }

    fn meets(&self, next: impl FnOnce(State<T>) -> (State<T>, Option<T>)) -> Option<T> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (after, both) = next(std::mem::replace(&mut *state, State::Over));
        *state = after;
        both
    }

    pub(super) fn timed(&self, what: T) -> Option<T> {
        self.meets(|state| match state {
            State::Nothing => (State::Timed(what), None),
            State::Taken => (State::Over, Some(what)),
            State::Timed(_) | State::Over => (State::Over, None),
        })
    }

    pub(super) fn answered(&self, taken: bool) -> Option<T> {
        self.meets(|state| match state {
            State::Nothing if taken => (State::Taken, None),
            State::Timed(what) if taken => (State::Over, Some(what)),
            _ => (State::Over, None),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_timed_comes_out_once_and_only_where_windows_took_it() {
        for taken in [true, false] {
            let [gate, present] = Answer::two_ends();
            assert_eq!((gate.timed(7), present.answered(taken)), (None, taken.then_some(7)), "timed first");
            let [gate, present] = Answer::two_ends();
            assert_eq!((present.answered(taken), gate.timed(7)), (None, taken.then_some(7)), "answered first");
            assert_eq!((present.answered(true), gate.timed(8)), (None, None), "once");
        }
    }
}
