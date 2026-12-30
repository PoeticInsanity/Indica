// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const A_CALL: Duration = Duration::from_millis(30);

#[derive(Default)]
struct Told {
    driver_ran: [u64; 3],
    asked: u32,
    whole: Vec<String>,
    ends: Option<Open>,
    line: Option<String>,
}

impl seen::Evidence for Told {
    fn stack(&mut self, thread: u32) -> String {
        format!("stack of {thread}")
    }

    fn others(&mut self, thread: u32) -> String {
        format!("not {thread}")
    }

    fn driver(&mut self, known: Option<&Vec<(u32, u64)>>) -> Vec<(u32, u64)> {
        assert_eq!(known.is_some(), self.asked != 0, "the threads are looked for once");
        if let Some(call) = self.ends.take() {
            self.line = call.over();
        }
        self.asked += 1;
        self.driver_ran.iter().enumerate().map(|(n, ran)| (n as u32, ran * u64::from(self.asked - 1))).collect()
    }

    fn whole(&mut self, why: &str) {
        self.whole.push(why.to_owned());
    }
}

fn board() -> &'static Board {
    Box::leak(Box::new(Board::new()))
}

fn begin(board: &'static Board, thread: u32, call: Call, behind: u32) -> Open {
    let slot = board.used().iter().find(|slot| slot.thread.load(Relaxed) == thread);
    let slot = slot.or_else(|| board.slot_for(thread)).expect("room");
    Open::begin(board, slot, A_CALL, (call, behind), ("graphics", "again", 2)).expect("one at a time")
}

fn looked(board: &Board, told: &mut Told) {
    seen::look(board, A_CALL, us_at(Instant::now()), told);
}

#[test]
fn every_call_is_where_its_number_says() {
    for (n, (call, name)) in Call::ALL.iter().enumerate() {
        assert_eq!((*call as usize, call.name(), Call::from(n as u32 + 1)), (n + 1, *name, Some(*call)));
    }
    assert_eq!([0, 10].map(Call::from), [None; 2]);
}

#[test]
fn two_hundred_milliseconds_unless_told_and_0_is_off() {
    assert_eq!([None, Some(""), Some("no")].map(long_by), [Some(LONG); 3]);
    assert_eq!([Some("0"), Some(" 500 ")].map(long_by), [None, Some(Duration::from_millis(500))]);
}

#[test]
fn a_short_call_is_neither_looked_at_nor_said() {
    let (board, mut told) = (board(), Told::default());
    let call = begin(board, 7, Call::Execute, 0);
    looked(board, &mut told);
    assert_eq!((call.over(), told.asked), (None, 0));
    assert_eq!(board.of(7), None);
}

#[test]
fn a_long_call_says_where_it_stood_and_what_the_driver_did() {
    let (board, mut told) = (board(), Told { driver_ran: [2_000_000, 0, 5], ..Told::default() });
    let call = begin(board, 7, Call::Execute, 0);
    let waits = begin(board, 8, Call::GraphicsTurn, 7);
    std::thread::sleep(2 * A_CALL);
    looked(board, &mut told);
    std::thread::sleep(A_CALL);
    looked(board, &mut told);
    looked(board, &mut told);
    let line = call.over().expect("a long one");
    assert!(
        line.starts_with("a long call: ")
            && line.contains(" ms in ExecuteCommandLists on the graphics queue, 2 list(s), again; "),
        "{line}"
    );
    assert!(line.contains(" ms in, it was at stack of 7; others: not 7; 1 of our threads stood behind it; "), "{line}");
    assert!(line.contains("of the 3 threads of the driver's own compiles 1 worked at first and "), "{line}");
    assert!(line.contains(" 400 ms in all, 3 look(s) (COROQ_LONG_SEND_MS"), "{line}");
    assert_eq!(told.whole.len(), 1);
    assert_eq!(waits.over(), None, "the one that stood behind it is told in its line");
}

#[test]
fn a_call_that_ends_while_the_rest_is_still_being_read_keeps_what_was_seen_of_it() {
    let (board, mut told) = (board(), Told::default());
    told.ends = Some(begin(board, 7, Call::Reset, 0));
    std::thread::sleep(2 * A_CALL);
    looked(board, &mut told);
    let line = told.line.expect("a long one");
    assert!(line.contains(" ms in the reset of a command allocator ") && line.contains("it was at stack of 7"), "{line}");
    assert_eq!(told.whole.len(), 1);
}

#[test]
fn the_making_of_frame_generation_does_not_take_the_stacks_of_every_thread() {
    let (board, mut told) = (board(), Told::default());
    let call = begin(board, 7, Call::Making, 0);
    std::thread::sleep(2 * A_CALL);
    looked(board, &mut told);
    assert!(call.over().is_some_and(|line| line.contains("stack of 7")));
    assert!(told.whole.is_empty());
}

#[test]
fn a_call_nobody_looked_at_does_not_take_the_words_of_another() {
    let (board, mut told) = (board(), Told::default());
    let first = begin(board, 7, Call::Present, 0);
    std::thread::sleep(2 * A_CALL);
    looked(board, &mut told);
    assert!(first.over().is_some_and(|line| line.contains("stack of 7")));
    let second = begin(board, 7, Call::Signal, 0);
    std::thread::sleep(2 * A_CALL);
    let line = second.over().expect("a long one");
    assert!(line.contains("in a Signal or a Wait") && line.contains("over before it was looked at"), "{line}");
}

#[test]
fn a_turn_held_by_a_thread_that_is_in_no_call_names_that_thread() {
    let (board, mut told) = (board(), Told::default());
    let waits = begin(board, 8, Call::EveryTurn, 9);
    std::thread::sleep(2 * A_CALL);
    looked(board, &mut told);
    let line = waits.over().expect("nobody else tells it");
    assert!(line.contains("in our turn on every queue") && line.contains("held by thread 9 as the wait began"), "{line}");
    assert!(line.contains(" ms in, thread 9, which held it, was in none of these calls, it was at stack of 9"), "{line}");
}

#[test]
fn a_wait_that_gives_up_while_the_call_goes_on_leaves_the_line_to_the_call() {
    let board = board();
    let call = begin(board, 7, Call::Execute, 0);
    let waits = begin(board, 8, Call::EveryTurn, 7);
    std::thread::sleep(2 * A_CALL);
    assert_eq!(waits.over(), None);
    assert!(call.over().is_some());
}

#[test]
fn a_thread_has_one_call_at_a_time_and_a_full_board_says_nothing() {
    let board = board();
    let slot = board.slot_for(7).expect("room");
    let outer = Open::begin(board, slot, A_CALL, (Call::Present, 0), ("", "", 0)).expect("free");
    assert!(Open::begin(board, slot, A_CALL, (Call::Execute, 0), ("", "", 0)).is_none());
    assert_eq!(board.of(7).map(|at| at.call), Some(Call::Present));
    drop(outer.over());
    assert_eq!((1..SLOTS as u32).filter(|&thread| board.slot_for(100 + thread).is_some()).count(), SLOTS - 1);
    assert!(board.slot_for(200).is_none());
    assert_eq!(board.used().len(), SLOTS);
}

#[test]
fn what_the_layer_itself_calls_is_timed_by_the_process_s_own_board() {
    let held = inside(Call::Signal, "", "", 0);
    let open = held.0.as_ref().expect("it is on by default");
    assert_eq!(BOARD.of(this_thread()).map(|at| (at.call, at.since_us)), Some((Call::Signal, open.at.since_us)));
    drop(held);
    assert_eq!(BOARD.of(this_thread()), None);
}

#[test]
fn every_stack_of_a_join_that_stands_is_written_place_by_place() {
    let mut all = String::new();
    seen::place_by_place(&mut all, 7, "title-main", "ntdll.dll+0x10 < title.dll+0x221c3ca < title.dll+0x5");
    seen::place_by_place(&mut all, 8, "", "ntdll.dll+0x20");
    let wanted = concat!(
        "\n  thread 7 \"title-main\"\n    #0  ntdll.dll+0x10\n    #1  title.dll+0x221c3ca\n    #2  title.dll+0x5",
        "\n  thread 8 \"\"\n    #0  ntdll.dll+0x20"
    );
    assert_eq!(all, wanted);
}

#[test]
fn no_stack_is_read_unless_it_was_asked_for() {
    if std::env::var_os("COROQ_LONG_SEND_STACKS").is_none() {
        assert!(!super::every_stack("a trial"));
        crate::submission::draw::title_for_test::in_a_process_with(
            module_path!(),
            "no_stack_is_read_unless_it_was_asked_for",
            false,
            &[("COROQ_LONG_SEND_STACKS", "1")],
        );
        return;
    }
    let read = (0..6).filter(|_| super::every_stack("a trial")).count();
    assert_eq!(read, 4, "a few times in a game, no more");
}

#[test]
fn a_thread_of_this_process_that_stands_is_read_as_it_is() {
    let board = board();
    let call = begin(board, this_thread(), Call::Execute, 0);
    std::thread::sleep(2 * A_CALL);
    seen::look(board, A_CALL, us_at(Instant::now()), &mut seen::Process);
    seen::look(board, A_CALL, us_at(Instant::now()), &mut seen::Process);
    let line = call.over().expect("a long one");
    assert!(line.contains("threads of the driver's own compiles") && line.contains(", 2 look(s)"), "{line}");
    let took: f64 = line.split(' ').nth(3).and_then(|ms| ms.parse().ok()).expect("a number");
    assert!((60.0..10_000.0).contains(&took), "{line}");
}
