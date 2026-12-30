// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::emit::rr_raw::{CULL, OPAQUE, prepass, scoped};

const CYCLE: usize = 0x1930;
const KEPT_BY_CULL: usize = 0xa4c;
const LAYER: (usize, u8) = (0x38, 6);
const LAYERS: u32 = 3;
const NUMBER_OF_THE_FRAME: i32 = 0x308;

#[derive(Default, Debug, Eq, PartialEq)]
pub(super) struct Sites {
    hash: u64,
    seen: u8,
}

impl Sites {
    pub(super) fn current() -> Self {
        let hash = crate::emit::by_hash::current_hash();
        if scoped(hash) { Self { hash, seen: 0 } } else { Self::default() }
    }

    pub(super) fn verify(&self) -> Result<(), Stop> {
        let expected = match self.hash {
            0 => 0,
            OPAQUE => 7,
            CULL => 1,
            _ => 3,
        };
        if self.seen == expected { Ok(()) } else { Err(unsupported(0, "a raw reflection program without the places to edit")) }
    }
}

impl Lower<'_> {
    fn raw_read(&mut self, at: usize, reg: Reg) -> Result<V, Why> {
        let insts = self.x.p.blocks.iter().flat_map(|b| &b.insts);
        let value = insts
            .into_iter()
            .find(|i| i.machine.offset == at)
            .and_then(|i| i.read(reg))
            .ok_or("an operand of the raw reflections")?;
        self.i32_of(value)
    }

    fn raw_constant(&mut self, at: usize, byte: i32) -> Result<V, Why> {
        let (b, i, mut load) = self
            .x
            .p
            .blocks
            .iter()
            .enumerate()
            .find_map(|(b, block)| {
                let i = block.insts.iter().position(|i| i.machine.offset == at)?;
                Some((b, i, block.insts[i].clone()))
            })
            .ok_or("the constants of the raw reflections")?;
        let Fields::Smem { offset, .. } = &mut load.fields else {
            return Err("a scalar load of the raw reflections");
        };
        *offset = byte;
        let before = self.captured.replace(Vec::new());
        let result = self.smem(&load, (b, i));
        let taken = std::mem::replace(&mut self.captured, before).unwrap_or_default();
        result?;
        match taken[..] {
            [word] => Ok(word),
            _ => Err("the size of a constant of the raw reflections"),
        }
    }

    pub(super) fn raw_cycle(&mut self, inst: &Inst, r: V) -> Result<V, Why> {
        if self.raw.hash != OPAQUE || inst.machine.offset != CYCLE || inst.name() != "v_and_or_b32" {
            return Ok(r);
        }
        let frame = self.raw_read(0x19dc, Reg::S(56))?;
        self.raw.seen |= 4;
        let c = self.cur;
        let m = &mut self.s.m;
        let (three, seven, mask) = (m.i32(3), m.i32(7), m.i32(127));
        let phase = m.bin(c, Bin::LShr, frame, three);
        let phase = m.bin(c, Bin::And, phase, seven);
        let [sx, sy] = [37, 89].map(|step| m.i32(step));
        let ox = m.bin(c, Bin::Mul, phase, sx);
        let oy = m.bin(c, Bin::Mul, phase, sy);
        let x = m.bin(c, Bin::Add, r, ox);
        let x = m.bin(c, Bin::And, x, mask);
        let y = m.bin(c, Bin::LShr, r, seven);
        let y = m.bin(c, Bin::Add, y, oy);
        let y = m.bin(c, Bin::And, y, mask);
        let y = m.bin(c, Bin::Shl, y, seven);
        Ok(m.bin(c, Bin::Or, y, x))
    }

    fn raw_water_xy(&mut self, inst: &Inst, table: usize) -> Result<(V, V), Why> {
        let of_a_lane = |uses: &[(Reg, Value)]| uses.iter().find(|r| matches!(r.0, Reg::V(_))).copied();
        let insts = self.x.p.blocks.iter().flat_map(|b| &b.insts);
        let load = insts
            .into_iter()
            .find(|i| i.machine.offset == table && i.name() == "buffer_load_format_x")
            .ok_or("the table of the water's rays")?;
        let word = of_a_lane(&inst.reads).filter(|r| load.writes.contains(r)).ok_or("the word of a ray of the water")?.1;
        let index = of_a_lane(&load.reads).ok_or("the number of a ray of the water")?.1;
        let (word, index) = (self.i32_of(word)?, self.i32_of(index)?);
        let Val::I32(group) = self.compute_id("groupId.i32", 94, 0) else {
            return Err("the group of a ray of the water");
        };
        let entry = self.s.entry;
        let thread = self.s.op(entry, "flattenedThreadIdInGroup.i32", Attr::ReadNone, self.s.t.i32, 96, &[]);
        let c = self.cur;
        let m = &mut self.s.m;
        let (golden, eight) = (m.i32(0x9e37_79b9), m.i32(8));
        let x = m.bin(c, Bin::Mul, word, golden);
        let x = m.bin(c, Bin::Add, x, index);
        let y = m.bin(c, Bin::Shl, group, eight);
        let y = m.bin(c, Bin::Add, y, thread);
        Ok((x, y))
    }

    pub(super) fn raw_ray(&mut self, inst: &Inst, r: V) -> Result<V, Why> {
        let Some(pass) = prepass(self.raw.hash) else {
            return Ok(r);
        };
        let Some(channel) = pass.bytes.iter().position(|&at| at == inst.machine.offset) else {
            return Ok(r);
        };
        if inst.name() != ["v_cvt_f32_ubyte0", "v_cvt_f32_ubyte1"][channel] {
            return Err("a random byte of the raw reflections");
        }
        let (x, y) = if self.raw.hash == OPAQUE {
            let x = self.raw_read(0x328, Reg::V(10))?;
            let y = self.raw_read(0x328, Reg::V(11))?;
            let attempt = self.raw_read(0x1a90, Reg::S(15))?;
            let c = self.cur;
            let sixteen = self.s.m.i32(16);
            let attempt = self.s.m.bin(c, Bin::Shl, attempt, sixteen);
            (self.s.m.bin(c, Bin::Xor, x, attempt), y)
        } else {
            self.raw_water_xy(inst, pass.table)?
        };
        let frame = self.raw_read(pass.frame.0, Reg::S(pass.frame.1))?;
        let render = self.raw_constant(pass.constants, NUMBER_OF_THE_FRAME)?;
        let c = self.cur;
        self.raw.seen |= 1 << channel;
        let f32t = self.s.t.f32;
        let m = &mut self.s.m;
        let sixteen = m.i32(16);
        let frame = m.bin(c, Bin::Shl, frame, sixteen);
        let z = m.bin(c, Bin::Xor, render, frame);
        let (mul, add) = (m.i32(1_664_525), m.i32(1_013_904_223));
        let mut v = [x, y, z].map(|a| {
            let a = m.bin(c, Bin::Mul, a, mul);
            m.bin(c, Bin::Add, a, add)
        });
        for round in 0..2 {
            for (i, j, k) in [(0, 1, 2), (1, 2, 0), (2, 0, 1)] {
                let p = m.bin(c, Bin::Mul, v[j], v[k]);
                v[i] = m.bin(c, Bin::Add, v[i], p);
            }
            if round == 0 {
                v = v.map(|a| {
                    let s = m.bin(c, Bin::LShr, a, sixteen);
                    m.bin(c, Bin::Xor, a, s)
                });
            }
        }
        let eight = m.i32(8);
        let bits = m.bin(c, Bin::LShr, v[channel], eight);
        let u = m.cast(c, Cast::UiToFp, bits, f32t);
        let scale = m.f32((256.0f32 / 16_777_216.0).to_bits());
        let half = m.f32((-0.5f32).to_bits());
        let u = m.bin(c, Bin::Mul, u, scale);
        Ok(m.bin(c, Bin::Add, u, half))
    }

    pub(super) fn raw_compare(&mut self, inst: &Inst, r: V) -> Result<V, Why> {
        if self.raw.hash != CULL || inst.machine.offset != KEPT_BY_CULL || inst.name() != "v_cmpx_ne_u32" {
            return Ok(r);
        }
        let layer = self.raw_read(LAYER.0, Reg::S(LAYER.1))?;
        self.raw.seen |= 1;
        let c = self.cur;
        let m = &mut self.s.m;
        let layers = m.i32(LAYERS);
        let known = m.cmp(c, pred::IULT, layer, layers);
        let kept = m.bool(true);
        Ok(m.select(c, known, kept, r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emit::rr_raw::{RR_RAW, with_rr_raw};

    #[test]
    fn a_program_is_edited_only_in_the_scope_and_has_to_have_every_place() {
        for hash in RR_RAW {
            let _hash = crate::emit::by_hash::enter_hash(hash);
            assert_eq!(Sites::current(), Sites::default(), "{hash:016x}");
            with_rr_raw(|| {
                let sites = Sites::current();
                assert_eq!(sites.hash, hash);
                assert!(sites.verify().is_err(), "{hash:016x}");
            });
            assert_eq!(Sites::current(), Sites::default(), "{hash:016x}");
        }
        assert!(Sites::default().verify().is_ok());
    }
}
