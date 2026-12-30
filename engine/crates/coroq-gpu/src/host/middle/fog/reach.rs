// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use super::super::carried::Tally;
use super::super::lock;
use super::Of;
use crate::memory::host_pools::Pool;

const WORD: u64 = 4;
const LOOKS_EVERY: u32 = 512;
const NOT_READ: u32 = u32::MAX;

struct Told {
    onto: ID3D12Resource,
    at: usize,
    said: Mutex<Said>,
}

unsafe impl Send for Told {}
unsafe impl Sync for Told {}

impl Told {
    fn new() -> Option<Told> {
        let onto = crate::host::host()?.read_back_buffer(Pool::ReadBack, WORD)?;
        let mut at = std::ptr::null_mut();
        unsafe { onto.Map(0, None, Some(&mut at)) }.ok()?;
        unsafe { at.cast::<u32>().write_volatile(NOT_READ) };
        Some(Told { onto, at: at as usize, said: Mutex::new(Said::NOTHING) })
    }

    fn now(&self) -> u32 {
        unsafe { (self.at as *const u32).read_volatile() }
    }
}

struct Said {
    launches: u32,
    reach: Option<f32>,
}

impl Said {
    const NOTHING: Said = Said { launches: 0, reach: None };

    fn line(&mut self, read: u32) -> Option<String> {
        let reach = Some(read).filter(|&read| read != NOT_READ).map(|read| f32::from_bits(read).round())?;
        let before = self.reach.replace(reach);
        match before {
            None => Some(format!("the fog: the title's volume reaches {reach} m from the camera")),
            Some(before) if before.to_bits() == reach.to_bits() => None,
            Some(before) => Some(format!("the fog: the title's volume now reaches {reach} m from the camera, and no longer {before} m")),
        }
    }

    fn looks_again(&mut self) -> bool {
        self.launches = self.launches.wrapping_add(1);
        self.reach.is_none() || self.launches.is_multiple_of(LOOKS_EVERY)
    }
}

static TOLD: OnceLock<Option<Told>> = OnceLock::new();

pub(super) fn tally(of: Of, from: u64) -> Option<Tally> {
    if of != Of::Veil {
        return None;
    }
    let told = TOLD.get_or_init(Told::new).as_ref()?;
    let mut said = lock(&told.said);
    if let Some(line) = said.line(told.now()) {
        tracing::info!(target: "coroq_gpu::host", "{line}");
    }
    said.looks_again().then(|| Tally { onto: told.onto.clone(), from: from * WORD, bytes: WORD })
}

#[cfg(test)]
pub(super) fn said_for_test() -> Option<f32> {
    TOLD.get().and_then(Option::as_ref).and_then(|told| lock(&told.said).reach)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_told_once_and_again_only_when_it_changes() {
        let mut said = Said::NOTHING;
        assert_eq!(said.line(NOT_READ), None, "the card has not been there yet");
        assert_eq!(said.line(9999.8f32.to_bits()).as_deref(), Some("the fog: the title's volume reaches 10000 m from the camera"));
        assert_eq!([10_000.0f32, 10_000.2, 9_999.6].map(|reach| said.line(reach.to_bits())), [None, None, None], "less than a metre");
        let line = said.line(4_000.0f32.to_bits()).expect("another reach");
        assert_eq!(line, "the fog: the title's volume now reaches 4000 m from the camera, and no longer 10000 m");
        assert_eq!(said.line(4_000.0f32.to_bits()), None);
        assert!(said.line(0).expect("a reach nobody hides").contains("now reaches 0 m"));
        assert!(said.line(f32::NAN.to_bits()).is_some_and(|line| line.contains("NaN m")));
        assert_eq!(said.line(f32::NAN.to_bits()), None, "nor is a wrong one told in every image");
    }

    #[test]
    fn it_is_looked_for_until_it_is_there_and_then_seldom() {
        let mut said = Said::NOTHING;
        assert!((0..2 * LOOKS_EVERY).all(|_| said.looks_again()));
        said.line(4_000.0f32.to_bits());
        assert_eq!((0..4 * LOOKS_EVERY).filter(|_| said.looks_again()).count(), 4);
    }
}
