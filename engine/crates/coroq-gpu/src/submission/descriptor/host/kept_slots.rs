// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicPtr, Ordering};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::Interface;

use crate::memory::direct_slab::DirectLease;

pub(crate) fn lean() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_SLOT_KEEP_LEAN").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "view heaps: a slot given the resource it keeps already {} (COROQ_SLOT_KEEP_LEAN)",
            if on { "is only read" } else { "is swapped as any other write" }
        );
        on
    })
}

#[derive(Clone)]
pub(crate) struct KeptResource {
    pub(crate) resource: ID3D12Resource,
    pub(crate) direct_lease: Option<Arc<DirectLease>>,
}

unsafe impl Send for KeptResource {}

impl KeptResource {
    pub(crate) fn new(resource: ID3D12Resource, direct_lease: Option<Arc<DirectLease>>) -> Self {
        Self { resource, direct_lease }
    }

    pub(crate) fn key(&self) -> usize {
        self.direct_lease
            .as_ref()
            .map_or_else(|| self.resource.as_raw() as usize, |lease| Arc::as_ptr(lease) as usize)
    }

    pub(crate) fn retire(self) {
        if self.direct_lease.is_some() {
            crate::host::retire(self);
        } else {
            crate::host::retire(self.resource);
        }
    }

    pub(crate) fn retire_sent(self) {
        if self.direct_lease.is_some() {
            crate::host::retire_sent(self);
        } else {
            crate::host::retire_sent(self.resource);
        }
    }
}

fn lease_raw(lease: Option<&Arc<DirectLease>>) -> *const DirectLease {
    lease.map_or(std::ptr::null(), Arc::as_ptr)
}

#[derive(Default)]
pub(crate) struct KeptSlot(AtomicPtr<c_void>, AtomicPtr<DirectLease>);

unsafe impl Send for KeptSlot {}
unsafe impl Sync for KeptSlot {}

impl KeptSlot {
    pub(crate) fn replace(&self, resource: Option<ID3D12Resource>) -> Option<KeptResource> {
        self.replace_with(resource, None)
    }

    pub(crate) fn replace_with(&self, resource: Option<ID3D12Resource>, lease: Option<Arc<DirectLease>>) -> Option<KeptResource> {
        if resource.is_none() && lean() && self.0.load(Ordering::Acquire).is_null() {
            return None;
        }
        let lease = lease.filter(|_| resource.is_some());
        let new = resource.map_or(std::ptr::null_mut(), Interface::into_raw);
        let new_lease = lease.map_or(std::ptr::null_mut(), |l| Arc::into_raw(l).cast_mut());
        let old_lease = self.1.swap(new_lease, Ordering::AcqRel);
        let old = self.0.swap(new, Ordering::AcqRel);
        Self::displaced(old, old_lease)
    }

    pub(crate) fn show_with(&self, resource: &ID3D12Resource, lease: Option<&Arc<DirectLease>>) -> Option<KeptResource> {
        let raw = resource.as_raw();
        if lean() && self.0.load(Ordering::Acquire) == raw && self.1.load(Ordering::Acquire).cast_const() == lease_raw(lease) {
            return None;
        }
        let new_lease = lease.map_or(std::ptr::null_mut(), |l| Arc::into_raw(l.clone()).cast_mut());
        let old_lease = self.1.swap(new_lease, Ordering::AcqRel);
        let old = self.0.swap(resource.clone().into_raw(), Ordering::AcqRel);
        Self::displaced(old, old_lease)
    }

    fn displaced(old: *mut c_void, old_lease: *mut DirectLease) -> Option<KeptResource> {
        let lease = (!old_lease.is_null()).then(|| unsafe { Arc::from_raw(old_lease.cast_const()) });
        if old.is_null() {
            drop(lease);
            return None;
        }
        Some(KeptResource::new(unsafe { ID3D12Resource::from_raw(old) }, lease))
    }

    pub(crate) fn take(&self) -> Option<KeptResource> {
        self.replace(None)
    }

    pub(crate) fn keeps(&self, raw: *mut c_void) -> bool {
        !raw.is_null() && self.0.load(Ordering::Acquire) == raw
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn keeps_with(&self, resource: &ID3D12Resource, lease: Option<&Arc<DirectLease>>) -> bool {
        self.keeps(resource.as_raw()) && self.1.load(Ordering::Acquire).cast_const() == lease_raw(lease)
    }

    pub(crate) fn is_some(&self) -> bool {
        !self.0.load(Ordering::Acquire).is_null()
    }

    pub(crate) fn raw(&self) -> usize {
        self.0.load(Ordering::Acquire) as usize
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn cloned(&self) -> Option<ID3D12Resource> {
        let raw = self.0.load(Ordering::Acquire);
        if raw.is_null() {
            return None;
        }
        unsafe { ID3D12Resource::from_raw_borrowed(&raw) }.cloned()
    }
}

pub(crate) fn showing<T>(
    kept: &[KeptSlot],
    copies: &crate::host::FastMap<usize, T>,
) -> impl Iterator<Item = (u32, *mut c_void)> {
    kept.iter()
        .enumerate()
        .map(|(index, slot)| (index as u32, slot.0.load(Ordering::Acquire)))
        .filter(|(_, copy)| !copy.is_null() && copies.contains_key(&(*copy as usize)))
}

impl Drop for KeptSlot {
    fn drop(&mut self) {
        let raw = std::mem::replace(self.0.get_mut(), std::ptr::null_mut());
        if !raw.is_null() {
            drop(unsafe { ID3D12Resource::from_raw(raw) });
        }
        let lease = std::mem::replace(self.1.get_mut(), std::ptr::null_mut());
        if !lease.is_null() {
            drop(unsafe { Arc::from_raw(lease.cast_const()) });
        }
    }
}

impl super::super::dynamic_slots::Parked<KeptResource> for KeptSlot {
    fn take_parked(&self) -> Option<KeptResource> {
        self.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_slots_that_show_a_copy_looked_for_are_found() {
        let slot = |copy: usize| KeptSlot(AtomicPtr::new(copy as *mut c_void), AtomicPtr::default());
        let kept = std::mem::ManuallyDrop::new([slot(0x10), slot(0), slot(0x30), slot(0x10)]);
        let copies = [(0x10, 1), (0x40, 1)].into_iter().collect();
        let found: Vec<_> = showing(&*kept, &copies).map(|(index, copy)| (index, copy as usize)).collect();
        assert_eq!(found, [(0, 0x10), (3, 0x10)]);
    }
}
