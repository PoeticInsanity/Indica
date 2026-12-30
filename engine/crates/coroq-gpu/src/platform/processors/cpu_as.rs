// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::sync::OnceLock;

use super::CpuSet;
use crate::platform::thread_policy::{machine_caches, machine_cores};

#[cfg(test)]
mod tests;

const SWITCH: &str = "COROQ_CPU_AS";
const EXAMPLES: &str = "4c8t, 8c8t, 6p4e16t or 6p8e2l22t";
const MOST: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    fast: usize,
    efficient: usize,
    low: usize,
    paired: bool,
}

impl Shape {
    fn processors(self) -> usize {
        self.fast * self.threads_of_a_fast_core() as usize + self.efficient + self.low
    }

    fn threads_of_a_fast_core(self) -> u32 {
        if self.paired { 2 } else { 1 }
    }

    fn hybrid(self) -> bool {
        self.efficient + self.low > 0
    }
}

fn parts(word: &str) -> Option<Vec<(char, usize)>> {
    let mut parts = Vec::new();
    let mut rest = word;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let count = rest[..digits].parse::<usize>().ok().filter(|n| (1..=MOST).contains(n))?;
        let kind = rest[digits..].chars().next()?;
        parts.push((kind, count));
        rest = &rest[digits + kind.len_utf8()..];
    }
    Some(parts)
}

fn shape_of(word: &str) -> Option<Shape> {
    let (fast, efficient, low, threads) = match parts(&word.to_ascii_lowercase())?[..] {
        [('c', cores), ('t', threads)] => (cores, 0, 0, threads),
        [('p', fast), ('e', efficient), ('t', threads)] => (fast, efficient, 0, threads),
        [('p', fast), ('e', efficient), ('l', low), ('t', threads)] => (fast, efficient, low, threads),
        _ => return None,
    };
    [false, true]
        .map(|paired| Shape { fast, efficient, low, paired })
        .into_iter()
        .find(|shape| shape.processors() == threads)
}

fn asked_in(value: Option<&str>) -> Result<Option<(String, Shape)>, String> {
    let Some(word) = value.map(str::trim).filter(|v| !v.is_empty()) else { return Ok(None) };
    shape_of(word).map(|shape| Some((word.to_owned(), shape))).ok_or_else(|| {
        format!(
            "{SWITCH}={word} is no processor this test's switch knows; it takes the cores (c), or the fast (p), \
             efficient (e) and low-power (l) ones, then the threads (t), as {EXAMPLES}"
        )
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    fast: u64,
    efficient: u64,
    low: u64,
}

impl Held {
    fn all(self) -> u64 {
        self.fast | self.efficient | self.low
    }

    fn beside_the_l3(self) -> u64 {
        self.fast | self.efficient
    }
}

fn lowest(mask: u64, count: u32) -> u64 {
    let rest = (0..count).fold(mask, |rest, _| rest & rest.wrapping_sub(1));
    mask & !rest
}

fn held_by(shape: Shape, cores: &[(u8, u64)], caches: &[(u64, u64)], allowed: u64) -> Option<Held> {
    let l3 = |core: u64| caches.iter().find(|cache| cache.1 & core != 0).map_or(u64::MAX, |cache| cache.0);
    let mut free: Vec<(u8, u64)> =
        cores.iter().map(|&(class, core)| (class, core & allowed)).filter(|core| core.1 != 0).collect();
    free.sort_by_key(|&(class, core)| (Reverse(class), l3(core), core.trailing_zeros()));
    let mut take = |count: usize, threads: u32| {
        let (mut taken, mut left) = (0u64, count);
        free.retain(|&(_, core)| {
            if left == 0 || core.count_ones() < threads {
                return true;
            }
            taken |= lowest(core, threads);
            left -= 1;
            false
        });
        (left == 0).then_some(taken)
    };
    Some(Held {
        fast: take(shape.fast, shape.threads_of_a_fast_core())?,
        efficient: take(shape.efficient, 1)?,
        low: take(shape.low, 1)?,
    })
}

#[derive(Debug)]
struct Simulation {
    word: String,
    shape: Shape,
    held: Held,
    pc: usize,
}

impl Simulation {
    fn cores(&self, found: Vec<(u8, u64)>) -> Vec<(u8, u64)> {
        let fast = |core: u64| self.shape.hybrid() && core & self.held.fast != 0;
        found
            .into_iter()
            .map(|(_, core)| core & self.held.all())
            .filter(|&core| core != 0)
            .map(|core| (u8::from(fast(core)), core))
            .collect()
    }

    fn caches(&self, found: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
        let kept = found.into_iter().filter(|cache| cache.1 & self.held.all() != 0);
        if self.shape.hybrid() {
            kept.map(|cache| cache.0).min().map(|size| (size, self.held.beside_the_l3())).into_iter().collect()
        } else {
            kept.map(|(size, mask)| (size, mask & self.held.all())).collect()
        }
    }

    fn set(&self, set: CpuSet) -> Option<CpuSet> {
        let own = 1u64.checked_shl(u32::from(set.index)).filter(|own| set.group == 0 && own & self.held.all() != 0)?;
        if !self.shape.hybrid() {
            return Some(CpuSet { class: 0, ..set });
        }
        let together = if own & self.held.low != 0 { self.held.low } else { self.held.beside_the_l3() };
        Some(CpuSet { class: u8::from(own & self.held.fast != 0), cache: together.trailing_zeros() as u8, ..set })
    }

    fn line(&self) -> String {
        let Shape { fast, efficient, low, .. } = self.shape;
        let mut kinds = if self.shape.hybrid() { format!("{fast} fast cores") } else { format!("{fast} cores") };
        for (count, kind) in [(efficient, "efficient"), (low, "low-power")] {
            if count > 0 {
                kinds += &format!(", {count} {kind}");
            }
        }
        format!(
            "processor simulation: SIMULATED, this PC counts as {} ({SWITCH}, a test's switch, unset by default): {kinds}, \
             {} logical processors in place of {}, and the process runs on those of the mask {:#x} alone; the clock, the \
             caches, the power limit, the memory, the number of threads the graphics driver starts and the other programs' \
             processors stay this PC's",
            self.word,
            self.shape.processors(),
            self.pc,
            self.held.all(),
        )
    }
}

static POSED: OnceLock<Simulation> = OnceLock::new();

pub fn pose() -> Result<(), String> {
    let Some((word, shape)) = asked_in(std::env::var(SWITCH).ok().as_deref())? else { return Ok(()) };
    let (Some(cores), Some(caches), Some((process, _))) = (machine_cores(), machine_caches(), super::affinity()) else {
        return Err(format!("{SWITCH}={word}: Windows does not describe this PC's processors in one group"));
    };
    let held = held_by(shape, &cores, &caches, process as u64).ok_or_else(|| {
        format!("{SWITCH}={word} is larger than this PC, or than the processors this process may run on ({process:#x})")
    })?;
    hold(held.all()).map_err(|e| format!("{SWITCH}={word}: Windows refused the processors {:#x} ({e})", held.all()))?;
    let pc = std::thread::available_parallelism().map_or(0, std::num::NonZeroUsize::get);
    let _ = POSED.set(Simulation { word, shape, held, pc });
    Ok(())
}

fn hold(mask: u64) -> std::io::Result<()> {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessAffinityMask};
    if unsafe { SetProcessAffinityMask(GetCurrentProcess(), mask as usize) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

pub fn report() {
    if let Some(posed) = POSED.get() {
        tracing::warn!("{}", posed.line());
    }
}

pub fn processors() -> Option<usize> {
    POSED.get().map(|posed| posed.shape.processors())
}

pub(super) fn by_speed() -> Option<Vec<usize>> {
    let Shape { fast, efficient, low, .. } = POSED.get()?.shape;
    Some(vec![fast, efficient + low])
}

pub fn cores(found: Vec<(u8, u64)>) -> Vec<(u8, u64)> {
    match POSED.get() {
        Some(posed) => posed.cores(found),
        None => found,
    }
}

pub fn caches(found: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    match POSED.get() {
        Some(posed) => posed.caches(found),
        None => found,
    }
}

pub(super) fn sets(found: Vec<CpuSet>) -> Vec<CpuSet> {
    match POSED.get() {
        Some(posed) => found.into_iter().filter_map(|set| posed.set(set)).collect(),
        None => found,
    }
}
