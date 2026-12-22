// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};

use super::super::bitcode::Module;
use super::super::bitcode::emulated::code;
use super::super::bitcode::interp::{self, End, Event, Trace, Val};
use super::super::{exact_check, translate as native};
use super::{Form, VERTEX_SHIFT, groups, translate};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Compared {
    pub threads: u32,
    pub outputs: u32,
    pub primitives: u32,
    pub unfinished: u32,
}

fn made<E: std::fmt::Display>(
    f: impl FnOnce() -> Result<super::HostShader, E>,
) -> Result<Module, String> {
    let (shader, kept) = exact_check::capture(f);
    let shader = shader.map_err(|e| e.to_string())?;
    exact_check::module_of(kept, &shader.dxil).ok_or_else(|| "the module was not kept".to_owned())
}

fn fixed(m: &Module, values: &[(i64, u32)]) -> Module {
    let mut m = m.clone();
    let mut with = HashMap::new();
    for &(wanted, value) in values {
        for (i, args) in m.call_named(wanted) {
            let first = args.get(1).is_none_or(|&c| m.int_value(c) == Some(0));
            let v = m.i32(if first { value } else { 0 });
            with.insert(i, v);
        }
    }
    m.replace_values(&with);
    m
}

fn calls<'t>(t: &'t Trace, wanted: u64) -> impl Iterator<Item = Vec<u64>> + 't {
    t.events.iter().filter_map(move |e| match e {
        Event::Call { args, .. } if args.first().and_then(Val::bits) == Some(wanted) => {
            Some(args.iter().map(|a| a.bits().unwrap_or(0)).collect())
        }
        _ => None,
    })
}

type Reads = BTreeMap<(String, usize), u64>;

fn lane_reads(t: &Trace) -> Reads {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut out = Reads::new();
    for e in &t.events {
        if let Event::Call { name, args } = e
            && name.starts_with("dx.op.waveRead.")
        {
            let n = seen.entry(name).or_default();
            out.insert((name.clone(), *n), args.get(1).and_then(Val::bits).unwrap_or(0));
            *n += 1;
        }
    }
    out
}

pub fn same(container: &[u8], seeds: u32, threads_tried: u32) -> Result<Compared, String> {
    let mut native = made(|| native(container))?;
    let vertex = made(|| translate(container, Form::Vertex))?;
    let indices = made(|| translate(container, Form::Indices))?;
    let primitives = groups(container).map_err(|e| e.to_string())?.primitives;
    native.read_own_values_and_note();
    let mut out = Compared::default();
    for seed in 0..u64::from(seeds) {
        let group = (seed as u32).wrapping_mul(0x9e37) % 1021;
        let mut together = Reads::new();
        for n in 0..threads_tried {
            let thread = if n < 2 { n } else { (n * 37 + seed as u32 * 11) % 128 };
            let own = [(code::FLAT_THREAD, thread), (code::GROUP_ID, group)];
            let (t, cells) = interp::run_outputs(&fixed(&native, &own), seed);
            let (v, _) = interp::run_outputs(&fixed(&vertex, &[(code::LOAD_INPUT, group << VERTEX_SHIFT | thread)]), seed);
            for (t, which) in [(&t, "native"), (&v, "vertex")] {
                if let End::Fault(why) = &t.end {
                    return Err(format!("seed {seed}, thread {thread}: {which}: {why}"));
                }
            }
            if t.end == End::Running || v.end == End::Running {
                out.unfinished += 1;
                continue;
            }
            out.threads += 1;
            for (site, x) in lane_reads(&t) {
                if let Some(&other) = together.get(&site)
                    && other != x
                {
                    return Err(format!("seed {seed}, thread {thread}: {site:?} reads {x:#x}, another thread {other:#x}"));
                }
                together.insert(site, x);
            }
            let stored: BTreeMap<(u64, u64), u64> = calls(&v, 5).map(|a| ((a[1], a[3]), a[4])).collect();
            for (&[_, id, _, col, at], &x) in &cells {
                if at != u64::from(thread) {
                    return Err(format!("seed {seed}, thread {thread}: writes vertex {at}"));
                }
                out.outputs += 1;
                if stored.get(&(id, col)) != Some(&x) {
                    return Err(format!(
                        "seed {seed}, thread {thread}, output {id}.{col}: native {x:#x}, vertex {:x?}",
                        stored.get(&(id, col))
                    ));
                }
            }
            if thread >= primitives {
                continue;
            }
            let (i, _) = interp::run_outputs(&fixed(&indices, &own), seed);
            if let End::Fault(why) = &i.end {
                return Err(format!("seed {seed}, thread {thread}: indices: {why}"));
            }
            let limit = calls(&t, 168).last().map_or(0, |a| a[2]);
            let mut wanted = [0u64; 3];
            for a in calls(&t, 169).filter(|a| a[1] == u64::from(thread)) {
                wanted = [a[2], a[3], a[4]];
            }
            if u64::from(thread) >= limit {
                wanted = [0; 3];
            }
            let wanted = wanted.map(|k| u64::from(group) << VERTEX_SHIFT | k);
            let written: Vec<Vec<u64>> = calls(&i, 140).collect();
            let place = u64::from((group * primitives + thread) * 12);
            match &written[..] {
                [w] if w[2] == place && w[4..7] == wanted => out.primitives += 1,
                w => return Err(format!("seed {seed}, thread {thread}: indices {w:x?}, not {wanted:x?} at {place:#x}")),
            }
        }
    }
    Ok(out)
}
