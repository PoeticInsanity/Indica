// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

impl HostList {
    pub(crate) fn bump_indirect_epoch(&self) {
        self.indirect_epoch.fetch_add(1, Ordering::Relaxed);
        self.list.notes().constants.a_launch_wrote();
    }

    pub(crate) fn indirect_epoch(&self) -> u64 {
        self.indirect_epoch.load(Ordering::Relaxed)
    }

    pub(crate) fn defers_gpu_write(&self, address: usize, len: usize) -> bool {
        let end = address.saturating_add(len);
        self.deferred().gpu_written.iter().any(|&(from, to)| from < end && address < to)
    }

    #[cfg(test)]
    pub(crate) fn gpu_writes_for_test(&self) -> Vec<(usize, usize)> {
        self.deferred().gpu_written.clone()
    }

    pub(crate) fn card_srv_padded(
        &self,
        shadow: &crate::memory::shadow::Shadow,
        address: u64,
        copy_len: u64,
        need: u64,
    ) -> Option<u64> {
        if need == 0 || need > crate::memory::shadow::ZEROS_LEN || copy_len > need {
            return None;
        }
        if copy_len == 0 {
            return crate::memory::shadow::zeros();
        }
        let (buffer, at) = self.card_constants_reaching(shadow, address, copy_len, need)?;
        Some(unsafe { buffer.GetGPUVirtualAddress() } + at)
    }
}
