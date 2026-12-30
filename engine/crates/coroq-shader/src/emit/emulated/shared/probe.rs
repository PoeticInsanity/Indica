// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::super::super::with_promotions_off;
use super::super::shared::{CORNERS_AT, UNLISTED, translate_shared};
use super::*;

fn native_of(mut m: Module, threads: u32) -> Result<Native, String> {
    let mut asked = m.read_own_values_and_note();
    asked.extend(m.settle_quad_reads().map_err(str::to_owned)?);
    if m.has_group_memory() && !asked.is_empty() {
        return Err("group memory and reads of other lanes in one program".to_owned());
    }
    let wave = super::super::WAVE.get();
    Ok(Native { m, asked, threads, wave, seen: HashMap::new(), reads: HashMap::new(), memory: HashMap::new(), alike: 0 })
}

thread_local! {
    static FIRST: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn first_number() -> u32 {
    FIRST.get()
}

pub fn same_unlisted(container: &[u8], seeds: u32, tried: u32) -> Result<Compared, String> {
    let own = made(|| with_promotions_off(|| native(container)))?;
    let shared = made(|| translate_shared(container).map(|(shader, _)| shader))?;
    let of = groups(container).map_err(|e| e.to_string())?;
    let before = FIRST.replace(UNLISTED);
    let same = compared_groups([own, shared], of, seeds, tried);
    FIRST.set(before);
    same
}

pub fn same_shared(container: &[u8], seeds: u32, tried: u32) -> Result<Compared, String> {
    let threads = groups(container).map_err(|e| e.to_string())?.threads;
    let mut native = native_of(made(|| with_promotions_off(|| native(container)))?, threads)?;
    let shared = made(|| translate_shared(container).map(|(shader, _)| shader))?;
    let mut out = Compared::default();
    for seed in 0..u64::from(seeds) {
        let group = (seed as u32).wrapping_mul(0x9e37) % 1021;
        for n in 0..tried {
            let thread = if n < 2 { n } else { (n * 37 + seed as u32 * 11) % threads };
            let place = || format!("seed {seed}, vertex {thread}");
            let Some(own) = native.run(seed, group, thread)? else {
                out.unfinished += 1;
                continue;
            };
            let number = group << CORNERS_AT | thread;
            let (v, _) = interp::run_outputs(&fixed(&shared, |_, which| Some(if which == 0 { number } else { 0 })), seed);
            if ended(&v).map_err(|why| format!("{}: {why}", place()))? {
                out.unfinished += 1;
                continue;
            }
            let (left, found): (Outputs, Outputs) = stored(&v).into_iter().partition(|(at, _)| !own.outputs.contains_key(at));
            if left.values().any(|&x| x != 0 && x != u64::from((-1.0f32).to_bits())) {
                return Err(format!("{}: written by the vertex alone: {left:x?}", place()));
            }
            out.threads += 1;
            out.left_out += u32::from(own.outputs.is_empty());
            out.outputs += differ(&own.outputs, &found, place)?;
        }
    }
    out.alike = native.alike;
    Ok(out)
}
