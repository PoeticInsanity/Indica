// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

#[test]
fn a_chunk_never_ends_between_two_barriers_that_go_together() {
    let waits = |access: [u32; 2]| GlobalBarrier { sync: [2; 2], access };
    let most = record_workers::chunk();
    let mut chunk = Chunk::default();
    chunk.commands.extend((1..most).map(|_| Command::Dispatch(1, 1, 1)));
    assert!(!chunk.ends());
    chunk.commands.push(Command::Global(waits([16, 128])));
    assert!(chunk.calls() == most && !chunk.ends());
    assert!(chunk.merge_barriers(&[waits([16, 64])], &[]));
    assert!(matches!(chunk.commands.last(), Some(Command::Barriers(_))) && chunk.calls() == most && !chunk.ends());
    chunk.commands.push(Command::Dispatch(1, 1, 1));
    assert!(chunk.ends());
}

struct Written {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList7,
    stream: Arc<Stream>,
    played: Arc<Mutex<Vec<usize>>>,
}

impl Written {
    fn new() -> Self {
        use windows::Win32::Graphics::{Direct3D::D3D_FEATURE_LEVEL_12_0, Dxgi};
        unsafe {
            let factory: Dxgi::IDXGIFactory4 = Dxgi::CreateDXGIFactory2(Dxgi::DXGI_CREATE_FACTORY_FLAGS(0)).expect("factory");
            let warp: Dxgi::IDXGIAdapter = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&warp, D3D_FEATURE_LEVEL_12_0, &mut device).expect("WARP device");
            let device = device.expect("WARP device");
            let allocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("allocator");
            let list: ID3D12GraphicsCommandList7 =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).expect("list");
            Written { allocator, stream: Stream::new(list.clone()), list, played: Arc::default() }
        }
    }

    fn begin(&self, packets: usize) {
        record_workers::PACKETS_FORCED.set(Some(packets));
        self.stream.begin();
        self.played.lock().unwrap().clear();
    }

    fn call(&self, n: usize) {
        let played = Arc::clone(&self.played);
        assert!(self.stream.capture(|_| Command::Call(Box::new(move |_| played.lock().unwrap().push(n)))));
    }

    fn played(&self) -> usize {
        self.played.lock().unwrap().len()
    }

    fn asked(&self) -> bool {
        self.stream.back().owner.busy()
    }

    fn again(&self) {
        self.stream.clear();
        unsafe {
            self.allocator.Reset().expect("the allocator again");
            self.list.Reset(&self.allocator, None).expect("the list again");
        }
    }
}

#[test]
fn packets_left_to_wait_are_played_in_order_whoever_ends_the_list() {
    let _alone = crate::host::software_device_alone();
    let packet = record_workers::chunk();
    let written = Written::new();
    let ends: [fn(&Written); 4] = [
        |w| assert!(w.stream.close(None) && w.stream.join()),
        |w| {
            assert!(w.stream.close(None));
            std::thread::scope(|scope| assert!(scope.spawn(|| w.stream.join()).join().unwrap()));
        },
        |w| {
            w.stream.native(Location::caller());
            unsafe { w.list.Close() }.expect("a list that was played here");
        },
        |w| {
            w.stream.quiesce();
            assert!(!w.stream.join());
            unsafe { w.list.Close() }.expect("a list that was played here");
        },
    ];
    for packets in [1, 4] {
        for (end, ends) in ends.iter().enumerate() {
            for calls in [1, packet - 1, packet, packet + 1, 4 * packet - 1, 4 * packet, 4 * packet + 1, 11 * packet + 7] {
                for in_place in [false, true] {
                    written.begin(packets);
                    for n in 0..calls {
                        written.call(n);
                        if in_place && n == calls / 2 {
                            let played = written.stream.enter_native(Location::caller()).then(|| written.played());
                            assert_eq!(played, Some(n + 1), "what comes before is in the list");
                            written.stream.leave_native();
                        }
                    }
                    ends(&written);
                    let played = std::mem::take(&mut *written.played.lock().unwrap());
                    assert!(played.iter().copied().eq(0..calls), "{packets} packets, end {end}, {calls} calls, {in_place}");
                    written.again();
                }
            }
        }
    }
}

#[test]
fn a_worker_is_asked_only_once_enough_packets_wait() {
    let _alone = crate::host::software_device_alone();
    let packet = record_workers::chunk();
    let written = Written::new();
    let until = |done: &dyn Fn() -> bool| {
        let since = std::time::Instant::now();
        while !done() {
            assert!(since.elapsed().as_secs() < 20, "{} calls played", written.played());
            std::thread::yield_now();
        }
    };
    written.begin(4);
    for round in 1..=3 {
        for n in 0..4 * packet - 1 {
            written.call(n);
        }
        assert!(!written.asked() && written.played() == (round - 1) * 4 * packet, "three packets wait");
        assert_eq!(written.stream.waiting_commands(), 0, "no submission counts on a worker for them");
        written.call(0);
        until(&|| written.played() == round * 4 * packet && !written.asked());
    }
    written.call(0);
    assert!(written.stream.close(None));
    until(&|| written.played() == 12 * packet + 1 && !written.asked());
    assert!(written.stream.join());
    written.again();
    written.begin(1);
    (0..packet).for_each(|n| written.call(n));
    until(&|| written.played() == packet);
    assert!(written.stream.close(None) && written.stream.join());
}
