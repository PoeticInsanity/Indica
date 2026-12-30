// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;

use super::*;
use crate::memory::host_pools::Pool;
use crate::submission::barriers::Wait;
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

const BUFFERS: usize = 4;
const SIZE: u64 = 4096;
const BEFORE: GlobalBarrier = Wait::CopyBefore.as_barrier();
const AFTER: GlobalBarrier = Wait::CopyAfter.as_barrier();

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) % n
    }
}

#[derive(Clone, Copy, Debug)]
struct Asked {
    to: (usize, u64),
    from: (usize, u64),
    bytes: u64,
}

impl Asked {
    fn of(self, buffers: &[ID3D12Resource; BUFFERS]) -> Copied<'_> {
        let title = [self.to, self.from].map(|(buffer, at)| (buffer as u64 + 1) * 0x10_0000 + at);
        let [to, from] = [self.to, self.from].map(|(buffer, at)| (&buffers[buffer], at));
        Copied { to, from, title, bytes: self.bytes }
    }

    fn done(self, memory: &mut [Vec<u8>; BUFFERS]) {
        let of = |at: u64| at as usize..(at + self.bytes) as usize;
        let read = memory[self.from.0][of(self.from.1)].to_vec();
        memory[self.to.0][of(self.to.1)].copy_from_slice(&read);
    }
}

fn copies(dice: &mut Dice, many: usize) -> Vec<Asked> {
    let mut asked: Vec<Asked> = Vec::new();
    while asked.len() < many {
        let bytes = [8, 48, 256][dice.below(3) as usize];
        let on = |last: &Asked| last.to.1.max(last.from.1) + last.bytes + bytes <= SIZE;
        let next = match asked.last().filter(|last| on(last)) {
            Some(last) if dice.below(4) != 0 => {
                let step = if dice.below(6) == 0 { 0 } else { last.bytes };
                Asked { to: (last.to.0, last.to.1 + step), from: (last.from.0, last.from.1 + last.bytes), bytes }
            }
            _ => {
                let to = dice.below(BUFFERS as u64) as usize;
                let from = (to + 1 + dice.below(BUFFERS as u64 - 1) as usize) % BUFFERS;
                let mut at = || dice.below((SIZE - 256) / 8) * 8;
                Asked { to: (to, at()), from: (from, at()), bytes }
            }
        };
        asked.push(next);
    }
    asked
}

fn filled() -> [Vec<u8>; BUFFERS] {
    std::array::from_fn(|buffer| (0..SIZE).map(|at| (at.wrapping_mul(31) ^ (at >> 5) ^ (buffer as u64 * 57)) as u8).collect())
}

fn made(device: &ID3D12Device) -> [ID3D12Resource; BUFFERS] {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: SIZE,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    std::array::from_fn(|_| {
        let mut buffer: Option<ID3D12Resource> = None;
        unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer)
        }
        .expect("a buffer");
        buffer.expect("a buffer")
    })
}

fn software_buffers() -> [ID3D12Resource; BUFFERS] {
    use windows::Win32::Graphics::{Direct3D::D3D_FEATURE_LEVEL_12_0, Dxgi};
    unsafe {
        let factory: Dxgi::IDXGIFactory4 = Dxgi::CreateDXGIFactory2(Dxgi::DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
        let warp: Dxgi::IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&warp, D3D_FEATURE_LEVEL_12_0, &mut device).expect("WARP device");
        made(&device.expect("WARP device"))
    }
}

struct List<'a> {
    buffers: &'a [ID3D12Resource; BUFFERS],
    chunk: Chunk,
    row: Row,
}

impl<'a> List<'a> {
    fn of(buffers: &'a [ID3D12Resource; BUFFERS]) -> Self {
        List { buffers, chunk: Chunk::default(), row: Row::default() }
    }

    fn waits(&mut self, wait: GlobalBarrier) {
        if !self.chunk.merge_barriers(&[wait], &[]) {
            self.chunk.commands.push(Command::Global(wait));
        }
    }

    fn asks(&mut self, asked: Asked) -> Answer {
        let copy = asked.of(self.buffers);
        let answer = self.row.takes(&mut self.chunk, &copy, AFTER);
        if answer != Answer::Joins {
            self.waits(BEFORE);
            let ((to, at), (from, first)) = (copy.to, copy.from);
            self.chunk.commands.push(Command::Copy(to.clone(), at, from.clone(), first, copy.bytes));
            let put_back = Command::Transition(to.clone(), D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON);
            self.chunk.commands.push(put_back);
            self.waits(AFTER);
            self.row.begins(&copy);
        }
        answer
    }

    fn buffer(&self, resource: &ID3D12Resource) -> usize {
        self.buffers.iter().position(|b| same(b, resource)).expect("a buffer of the test")
    }

    fn rows(&self) -> Vec<Vec<Asked>> {
        let (mut rows, mut row, mut written) = (Vec::new(), Vec::new(), Vec::new());
        for command in &self.chunk.commands {
            match command {
                Command::Copy(to, at, from, first, bytes) => {
                    assert!(written.is_empty(), "a copy after its buffer was put back, with no wait between");
                    row.push(Asked { to: (self.buffer(to), *at), from: (self.buffer(from), *first), bytes: *bytes });
                }
                Command::Transition(buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON) => {
                    let buffer = self.buffer(buffer);
                    assert!(!written.contains(&buffer), "a buffer put back twice");
                    written.push(buffer);
                }
                Command::Global(_) | Command::Barriers(_) => {
                    let mut to: Vec<usize> = row.iter().map(|copy: &Asked| copy.to.0).collect();
                    to.sort_unstable();
                    to.dedup();
                    written.sort_unstable();
                    assert_eq!(to, written, "each buffer a row writes is put back");
                    let meets = |n: usize| row.iter().enumerate().any(|(m, copy)| n != m && copy.to.0 == row[n].from.0);
                    assert!(!(0..row.len()).any(meets), "a buffer read and written in one row");
                    if !row.is_empty() {
                        rows.push(std::mem::take(&mut row));
                    }
                    written.clear();
                }
                _ => assert!(row.is_empty(), "work between a copy and its wait"),
            }
        }
        assert!(row.is_empty(), "a row with no wait after it");
        rows
    }
}

#[test]
fn copies_share_their_waits_unless_the_switch_is_put_out() {
    let asked = [None, Some(""), Some("1"), Some(" on "), Some("0"), Some(" off "), Some("false")].map(asked_of);
    assert_eq!(asked, [true, true, true, true, false, false, false]);
}

#[test]
fn whatever_order_the_card_runs_a_row_in_the_bytes_are_those_of_the_games_order() {
    let _alone = crate::host::software_device_alone();
    let buffers = software_buffers();
    let mut dice = Dice(0x2412_2412_2412);
    let (mut joined, mut met) = (0, 0);
    for round in 0..200 {
        let asked = copies(&mut dice, 60);
        let mut list = List::of(&buffers);
        let mut in_order = filled();
        for &copy in &asked {
            match list.asks(copy) {
                Answer::Joins => joined += 1,
                Answer::Meets => met += 1,
                Answer::Begins => {}
            }
            copy.done(&mut in_order);
            if dice.below(16) == 0 {
                list.chunk.commands.push(Command::Dispatch(1, 1, 1));
            }
        }
        let rows = list.rows();
        assert_eq!(rows.iter().map(Vec::len).sum::<usize>(), asked.len());
        for order in 0..3 {
            let mut memory = filled();
            for row in &rows {
                let mut row = row.clone();
                match order {
                    0 => {}
                    1 => row.reverse(),
                    _ => (1..row.len()).rev().for_each(|at| row.swap(at, dice.below(at as u64 + 1) as usize)),
                }
                row.iter().for_each(|copy| copy.done(&mut memory));
            }
            assert!(memory == in_order, "round {round}, order {order}: other bytes than in the game's order");
        }
    }
    println!("{joined} copies joined a row, {met} touched what the one before did");
    assert!(joined > 3_000 && met > 300);
}

#[test]
fn a_copy_that_touches_the_row_or_follows_something_else_waits_as_before() {
    let _alone = crate::host::software_device_alone();
    let buffers = software_buffers();
    let one = Asked { to: (0, 512), from: (1, 0), bytes: 64 };
    let answers = |then: Asked, between: &dyn Fn(&mut List)| {
        let mut list = List::of(&buffers);
        assert_eq!(list.asks(one), Answer::Begins);
        between(&mut list);
        let answer = list.asks(then);
        assert_eq!(list.rows().len(), if answer == Answer::Joins { 1 } else { 2 });
        answer
    };
    let nothing = |_: &mut List| {};
    let beside = Asked { to: (0, 576), from: (1, 8), ..one };
    assert_eq!(answers(beside, &nothing), Answer::Joins);
    assert_eq!(answers(Asked { to: (0, 448), ..one }, &nothing), Answer::Joins);
    assert_eq!(answers(Asked { to: (2, 0), from: (3, 0), ..one }, &nothing), Answer::Joins);
    for (what, then) in [
        ("the same bytes again", one),
        ("its last bytes", Asked { to: (0, 568), ..one }),
        ("its first bytes", Asked { to: (0, 456), ..one }),
        ("reads what it wrote", Asked { to: (2, 0), from: (0, 512), ..one }),
        ("reads the buffer it wrote", Asked { to: (2, 0), from: (0, 2048), ..one }),
        ("writes the buffer it read", Asked { to: (1, 2048), from: (2, 0), ..one }),
        ("within one buffer", Asked { to: (2, 0), from: (2, 2048), ..one }),
    ] {
        assert_eq!(answers(then, &nothing), Answer::Meets, "{what}");
    }
    let title = GlobalBarrier { sync: [0x20, 0x100], access: [0x10, 0x80] };
    assert_eq!(answers(beside, &|list| list.chunk.commands.push(Command::Dispatch(1, 1, 1))), Answer::Begins);
    assert_eq!(answers(beside, &|list| list.waits(title)), Answer::Begins);
    assert_eq!(answers(beside, &|list| list.row = Row::default()), Answer::Begins);
}

#[test]
fn the_same_bytes_of_the_game_in_two_buffers_are_not_written_side_by_side() {
    let _alone = crate::host::software_device_alone();
    let buffers = software_buffers();
    let of = |to: usize, from: usize, title: [u64; 2]| {
        Copied { to: (&buffers[to], 0), from: (&buffers[from], 0), title, bytes: 64 }
    };
    for (title, answer) in [
        ([0x9000, 0x5000], Answer::Joins),
        ([0x1020, 0x5000], Answer::Meets),
        ([0x9000, 0x1020], Answer::Meets),
        ([0x2020, 0x5000], Answer::Meets),
    ] {
        let (mut chunk, mut row) = (Chunk::default(), Row::default());
        let first = of(0, 1, [0x1000, 0x2000]);
        assert_eq!(row.takes(&mut chunk, &first, AFTER), Answer::Begins);
        let ((to, at), (from, start)) = (first.to, first.from);
        chunk.commands.push(Command::Copy(to.clone(), at, from.clone(), start, first.bytes));
        chunk.commands.push(Command::Transition(to.clone(), D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON));
        chunk.commands.push(Command::Global(AFTER));
        row.begins(&first);
        assert_eq!(row.takes(&mut chunk, &of(2, 3, title), AFTER), answer, "{title:x?}");
    }
}

#[test]
fn a_row_ends_at_its_longest() {
    let _alone = crate::host::software_device_alone();
    let buffers = software_buffers();
    let mut list = List::of(&buffers);
    let many = 2 * LONGEST + 3;
    for n in 0..many as u64 {
        list.asks(Asked { to: (0, 8 * n), from: (1, 8 * n), bytes: 8 });
    }
    assert_eq!(list.rows().iter().map(Vec::len).collect::<Vec<_>>(), [LONGEST, LONGEST, 3]);
}

#[test]
fn the_card_leaves_the_same_bytes_with_rows_and_without() {
    if !is_the_child() {
        for rows in ["1", "0"] {
            let name = "the_card_leaves_the_same_bytes_with_rows_and_without";
            in_a_process_with(module_path!(), name, true, &[(SWITCH, rows), ("COROQ_CARD_TIMES", "0")]);
        }
        return;
    }
    crate::host::install_warp();
    let host = crate::host::made().expect("the software card");
    let (device, all) = (&host.device, BUFFERS as u64 * SIZE);
    let queue: ID3D12CommandQueue = unsafe { device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()) }.expect("a queue");
    let fence: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let (first, start) = host.upload_buffer(Pool::Bind, all).expect("the first bytes");
    let read = host.read_back_buffer(Pool::Bind, all).expect("a buffer to read");
    let buffers = made(device);
    for (buffer, bytes) in filled().iter().enumerate() {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), start.add(buffer * SIZE as usize), bytes.len()) };
    }
    let mut dice = Dice(0x51de_b75e_2412);
    for round in 1..=12u64 {
        let asked = copies(&mut dice, 150);
        let list = host.new_list().expect("a list");
        list.list.begin(false);
        let wait = |wait| crate::submission::barriers::wait(&list, wait);
        for (n, buffer) in buffers.iter().enumerate() {
            list.list.copy_buffer(buffer, 0, &first, n as u64 * SIZE, SIZE);
            list.list.transition_buffer(buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON);
        }
        wait(Wait::CopyAfter);
        let mut in_order = filled();
        for copy in &asked {
            crate::submission::list::copied_at_once(&list, &copy.of(&buffers));
            copy.done(&mut in_order);
        }
        wait(Wait::CopyBefore);
        for (n, buffer) in buffers.iter().enumerate() {
            list.list.copy_buffer(&read, n as u64 * SIZE, buffer, 0, SIZE);
        }
        unsafe {
            list.list.lifecycle().Close().expect("a list the card takes");
            queue.ExecuteCommandLists(&[Some(list.list.lifecycle().cast().expect("a list"))]);
            queue.Signal(&fence, round).expect("a signal");
            fence.SetEventOnCompletion(round, Default::default()).expect("done");
            device.GetDeviceRemovedReason().expect("the card goes on");
            let mut at = std::ptr::null_mut();
            read.Map(0, None, Some(&mut at)).expect("the bytes");
            let bytes = std::slice::from_raw_parts(at.cast::<u8>(), all as usize).to_vec();
            read.Unmap(0, None);
            assert!(bytes == in_order.concat(), "round {round}: other bytes than in the game's order");
        }
    }
    let [joined, begun, met] = answered();
    println!("{joined} copies joined a row, {begun} began one, {met} touched what the one before did");
    assert!(if asked() { joined > 500 && met > 50 } else { joined + begun + met == 0 });
}
