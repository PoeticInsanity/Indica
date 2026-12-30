// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::gpu_upload::by_driver;
use super::*;
use crate::memory::host_pools::{Place, place_of};

pub(crate) static MADE: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];

fn copy_flags(pool: Pool, width: u64) -> D3D12_RESOURCE_FLAGS {
    if pool == Pool::Copies { crate::memory::heaps::copy_flags(0, width) } else { D3D12_RESOURCE_FLAG_NONE }
}

static REFUSED_BY_A_LOST_CARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn refused(error: &windows::core::Error, size: u64, what: &'static str) {
    if !worth_saying(&REFUSED_BY_A_LOST_CARD, error.code()) {
        return;
    }
    let after = if super::removal::card_gone(error.code()) { " (the card is lost, said once)" } else { "" };
    tracing::warn!(target: "coroq_gpu::host", error = %error, size, "host buffers: {what}{after}");
}

fn worth_saying(said: &std::sync::atomic::AtomicBool, code: windows::core::HRESULT) -> bool {
    !super::removal::card_gone(code) || !said.swap(true, std::sync::atomic::Ordering::Relaxed)
}

impl Host {
    #[track_caller]
    pub(crate) fn read_back_buffer(&self, pool: Pool, size: u64) -> Option<ID3D12Resource> {
        if let Some(buffer) = crate::memory::heaps::buffer(
            &self.device,
            crate::memory::heaps::Kind::ReadBack,
            pool,
            size,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_FLAG_NONE,
        ) {
            note_buffer("read-back", &buffer, size);
            return Some(buffer);
        }
        crate::diag::objects_made::at("read-back buffer", size);
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_READBACK,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size.max(1),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        let made = unsafe {
            self.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut buffer,
            )
        };
        match made {
            Ok(()) => buffer.inspect(|b| {
                crate::memory::host_pools::committed(pool, &heap, b);
                note_buffer("read-back", b, size);
            }),
            Err(e) => {
                refused(&e, size, "no read-back buffer");
                None
            }
        }
    }

    #[track_caller]
    pub(crate) fn upload_buffer(&self, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        self.upload_with(pool, size, crate::memory::heaps::Wait::Immediate, false)
    }

    #[track_caller]
    pub(crate) fn upload_for_long(&self, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        self.upload_with(pool, size, crate::memory::heaps::Wait::Immediate, super::gpu_upload::may_leave())
    }

    #[track_caller]
    pub(crate) fn upload_unlocked(&self, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        self.upload_with(pool, size, crate::memory::heaps::Wait::Unlocked, false)
    }

    #[track_caller]
    fn upload_with(
        &self,
        pool: Pool,
        size: u64,
        wait: crate::memory::heaps::Wait,
        apart: bool,
    ) -> Option<(ID3D12Resource, *mut u8)> {
        MADE[0].fetch_add(1, Ordering::Relaxed);
        MADE[1].fetch_add(size, Ordering::Relaxed);
        let in_pc = super::gpu_upload::pool_in_pc(pool);
        if !apart
            && super::gpu_upload::shares_heaps(pool)
            && let Some(buffer) = crate::memory::heaps::buffer_with(
                &self.device,
                crate::memory::heaps::Kind::Upload,
                pool,
                size,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                D3D12_RESOURCE_FLAG_NONE,
                wait,
            )
        {
            let mut data = std::ptr::null_mut();
            if unsafe { buffer.Map(0, None, Some(&mut data)) }.is_ok() {
                note_buffer("upload", &buffer, size);
                return Some((buffer, data.cast()));
            }
        }
        crate::diag::objects_made::at("upload buffer", size);
        let in_card = super::gpu_upload::on(&self.device);
        let room = in_card && super::gpu_upload::card_room(size);
        if in_card && !room {
            super::gpu_upload::pressed(size);
        }
        let mut heap = if room { upload_heap(&self.device) } else { pc_upload_heap(in_pc) };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size.max(1),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let make = |heap: &D3D12_HEAP_PROPERTIES| -> windows::core::Result<(ID3D12Resource, *mut u8)> {
            let mut buffer: Option<ID3D12Resource> = None;
            let mut data = std::ptr::null_mut();
            unsafe {
                self.device.CreateCommittedResource(
                    heap,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_GENERIC_READ,
                    None,
                    &mut buffer,
                )?;
                let b = buffer.ok_or_else(windows::core::Error::empty)?;
                b.Map(0, None, Some(&mut data))?;
                Ok((b, data.cast()))
            }
        };
        let mut made = make(&heap);
        if made.is_err() && room {
            super::gpu_upload::fell_back(size);
            heap = pc_upload_heap(in_pc);
            made = make(&heap);
        }
        match made {
            Ok((b, data)) => {
                crate::memory::host_pools::committed_upload(pool, &heap, &b);
                note_buffer("upload", &b, size);
                Some((b, data))
            }
            Err(e) => {
                arc::upload_failed(&self.device);
                refused(&e, size, "no upload buffer");
                None
            }
        }
    }

    #[track_caller]
    pub(crate) fn shared_scratch(&self, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        if let Some(buffer) = crate::memory::heaps::buffer(
            &self.device,
            crate::memory::heaps::Kind::Shared,
            pool,
            size,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ) {
            let mut data = std::ptr::null_mut();
            if unsafe { buffer.Map(0, None, Some(&mut data)) }.is_ok() {
                return Some((buffer, data.cast()));
            }
        }
        self.shared_buffer(pool, size)
    }

    #[track_caller]
    pub(crate) fn shared_buffer(&self, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        crate::diag::objects_made::at("shared buffer", size);
        MADE[2].fetch_add(1, Ordering::Relaxed);
        MADE[3].fetch_add(size, Ordering::Relaxed);
        if pool == Pool::Copies
            && let Some(buffer) = crate::memory::heaps::fresh_buffer(
                &self.device,
                crate::memory::heaps::Kind::Shared,
                pool,
                crate::memory::heaps::CopyProducer::Uploaded,
                size,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            )
        {
            let mut data = std::ptr::null_mut();
            if unsafe { buffer.Map(0, None, Some(&mut data)) }.is_ok() {
                note_buffer("shared, a fresh piece", &buffer, size);
                return Some((buffer, data.cast()));
            }
        }
        let started = std::time::Instant::now();
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size.max(1),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        let mut data = std::ptr::null_mut();
        let made = unsafe {
            self.device
                .CreateCommittedResource(
                    &heap,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_COMMON,
                    None,
                    &mut buffer,
                )
                .and_then(|()| {
                    let b = buffer.as_ref().ok_or_else(windows::core::Error::empty)?;
                    b.Map(0, None, Some(&mut data))
                })
        };
        if pool == Pool::Copies && made.is_ok() {
            crate::host::create_times::note(crate::host::create_times::Kind::CopiesBuffer, started);
            crate::memory::heaps::committed_small(
                crate::memory::heaps::Kind::Shared,
                size,
                started.elapsed().as_micros() as u64,
            );
        }
        match made {
            Ok(()) => Some((
                buffer.inspect(|b| {
                    crate::memory::host_pools::committed(pool, &heap, b);
                    note_buffer("shared", b, size);
                })?,
                data.cast(),
            )),
            Err(e) => {
                refused(&e, size, "no shared buffer");
                None
            }
        }
    }

    #[track_caller]
    pub(crate) fn shared_zeros(&self, pool: Pool, size: u64, named: &'static str) -> Option<(ID3D12Resource, u64)> {
        self.shared_buffer(pool, size).map(|(buffer, data)| zeroed(buffer, data, size, named))
    }

    #[track_caller]
    pub(crate) fn uav_buffer(&self, pool: Pool, size: u64) -> Option<ID3D12Resource> {
        self.uav_buffer_by(pool, size, crate::memory::heaps::CopyProducer::Uploaded)
    }

    #[track_caller]
    pub(crate) fn owned_copy_buffer(&self, size: u64) -> Option<ID3D12Resource> {
        self.uav_buffer_by(Pool::Copies, size, crate::memory::heaps::CopyProducer::Owned)
    }

    #[track_caller]
    fn uav_buffer_by(&self, pool: Pool, size: u64, producer: crate::memory::heaps::CopyProducer) -> Option<ID3D12Resource> {
        crate::diag::objects_made::at("card buffer", size);
        MADE[4].fetch_add(1, Ordering::Relaxed);
        MADE[5].fetch_add(size, Ordering::Relaxed);
        if pool == Pool::Copies
            && let Some(buffer) = crate::memory::heaps::fresh_buffer(
                &self.device,
                crate::memory::heaps::Kind::Card,
                pool,
                producer,
                size,
                D3D12_RESOURCE_STATE_COMMON,
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            )
        {
            note_buffer("unordered access, a fresh piece", &buffer, size);
            return Some(buffer);
        }
        let started = std::time::Instant::now();
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size.max(1),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS | copy_flags(pool, size),
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        let made = unsafe {
            self.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut buffer,
            )
        };
        if pool == Pool::Copies && made.is_ok() {
            crate::host::create_times::note(crate::host::create_times::Kind::CopiesBuffer, started);
            crate::memory::heaps::committed_small(
                crate::memory::heaps::Kind::Card,
                size,
                started.elapsed().as_micros() as u64,
            );
        }
        match made {
            Ok(()) => buffer.inspect(|b| {
                crate::memory::host_pools::committed(pool, &heap, b);
                note_buffer("unordered access", b, size);
            }),
            Err(e) => {
                refused(&e, size, "no unordered-access buffer");
                None
            }
        }
    }

    #[track_caller]
    pub(crate) fn uav_buffer_in_heap(&self, pool: Pool, size: u64, below: u64) -> Option<(ID3D12Resource, ID3D12Heap)> {
        crate::diag::objects_made::at("card buffer", size);
        MADE[4].fetch_add(1, Ordering::Relaxed);
        MADE[5].fetch_add(size, Ordering::Relaxed);
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: below.saturating_add(size).max(1),
            Properties: D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            },
            Alignment: 0,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
        };
        crate::memory::card_budget::required_heap(desc.SizeInBytes);
        let mut heap: Option<ID3D12Heap> = None;
        let made = unsafe { self.device.CreateHeap(&desc, &mut heap) };
        let heap = match made.ok().and(heap) {
            Some(heap) => heap,
            None => {
                tracing::warn!(target: "coroq_gpu::host", size, "host buffers: no heap in the card's memory for an unordered-access buffer");
                return None;
            }
        };
        crate::memory::host_pools::heap(pool, &heap);
        let buffer = self.uav_buffer_from(&heap, below, size)?;
        note_buffer("unordered access, over a heap of its own", &buffer, size);
        Some((buffer, heap))
    }

    #[track_caller]
    pub(crate) fn card_mapped_buffer(&self, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        self.card_mapped_buffer_flags(pool, size, D3D12_RESOURCE_FLAG_NONE)
    }

    #[track_caller]
    pub(crate) fn table_buffer(&self, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        if !super::gpu_upload::tables_in_card() {
            return None;
        }
        by_driver::tables::table(self, size).or_else(|| self.card_mapped_buffer(Pool::Bind, size))
    }

    pub(crate) fn card_mapped_uav_buffer(&self, pool: Pool, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        if let Some((buffer, data)) = crate::memory::heaps::card_mapped_piece(&self.device, pool, size) {
            note_buffer("mapped in the card's memory, a piece of a shared heap", &buffer, size);
            return Some((buffer, data));
        }
        self.card_mapped_buffer_flags(pool, size, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS | copy_flags(pool, size))
    }

    pub(crate) fn direct_slab_buffer(&self, size: u64) -> Option<(ID3D12Resource, *mut u8)> {
        if !super::gpu_upload::card_mapped() || !super::gpu_upload::card_room(size) {
            return None;
        }
        let heap = super::gpu_upload::mapped_heap();
        let mut buffer: Option<ID3D12Resource> = None;
        let mut data = std::ptr::null_mut();
        let made = unsafe {
            match self.device10() {
                Some(device) => {
                    let desc = D3D12_RESOURCE_DESC1 {
                        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                        Width: size.max(1),
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                        ..Default::default()
                    };
                    device.CreateCommittedResource3(
                        &heap,
                        D3D12_HEAP_FLAG_NONE,
                        &desc,
                        D3D12_BARRIER_LAYOUT_UNDEFINED,
                        None,
                        None::<&ID3D12ProtectedResourceSession>,
                        None,
                        &mut buffer,
                    )
                }
                None => {
                    let desc = D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                        Width: size.max(1),
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                        ..Default::default()
                    };
                    self.device.CreateCommittedResource(
                        &heap,
                        D3D12_HEAP_FLAG_NONE,
                        &desc,
                        D3D12_RESOURCE_STATE_COMMON,
                        None,
                        &mut buffer,
                    )
                }
            }
            .and_then(|()| {
                let b = buffer.as_ref().ok_or_else(windows::core::Error::empty)?;
                b.Map(0, None, Some(&mut data))
            })
        };
        match made {
            Ok(()) => {
                crate::diag::objects_made::at("card-mapped buffer", size);
                let buffer = buffer?;
                crate::memory::host_pools::committed(Pool::Copies, &heap, &buffer);
                note_buffer("small copies packed in card memory the CPU maps", &buffer, size);
                Some((buffer, data.cast()))
            }
            Err(e) => {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| {
                    tracing::warn!(
                        target: "coroq_gpu::host",
                        error = %e,
                        size,
                        "host buffers: no shared buffer for small copies in card memory the CPU maps, a buffer of \
                         their own each instead (said once)"
                    );
                });
                None
            }
        }
    }

    fn card_mapped_buffer_flags(
        &self,
        pool: Pool,
        size: u64,
        flags: D3D12_RESOURCE_FLAGS,
    ) -> Option<(ID3D12Resource, *mut u8)> {
        if !super::gpu_upload::card_mapped() || !super::gpu_upload::card_room(size) {
            return None;
        }
        let started = std::time::Instant::now();
        let heap = super::gpu_upload::mapped_heap();
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size.max(1),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        let mut data = std::ptr::null_mut();
        let made = unsafe {
            self.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer)
                .and_then(|()| {
                    let b = buffer.as_ref().ok_or_else(windows::core::Error::empty)?;
                    b.Map(0, None, Some(&mut data))
                })
        };
        if pool == Pool::Copies && made.is_ok() {
            crate::host::create_times::note(crate::host::create_times::Kind::CopiesBuffer, started);
        }
        match made {
            Ok(()) => {
                crate::diag::objects_made::at("card-mapped buffer", size);
                let buffer = buffer?;
                crate::memory::host_pools::committed(pool, &heap, &buffer);
                note_buffer("mapped in the card's memory", &buffer, size);
                Some((buffer, data.cast()))
            }
            Err(e) => {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| {
                    tracing::warn!(
                        target: "coroq_gpu::host",
                        error = %e,
                        size,
                        "host buffers: no buffer in card memory the CPU maps, the PC's memory instead (said once)"
                    );
                });
                None
            }
        }
    }

    #[track_caller]
    pub(crate) fn uav_buffer_in_mapped_heap(
        &self,
        pool: Pool,
        size: u64,
        below: u64,
    ) -> Option<(ID3D12Resource, ID3D12Heap, *mut u8)> {
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: below.saturating_add(size).max(1),
            Properties: super::gpu_upload::mapped_heap(),
            Alignment: 0,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
        };
        let (heap, place) = if by_driver::chosen() {
            (by_driver::heap(&self.device, desc.SizeInBytes), Place::Card)
        } else {
            let mut heap: Option<ID3D12Heap> = None;
            let made = unsafe { self.device.CreateHeap(&desc, &mut heap) };
            (made.ok().and(heap), place_of(&desc.Properties))
        };
        let Some(heap) = heap else {
            tracing::warn!(
                target: "coroq_gpu::host",
                size,
                "host buffers: no heap in card memory the CPU maps for an unordered-access buffer, the card's own memory instead"
            );
            return None;
        };
        let buffer = self.uav_buffer_from(&heap, below, size)?;
        let read = D3D12_RANGE::default();
        let mut data: *mut std::ffi::c_void = std::ptr::null_mut();
        if unsafe { buffer.Map(0, Some(&raw const read), Some(&mut data)) }.is_err() || data.is_null() {
            tracing::warn!(
                target: "coroq_gpu::host",
                size,
                "host buffers: a buffer in card memory the CPU maps could not be mapped, the card's own memory instead"
            );
            return None;
        }
        super::fence_state::card_memory_mapped(data as usize, size as usize);
        crate::diag::objects_made::at("card buffer", size);
        MADE[4].fetch_add(1, Ordering::Relaxed);
        MADE[5].fetch_add(size, Ordering::Relaxed);
        crate::memory::card_budget::required_heap(desc.SizeInBytes);
        crate::memory::host_pools::heap_at(pool, &heap, place);
        note_buffer("unordered access, over a heap of its own the CPU maps", &buffer, size);
        Some((buffer, heap, data.cast()))
    }

    pub(crate) fn uav_buffer_from(&self, heap: &ID3D12Heap, from: u64, size: u64) -> Option<ID3D12Resource> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size.max(1),
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut buffer: Option<ID3D12Resource> = None;
        let made =
            unsafe { self.device.CreatePlacedResource(heap, from, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer) };
        match made {
            Ok(()) => buffer,
            Err(e) => {
                tracing::warn!(target: "coroq_gpu::host", error = %e, from, size, "host buffers: no unordered-access buffer placed in its heap");
                None
            }
        }
    }
}

fn zeroed(buffer: ID3D12Resource, data: *mut u8, size: u64, named: &'static str) -> (ID3D12Resource, u64) {
    unsafe { std::ptr::write_bytes(data, 0, size as usize) };
    super::name(&buffer, || named.into());
    let gpu = unsafe { buffer.GetGPUVirtualAddress() };
    (buffer, gpu)
}

pub(crate) fn upload_heap(device: &ID3D12Device) -> D3D12_HEAP_PROPERTIES {
    if super::gpu_upload::on(device) {
        D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_GPU_UPLOAD, ..Default::default() }
    } else {
        pc_upload_heap(super::gpu_upload::in_pc())
    }
}

pub(crate) fn pc_upload_heap(cached: bool) -> D3D12_HEAP_PROPERTIES {
    if cached {
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        }
    } else {
        D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() }
    }
}

static FILL_WAYS: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];
pub(crate) const FILL_ON_CPU: usize = 0;
pub(crate) const FILL_WAITED: usize = 1;

pub(crate) fn fill_way(how: usize) {
    fill_ways(how, 1);
}

pub(crate) fn fill_ways(how: usize, times: u64) {
    FILL_WAYS[how].fetch_add(times, Ordering::Relaxed);
}

pub(crate) fn fill_line() {
    static SINCE: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut since = SINCE.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    let from = *since.get_or_insert(now);
    if now - from < std::time::Duration::from_secs(30) {
        return;
    }
    *since = Some(now);
    let [cpu, waited] = FILL_WAYS.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    tracing::info!(
        target: "coroq_gpu::host",
        "scratch fills over the last {:.0} s: on the CPU={cpu} waited={waited}{}; {}",
        (now - from).as_secs_f64(),
        super::deferred::fills_line(),
        super::scratch::copy_sources(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_card_refuses_buffers_in_one_line_and_leaves_the_rest_of_the_log() {
        use windows::Win32::Foundation::E_OUTOFMEMORY;
        use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};
        let said = std::sync::atomic::AtomicBool::new(false);
        assert!(worth_saying(&said, E_OUTOFMEMORY));
        assert!(worth_saying(&said, DXGI_ERROR_DEVICE_REMOVED));
        for code in [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_RESET] {
            assert!(!worth_saying(&said, code), "{code:?}");
        }
        assert!(worth_saying(&said, E_OUTOFMEMORY), "a refusal for want of memory is still said each time");
    }

    #[test]
    fn a_buffer_of_zeros_is_one_whatever_its_memory_held() {
        const SIZE: u64 = 64 << 10;
        let _one = software_device_alone();
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: SIZE,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut data = std::ptr::null_mut();
        let buffer = unsafe {
            let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
            let warp: IDXGIAdapter1 = factory.EnumWarpAdapter().expect("WARP");
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(&warp, D3D_FEATURE_LEVEL_12_0, &mut device).expect("WARP device");
            let mut buffer: Option<ID3D12Resource> = None;
            device
                .unwrap()
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut buffer)
                .expect("a buffer");
            let buffer = buffer.unwrap();
            buffer.Map(0, None, Some(&mut data)).expect("mapped");
            std::ptr::write_bytes(data.cast::<u8>(), 0xA5, SIZE as usize);
            buffer
        };
        let (_buffer, gpu) = zeroed(buffer, data.cast(), SIZE, "zeros");
        assert_ne!(gpu, 0);
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), SIZE as usize) };
        assert!(bytes.iter().all(|&b| b == 0));
    }
}
