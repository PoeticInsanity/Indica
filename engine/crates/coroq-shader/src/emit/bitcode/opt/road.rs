use std::collections::HashMap;

use crate::emit::bitcode::{Attr, Cast, Const, Module, Op, V};
use crate::emit::{PROMOTED_TABLE_SRV_SPACE, UNBIASED_SAMPLERS};

const CONCRETE_ROAD: u64 = 0xd4f7_cbbb_f181_e452;

fn on(switch: &str) -> bool {
    std::env::var(switch).map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

pub(crate) fn road_gradients_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| on("COROQ_ROAD_GRADIENTS"))
}

pub(crate) fn unbiased_relief(hash: u64) -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    hash == CONCRETE_ROAD && *ON.get_or_init(|| on("COROQ_ROAD_RELIEF"))
}

impl Module {
    fn called(&self, name: &str, value: V) -> Option<&[V]> {
        match self.op_of(value)? {
            Op::Call(f, args) if self.func_ids.get(name) == Some(f) => Some(&args[1..]),
            _ => None,
        }
    }

    fn bound_slot(&self, sampler: V) -> Option<u32> {
        let &[V::Const(range), register, _] = self.called("dx.op.createHandleFromBinding", sampler)? else {
            return None;
        };
        let Const::Aggregate(fields) = &self.consts[range as usize].1 else {
            return None;
        };
        let space = self.int_value(V::Const(*fields.get(2)?))?;
        let slot = self.bound_samplers.get(&self.int_value(register)?).copied();
        slot.filter(|_| space == PROMOTED_TABLE_SRV_SPACE.into())
    }

    fn unbiased(&mut self, block: usize, sampler: V) -> Option<V> {
        let &[made, kind] = self.called("dx.op.annotateHandle", sampler)? else {
            return None;
        };
        let (slot, nonuniform) = match self.called("dx.op.createHandleFromHeap", made) {
            Some(&[index, _, nonuniform]) => (u32::try_from(self.int_value(index)?).ok()?, nonuniform),
            _ => (self.bound_slot(made)?, self.bool(false)),
        };
        if slot >= UNBIASED_SAMPLERS {
            return None;
        }
        let handle = self.type_of(made);
        let twin = [self.i32(slot + UNBIASED_SAMPLERS), self.bool(true), nonuniform];
        let twin = self.emit_dx_op(block, "createHandleFromHeap", Attr::ReadNone, handle, 218, &twin);
        Some(self.emit_dx_op(block, "annotateHandle", Attr::ReadNone, handle, 216, &[twin, kind]))
    }

    fn bits_of(&self, x: V) -> V {
        match self.op_of(x) {
            Some(&Op::Cast(Cast::Bitcast, bits)) => bits,
            _ => x,
        }
    }

    pub(super) fn road_normal_gradients(&mut self, relief: bool) -> bool {
        let Some(&sample) = self.func_ids.get("dx.op.sample.f32") else {
            return false;
        };
        let reached = self.reached();
        let mut joins = HashMap::new();
        let mut channels = HashMap::<u32, u32>::new();
        for (block, b) in self.blocks.iter().enumerate().filter(|(b, _)| reached[*b]) {
            joins.extend(b.phis.iter().map(|&id| (V::Inst(id), block)));
            for &id in &b.body {
                if let Op::Extract(V::Inst(read), channel) = self.insts[id as usize].op {
                    *channels.entry(read).or_default() |= 1 << channel;
                }
            }
        }

        let mut sites = Vec::new();
        for (block, b) in self.blocks.iter().enumerate().filter(|(b, _)| reached[*b]) {
            for (at, &id) in b.body.iter().enumerate() {
                let Op::Call(f, args) = &self.insts[id as usize].op else {
                    continue;
                };
                if *f != sample || args.len() != 11 || channels.get(&id) != Some(&3) {
                    continue;
                }
                let chosen = [args[3], args[4]].map(|x| self.op_of(self.bits_of(x)));
                let [Some(&Op::Select(cond, u, s)), Some(&Op::Select(other, v, t))] = chosen else {
                    continue;
                };
                let uv = [u, v, s, t].map(|x| self.bits_of(x));
                let Some(&join) = joins.get(&uv[0]) else {
                    continue;
                };
                if cond == other && uv.iter().all(|x| joins.get(x) == Some(&join)) {
                    sites.push((block, at, id, cond, join, uv));
                }
            }
        }
        let Some(&(.., join, uv)) = sites.first() else {
            return false;
        };
        let tree = self.dominator_tree();
        if !sites.iter().all(|&(block, .., j, pairs)| {
            j == join && pairs == uv && block != join && Self::dominates(&tree.idom, join, block)
        }) {
            return false;
        }

        let float = self.float();
        let uv = uv.map(|x| if self.type_of(x) == float { x } else { self.cast(join, Cast::Bitcast, x, float) });
        let gradients =
            [85, 86].map(|fine| uv.map(|x| self.emit_dx_op(join, "unary.f32", Attr::ReadNone, float, fine, &[x])));
        let undef = self.undef(float);
        let mut unbiased = HashMap::new();
        for &(block, at, id, cond, ..) in sites.iter().rev() {
            let rest = self.blocks[block].body.split_off(at);
            let axes = gradients.map(|[u, v, s, t]| {
                let x = self.select(block, cond, u, s);
                [x, self.select(block, cond, v, t), undef]
            });
            let Op::Call(_, args) = &self.insts[id as usize].op else {
                unreachable!()
            };
            let mut args = args[1..].to_vec();
            args.splice(9..9, axes.into_iter().flatten());
            if relief && let Some(twin) = *unbiased.entry(args[1]).or_insert_with_key(|&sampler| self.unbiased(join, sampler)) {
                args[1] = twin;
            }
            let ret = self.insts[id as usize].ty;
            let V::Inst(read) = self.emit_dx_op(block, "sampleGrad.f32", Attr::ReadOnly, ret, 63, &args) else {
                unreachable!()
            };
            self.blocks[block].body.pop();
            self.insts[id as usize].op = self.insts[read as usize].op.clone();
            self.blocks[block].body.extend(rest);
        }
        self.drop_unused_functions();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::check_ssa;
    use super::*;
    use crate::emit::bitcode::{Term, Ty, pred};

    const SAMPLER: u32 = 75;

    struct Road {
        m: Module,
        join: usize,
        layers: Vec<usize>,
    }

    fn annotated(m: &mut Module, block: usize, made: V) -> V {
        let int = m.int(32);
        let properties = m.named_struct("dx.types.ResourceProperties", vec![int, int]);
        let kind = [m.i32(14), m.i32(0)];
        let kind = m.aggregate(properties, &kind);
        m.emit_dx_op(block, "annotateHandle", Attr::ReadNone, m.type_of(made), 216, &[made, kind])
    }

    fn handle(m: &mut Module, block: usize, slot: V) -> V {
        let int = m.int(32);
        let handle = m.named_struct("dx.types.Handle", vec![int]);
        let (sampler, uniform) = (m.bool(true), m.bool(false));
        let made = m.emit_dx_op(block, "createHandleFromHeap", Attr::ReadNone, handle, 218, &[slot, sampler, uniform]);
        annotated(m, block, made)
    }

    fn bound(m: &mut Module, block: usize, register: u32, space: u32) -> V {
        let (int, byte) = (m.int(32), m.int(8));
        let handle = m.named_struct("dx.types.Handle", vec![int]);
        let range = m.named_struct("dx.types.ResBind", vec![int, int, int, byte]);
        let (register, uniform) = (m.i32(register), m.bool(false));
        let of = [register, register, m.i32(space), m.i8(3)];
        let of = m.aggregate(range, &of);
        let made = m.emit_dx_op(block, "createHandleFromBinding", Attr::ReadNone, handle, 217, &[of, register, uniform]);
        annotated(m, block, made)
    }

    fn read_through(m: &mut Module, layers: &[usize], sampler: V) {
        for &layer in layers {
            for &id in &m.blocks[layer].body.clone() {
                if let Op::Call(_, args) = &mut m.insts[id as usize].op {
                    args[2] = sampler;
                }
            }
        }
    }

    fn samplers_of(m: &Module, layers: &[usize]) -> Vec<V> {
        layers.iter().flat_map(|&layer| calls(m, layer, "dx.op.sampleGrad.f32")).map(|read| read[2]).collect()
    }

    fn texel(m: &mut Module) -> Ty {
        let (float, int) = (m.float(), m.int(32));
        m.named_struct("dx.types.ResRet.f32", vec![float, float, float, float, int])
    }

    fn slot_of(m: &Module, read: &[V]) -> Option<i64> {
        let made = m.called("dx.op.annotateHandle", read[2])?[0];
        m.int_value(m.called("dx.op.createHandleFromHeap", made)?[0])
    }

    fn road(layers: usize, integers: bool) -> Road {
        let mut m = Module::default();
        let [entry, near, far, join] = [(); 4].map(|_| m.new_block());
        let (float, int) = (m.float(), m.int(32));
        let varying = m.global("varying", float, 3);
        let depth = m.load(entry, varying);
        let half = m.f32(0.5f32.to_bits());
        let close = m.cmp(entry, pred::OGT, depth, half);
        m.terminate(entry, Term::CondBr(close, near, far));
        m.terminate(near, Term::Br(join));
        m.terminate(far, Term::Br(join));
        let (part, there) = if integers {
            (m.cast(entry, Cast::Bitcast, depth, int), m.i32(0.5f32.to_bits()))
        } else {
            (depth, half)
        };
        let [u, v, s, t] = [(); 4].map(|_| {
            let joined = m.phi(join, m.type_of(part));
            m.set_phi(joined, vec![(part, near), (there, far)]);
            joined
        });
        let ret = texel(&mut m);
        let (zero, none, unread) = (m.i32(0), m.undef(float), m.undef(int));
        let slot = m.i32(SAMPLER);
        let sampler = handle(&mut m, entry, slot);
        let mut from = join;
        let layers = (0..layers)
            .map(|_| {
                let [layer, next] = [(); 2].map(|_| m.new_block());
                let shown = m.cmp(from, pred::OGT, depth, half);
                m.terminate(from, Term::CondBr(shown, layer, next));
                let [x, y] = [(u, s), (v, t)].map(|(a, b)| {
                    let chosen = m.select(layer, close, a, b);
                    if integers { m.cast(layer, Cast::Bitcast, chosen, float) } else { chosen }
                });
                let args = [zero, sampler, x, y, none, none, unread, unread, unread, none];
                let read = m.emit_dx_op(layer, "sample.f32", Attr::ReadOnly, ret, 60, &args);
                for channel in 0..2 {
                    let value = m.extract(layer, read, channel);
                    m.store(layer, varying, value);
                }
                m.terminate(layer, Term::Br(next));
                from = next;
                layer
            })
            .collect();
        m.terminate(from, Term::Ret);
        Road { m, join, layers }
    }

    fn calls(m: &Module, block: usize, name: &str) -> Vec<Vec<V>> {
        let Some(&f) = m.func_ids.get(name) else {
            return Vec::new();
        };
        m.blocks[block]
            .body
            .iter()
            .filter_map(|&id| match &m.insts[id as usize].op {
                Op::Call(g, args) if *g == f => Some(args.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_road_shape_reads_its_layers_with_the_gradients_of_their_join() {
        for (count, integers) in [(2, false), (4, false), (2, true), (4, true)] {
            let Road { mut m, join, layers } = road(count, integers);
            assert!(m.road_normal_gradients(false));
            check_ssa(&m);
            assert_eq!(calls(&m, join, "dx.op.unary.f32").len(), 8);
            for &layer in &layers {
                assert!(calls(&m, layer, "dx.op.sample.f32").is_empty());
                let reads = calls(&m, layer, "dx.op.sampleGrad.f32");
                assert_eq!(reads.iter().map(Vec::len).collect::<Vec<_>>(), [17]);
                assert_eq!(slot_of(&m, &reads[0]), Some(SAMPLER.into()));
            }
            assert!(!m.func_ids.contains_key("dx.op.sample.f32"));
            assert!(!m.road_normal_gradients(false), "a second pass");
        }
    }

    #[test]
    fn a_layer_read_before_the_branches_keeps_every_read_as_it_is() {
        let Road { mut m, join, layers } = road(4, true);
        let moved = std::mem::take(&mut m.blocks[layers[0]].body);
        m.blocks[join].body.splice(0..0, moved);
        assert!(!m.road_normal_gradients(false));
        assert!(calls(&m, join, "dx.op.unary.f32").is_empty());
        assert_eq!(calls(&m, join, "dx.op.sample.f32").len(), 1);
    }

    #[test]
    fn the_relief_alone_reads_the_twin_of_its_sampler() {
        for integers in [false, true] {
            let Road { mut m, join, layers } = road(4, integers);
            let relief = calls(&m, layers[1], "dx.op.sample.f32").remove(0);
            let ret = texel(&mut m);
            let colour = m.emit_dx_op(layers[1], "sample.f32", Attr::ReadOnly, ret, 60, &relief[1..]);
            let float = m.float();
            let shown = m.global("shown", float, 3);
            for channel in 0..3 {
                let value = m.extract(layers[1], colour, channel);
                m.store(layers[1], shown, value);
            }
            assert!(m.road_normal_gradients(true));
            check_ssa(&m);
            assert_eq!(calls(&m, join, "dx.op.createHandleFromHeap").len(), 1);
            let slots = |layer: usize, name: &str| -> Vec<Option<i64>> {
                calls(&m, layer, name).iter().map(|read| slot_of(&m, read)).collect()
            };
            for &layer in &layers {
                assert_eq!(slots(layer, "dx.op.sampleGrad.f32"), [Some((UNBIASED_SAMPLERS + SAMPLER).into())]);
            }
            assert_eq!(slots(layers[1], "dx.op.sample.f32"), [Some(SAMPLER.into())]);
        }
    }

    #[test]
    fn a_sampler_with_no_twin_stays_the_one_the_relief_reads() {
        for slot in [Some(UNBIASED_SAMPLERS), Some(UNBIASED_SAMPLERS + SAMPLER), None] {
            let Road { mut m, join, layers } = road(4, true);
            let varying = V::Global(0);
            let int = m.int(32);
            let entry = 0;
            let index = match slot {
                Some(slot) => m.i32(slot),
                None => {
                    let picked = m.load(entry, varying);
                    m.cast(entry, Cast::Bitcast, picked, int)
                }
            };
            let sampler = handle(&mut m, entry, index);
            read_through(&mut m, &layers, sampler);
            assert!(m.road_normal_gradients(true));
            check_ssa(&m);
            assert!(calls(&m, join, "dx.op.createHandleFromHeap").is_empty());
            assert_eq!(samplers_of(&m, &layers), [sampler; 4]);
        }
    }

    #[test]
    fn a_sampler_bound_by_a_table_has_its_twin_in_the_heap() {
        const REGISTER: u32 = 11;
        let tables = PROMOTED_TABLE_SRV_SPACE;
        for (register, space, twin) in [(REGISTER, tables, true), (REGISTER, 0, false), (REGISTER + 1, tables, false)] {
            let Road { mut m, join, layers } = road(4, true);
            m.bind_sampler(REGISTER as u8, SAMPLER);
            let sampler = bound(&mut m, 0, register, space);
            read_through(&mut m, &layers, sampler);
            assert!(m.road_normal_gradients(true));
            check_ssa(&m);
            assert_eq!(calls(&m, join, "dx.op.createHandleFromHeap").len(), usize::from(twin));
            if !twin {
                assert_eq!(samplers_of(&m, &layers), [sampler; 4]);
                continue;
            }
            for read in layers.iter().flat_map(|&layer| calls(&m, layer, "dx.op.sampleGrad.f32")) {
                assert_eq!(slot_of(&m, &read), Some((UNBIASED_SAMPLERS + SAMPLER).into()));
            }
        }
    }

    #[test]
    fn one_road_alone_has_its_relief_read_apart() {
        assert!(unbiased_relief(CONCRETE_ROAD));
        assert!([0, CONCRETE_ROAD ^ 1, !CONCRETE_ROAD].iter().all(|&hash| !unbiased_relief(hash)));
        assert!(crate::emit::key::LATER_SWITCHES.contains(&"COROQ_ROAD_RELIEF"));
        assert!(!crate::SWITCHES.contains(&"COROQ_ROAD_RELIEF"));
    }
}
