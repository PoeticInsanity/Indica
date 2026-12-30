// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

use windows::Win32::Graphics::Direct3D12::ID3D12Fence;
use windows::core::Interface;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use super::{Fence, FenceNote, QUEUES, Queue, fence_of, on};

const KEPT: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Call {
    Signal,
    Wait,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Number {
    of: usize,
    fence: Fence,
    value: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Note {
    call: Call,
    queue: Queue,
    number: Number,
    at: u64,
    by: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::host) struct Awaited {
    number: Number,
    since: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Given {
    NotYet,
    Forgotten,
    By(usize, Note),
}

struct Lately(VecDeque<Note>);

static LATELY: Mutex<Lately> = Mutex::new(Lately(VecDeque::new()));

fn lately() -> MutexGuard<'static, Lately> {
    LATELY.lock().unwrap_or_else(|e| e.into_inner())
}

impl Lately {
    fn push(&mut self, note: Note) {
        if self.0.len() >= KEPT {
            self.0.pop_front();
        }
        self.0.push_back(note);
    }

    fn given(&self, number: Number) -> Given {
        let mut before = false;
        for (nth, &note) in self.0.iter().enumerate() {
            if note.call != Call::Signal || note.number.of != number.of {
                continue;
            }
            if note.number.value >= number.value {
                let first = before || note.number.value == number.value || self.0.len() < KEPT;
                return if first { Given::By(nth, note) } else { Given::Forgotten };
            }
            before = true;
        }
        Given::NotYet
    }

    fn holds(&self, first: Number, since: u64, over: impl Fn(Number) -> bool) -> Number {
        let mut number = first;
        for _ in 0..QUEUES {
            let Given::By(nth, given) = self.given(number) else { break };
            if given.at >= since || given.queue == Queue::Other {
                break;
            }
            let stands_at = |note: &&Note| note.call == Call::Wait && note.queue == given.queue && !over(note.number);
            let Some(wait) = self.0.iter().take(nth).find(stands_at) else { break };
            number = wait.number;
        }
        number
    }
}

impl Awaited {
    fn words(self, given: Given, name_of: impl Fn(u32) -> String) -> String {
        let what = format!("{} at {}", self.number.fence.name(), self.number.value);
        let given = match given {
            Given::NotYet if self.number.fence != Fence::Other => return format!("{what}, not given yet"),
            Given::NotYet | Given::Forgotten => return format!("{what}, and who gives it is not known"),
            Given::By(_, given) => given,
        };
        let Some(after) = given.at.checked_sub(self.since) else {
            return format!("{what}, given before the wait began: the card is at it, or its queue waits for another fence");
        };
        let by = Some(name_of(given.by)).filter(|name| !name.is_empty()).unwrap_or_else(|| "without a name".to_owned());
        format!("{what}, given {:.1} ms after the wait began (thread {by})", after as f64 / 1000.0)
    }
}

pub(super) fn note(call: Call, queue: Queue, of: &ID3D12Fence, note: &FenceNote) {
    let number = Number { of: of.as_raw() as usize, fence: note.fence, value: note.value };
    let by = unsafe { GetCurrentThreadId() };
    lately().push(Note { call, queue, number, at: note.at, by });
}

pub(in crate::host) fn awaits(fence: &ID3D12Fence, value: u64, since: u64) -> Option<Awaited> {
    let host = crate::host::made().filter(|_| on())?;
    let done = |fence| match fence {
        Fence::Tiles => Some(unsafe { host.tiles_fence.GetCompletedValue() }),
        _ => Queue::ALL.into_iter().find(|queue| queue.own_fence() == Some(fence))?.done(host),
    };
    let over = |number: Number| done(number.fence).is_none_or(|done| done >= number.value);
    let first = Number { of: fence.as_raw() as usize, fence: fence_of(host, fence), value };
    Some(Awaited { number: lately().holds(first, since, over), since })
}

pub(in crate::host) fn said(awaited: Awaited) -> String {
    let given = lately().given(awaited.number);
    awaited.words(given, crate::diag::stall::query_thread_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRAPHICS: usize = 0x10;
    const COPY: usize = 0x20;

    fn number(of: usize, value: u64) -> Number {
        Number { of, fence: if of == COPY { Fence::Copy } else { Fence::Graphics }, value }
    }

    fn lined(notes: &[(Call, Queue, Number, u64, u32)]) -> Lately {
        let mut lately = Lately(VecDeque::new());
        for &(call, queue, number, at, by) in notes {
            lately.push(Note { call, queue, number, at, by });
        }
        lately
    }

    fn told(lately: &Lately, first: Number, since: u64, over: impl Fn(Number) -> bool) -> String {
        let awaited = Awaited { number: lately.holds(first, since, over), since };
        awaited.words(lately.given(awaited.number), |by| match by {
            7 => "coroq-card-calls".to_owned(),
            9 => "another".to_owned(),
            _ => String::new(),
        })
    }

    #[test]
    fn a_number_given_late_is_told_with_its_thread() {
        let mut lately = lined(&[(Call::Signal, Queue::Graphics, number(GRAPHICS, 4), 900, 9)]);
        let first = number(GRAPHICS, 5);
        assert_eq!(told(&lately, first, 1_000, |_| true), "the graphics queue's fence at 5, not given yet");
        for (value, at, by) in [(5, 501_000, 7), (6, 502_000, 9)] {
            lately.push(Note { call: Call::Signal, queue: Queue::Graphics, number: number(GRAPHICS, value), at, by });
        }
        let late = "the graphics queue's fence at 5, given 500.0 ms after the wait began (thread coroq-card-calls)";
        assert_eq!(told(&lately, first, 1_000, |_| true), late);
        let elsewhere = Number { of: 0x30, ..first };
        assert_eq!(told(&lately, elsewhere, 1_000, |_| true), "the graphics queue's fence at 5, not given yet");
    }

    #[test]
    fn a_number_given_before_is_never_put_on_a_thread_that_gave_the_next_one() {
        let lately = lined(&[
            (Call::Signal, Queue::Graphics, number(GRAPHICS, 6), 500, 7),
            (Call::Signal, Queue::Graphics, number(GRAPHICS, 7), 30_000, 9),
        ]);
        let said = told(&lately, number(GRAPHICS, 6), 1_000, |_| true);
        let before = "given before the wait began: the card is at it, or its queue waits for another fence";
        assert_eq!(said, format!("the graphics queue's fence at 6, {before}"));
    }

    #[test]
    fn only_a_wait_before_the_number_holds_it() {
        let copy = number(COPY, 12);
        let signal = (Call::Signal, Queue::Graphics, number(GRAPHICS, 6), 500, 7);
        let wait = (Call::Wait, Queue::Graphics, copy, 400, 7);
        let elsewhere = (Call::Wait, Queue::Compute, copy, 400, 7);
        let first = number(GRAPHICS, 6);
        let said = |notes: &[_], over: bool| told(&lined(notes), first, 1_000, |_| over);
        let card = "the graphics queue's fence at 6, given before the wait began: the card is at it, or its queue waits \
                    for another fence";
        assert_eq!(said(&[wait, signal], false), "the copy queue's fence at 12, not given yet");
        assert_eq!(said(&[wait, signal], true), card, "that one was reached");
        assert_eq!(said(&[signal, wait], false), card, "that one came after it");
        assert_eq!(said(&[elsewhere, signal], false), card, "that one holds another queue");
        let given = (Call::Signal, Queue::Copy, copy, 81_000, 9);
        let late = "the copy queue's fence at 12, given 80.0 ms after the wait began (thread another)";
        assert_eq!(said(&[wait, signal, given], false), late);
    }

    #[test]
    fn only_the_last_ones_are_kept() {
        let mut lately = Lately(VecDeque::new());
        for value in 0..KEPT as u64 + 5 {
            lately.push(Note { call: Call::Signal, queue: Queue::Copy, number: number(COPY, value), at: value, by: 1 });
        }
        assert_eq!((lately.0.len(), lately.0[0].at), (KEPT, 5));
        assert_eq!(told(&lately, number(COPY, 3), 0, |_| true), "the copy queue's fence at 3, and who gives it is not known");
        assert!(told(&lately, number(COPY, 9), 1, |_| true).contains(" at 9, given 0.0 ms after the wait began"));
    }
}
