// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::*;
use crate::memory::fed_heap::title_memory::{self, tests::shown_to_the_layer};
use crate::memory::host_pools::Pool;

const AT: usize = 0x36_0000_0000;
const BYTES: usize = 256 << 20;
const LINE: u64 = 64;
const HOLE: u64 = 1024;

type Run = (u64, u64, u64);

fn runs_of(path: &str) -> Vec<(u64, u64)> {
    let mut sends: Vec<Vec<(u64, u64)>> = vec![Vec::new()];
    for line in std::fs::read_to_string(path).expect("the recorded announcements").lines() {
        let words: Vec<&str> = line.split(' ').collect();
        if words[1] == "send" {
            sends.push(Vec::new());
            continue;
        }
        let (at, len): (u64, u64) = (words[1].parse().expect("a number"), words[2].parse().expect("a number"));
        sends.last_mut().expect("a send").push((at / LINE * LINE, (at + len).next_multiple_of(LINE)));
    }
    let mut runs = Vec::new();
    for mut ranges in sends {
        ranges.sort_unstable();
        let mut of_the_send: Vec<(u64, u64)> = Vec::new();
        for (from, to) in ranges {
            match of_the_send.last_mut() {
                Some(last) if from <= last.1 + HOLE => last.1 = last.1.max(to),
                _ => of_the_send.push((from, to)),
            }
        }
        runs.append(&mut of_the_send);
    }
    runs
}

struct Timed<'a> {
    host: &'a Host,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    sent: std::cell::Cell<u64>,
}

impl<'a> Timed<'a> {
    fn new(host: &'a Host, kind: D3D12_COMMAND_LIST_TYPE) -> Timed<'a> {
        let device = &host.device;
        unsafe {
            let desc = D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() };
            let queue = device.CreateCommandQueue(&desc).expect("a queue");
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None).expect("a list");
            list.Close().expect("closed");
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
            Timed { host, queue, allocator, list, fence, sent: std::cell::Cell::new(0) }
        }
    }

    fn ms(&self, record: &dyn Fn(&ID3D12GraphicsCommandList)) -> f64 {
        let value = self.sent.get() + 1;
        self.sent.set(value);
        unsafe {
            self.allocator.Reset().expect("reset");
            self.list.Reset(&self.allocator, None).expect("reset");
            record(&self.list);
            self.list.Close().expect("closed");
            let list = self.list.cast::<ID3D12CommandList>().expect("a list");
            let from = Instant::now();
            self.queue.ExecuteCommandLists(&[Some(list)]);
            self.queue.Signal(&self.fence, value).expect("signalled");
            self.fence.SetEventOnCompletion(value, HANDLE::default()).expect("done");
            let ms = from.elapsed().as_secs_f64() * 1e3;
            self.host.device.GetDeviceRemovedReason().expect("the card answers");
            ms
        }
    }
}

fn middle(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}

#[test]
#[ignore = "measures the card of this PC, with COROQ_TEST_ANNOUNCED=<a list of announcements>"]
fn the_bus_brings_the_titles_ranges_as_fast_as_one_piece_of_the_pcs_memory() {
    let Ok(path) = std::env::var("COROQ_TEST_ANNOUNCED") else { return };
    unsafe { std::env::set_var("COROQ_HEAP_FETCHED", "all") };
    let host = crate::host::host().expect("a card");
    assert_eq!(shown_to_the_layer(AT, BYTES), AT as u64);
    unsafe { std::slice::from_raw_parts_mut(AT as *mut u64, BYTES / 8) }
        .iter_mut()
        .enumerate()
        .for_each(|(k, w)| *w = k as u64);
    let title = title_memory::opened_for_the_card(AT as u64, BYTES as u64).expect("opened to the card").buffer;
    let dest = host.uav_buffer(Pool::Copies, BYTES as u64).expect("a heap");
    let runs = runs_of(&path);
    let bytes: u64 = runs.iter().map(|(from, to)| to - from).sum();
    let (upload, data) = host.shared_buffer(Pool::Upload, bytes).expect("memory of the PC");
    unsafe { data.write_bytes(7, bytes as usize) };
    let mut packed = 0;
    let (mut there, mut one_piece): (Vec<Run>, Vec<Run>) = (Vec::new(), Vec::new());
    for &(from, to) in &runs {
        there.push((from, from, to - from));
        one_piece.push((from, packed, to - from));
        packed += to - from;
    }
    println!("bus: {} ranges, {:.1} MB", runs.len(), bytes as f64 / 1e6);
    let pass = Scatter::make(&host.device).expect("the pass");
    let (compute, copy) =
        (Timed::new(host, D3D12_COMMAND_LIST_TYPE_COMPUTE), Timed::new(host, D3D12_COMMAND_LIST_TYPE_COPY));
    let whole: Vec<Run> = vec![(0, 0, bytes)];
    let ways: [(&str, &ID3D12Resource, &[Run]); 5] = [
        ("one piece of the PC's memory, the ranges side by side", &upload, &one_piece),
        ("the title's memory, the ranges where they are", &title, &there),
        ("the title's memory, the ranges side by side", &title, &one_piece),
        ("one piece of the PC's memory in one range", &upload, &whole),
        ("the title's memory in one range", &title, &whole),
    ];
    for round in 0..2 {
        for (what, from, runs) in &ways {
            let mut table = Vec::new();
            runs.iter().for_each(|&(at, offset, len)| assert!(rows(at, offset, len, &mut table)));
            let (rows, to) =
                host.upload_buffer(Pool::Upload, (table.len() * size_of::<Row>()) as u64).expect("a table");
            unsafe { std::ptr::copy_nonoverlapping(table.as_ptr(), to.cast::<Row>(), table.len()) };
            let groups = [(*from, 0, table.len() as u32)];
            let shader = |list: &ID3D12GraphicsCommandList| unsafe {
                pass.record(list, &dest, rows.GetGPUVirtualAddress(), &groups)
            };
            let copies = |list: &ID3D12GraphicsCommandList| {
                runs.iter()
                    .for_each(|&(at, offset, len)| unsafe { list.CopyBufferRegion(&dest, at, *from, offset, len) })
            };
            let of = |ms: f64| format!("{ms:.3} ms, {:.1} GB/s", bytes as f64 / 1e6 / ms);
            let times = |timed: &Timed<'_>, record: &dyn Fn(&ID3D12GraphicsCommandList)| {
                middle((0..15).map(|_| timed.ms(record)).collect())
            };
            println!(
                "bus: round {round}: {what}: the shader {}; the copy queue {}",
                of(times(&compute, &shader)),
                of(times(&copy, &copies))
            );
        }
    }
}
