use super::more::FxHashMap;
use super::super::{Attr, Bin, Const, Inst, Module, Op, Term, TypeDef, V, for_each_operand, successors};
use super::Effect;

const UNIFORM_MIN_COST: u32 = 16;
const UNIFORM_MIN_PURE_INSTS: usize = 10;
const WAVE_SKIP_MIN_COST: u32 = 24;
const WAVE_SKIP_MIN_PURE_INSTS: usize = 18;
const MAX_GROUP_SELECTS: usize = 16;
const MAX_SCAN_BACK: usize = 192;
const MAX_GATES_PER_SHADER: usize = 16;
const MAX_BLOCKS_FOR_GATING: usize = 2048;

struct Gate {
    condition: V,
    take_true: bool,
    dynamic_uniform: bool,
    start: usize,
    end: usize,
    moved: Vec<u32>,
}

#[derive(Clone, Copy)]
struct ConeStats {
    cost: u32,
    tex_ops: u32,
    mem_ops: u32,
    insts: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Gated {
    pub uniform: usize,
    pub wave: usize,
}

fn switch_on(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn switch_asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

fn lighting_gates_of(gates: Option<&str>, wave_fast_skip: bool) -> bool {
    match gates {
        Some(v) if !switch_on(Some(v)) => false,
        Some(_) => true,
        None => wave_fast_skip,
    }
}

pub(crate) fn wave_fast_skip_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_on(std::env::var("COROQ_WAVE_FAST_SKIP").ok().as_deref()))
}

pub(crate) fn lighting_gates_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        lighting_gates_of(std::env::var("COROQ_LIGHTING_GATES").ok().as_deref(), wave_fast_skip_enabled())
    })
}

pub(crate) fn loop_lighting_gates_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_on(std::env::var("COROQ_LOOP_LIGHTING_GATES").ok().as_deref()))
}

pub(crate) fn pixel_wave_skip_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| switch_asked(std::env::var("COROQ_PIXEL_WAVE_SKIP").ok().as_deref()))
}

pub(crate) fn lighting_gates() -> [bool; 4] {
    [lighting_gates_enabled(), wave_fast_skip_enabled(), loop_lighting_gates_enabled(), pixel_wave_skip_enabled()]
}

struct Facts {
    uni: Vec<bool>,
    places: super::more::Places,
}

impl Facts {
    fn at(&self, v: V, read: usize) -> bool {
        match v {
            V::Const(_) | V::Global(_) | V::Func(_) => true,
            V::Inst(i) => self.uni[i as usize] && self.places.stays(v, read),
        }
    }
}

impl Module {
    fn too_many_blocks_to_gate(&self) -> bool {
        self.blocks.len() > MAX_BLOCKS_FOR_GATING + self.limit_exits
    }

    pub(crate) fn guard_material_work(&mut self, pixel: bool, uniform_strict: bool) -> Gated {
        if !lighting_gates_enabled() || self.blocks.is_empty() || self.too_many_blocks_to_gate() {
            return Gated::default();
        }
        if pixel && !pixel_wave_skip_enabled() {
            return Gated::default();
        }
        let allow_wave_skip = wave_fast_skip_enabled() && !pixel;
        let allow_loops = loop_lighting_gates_enabled();
        if !uniform_strict && !allow_wave_skip {
            return Gated::default();
        }
        self.guard_material_work_with(uniform_strict, allow_wave_skip, allow_loops, pixel)
    }

    pub(crate) fn guard_material_work_with(
        &mut self,
        allow_uniform: bool,
        allow_wave_skip: bool,
        allow_loops: bool,
        pixel: bool,
    ) -> Gated {
        let allow_wave_skip = allow_wave_skip && !pixel;
        let mut gated = Gated::default();
        if (!allow_uniform && !allow_wave_skip) || self.blocks.is_empty() || self.too_many_blocks_to_gate() {
            return gated;
        }
        let facts = Facts {
            uni: if allow_uniform { self.wave_uniform_set() } else { vec![false; self.insts.len()] },
            places: self.places(),
        };
        let effects = self.effects();
        let mut uses = vec![0usize; self.insts.len()];
        for block in &self.blocks {
            for &id in block.phis.iter().chain(&block.body) {
                for_each_operand(&self.insts[id as usize].op, |v| {
                    if let V::Inst(i) = v {
                        uses[i as usize] += 1;
                    }
                });
            }
            if let Some(Term::CondBr(V::Inst(i), ..)) = block.term {
                uses[i as usize] += 1;
            }
        }

        let mut remaining = MAX_GATES_PER_SHADER;
        let orig_blocks = self.blocks.len();
        for b in 0..orig_blocks {
            if remaining == 0 {
                break;
            }
            if (!allow_loops && facts.places.in_loop(b)) || self.blocks[b].term.is_none() {
                continue;
            }
            let body = &self.blocks[b].body;
            let mut best: Option<(u32, Gate)> = None;
            let mut start = 0;
            while start < body.len() {
                let Op::Select(cond @ V::Inst(_), _, _) = self.insts[body[start] as usize].op else {
                    start += 1;
                    continue;
                };
                let mut end = start + 1;
                while end < body.len()
                    && end - start < MAX_GROUP_SELECTS
                    && matches!(self.insts[body[end] as usize].op, Op::Select(c, ..) if c == cond)
                {
                    end += 1;
                }
                let types_ok = body[start..end].iter().all(|&id| {
                    matches!(
                        self.types[self.insts[id as usize].ty.0 as usize],
                        TypeDef::Int(32) | TypeDef::Int(1) | TypeDef::Float
                    )
                });
                if types_ok {
                    let is_uniform = allow_uniform && facts.at(cond, b);
                    if is_uniform || allow_wave_skip {
                        let dynamic_uniform = !is_uniform;
                        for take_true in [true, false] {
                            if let Some((moved, stats)) =
                                self.private_material_arm(body, start, end, take_true, dynamic_uniform, &uses, &effects)
                                && best.as_ref().is_none_or(|(c, _)| stats.cost > *c)
                            {
                                best = Some((
                                    stats.cost,
                                    Gate { condition: cond, take_true, dynamic_uniform, start, end, moved },
                                ));
                            }
                        }
                    }
                }
                start = end;
            }
            if let Some((_, gate)) = best {
                if gate.dynamic_uniform {
                    gated.wave += 1;
                } else {
                    gated.uniform += 1;
                }
                self.split_material_arm(b, gate);
                remaining -= 1;
            }
        }
        gated
    }

    fn gated_material_read(&self, id: u32) -> bool {
        let Op::Call(f, args) = &self.insts[id as usize].op else {
            return false;
        };
        let Some(op) = self.funcs[*f as usize].name.strip_prefix("dx.op.").and_then(|n| n.split('.').next()) else {
            return false;
        };
        if !matches!(op, "textureLoad" | "sampleLevel" | "sampleCmpLevelZero" | "bufferLoad") {
            return false;
        }
        let Some(&V::Inst(handle)) = args.get(1) else {
            return false;
        };
        let Op::Call(annotate, a) = &self.insts[handle as usize].op else {
            return false;
        };
        if self.funcs[*annotate as usize].name != "dx.op.annotateHandle" {
            return false;
        }
        let Some(&V::Const(props)) = a.get(2) else {
            return false;
        };
        let Const::Aggregate(words) = &self.consts[props as usize].1 else {
            return false;
        };
        words
            .first()
            .is_some_and(|&w| matches!(self.int_k(V::Const(w)), Some((32, 1..=7 | 9 | 10))))
    }

    fn safe_speculative_op(&self, id: u32, effects: &[Effect]) -> Option<(u32, bool, bool)> {
        if matches!(self.class(effects, id), Effect::Writes | Effect::Lanes) {
            return None;
        }
        match &self.insts[id as usize].op {
            Op::Bin(Bin::SDiv | Bin::UDiv | Bin::URem, ..) => Some((2, false, false)),
            Op::Bin(..) | Op::Cast(..) | Op::Cmp(..) | Op::Extract(..) | Op::Select(..) => Some((1, false, false)),
            Op::Call(f, args) => {
                let name = self.funcs[*f as usize].name.as_str();
                if self.gated_material_read(id)
                    || name.starts_with("dx.op.textureLoad.")
                    || name.starts_with("dx.op.sampleLevel.")
                    || name.starts_with("dx.op.sampleCmpLevelZero.")
                    || name.starts_with("dx.op.textureGather.")
                    || name.starts_with("dx.op.textureGatherCmp.")
                {
                    return Some((10, true, true));
                }
                if name.starts_with("dx.op.rawBufferLoad.") || name.starts_with("dx.op.bufferLoad.") {
                    return Some((4, false, true));
                }
                if name.starts_with("dx.op.cbufferLoadLegacy.") || name.starts_with("dx.op.cbufferLoad.") {
                    return Some((2, false, true));
                }
                if matches!(
                    name,
                    "dx.op.createHandleFromBinding" | "dx.op.createHandleFromHeap" | "dx.op.annotateHandle" | "dx.op.getDimensions"
                ) {
                    return Some((1, false, false));
                }
                if matches!(name, "dx.op.dot2.f32" | "dx.op.dot3.f32" | "dx.op.dot4.f32" | "dx.op.tertiary.f32") {
                    return Some((2, false, false));
                }
                if name == "dx.op.unary.f32" {
                    let code = args.first().and_then(|&v| self.int_k(v)).map(|(_, k)| k);
                    if matches!(code, Some(83..=86)) {
                        return None;
                    }
                    let cost = if matches!(code, Some(12..=25)) { 2 } else { 1 };
                    return Some((cost, false, false));
                }
                if matches!(
                    name,
                    "dx.op.binary.f32"
                        | "dx.op.unary.i32"
                        | "dx.op.binary.i32"
                        | "dx.op.tertiary.i32"
                        | "dx.op.unaryBits.i32"
                        | "dx.op.isSpecialFloat.f32"
                        | "dx.op.legacyF16ToF32"
                        | "dx.op.legacyF32ToF16"
                        | "dx.op.makeDouble"
                        | "dx.op.splitDouble"
                ) {
                    return Some((1, false, false));
                }
                None
            }
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn private_material_arm(
        &self,
        body: &[u32],
        start: usize,
        end: usize,
        take_true: bool,
        dynamic_uniform: bool,
        uses: &[usize],
        effects: &[Effect],
    ) -> Option<(Vec<u32>, ConeStats)> {
        let mut needed: FxHashMap<u32, usize> = FxHashMap::default();
        for &id in &body[start..end] {
            let Op::Select(_, t, f) = self.insts[id as usize].op else {
                return None;
            };
            if [t, f].iter().any(|v| matches!(v, V::Inst(i) if body[start..end].contains(i))) {
                return None;
            }
            let chosen = if take_true { t } else { f };
            if let V::Inst(src) = chosen {
                *needed.entry(src).or_default() += 1;
            }
        }
        if needed.is_empty() {
            return None;
        }
        let mut moved = Vec::new();
        let mut cost = 0u32;
        let mut tex_ops = 0u32;
        let mut mem_ops = 0u32;
        for &id in body[..start].iter().rev().take(MAX_SCAN_BACK) {
            let Some((op_cost, is_tex, is_mem)) = self.safe_speculative_op(id, effects) else {
                break;
            };
            if needed.get(&id) != Some(&uses[id as usize]) {
                continue;
            }
            moved.push(id);
            cost = cost.saturating_add(op_cost);
            tex_ops += u32::from(is_tex);
            mem_ops += u32::from(is_mem);
            for_each_operand(&self.insts[id as usize].op, |v| {
                if let V::Inst(src) = v {
                    *needed.entry(src).or_default() += 1;
                }
            });
        }
        let stats = ConeStats { cost, tex_ops, mem_ops, insts: moved.len() };
        let worthwhile = if dynamic_uniform {
            stats.cost >= WAVE_SKIP_MIN_COST
                && (stats.tex_ops >= 1 || stats.mem_ops >= 3 || stats.insts >= WAVE_SKIP_MIN_PURE_INSTS)
        } else {
            stats.cost >= UNIFORM_MIN_COST && (stats.mem_ops >= 1 || stats.insts >= UNIFORM_MIN_PURE_INSTS)
        };
        if !worthwhile {
            return None;
        }
        moved.reverse();
        Some((moved, stats))
    }

    fn split_material_arm(&mut self, b: usize, gate: Gate) {
        let arm = self.new_block();
        let join = self.new_block();
        let mut body = std::mem::take(&mut self.blocks[b].body);
        self.blocks[join].body = body.split_off(gate.end);
        let selects = body.split_off(gate.start);
        let mut moving = gate.moved.iter().copied().peekable();
        body.retain(|id| moving.next_if_eq(id).is_none());
        self.blocks[b].body = body;
        self.blocks[arm].body = gate.moved;

        let term = self.blocks[b].term.take();
        for &succ in successors(term).iter() {
            for &phi in &self.blocks[succ].phis {
                if let Op::Phi(ref mut incoming) = self.insts[phi as usize].op {
                    for (_, pred) in incoming {
                        if *pred == b {
                            *pred = join;
                        }
                    }
                }
            }
        }
        self.blocks[join].term = term;
        self.blocks[arm].term = Some(Term::Br(join));

        if gate.dynamic_uniform {
            let i1_ty = self.int(1);
            let i32_ty = self.int(32);
            let vote_pred = if gate.take_true {
                gate.condition
            } else {
                let true_v = self.bool(true);
                let not_id = self.insts.len() as u32;
                self.insts.push(Inst { ty: i1_ty, op: Op::Bin(Bin::Xor, gate.condition, true_v) });
                self.blocks[b].body.push(not_id);
                V::Inst(not_id)
            };
            let sig = self.func_ty(i1_ty, vec![i32_ty, i1_ty]);
            self.ptr(sig);
            let V::Func(f_any) = self.function("dx.op.waveAnyTrue", sig, Some(Attr::NoUnwind), false) else {
                unreachable!()
            };
            let op_any = self.i32(113);
            let any_id = self.insts.len() as u32;
            self.insts.push(Inst { ty: i1_ty, op: Op::Call(f_any, vec![op_any, vote_pred]) });
            self.skip_votes.push(any_id);
            self.blocks[b].body.push(any_id);
            self.blocks[b].term = Some(Term::CondBr(V::Inst(any_id), arm, join));

            for &id in &selects {
                let ty = self.insts[id as usize].ty;
                let Op::Select(cond, t, f) = self.insts[id as usize].op else {
                    unreachable!()
                };
                let bypass = if gate.take_true { f } else { t };
                let arm_sel_id = self.insts.len() as u32;
                self.insts.push(Inst { ty, op: Op::Select(cond, t, f) });
                self.blocks[arm].body.push(arm_sel_id);
                self.insts[id as usize].op = Op::Phi(vec![(V::Inst(arm_sel_id), arm), (bypass, b)]);
            }
        } else {
            let (yes, no) = if gate.take_true { (arm, join) } else { (join, arm) };
            self.blocks[b].term = Some(Term::CondBr(gate.condition, yes, no));
            for &id in &selects {
                let Op::Select(_, t, f) = self.insts[id as usize].op else {
                    unreachable!()
                };
                let (taken, bypass) = if gate.take_true { (t, f) } else { (f, t) };
                self.insts[id as usize].op = Op::Phi(vec![(taken, arm), (bypass, b)]);
            }
        }
        self.blocks[join].phis = selects;
    }
}

#[cfg(test)]
mod tests {
    use super::{Attr, Bin, Gated, MAX_BLOCKS_FOR_GATING, Module, Term, lighting_gates_of, switch_asked, switch_on};
    use crate::emit::bitcode::interp::{Event, first_difference, run};
    use crate::emit::bitcode::pred;

    #[test]
    fn a_vote_that_skips_work_no_lane_needs_changes_no_result() {
        let mut m = Module::default();
        let (i32t, b) = (m.int(32), m.new_block());
        let words = m.array(3, i32t);
        let shared = m.global("shared", words, 3);
        let places = [0, 1, 2].map(|k| m.i32(k));
        let [x, y] = [places[0], places[1]].map(|k| {
            let at = m.element(b, shared, k);
            m.load(b, at)
        });
        let (zero, three) = (m.i32(0), m.i32(3));
        let low = m.bin(b, Bin::And, y, three);
        let wanted = m.cmp(b, pred::NE, low, zero);
        let mut made = x;
        for k in 0..80 {
            let step = m.i32(k | 1);
            made = m.bin(b, if k % 2 == 0 { Bin::Mul } else { Bin::Xor }, made, step);
        }
        let kept = m.select(b, wanted, made, zero);
        let at = m.element(b, shared, places[2]);
        m.store(b, at, kept);
        m.terminate(b, Term::Ret);
        let mut skipped = m.clone();
        assert_eq!(skipped.guard_material_work_with(false, true, true, false).wave, 1);
        let mut seen = [false; 2];
        for seed in 0..64 {
            let (whole, part) = (run(&m, seed), run(&skipped, seed));
            assert_eq!(first_difference(&whole, &part), None, "seed {seed}");
            let [Event::Shared { value, .. }] = part.events[..] else { panic!("{:?}", part.events) };
            seen[usize::from(value != 0)] = true;
        }
        assert_eq!(seen, [true; 2]);
    }

    #[test]
    fn the_ways_out_of_limited_loops_do_not_cost_a_large_program_its_gates() {
        let gated = |blocks: usize, exits: usize| {
            let mut m = Module::default();
            let void = m.void();
            let main = m.func_ty(void, vec![]);
            m.ptr(main);
            m.function("main", main, None, true);
            let all: Vec<usize> = (0..blocks).map(|_| m.new_block()).collect();
            let (i32t, zero, one) = (m.int(32), m.i32(0), m.i32(1));
            let id = m.emit_dx_op(all[0], "threadId.i32", Attr::ReadNone, i32t, 93, &[zero]);
            let wanted = m.cmp(all[0], pred::EQ, id, one);
            let work = (0..24).fold(id, |v, _| m.bin(all[0], Bin::Mul, v, id));
            m.select(all[0], wanted, work, zero);
            for w in all.windows(2) {
                m.terminate(w[0], Term::Br(w[1]));
            }
            m.terminate(all[blocks - 1], Term::Ret);
            (0..exits).for_each(|_| m.mark_limit_exit());
            m.guard_material_work_with(false, true, true, false)
        };
        let (none, one) = (Gated::default(), Gated { uniform: 0, wave: 1 });
        assert_eq!([gated(MAX_BLOCKS_FOR_GATING, 0), gated(MAX_BLOCKS_FOR_GATING + 1, 0)], [one, none]);
        assert_eq!([gated(MAX_BLOCKS_FOR_GATING + 3, 3), gated(MAX_BLOCKS_FOR_GATING + 4, 3)], [one, none]);
    }

    #[test]
    fn gates_follow_the_wave_skip_unless_asked_apart() {
        assert!(lighting_gates_of(None, true));
        assert!(!lighting_gates_of(None, false));
        assert!(lighting_gates_of(Some("1"), false));
        assert!(!lighting_gates_of(Some("0"), true));
        assert!(!lighting_gates_of(Some(" off "), true));
        assert!(switch_on(None));
        assert!(!switch_on(Some("no")));
        assert!(!switch_asked(None));
        assert!(switch_asked(Some(" ON ")));
    }
}
