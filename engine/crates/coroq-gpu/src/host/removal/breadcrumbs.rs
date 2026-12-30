// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Stands {
    PartWay,
    NotBegun,
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Traced {
    pub(super) done: u32,
    pub(super) of: u32,
    pub(super) index: Option<usize>,
    pub(super) queue: &'static str,
}

impl Traced {
    pub(super) fn stands(self) -> Stands {
        match self.done {
            done if done >= self.of => Stands::Done,
            0 => Stands::NotBegun,
            _ => Stands::PartWay,
        }
    }

    pub(super) fn turn(self) -> (Stands, bool, Option<usize>) {
        (self.stands(), self.index.is_none(), self.index)
    }

    pub(super) fn told(self, op: i32, runs: usize) -> String {
        let Traced { done, of, index, queue } = self;
        let mut text = match self.stands() {
            Stands::NotBegun => format!("a list not begun, of {of} commands (op {op} first), on {queue}"),
            _ => format!("a list stopped at command {done} of {of} (op {op}) on {queue}"),
        };
        if let Some(index) = index {
            let _ = write!(text, ", list {index} of {runs}");
        }
        text
    }
}

fn queues(lists: &[Traced]) -> Vec<&'static str> {
    let mut queues = Vec::new();
    for list in lists {
        if !queues.contains(&list.queue) {
            queues.push(list.queue);
        }
    }
    queues
}

pub(super) fn counted(lists: &[Traced]) -> String {
    let mut text = format!("breadcrumbs of {} lists:", lists.len());
    for (stands, name) in [(Stands::PartWay, "stopped part way"), (Stands::NotBegun, "not begun")] {
        let so: Vec<Traced> = lists.iter().copied().filter(|list| list.stands() == stands).collect();
        let _ = write!(text, " {} {name}", so.len());
        for (n, queue) in queues(&so).into_iter().enumerate() {
            let there = so.iter().filter(|list| list.queue == queue).count();
            let _ = write!(text, "{}{there} on {queue}", if n == 0 { " (" } else { ", " });
        }
        text.push_str(if so.is_empty() { "," } else { ")," });
    }
    let done = lists.iter().filter(|list| list.stands() == Stands::Done).count();
    let _ = write!(text, " {done} done");
    text
}

pub(super) fn by_queue(lists: &[Traced]) -> Vec<String> {
    let each = |queue: &'static str| {
        let mut text = format!("breadcrumbs on {queue}, commands done of each list:");
        for (n, list) in lists.iter().filter(|list| list.queue == queue).enumerate() {
            let _ = write!(text, "{} {}/{}", if n == 0 { "" } else { "," }, list.done, list.of);
            if let Some(index) = list.index {
                let _ = write!(text, " list {index}");
            }
        }
        text
    };
    queues(lists).into_iter().map(each).collect()
}

#[test]
fn the_lists_that_stopped_come_before_those_that_wait_and_those_done() {
    let list = |done, of, index, queue| Traced { done, of, index, queue };
    let (graphics, present) = ("the graphics queue", "the present queue");
    let lists = [
        list(3, 3, None, present),
        list(0, 3, None, present),
        list(5, 5, Some(47), graphics),
        list(0, 3, None, present),
        list(12, 45, Some(48), graphics),
        list(0, 7, Some(49), graphics),
    ];
    assert_eq!(
        counted(&lists),
        "breadcrumbs of 6 lists: 1 stopped part way (1 on the graphics queue), \
         3 not begun (2 on the present queue, 1 on the graphics queue), 2 done"
    );
    assert_eq!(counted(&lists[..1]), "breadcrumbs of 1 lists: 0 stopped part way, 0 not begun, 1 done");
    assert_eq!(
        by_queue(&lists),
        [
            "breadcrumbs on the present queue, commands done of each list: 3/3, 0/3, 0/3",
            "breadcrumbs on the graphics queue, commands done of each list: 5/5 list 47, 12/45 list 48, 0/7 list 49",
        ]
    );
    let mut stopped = lists.to_vec();
    stopped.sort_by_key(|list| list.turn());
    assert_eq!(stopped[0].told(5, 234), "a list stopped at command 12 of 45 (op 5) on the graphics queue, list 48 of 234");
    assert_eq!(stopped[1].told(20, 234), "a list not begun, of 7 commands (op 20 first), on the graphics queue, list 49 of 234");
    assert_eq!(stopped[2].told(15, 234), "a list not begun, of 3 commands (op 15 first), on the present queue");
    assert_eq!(stopped[5].stands(), Stands::Done);
    assert_eq!(list(0, 0, None, present).stands(), Stands::Done);
}
