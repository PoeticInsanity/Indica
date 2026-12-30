// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};

use super::strands::stores;
use crate::diag::turns::Turns;
use crate::host::Host;
use crate::host::scatter::{Row, Scatter, rows};
use crate::memory::shadow::Shadow;
use crate::presentation::middle_image;
use crate::submission::barriers::card_writes::{Before, finish};

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_WRITES_AT_ONCE";
const ENOUGH: usize = if cfg!(test) { 1 } else { 32 };

static PASS: OnceLock<Option<Pass>> = OnceLock::new();
static WRITTEN: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) type Onto = (Arc<Shadow>, Vec<(u64, usize, usize)>);

struct Pass(Scatter);

unsafe impl Send for Pass {}
unsafe impl Sync for Pass {}

fn pass() -> Option<&'static Scatter> {
    static ASKED: AtomicBool = AtomicBool::new(false);
    fn make() {
        let made = |host: &'static Host| {
            let refused = |e: &windows::core::Error| {
                tracing::warn!(target: "coroq_gpu::host", "the image in the middle: what moves is copied place by place ({e}, {SWITCH})");
            };
            Scatter::make(&host.device).inspect_err(refused).ok().map(Pass)
        };
        _ = PASS.set(crate::host::host().and_then(made));
    }
    if !ASKED.swap(true, Relaxed) {
        let aside = || std::thread::Builder::new().name("coroq-middle-writes".into()).spawn(make);
        if cfg!(test) || aside().is_err() {
            make();
        }
    }
    PASS.get()?.as_ref().map(|Pass(pass)| pass)
}

fn wanted() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(SWITCH)) && TURNS.on()
}

pub(super) struct Together {
    pass: &'static Scatter,
    rows: Vec<Row>,
    each: Vec<Option<[u32; 2]>>,
}

fn laid_out(places: &[(u64, usize, usize)], all: &mut Vec<Row>) -> Option<[u32; 2]> {
    let first = all.len();
    let fits = places.iter().all(|&(to, from, len)| rows(to, from as u64, len as u64, all));
    all[first..].sort_by_key(|row| row.dst);
    let apart = |two: &[Row]| two[0].dst + two[0].len <= two[1].dst;
    if !fits || !all[first..].windows(2).all(apart) {
        all.truncate(first);
        return None;
    }
    Some([first as u32, (all.len() - first) as u32])
}

impl Together {
    pub(super) fn of(onto: &[Onto]) -> Option<Together> {
        let pass = wanted().then(pass).flatten()?;
        let mut all = Vec::new();
        let mut laid = |(copy, places): &Onto| {
            let takes = places.len() >= ENOUGH && stores(&copy.buffer);
            takes.then(|| laid_out(places, &mut all)).flatten()
        };
        let each: Vec<_> = onto.iter().map(&mut laid).collect();
        let alone = onto.iter().zip(&each).filter(|(_, rows)| rows.is_none()).map(|((_, places), _)| places.len() as u64);
        WRITTEN[2].fetch_add(alone.sum(), Relaxed);
        (!all.is_empty()).then_some(Together { pass, rows: all, each })
    }

    pub(super) fn writes(&self, n: usize) -> bool {
        self.each[n].is_some()
    }

    pub(super) fn len(&self) -> usize {
        size_of_val(&self.rows[..])
    }

    pub(super) fn is_told(&self, to: *mut u8) {
        unsafe { to.copy_from_nonoverlapping(self.rows.as_ptr().cast(), self.len()) };
    }

    pub(super) fn record(&self, list: &ID3D12GraphicsCommandList, onto: &[Onto], told: &ID3D12Resource, table: u64) {
        finish(list, Before::Compute);
        let table = unsafe { told.GetGPUVirtualAddress() } + table;
        for ((copy, _), rows) in onto.iter().zip(&self.each) {
            let Some([first, many]) = *rows else { continue };
            unsafe { self.pass.record(list, &copy.buffer, table, &[(told, first, many)]) };
            WRITTEN[0].fetch_add(1, Relaxed);
        }
        WRITTEN[1].fetch_add(self.rows.len() as u64, Relaxed);
    }
}

pub(super) fn taken(images: u64) -> String {
    match WRITTEN.each_ref().map(|count| count.swap(0, Relaxed)) {
        [0, ..] => String::new(),
        all => {
            let [launches, places, alone] = all.map(|count| count as f64 / images.max(1) as f64);
            format!("; {places:.0} places an image written by {launches:.1} launches and {alone:.0} copied one by one ({SWITCH})")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_is_a_row_and_one_too_far_or_over_another_leaves_them_all_to_copies() {
        let mut all = vec![Row { dst: 1, src: 2, len: 4, pad: 0 }];
        let row = |dst, src, len| Row { dst, src, len, pad: 0 };
        assert_eq!(laid_out(&[(0x4000, 64, 4100), (0x100, 0, 64)], &mut all), Some([1, 3]));
        assert_eq!(all[1..], [row(0x100, 0, 64), row(0x4000, 64, 4096), row(0x5000, 4160, 4)]);
        assert_eq!(laid_out(&[(0x100, 0, 64), (1 << 32, 64, 16)], &mut all), None);
        assert_eq!(laid_out(&[(0x100, 0, 64), (0x13c, 64, 16)], &mut all), None);
        assert_eq!(all.len(), 4, "nothing of them is left behind");
    }
}
