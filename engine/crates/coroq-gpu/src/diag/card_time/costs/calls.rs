// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const SENT: u32 = 32;
pub(super) const DRAWS: u32 = 64;

#[derive(Clone, Copy, PartialEq)]
enum Around {
    OneCall,
    CallEach,
    Signal,
    WaitAndSignal,
    OwnWaitAndSignal,
}

pub(super) type Made = Vec<(ID3D12CommandAllocator, ID3D12GraphicsCommandList7)>;

impl Bench {
    pub(super) fn lists_of(&self, count: u32, record: &dyn Fn(&ID3D12GraphicsCommandList7)) -> Made {
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        (0..count)
            .map(|i| unsafe {
                let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(kind).expect("an allocator");
                let l: ID3D12GraphicsCommandList7 = self.device.CreateCommandList(0, kind, &allocator, None).expect("a list");
                self.state(&l);
                if i == 0 {
                    self.mark(&l, 0);
                }
                record(&l);
                if i + 1 == count {
                    self.mark(&l, 1);
                }
                l.Close().expect("closed");
                (allocator, l)
            })
            .collect()
    }

    pub(super) fn usual(&self, l: &ID3D12GraphicsCommandList7) {
        unsafe {
            l.SetPipelineState(&self.draws);
            (0..DRAWS).for_each(|_| l.DrawIndexedInstanced(3, TRIANGLES, 0, 0, 0));
            record_global(l, EVERYTHING);
            l.SetPipelineState(&self.groups);
            l.Dispatch(DRAWS, 1, 1);
        }
    }

    fn sent(&self, made: &Made, around: Around) -> f64 {
        let lists: Vec<Option<ID3D12CommandList>> = made.iter().map(|(_, l)| Some(l.cast().expect("a list"))).collect();
        let fence = |_| unsafe { self.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        let [gate, met, own] = [0, 1, 2].map(fence);
        self.median(|| unsafe {
            let turn = gate.GetCompletedValue() + 1;
            self.queue.Wait(&gate, turn).expect("held");
            if around == Around::OneCall {
                self.queue.ExecuteCommandLists(&lists);
            } else {
                for (i, one) in lists.iter().enumerate() {
                    let value = turn * u64::from(SENT) + i as u64;
                    match around {
                        Around::WaitAndSignal => self.queue.Wait(&met, value).expect("held"),
                        Around::OwnWaitAndSignal if i > 0 => self.queue.Wait(&own, value - 1).expect("held"),
                        _ => {}
                    }
                    self.queue.ExecuteCommandLists(std::slice::from_ref(one));
                    if around != Around::CallEach {
                        self.queue.Signal(&own, value).expect("signalled");
                    }
                }
            }
            let landed = self.fence.GetCompletedValue() + 1;
            self.queue.Signal(&self.fence, landed).expect("signalled");
            met.Signal((turn + 1) * u64::from(SENT)).expect("met");
            std::thread::sleep(self.size.warm / 50);
            gate.Signal(turn).expect("let go");
            self.fence.SetEventOnCompletion(landed, HANDLE::default()).expect("landed");
            self.still_there();
            self.ns()
        }) / f64::from(SENT - 1)
    }

    fn calls(&self) -> Vec<(String, f64)> {
        let small = self.lists_of(SENT, &|l| unsafe {
            l.SetPipelineState(&self.groups);
            l.Dispatch(1, 1, 1);
        });
        let drawn = self.lists_of(SENT, &|l| self.usual(l));
        let ways = [
            (Around::OneCall, "all in one call"),
            (Around::CallEach, "a call each"),
            (Around::Signal, "a call and a signal each"),
            (Around::WaitAndSignal, "a wait already met, a call and a signal each"),
            (Around::OwnWaitAndSignal, "a wait for the signal before, a call and a signal each"),
        ];
        [("lists of one dispatch", &small), ("lists of 64 draws of 1,000 small triangles, a wait and a dispatch", &drawn)]
            .into_iter()
            .flat_map(|(what, made)| {
                ways.map(|(around, how)| {
                    self.warm();
                    (format!("{what}: {how}"), self.sent(made, around))
                })
            })
            .collect()
    }
}

#[test]
#[ignore = "sends lists every way on the software card, run alone with --ignored --nocapture"]
fn every_way_to_send_lists_runs_on_the_software_card() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    let table = text(&bench.calls());
    println!("{table}");
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{} errors: {:#?}", errors.len(), &errors[..errors.len().min(8)]);
    assert_eq!(table.lines().count(), 10, "{table}");
}

#[test]
#[ignore = "times the card for a few seconds, run alone with --ignored --nocapture"]
fn what_a_call_costs_the_card() {
    let bench = Bench::new(device(Some(chosen())), Size { items: 64, lists: 4, runs: 9, warm: Duration::from_millis(150) });
    let table = text(&bench.calls());
    let card = crate::diag::card_time::frequencies::now(unsafe { bench.device.GetAdapterLuid() });
    println!("{table}right after: {}", card.as_deref().unwrap_or("the card's frequencies were not read"));
}
