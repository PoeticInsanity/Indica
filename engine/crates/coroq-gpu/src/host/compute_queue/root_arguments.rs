// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::{D3D12_GPU_DESCRIPTOR_HANDLE, ID3D12GraphicsCommandList};

use super::deferred_record::{Arg, Pipe};

const SRV: u8 = Arg::Srv as u8;
const CBV: u8 = Arg::Cbv as u8;
const TABLE: u8 = Arg::Table as u8;
const CONSTANTS: u8 = TABLE + 1;

#[derive(Default)]
pub(crate) struct RootArguments {
    words: Vec<u64>,
    count: usize,
    tables: bool,
}

#[inline]
fn head(kind: u8, param: u32, at: u32, count: usize) -> u64 {
    debug_assert!(param < 1 << 24 && at < 1 << 16 && count < 1 << 16);
    u64::from(kind) | u64::from(param) << 8 | u64::from(at) << 32 | (count as u64) << 48
}

impl RootArguments {
    #[inline]
    pub(crate) fn view(&mut self, kind: Arg, param: u32, value: u64) {
        self.words.extend_from_slice(&[head(kind as u8, param, 0, 0), value]);
        self.count += 1;
        self.tables |= kind == Arg::Table;
    }

    pub(crate) fn constants(&mut self, param: u32, values: &[u32], at: u32) {
        self.words.push(head(CONSTANTS, param, at, values.len()));
        self.words.extend(values.chunks(2).map(|two| u64::from(two[0]) | two.get(1).map_or(0, |&high| u64::from(high) << 32)));
        self.count += 1;
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(crate) fn clear(&mut self) {
        self.words.clear();
        (self.count, self.tables) = (0, false);
    }

    pub(super) fn words(&self) -> &[u64] {
        &self.words
    }

    pub(super) fn count(&self) -> usize {
        self.count
    }

    pub(super) fn tables(&self) -> bool {
        self.tables
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Told {
    pub(super) tables: u64,
    pub(super) views: u64,
    pub(super) constants: u64,
}

pub(super) fn told(words: &[u64]) -> Told {
    let mut told = Told::default();
    let mut rest = words;
    while let [head, after @ ..] = rest {
        let count = (head >> 48) as usize;
        let taken = match *head as u8 {
            CONSTANTS => {
                told.constants += count as u64;
                count.div_ceil(2)
            }
            TABLE => {
                told.tables += 1;
                1
            }
            _ => {
                told.views += 1;
                1
            }
        };
        rest = after.get(taken..).unwrap_or_default();
    }
    told
}

pub(super) enum Argument<'a> {
    View(Arg, u32, u64),
    Constants(u32, u32, &'a [u32]),
}

pub(super) fn each<'a>(words: &'a [u64], mut each: impl FnMut(Argument<'a>)) {
    let mut rest = words;
    while let [head, after @ ..] = rest {
        let (kind, param) = (*head as u8, (head >> 8) as u32 & 0xFF_FFFF);
        if kind == CONSTANTS {
            let (at, count) = ((head >> 32) as u32 & 0xFFFF, (head >> 48) as usize);
            let (values, next) = after.split_at(count.div_ceil(2));
            each(Argument::Constants(param, at, unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), count) }));
            rest = next;
            continue;
        }
        let [value, next @ ..] = after else { return };
        let kind = match kind {
            TABLE => Arg::Table,
            SRV => Arg::Srv,
            CBV => Arg::Cbv,
            _ => Arg::Uav,
        };
        each(Argument::View(kind, param, *value));
        rest = next;
    }
}

pub(super) fn set(l: &ID3D12GraphicsCommandList, compute: bool, kind: Arg, param: u32, value: u64) {
    let table = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: value };
    unsafe {
        match (kind, compute) {
            (Arg::Table, true) => l.SetComputeRootDescriptorTable(param, table),
            (Arg::Table, false) => l.SetGraphicsRootDescriptorTable(param, table),
            (Arg::Srv, true) => l.SetComputeRootShaderResourceView(param, value),
            (Arg::Srv, false) => l.SetGraphicsRootShaderResourceView(param, value),
            (Arg::Cbv, true) => l.SetComputeRootConstantBufferView(param, value),
            (Arg::Cbv, false) => l.SetGraphicsRootConstantBufferView(param, value),
            (Arg::Uav, true) => l.SetComputeRootUnorderedAccessView(param, value),
            (Arg::Uav, false) => l.SetGraphicsRootUnorderedAccessView(param, value),
        }
    }
}

pub(super) fn issue(words: &[u64], pipe: Pipe, l: &ID3D12GraphicsCommandList) {
    let compute = pipe == Pipe::Compute;
    each(words, |argument| match argument {
        Argument::View(kind, param, value) => set(l, compute, kind, param, value),
        Argument::Constants(param, at, values) => unsafe {
            if compute {
                l.SetComputeRoot32BitConstants(param, values.len() as u32, values.as_ptr().cast(), at);
            } else {
                l.SetGraphicsRoot32BitConstants(param, values.len() as u32, values.as_ptr().cast(), at);
            }
        },
    });
}
