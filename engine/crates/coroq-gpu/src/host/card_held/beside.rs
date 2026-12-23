// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::*;

const SIZE: u64 = 1 << 16;

pub(in crate::host) struct Beside([One; 2]);

struct One {
    kind: &'static str,
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    list: ID3D12GraphicsCommandList,
    _behind: (ID3D12CommandAllocator, ID3D12Resource, [ID3D12DescriptorHeap; 2]),
    sent: u64,
    at: Option<u64>,
}

unsafe impl Send for One {}

impl Beside {
    pub(in crate::host) fn new(device: &ID3D12Device) -> windows::core::Result<Beside> {
        Ok(Beside([
            One::new(device, D3D12_COMMAND_LIST_TYPE_DIRECT, "graphics")?,
            One::new(device, D3D12_COMMAND_LIST_TYPE_COMPUTE, "compute")?,
        ]))
    }

    pub(in crate::host) fn send(&mut self, now: u64) -> bool {
        let mut given = false;
        for one in self.0.iter_mut().filter(|one| one.at.is_none()) {
            match one.send(now) {
                Ok(()) => given = true,
                Err(e) => {
                    tracing::warn!(target: "coroq_gpu::host", error = %e, "card held: no work was given to a {} queue beside", one.kind);
                }
            }
        }
        given
    }

    pub(in crate::host) fn pass(&mut self, now: u64) -> Vec<String> {
        self.0.iter_mut().filter_map(|one| Some((one.kind, one.done(now)?))).map(|(kind, us)| said(kind, us)).collect()
    }

    pub(in crate::host) fn any(&self) -> bool {
        self.0.iter().any(|one| one.at.is_some())
    }

    #[cfg(test)]
    pub(in crate::host) fn given(&self) -> [u64; 2] {
        self.0.each_ref().map(|one| one.sent)
    }
}

fn said(kind: &str, us: u64) -> String {
    format!(
        "card held: a {kind} queue of the same priority that shows nothing, given a small work then, had done it after {:.1} ms",
        super::ms(us)
    )
}

impl One {
    fn new(device: &ID3D12Device, kind: D3D12_COMMAND_LIST_TYPE, name: &'static str) -> windows::core::Result<One> {
        unsafe {
            let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: kind,
                Priority: D3D12_COMMAND_QUEUE_PRIORITY_HIGH.0,
                ..Default::default()
            })?;
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let mut buffer = None::<ID3D12Resource>;
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: SIZE,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut buffer,
            )?;
            let buffer = buffer.ok_or_else(windows::core::Error::empty)?;
            let heaps = [D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, D3D12_DESCRIPTOR_HEAP_FLAG_NONE].map(|flags| {
                device.CreateDescriptorHeap::<ID3D12DescriptorHeap>(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 1,
                    Flags: flags,
                    NodeMask: 0,
                })
            });
            let [seen, own] = heaps;
            let (seen, own) = (seen?, own?);
            let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_R32_TYPELESS,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV {
                        NumElements: (SIZE / 4) as u32,
                        Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                        ..Default::default()
                    },
                },
            };
            for heap in [&seen, &own] {
                device.CreateUnorderedAccessView(&buffer, None, Some(&view), heap.GetCPUDescriptorHandleForHeapStart());
            }
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind)?;
            let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, kind, &allocator, None)?;
            list.SetDescriptorHeaps(&[Some(seen.clone())]);
            list.ResourceBarrier(&[transition(&buffer, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            list.ClearUnorderedAccessViewUint(
                seen.GetGPUDescriptorHandleForHeapStart(),
                own.GetCPUDescriptorHandleForHeapStart(),
                &buffer,
                &[0; 4],
                &[],
            );
            list.Close()?;
            Ok(One { kind: name, queue, fence, list, _behind: (allocator, buffer, [seen, own]), sent: 0, at: None })
        }
    }

    fn send(&mut self, now: u64) -> windows::core::Result<()> {
        unsafe {
            self.queue.ExecuteCommandLists(&[Some(self.list.cast()?)]);
            self.queue.Signal(&self.fence, self.sent + 1)?;
        }
        self.sent += 1;
        self.at = Some(now);
        Ok(())
    }

    fn done(&mut self, now: u64) -> Option<u64> {
        let at = self.at.filter(|_| unsafe { self.fence.GetCompletedValue() } >= self.sent)?;
        self.at = None;
        Some(now.saturating_sub(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    #[test]
    fn both_queues_beside_do_their_work_and_say_so_once() {
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), "both_queues_beside_do_their_work_and_say_so_once", true);
        }
        crate::host::install_warp();
        let mut beside = Beside::new(&crate::host::host().expect("the host").device).expect("two queues");
        assert!(!beside.any() && beside.pass(1_000).is_empty());
        for round in 0..40u64 {
            let at = round * 100_000;
            beside.send(at);
            assert!(beside.any());
            let mut said = Vec::new();
            let started = std::time::Instant::now();
            while said.len() < 2 {
                assert!(started.elapsed() < std::time::Duration::from_secs(20), "{said:?}");
                said.extend(beside.pass(at + 2_300));
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            said.sort();
            assert_eq!(said, ["compute", "graphics"].map(|kind| super::said(kind, 2_300)));
            assert!(!beside.any() && beside.pass(at + 9_000).is_empty());
        }
    }
}
