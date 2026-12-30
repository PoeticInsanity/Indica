// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandList;
use windows::core::Interface;

use super::{ago, on, trail};
use crate::host::frame_time::Origin;

const KEPT: usize = 128;
const BEFORE_THE_LAST_ENDED: usize = 3;
const SAID: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum What {
    Numbered(Origin),
    OfOurOwn(Origin),
    Generated(u64),
    ShownCopy,
}

impl What {
    fn numbered(self) -> bool {
        matches!(self, What::Numbered(_) | What::ShownCopy)
    }

    fn name(self) -> String {
        match self {
            What::Numbered(Origin::Title) => "the title's".to_owned(),
            What::Numbered(origin) | What::OfOurOwn(origin) => format!("the layer's ({})", origin.name()),
            What::Generated(nth) => format!("frame generation's, number {nth} since it was made"),
            What::ShownCopy => "the copy that shows the title's image".to_owned(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Sent {
    at: u64,
    what: What,
    lists: usize,
    number: Option<u64>,
}

#[derive(Clone)]
pub(super) struct Sends {
    last: [Option<Sent>; KEPT],
    next: usize,
    generated: u64,
}

impl Sends {
    pub(super) const fn new() -> Sends {
        Sends { last: [None; KEPT], next: 0, generated: 0 }
    }

    fn push(&mut self, at: u64, what: What, lists: usize) {
        self.last[self.next] = Some(Sent { at, what, lists, number: None });
        self.next = (self.next + 1) % KEPT;
    }

    pub(super) fn numbered(&mut self, number: u64) {
        for back in 1..=KEPT {
            let Some(sent) = &mut self.last[(self.next + KEPT - back) % KEPT] else { return };
            if !sent.what.numbered() {
                continue;
            }
            if sent.number.is_some() {
                return;
            }
            sent.number = Some(number);
        }
    }

    pub(super) fn say(&self, finished: Option<u64>, now: u64) -> String {
        let sent: Vec<Sent> = (0..KEPT).filter_map(|n| self.last[(self.next + n) % KEPT]).collect();
        let Some(newest) = sent.last() else {
            return "; sends on the graphics queue: none since the start".to_owned();
        };
        let ended = |one: &Sent| one.number.zip(finished).is_some_and(|(number, finished)| number <= finished);
        let last_ended = sent.iter().rposition(ended);
        let from = last_ended.map_or(0, |last| last.saturating_sub(BEFORE_THE_LAST_ENDED));
        let whence = match last_ended {
            Some(_) => format!("the {BEFORE_THE_LAST_ENDED} before the last one seen to end"),
            None => format!("the last {} kept, none seen to end", sent.len()),
        };
        let mut text =
            format!("; sends on the graphics queue, oldest first, from {whence} (two threads sending together may be swapped):");
        for (n, one) in sent.iter().enumerate().skip(from).take(SAID) {
            let _ = write!(
                text,
                "{} {:.1} ms before, {}, {} list(s){}, {}",
                if n == from { "" } else { ";" },
                ago(now, one.at),
                one.what.name(),
                one.lists,
                one.number.map_or_else(String::new, |number| format!(", graphics fence {number}")),
                if ended(one) {
                    "ended"
                } else if last_ended.is_some_and(|last| n < last) {
                    "a later one ended"
                } else {
                    "not seen to end"
                }
            );
        }
        let more = (sent.len() - from).saturating_sub(SAID);
        if more > 0 {
            let _ = write!(text, "; and {more} more, the last of them {:.1} ms before", ago(now, newest.at));
        }
        text
    }
}

static SHOWN_BY: AtomicUsize = AtomicUsize::new(0);

pub(in crate::host) fn shows_the_image(list: &ID3D12CommandList) {
    SHOWN_BY.store(list.as_raw() as usize, Relaxed);
}

pub(in crate::host) fn sending(origin: Origin, lists: &[Option<ID3D12CommandList>]) {
    if lists.is_empty() || !on() {
        return;
    }
    let shows = SHOWN_BY.load(Relaxed);
    let copy = shows != 0 && lists.iter().flatten().any(|list| list.as_raw() as usize == shows);
    let what = if copy { What::ShownCopy } else { What::Numbered(origin) };
    trail().sends.push(crate::host::now_us(), what, lists.len());
}

pub(in crate::host) fn sending_our_own(origin: Origin) {
    if !on() {
        return;
    }
    let mut trail = trail();
    let what = match origin {
        Origin::Generation => {
            trail.sends.generated += 1;
            What::Generated(trail.sends.generated)
        }
        origin => What::OfOurOwn(origin),
    };
    trail.sends.push(crate::host::now_us(), what, 1);
}

pub(crate) fn a_generator_starts() {
    if on() {
        trail().sends.generated = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn a_submission_gives_its_fence_value_to_the_sends_it_is_made_of_and_to_no_list_of_ours() {
        let mut sends = Sends::new();
        sends.push(1_000, What::Numbered(Origin::Copies), 1);
        sends.push(2_000, What::Numbered(Origin::Title), 3);
        sends.numbered(7);
        sends.push(3_000, What::Generated(1), 1);
        sends.push(4_000, What::Numbered(Origin::Title), 2);
        sends.numbered(8);
        let said = sends.say(Some(7), 5_000);
        assert_eq!(
            said,
            "; sends on the graphics queue, oldest first, from the 3 before the last one seen to end (two threads sending \
             together may be swapped): 4.0 ms before, the layer's (copies), 1 list(s), graphics fence 7, ended; 3.0 ms before, \
             the title's, 3 list(s), graphics fence 7, ended; 2.0 ms before, frame generation's, number 1 since it was made, 1 \
             list(s), not seen to end; 1.0 ms before, the title's, 2 list(s), graphics fence 8, not seen to end"
        );
        let all = sends.say(Some(8), 5_000);
        assert_eq!((all.matches(", ended").count(), all.matches("not seen to end").count()), (3, 0), "{all}");
        assert!(all.contains("1 list(s), a later one ended; 1.0 ms before"), "its own end is not known: {all}");
        assert_eq!(sends.say(None, 5_000).matches("not seen to end").count(), 4);
    }

    #[test]
    fn what_is_said_begins_just_before_the_first_that_did_not_end_however_many_came_after() {
        let mut sends = Sends::new();
        assert_eq!(sends.say(None, 0), "; sends on the graphics queue: none since the start");
        let last = KEPT as u64 + 5;
        for n in 1..=last {
            sends.push(n * 1_000, What::Numbered(Origin::Title), 1);
            sends.numbered(n);
        }
        let told = |said: &str| -> Vec<u64> {
            let values = said.split("graphics fence ").skip(1).filter_map(|rest| rest.split(',').next());
            values.map(|value| value.parse().expect("a value")).collect()
        };
        let said = sends.say(Some(40), 200_000);
        assert_eq!(told(&said), (37..37 + SAID as u64).collect::<Vec<_>>());
        assert_eq!((said.matches(", ended").count(), said.matches("not seen to end").count()), (4, SAID - 4));
        assert!(said.ends_with("; and 65 more, the last of them 67.0 ms before"), "{said}");
        let said = sends.say(Some(last - 2), 200_000);
        assert_eq!(told(&said), (last - 5..=last).collect::<Vec<_>>());
        assert!(!said.contains(" more, "), "{said}");
        let said = sends.say(None, 200_000);
        assert_eq!(told(&said), (6..6 + SAID as u64).collect::<Vec<_>>(), "the oldest kept comes first");
        assert!(said.contains("from the last 128 kept, none seen to end ("), "{said}");
    }

    #[test]
    fn a_report_names_what_went_to_the_graphics_queue_in_its_order() {
        use windows::Win32::Graphics::Direct3D12::*;

        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "a_report_names_what_went_to_the_graphics_queue_in_its_order", true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("a card");
        let fence = || -> ID3D12Fence { unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence") };
        let (gate, own) = (fence(), fence());
        let of_the_title = || {
            let list = host.new_list().expect("a list");
            list.close();
            list
        };
        let ours = || unsafe {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            list.Close().expect("closed");
            (allocator, list)
        };
        let report = || {
            crate::host::issue::drain(crate::host::issue::Why::Own);
            super::super::report().expect("a report")
        };
        a_generator_starts();
        let (first, copy, next) = (of_the_title(), of_the_title(), of_the_title());
        let (generated, other) = (ours(), ours());
        host.execute(&[&first]);
        shows_the_image(&copy.list.direct_list());
        host.execute(&[&copy]);
        unsafe { host.graphics().0.Wait(&gate, 1) }.expect("the card stands");
        drop(host.run_for_present(&generated.1, &own, 1).expect("sent"));
        host.run_own(&other.1, &own, 2).expect("sent");
        host.execute_own(&next);
        let said = report();
        let copied = "the copy that shows the title's image, 1";
        let order = ["the title's, 1", copied, "frame generation's, number 1 ", "the layer's (other), 1"];
        let places = order.map(|words| said.find(words).unwrap_or_else(|| panic!("{words}: {said}")));
        assert!(places.is_sorted(), "{places:?} {said}");
        assert!(said.rfind("the title's, 1") > Some(places[3]), "{said}");
        assert!(said[places[2]..places[3]].contains("not seen to end"), "the card stands: {said}");
        a_generator_starts();
        drop(host.run_for_present(&generated.1, &own, 3).expect("sent"));
        let said = report();
        assert_eq!(said.matches("frame generation's, number 1 ").count(), 2, "it counts from one again: {said}");
        unsafe { gate.Signal(1).expect("the card goes on") };
        unsafe { own.SetEventOnCompletion(3, Default::default()) }.expect("they end");
    }
}
