// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use super::*;

const SOON: Duration = Duration::from_millis(200);
const LONG: Duration = Duration::from_secs(60);

struct Another {
    has_them: Receiver<()>,
    lets_go: Sender<()>,
    thread: JoinHandle<()>,
}

impl Another {
    fn asks_for(names: &[&str]) -> Another {
        let programs = numbers(names.iter().copied(), Mode::ByProgram).expect("numbers");
        let ((has, has_them), (lets_go, told)) = (channel(), channel());
        let thread = std::thread::spawn(move || {
            let held = lock(programs).expect("the first of this thread");
            has.send(()).expect("the test listens");
            told.recv().expect("the test says when");
            drop(held);
        });
        Another { has_them, lets_go, thread }
    }

    fn has_them(self) -> Another {
        self.has_them.recv_timeout(LONG).expect("nothing holds them");
        self
    }

    fn waits(self) -> Another {
        assert_eq!(self.has_them.recv_timeout(SOON), Err(RecvTimeoutError::Timeout));
        self
    }

    fn lets_go(self) {
        self.lets_go.send(()).expect("it waits for this");
        self.thread.join().expect("it ends well");
    }
}

#[test]
fn a_creation_waits_for_one_that_shares_a_program_and_for_no_other() {
    let long = Another::asks_for(&["a long one"]).has_them();
    Another::asks_for(&["a vertex", "a pixel"]).has_them().lets_go();
    let shares = Another::asks_for(&["a vertex", "a long one"]).waits();
    Another::asks_for(&["a vertex", "a pixel"]).has_them().lets_go();
    long.lets_go();
    let shares = shares.has_them();
    let next = Another::asks_for(&["a vertex"]).waits();
    shares.lets_go();
    next.has_them().lets_go();
}

#[test]
fn only_stripes_take_two_programs_for_one() {
    let long = "a long one";
    let shared = |name: &String| number(name, Mode::Striped) == number(long, Mode::Striped);
    let other = (0..).map(|n| format!("another {n}")).find(shared).expect("one in 256");
    assert_ne!(number(&other, Mode::ByProgram), number(long, Mode::ByProgram));
    let of = |mode| numbers([long, other.as_str(), long], mode).map(|numbers| numbers.len());
    assert_eq!([Mode::ByProgram, Mode::Striped, Mode::Off].map(of), [Some(2), Some(1), None]);
}

#[test]
fn a_thread_that_holds_its_programs_never_waits_for_itself() {
    let mine = || numbers(["mine", "mine too"], Mode::ByProgram).expect("numbers");
    let held = lock(mine()).expect("the first");
    assert!(lock(mine()).is_none());
    drop(held);
    assert!(lock(mine()).is_some() && lock(Vec::new()).is_none());
}

#[test]
fn unrelated_creations_never_wait_unless_asked() {
    let said = [None, Some("1"), Some(" striped "), Some("0")].map(mode_of);
    assert_eq!(said, [Mode::ByProgram, Mode::ByProgram, Mode::Striped, Mode::Off]);
}
