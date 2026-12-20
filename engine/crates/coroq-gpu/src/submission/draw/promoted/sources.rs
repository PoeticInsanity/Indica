// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::diag::refresh_asks::{Ask, Who};
use crate::host::HostList;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PromotedNull {
    Described,
    Missed,
}

impl PromotedNull {
    #[inline]
    pub(super) fn mark(self, steady_out: &mut bool) {
        if self == Self::Missed {
            *steady_out = false;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PromotedSource {
    Cpu,
    Flight,
    Card,
}

impl PromotedSource {
    pub(super) fn shadow<T>(self, find: impl FnOnce() -> Option<T>) -> Result<Option<T>, ()> {
        match self {
            Self::Cpu => Ok(None),
            Self::Flight => Ok(find()),
            Self::Card => find().map(Some).ok_or(()),
        }
    }
}

pub(super) fn promoted_source(
    address: usize,
    len: usize,
    same_list: bool,
    flights_write: impl FnOnce(usize, usize) -> bool,
) -> PromotedSource {
    if same_list {
        PromotedSource::Card
    } else if flights_write(address, address.saturating_add(len)) {
        PromotedSource::Flight
    } else {
        PromotedSource::Cpu
    }
}

pub(super) fn promoted_mirror_source(list: &HostList, address: u64, len: u64) -> PromotedSource {
    let (address, len) = (address as usize, len as usize);
    promoted_source(address, len, list.defers_gpu_write(address, len), |from, to| {
        crate::host::late() && crate::host::flights_write(from, to)
    })
}

pub(super) fn hold_fed(
    list: &HostList,
    copy: &std::sync::Arc<crate::memory::shadow::Shadow>,
    address: u64,
    len: u64,
    who: Who,
) {
    copy.refresh(list, address, len, Ask::sized(who, len));
}
