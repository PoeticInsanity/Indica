// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::*;

const SENT: u32 = 20;
const DRY_US: [i64; 4] = [20, 100, 500, 2000];

#[derive(Clone, Copy, PartialEq)]
enum How {
    One,
    All,
    FirstAlone,
    BehindAGate,
}

const WAYS: [(How, &str); 4] = [
    (How::One, "a call of one list"),
    (How::All, "a call of 20 lists"),
    (How::FirstAlone, "a call of one list, then one of the 19 others"),
    (How::BehindAGate, "one list sent before, held until the processor signals"),
];

struct Begun {
    begins: f64,
    called: f64,
    ends: f64,
}

pub(super) fn ticks() -> i64 {
    let mut now = 0;
    assert!(unsafe { QueryPerformanceCounter(&mut now) } != 0, "no clock");
    now
}

pub(super) fn a_second() -> i64 {
    let mut each = 0;
    assert!(unsafe { QueryPerformanceFrequency(&mut each) } != 0, "no clock");
    each
}

pub(super) fn share(mut all: Vec<f64>, part: f64) -> f64 {
    all.sort_by(f64::total_cmp);
    all[((all.len() - 1) as f64 * part).round() as usize]
}

impl Bench {
    fn landed(&self, value: u64) {
        while unsafe { self.fence.GetCompletedValue() } < value {
            std::hint::spin_loop();
        }
        self.still_there();
    }

    fn begun(&self, queue: &ID3D12CommandQueue, lists: &[Option<ID3D12CommandList>], how: How, dry_us: i64) -> Begun {
        let second = a_second();
        unsafe {
            self.allocator.Reset().expect("reset");
            self.list.Reset(&self.allocator, None).expect("reset");
            self.link(&self.list, [FREE_GROUPS, STEPS]);
            self.list.Close().expect("closed");
            let value = self.fence.GetCompletedValue() + 1;
            queue.ExecuteCommandLists(&[Some(self.list.cast().expect("a list"))]);
            queue.Signal(&self.fence, value).expect("signalled");
            self.landed(value);
            let dry = ticks();
            let gate: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            if how == How::BehindAGate {
                queue.Wait(&gate, 1).expect("held");
                queue.ExecuteCommandLists(lists);
            }
            while ticks() < dry + dry_us * second / 1_000_000 {
                std::hint::spin_loop();
            }
            let from = ticks();
            match how {
                How::One | How::All => queue.ExecuteCommandLists(lists),
                How::FirstAlone => {
                    queue.ExecuteCommandLists(&lists[..1]);
                    queue.ExecuteCommandLists(&lists[1..]);
                }
                How::BehindAGate => gate.Signal(1).expect("let go"),
            }
            let called = (ticks() - from) as f64 * 1e6 / second as f64;
            queue.Signal(&self.fence, value + 1).expect("signalled");
            self.landed(value + 1);
            let (mut card, mut here) = (0, 0);
            queue.GetClockCalibration(&mut card, &mut here).expect("both clocks");
            let each = 1e6 / queue.GetTimestampFrequency().expect("a frequency") as f64;
            let since = (here as i64 - from) as f64 * 1e6 / second as f64;
            let [begins, ends] = self.answer::<2>().map(|at| since - card.saturating_sub(at) as f64 * each);
            Begun { begins, called, ends }
        }
    }

    fn starts(&self) -> Vec<(String, [f64; 4])> {
        let high = D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
            Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0,
            ..Default::default()
        };
        let high: ID3D12CommandQueue = unsafe { self.device.CreateCommandQueue(&high) }.expect("a queue");
        let made = [1, SENT].map(|count| self.lists_of(count, &|l| self.usual(l)));
        let [one, all] = made.each_ref().map(|made| -> Vec<Option<ID3D12CommandList>> {
            made.iter().map(|(_, l)| Some(l.cast().expect("a list"))).collect()
        });
        let mut rows = Vec::new();
        for (queue, priority) in [(&self.queue, "normal"), (&high, "high")] {
            for (how, way) in WAYS {
                let lists = if matches!(how, How::One | How::BehindAGate) { &one } else { &all };
                for dry_us in DRY_US {
                    self.warm();
                    let seen: Vec<Begun> = (0..self.size.runs).map(|_| self.begun(queue, lists, how, dry_us)).collect();
                    let of = |what: fn(&Begun) -> f64, part| share(seen.iter().map(what).collect(), part);
                    let row = [of(|b| b.begins, 0.5), of(|b| b.begins, 0.9), of(|b| b.called, 0.5), of(|b| b.ends, 0.5)];
                    rows.push((format!("{priority} priority, {way}, dry for {dry_us} us"), row));
                }
            }
        }
        rows
    }
}

fn table(rows: &[(String, [f64; 4])]) -> String {
    let mut table = "   begins   (nine tenths)   the call    ends, all in us from the call\n".to_owned();
    for (what, [begins, most, called, ends]) in rows {
        table += &format!("{begins:9.1} {most:15.1} {called:10.1} {ends:7.1}   {what}\n");
    }
    table
}

#[test]
#[ignore = "sends lists to an idle queue on the software card, run alone with --ignored --nocapture"]
fn an_idle_queue_begins_again_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked_at(Size { items: 64, lists: 4, runs: 3, warm: Duration::ZERO });
    let rows = bench.starts();
    println!("{}", table(&rows));
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(rows.len(), 32);
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_a_dry_queue_takes_to_begin_again() {
    let bench = Bench::new(device(Some(chosen())), Size { items: 64, lists: 4, runs: 151, warm: Duration::from_millis(60) });
    let rows = bench.starts();
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{}right after: {}", table(&rows), card.as_deref().unwrap_or("the card's frequencies were not read"));
}
