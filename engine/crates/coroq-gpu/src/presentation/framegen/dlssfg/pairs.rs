// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12Fence;

use super::{InputCopies, NrInputs, PENDING, PENDING_ANY, held};
use crate::device::object::This;
use crate::host::Host;

static READ_BESIDE: AtomicBool = AtomicBool::new(false);
static WAITED: AtomicU64 = AtomicU64::new(0);

pub(super) struct Pairs {
    pub(super) last: Option<Arc<InputCopies>>,
    other: Option<Arc<InputCopies>>,
}

impl Pairs {
    pub(super) const NONE: Pairs = Pairs { last: None, other: None };

    pub(super) fn turn(&mut self) {
        if READ_BESIDE.load(Relaxed) {
            std::mem::swap(&mut self.last, &mut self.other);
        }
    }

    pub(super) fn forget(&mut self) {
        *self = Pairs::NONE;
        READ_BESIDE.store(false, Relaxed);
    }
}

impl InputCopies {
    pub(super) fn read_beside(&self, fence: &ID3D12Fence, value: u64) {
        *held(&self.read_by) = Some((fence.clone(), value));
        if !READ_BESIDE.swap(true, Relaxed) {
            tracing::debug!("frame generation: a compute queue reads the frame's depth and motion vectors: two copies of them take turns");
        }
    }

    fn written_on(&self, host: &Host, queue: usize) {
        let Some((fence, value)) = held(&self.read_by).take() else { return };
        if !host.queue_after(queue, &fence, value) {
            return;
        }
        let times = WAITED.fetch_add(1, Relaxed) + 1;
        if times.is_power_of_two() {
            tracing::info!(
                times,
                "frame generation: the title's list that writes a frame's depth and motion vectors waits for the compute queue, \
                 which still reads the earlier ones in the same copies"
            );
        }
    }
}

impl NrInputs {
    pub(crate) fn read_beside(&self, fence: &ID3D12Fence, value: u64) {
        if let Some(copies) = &self.hold {
            copies.read_beside(fence, value);
        }
    }
}

pub(crate) fn about_to_submit(host: &Host, lists: &[This], queue: usize) {
    if !READ_BESIDE.load(Relaxed) || !PENDING_ANY.load(Relaxed) {
        return;
    }
    let pending = held(&PENDING);
    for &list in lists {
        if let Some((_, Some(inputs))) = pending.iter().find(|(key, _)| *key == list as usize) {
            inputs.copies.written_on(host, queue);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_TEXTURE2D};
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R32_FLOAT, DXGI_SAMPLE_DESC};

    use super::super::{COPIES, INPUT_REST, current_epoch, forget_inputs, input_copies, inputs_for_test, pending_inputs, texture};
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
    use crate::submission::queue::host_queues::GRAPHICS;

    fn of_the_title(width: u64, format: DXGI_FORMAT) -> windows::Win32::Graphics::Direct3D12::ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: width,
            Height: 180,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        texture(&desc, INPUT_REST).expect("a texture")
    }

    #[test]
    fn two_copies_take_turns_and_one_still_read_is_written_after() {
        let name = "two_copies_take_turns_and_one_still_read_is_written_after";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        crate::host::install_warp();
        let host = crate::host::host().expect("the host");
        let of_the_title = |width| (of_the_title(width, DXGI_FORMAT_R32_FLOAT), of_the_title(width, DXGI_FORMAT_R16G16_FLOAT));
        let (depth, vectors) = of_the_title(320);
        let taken = |(depth, vectors): (&_, &_)| {
            let epoch = super::super::INPUT_EPOCH.load(std::sync::atomic::Ordering::Acquire);
            assert!(current_epoch(epoch));
            input_copies(epoch, depth, vectors).expect("copies")
        };
        let of_the_frame = || taken((&depth, &vectors));
        let first = of_the_frame();
        assert!((0..3).all(|_| of_the_frame().id == first.id), "one copy while only the graphics queue reads it");

        let fence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
        first.read_beside(&fence, 1);
        let second = of_the_frame();
        assert_ne!(second.id, first.id, "the compute queue reads the first");
        let turns: Vec<u64> = (0..4).map(|_| of_the_frame().id).collect();
        assert_eq!(turns, [first.id, second.id, first.id, second.id]);

        let title_list = 0x40 as This;
        let send = |copies: &Arc<InputCopies>| {
            pending_inputs(title_list, Some(inputs_for_test(copies.clone(), [320, 180], 1)), 0);
            about_to_submit(host, &[title_list], GRAPHICS);
            let (queue, own) = host.graphics();
            let sent = unsafe { own.GetCompletedValue() } + 1;
            unsafe { queue.Signal(own, sent) }.expect("the title's list");
            sent
        };
        let ended = |sent: u64| unsafe { host.graphics().1.GetCompletedValue() } >= sent;
        let until_ended = |sent: u64| {
            let since = Instant::now();
            while !ended(sent) {
                assert!(since.elapsed() < Duration::from_secs(20), "the graphics queue goes on");
                std::thread::sleep(Duration::from_micros(200));
            }
        };
        until_ended(send(&second));
        assert_eq!(WAITED.load(Relaxed), 0, "nothing reads the second copy");
        let sent = send(&first);
        assert_eq!(WAITED.load(Relaxed), 1);
        std::thread::sleep(Duration::from_millis(50));
        assert!(!ended(sent), "the title's list ran while the first copy was still read");
        unsafe { fence.Signal(1) }.expect("the compute queue is done");
        until_ended(sent);
        until_ended(send(&first));
        assert_eq!(WAITED.load(Relaxed), 1, "a copy is waited for once");

        let (wider, wide) = of_the_title(640);
        let resized: Vec<u64> = (0..4).map(|_| taken((&wider, &wide)).id).collect();
        assert!(resized[0] > second.id && resized[1] > resized[0], "both are made again for another size");
        assert_eq!(resized[2..], resized[..2]);

        forget_inputs();
        assert!(held(&COPIES).last.is_none() && held(&COPIES).other.is_none());
        assert!((0..2).map(|_| of_the_frame().id).all(|id| id == resized[1] + 1), "one copy again");
    }
}
