// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE, ID3D12CommandAllocator, ID3D12Fence, ID3D12GraphicsCommandList,
};

use super::{Clock, OwnQueue};
use crate::host::Host;
use crate::host::frame_time::Origin;

struct List {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    sent: u64,
}

impl List {
    fn new(host: &Host, kind: D3D12_COMMAND_LIST_TYPE) -> windows::core::Result<List> {
        unsafe {
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind)?;
            let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, kind, &allocator, None)?;
            list.Close()?;
            Ok(List { allocator, list, sent: 0 })
        }
    }
}

pub(crate) struct Lane {
    of: (&'static str, Origin),
    lists: Vec<List>,
    clock: Option<Clock>,
}

impl Lane {
    pub(crate) const fn new(of: &'static str, origin: Origin) -> Lane {
        Lane { of: (of, origin), lists: Vec::new(), clock: None }
    }

    pub(crate) fn run(
        &mut self,
        host: &Host,
        queue: &OwnQueue,
        after: &[(&ID3D12Fence, u64)],
        (fence, then): (&ID3D12Fence, u64),
        record: impl FnOnce(&ID3D12GraphicsCommandList),
    ) -> windows::core::Result<Option<f64>> {
        if self.clock.is_none() && self.lists.is_empty() {
            self.clock = Clock::new(host, queue, self.of);
        }
        let finished = unsafe { fence.GetCompletedValue() };
        let at = match self.lists.iter().position(|own| own.sent <= finished) {
            Some(at) => at,
            None => {
                self.lists.push(List::new(host, queue.kind)?);
                self.lists.len() - 1
            }
        };
        let own = &mut self.lists[at];
        let took = self.clock.as_mut().filter(|_| own.sent != 0).and_then(|clock| clock.read(queue, at));
        unsafe {
            own.allocator.Reset()?;
            own.list.Reset(&own.allocator, None)?;
        }
        if let Some(clock) = &self.clock {
            clock.start(&own.list, at);
        }
        record(&own.list);
        if let Some(clock) = &self.clock {
            clock.end(&own.list, at);
        }
        unsafe { own.list.Close()? };
        queue.run(&own.list, after, (fence, then))?;
        own.sent = then;
        if let Some(clock) = &mut self.clock {
            clock.sent(queue, at);
        }
        Ok(took)
    }

    #[cfg(test)]
    pub(crate) fn clock(&mut self) -> Option<&mut Clock> {
        self.clock.as_mut()
    }
}
