// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub of: [u32; 2],
    pub rect: Option<[i32; 4]>,
}

#[derive(Clone, Copy)]
struct Watched {
    part: Part,
    cleared: bool,
}

thread_local! {
    static WATCHED: Cell<Option<Watched>> = const { Cell::new(None) };
}

struct Before(Option<Watched>);

impl Drop for Before {
    fn drop(&mut self) {
        WATCHED.set(self.0);
    }
}

pub fn only<R>(part: Part, work: impl FnOnce() -> R) -> (R, bool) {
    let _before = Before(WATCHED.replace(Some(Watched { part, cleared: false })));
    let done = work();
    (done, WATCHED.get().is_some_and(|watched| watched.cleared))
}

pub fn of_a_whole_clear(size: impl FnOnce() -> Option<[u32; 2]>) -> Option<[i32; 4]> {
    let watched = WATCHED.get()?;
    if size()? != watched.part.of {
        return None;
    }
    WATCHED.set(Some(Watched { cleared: true, ..watched }));
    watched.part.rect
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: [i32; 4] = [0, 0, 2048, 6144];
    const PART: Part = Part { of: [2048, 8192], rect: Some(RECT) };

    fn cleared(size: [u32; 2]) -> Option<[i32; 4]> {
        of_a_whole_clear(|| Some(size))
    }

    #[test]
    fn a_whole_clear_of_that_picture_is_kept_to_the_part_while_the_work_runs() {
        assert_eq!(cleared(PART.of), None);
        let nested = || only(Part { rect: Some([0, 0, 1, 1]), ..PART }, || cleared(PART.of));
        let inside = only(PART, || [cleared(PART.of), cleared([1024, 1024]), of_a_whole_clear(|| None), nested().0]);
        assert_eq!(inside, ([Some(RECT), None, None, Some([0, 0, 1, 1])], true));
        assert_eq!(cleared(PART.of), None);
    }

    #[test]
    fn it_says_whether_that_picture_was_cleared() {
        assert_eq!(only(PART, || cleared([1024, 4096])), (None, false));
        assert_eq!(only(PART, || ()), ((), false));
        assert_eq!(only(Part { rect: None, ..PART }, || cleared(PART.of)), (None, true), "seen, and left whole");
        assert_eq!(only(PART, || only(PART, || cleared(PART.of)).1), (true, false), "each work for itself");
    }

    #[test]
    fn another_thread_clears_the_whole_and_an_unwound_work_leaves_nothing() {
        only(PART, || std::thread::scope(|s| assert_eq!(s.spawn(|| cleared(PART.of)).join().expect("a clear"), None)));
        let unwound = std::panic::catch_unwind(|| only(PART, || std::panic::resume_unwind(Box::new(()))));
        assert!(unwound.is_err());
        assert_eq!(cleared(PART.of), None);
    }

    #[test]
    fn a_clear_outside_of_it_does_not_ask_for_the_size() {
        assert_eq!(of_a_whole_clear(|| unreachable!()), None);
    }
}
