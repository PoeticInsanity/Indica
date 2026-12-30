use super::{Bin, Module, Op, Term, TypeDef, V, for_each_operand, pred, successors};

pub(crate) fn strict_kind(kind: u32) -> bool {
    matches!(kind, 3..=7 | 17..=19)
}

pub(crate) fn target_kind(kind: u32) -> bool {
    kind == 16
}

fn unless_zero(on: &std::sync::OnceLock<bool>, switch: &str) -> bool {
    *on.get_or_init(|| std::env::var_os(switch).is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

fn scaled_guards() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    unless_zero(&ON, "COROQ_FASTFP_SCALED_GUARDS")
}

fn whole_positions() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    unless_zero(&ON, "COROQ_FASTFP_WHOLE_POSITIONS")
}

impl Module {
    pub fn set_fast_fp(&mut self, on: bool) {
        self.fast_fp = on;
    }

    pub fn set_strict_outputs(&mut self, ids: Vec<u32>) {
        self.strict_outputs = ids;
    }

    pub fn set_targets(&mut self, ids: Vec<u32>) {
        self.targets = ids;
    }

    pub fn keep_exact(&mut self, v: V) {
        if let V::Inst(i) = v {
            self.exact_fp.push(i);
        }
    }

    fn f32_const(&self, v: V) -> Option<f32> {
        match v {
            V::Const(i) => match self.consts[i as usize].1 {
                super::Const::Float(bits) if matches!(self.types[self.consts[i as usize].0.0 as usize], TypeDef::Float) => {
                    Some(f32::from_bits(bits))
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn is_float(&self, i: u32) -> bool {
        matches!(self.types[self.insts[i as usize].ty.0 as usize], TypeDef::Float)
    }

    pub(crate) fn may_be_non_finite(&self, v: V, depth: u32) -> bool {
        match v {
            V::Const(_) => self.f32_const(v).is_some_and(|x| !x.is_finite()),
            V::Inst(idx) => {
                let inst = &self.insts[idx as usize];
                match &inst.op {
                    Op::Bin(Bin::SDiv, _, _) => self.is_float(idx),
                    Op::Call(f, args) => {
                        if self.funcs[*f as usize].name != "dx.op.unary.f32" {
                            return false;
                        }
                        match args.first().and_then(|&op| self.int_value(op)) {
                            Some(21 | 23 | 25) => true,
                            Some(6) if depth > 0 => args.get(1).is_some_and(|&a| self.may_be_non_finite(a, depth - 1)),
                            _ => false,
                        }
                    }
                    Op::Bin(Bin::Mul, a, b)
                        if depth > 0
                            && self.is_float(idx)
                            && (matches!(a, V::Const(_)) || matches!(b, V::Const(_)))
                            && scaled_guards() =>
                    {
                        self.may_be_non_finite(*a, depth - 1) || self.may_be_non_finite(*b, depth - 1)
                    }
                    Op::Bin(Bin::Sub, a, b) if depth > 0 && self.is_float(idx) && self.f32_const(*a) == Some(0.0) => {
                        self.may_be_non_finite(*b, depth - 1)
                    }
                    Op::Select(_, t, f) if depth > 0 => {
                        self.may_be_non_finite(*t, depth - 1) || self.may_be_non_finite(*f, depth - 1)
                    }
                    Op::Phi(arms) if depth > 0 => arms.iter().any(|&(a, _)| self.may_be_non_finite(a, depth - 1)),
                    Op::Cast(super::Cast::Bitcast, x) if depth > 0 => self.may_be_non_finite(*x, depth - 1),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    pub(super) fn strict_fp_insts(&self) -> Vec<bool> {
        let mut strict = vec![false; self.insts.len()];
        for &i in &self.exact_fp {
            if let Some(s) = strict.get_mut(i as usize) {
                *s = true;
            }
        }
        let mut work: Vec<u32> = Vec::new();
        let mut positions = Vec::new();
        let mut placed = Vec::new();
        let mark = |v: V, strict: &mut [bool], work: &mut Vec<u32>| {
            if let V::Inst(idx) = v
                && !strict[idx as usize]
            {
                strict[idx as usize] = true;
                work.push(idx);
            }
        };
        let mut has_stores = false;
        for (at, blk) in self.blocks.iter().enumerate() {
            for &i in &blk.body {
                let inst = &self.insts[i as usize];
                match &inst.op {
                    Op::Store(..) => has_stores = true,
                    Op::Bin(Bin::SDiv, _, _) if self.is_float(i) => strict[i as usize] = true,
                    Op::Bin(Bin::Add | Bin::Sub | Bin::Mul, a, b)
                        if self.is_float(i) && (self.may_be_non_finite(*a, 2) || self.may_be_non_finite(*b, 2)) =>
                    {
                        strict[i as usize] = true;
                    }
                    Op::Cmp(p, a, b) if matches!(*p, pred::ORD | pred::UNO) => {
                        mark(*a, &mut strict, &mut work);
                        mark(*b, &mut strict, &mut work);
                    }
                    Op::Call(f, args) => {
                        let name = self.funcs[*f as usize].name.as_str();
                        if !self.strict_outputs.is_empty()
                            && (name.starts_with("dx.op.storeOutput.") || name.starts_with("dx.op.storeVertexOutput."))
                            && let Some(&sig) = args.get(1)
                            && let Some(id) = self.int_value(sig)
                            && u32::try_from(id).is_ok_and(|id| self.strict_outputs.contains(&id))
                            && let Some(&val) = args.get(4)
                        {
                            positions.push(val);
                            placed.push(at);
                            mark(val, &mut strict, &mut work);
                        } else if name.starts_with("dx.op.isSpecialFloat.")
                            && let Some(&val) = args.get(1)
                        {
                            mark(val, &mut strict, &mut work);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut seeded_lds = false;
        while let Some(i) = work.pop() {
            if matches!(self.insts[i as usize].op, Op::Load(..)) && has_stores && !seeded_lds {
                seeded_lds = true;
                for blk in &self.blocks {
                    for &s in &blk.body {
                        if let Op::Store(_, val) = self.insts[s as usize].op {
                            mark(val, &mut strict, &mut work);
                        }
                    }
                }
            }
            for_each_operand(&self.insts[i as usize].op, |v| mark(v, &mut strict, &mut work));
        }
        if whole_positions() {
            positions.extend(self.conditions_before(&placed));
            self.keep_whole(positions, &mut strict);
        }
        strict
    }

    fn conditions_before(&self, ends: &[usize]) -> impl Iterator<Item = V> {
        let mut before = vec![Vec::new(); self.blocks.len()];
        for (from, blk) in self.blocks.iter().enumerate() {
            successors(blk.term).iter().for_each(|&to| before[to].push(from));
        }
        let mut leads = vec![false; self.blocks.len()];
        let mut work: Vec<usize> = ends.iter().flat_map(|&end| before[end].iter().copied()).collect();
        while let Some(at) = work.pop() {
            if !std::mem::replace(&mut leads[at], true) {
                work.extend(&before[at]);
            }
        }
        self.blocks.iter().zip(leads).filter_map(|(blk, leads)| match blk.term {
            Some(Term::CondBr(condition, ..)) if leads => Some(condition),
            _ => None,
        })
    }

    fn keep_whole(&self, mut work: Vec<V>, strict: &mut [bool]) {
        let mut walked = vec![false; strict.len()];
        let mut stores_too = true;
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else { continue };
            if std::mem::replace(&mut walked[i as usize], true) {
                continue;
            }
            strict[i as usize] = true;
            let op = &self.insts[i as usize].op;
            if matches!(op, Op::Load(..)) && std::mem::take(&mut stores_too) {
                let kept = self.blocks.iter().flat_map(|blk| &blk.body);
                work.extend(kept.filter_map(|&s| if let Op::Store(_, val) = self.insts[s as usize].op { Some(val) } else { None }));
            }
            for_each_operand(op, |v| work.push(v));
        }
    }

    pub(super) fn fast_bin(&self, i: u32, strict: &[bool]) -> bool {
        let Op::Bin(op, a, _) = self.insts[i as usize].op else { return false };
        matches!(op, Bin::Add | Bin::Sub | Bin::Mul | Bin::SDiv)
            && self.is_float(i)
            && !strict[i as usize]
            && !(op == Bin::Sub && self.f32_const(a) == Some(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Attr, Module, Term, V, pred};
    use super::Bin;

    fn module() -> (Module, usize, V) {
        let mut m = Module::default();
        let b = m.new_block();
        let f32t = m.float();
        let g = m.global("x", f32t, 3);
        let x = m.load(b, g);
        (m, b, x)
    }

    fn index(v: V) -> usize {
        match v {
            V::Inst(i) => i as usize,
            _ => panic!("not an instruction"),
        }
    }

    #[test]
    fn plain_arithmetic_is_fast_and_negation_is_not() {
        let (mut m, b, x) = module();
        let two = m.f32(2f32.to_bits());
        let zero = m.f32(0);
        let mul = m.bin(b, Bin::Mul, x, two);
        let add = m.bin(b, Bin::Add, mul, x);
        let neg = m.bin(b, Bin::Sub, zero, add);
        let strict = m.strict_fp_insts();
        assert!(m.fast_bin(index(mul) as u32, &strict));
        assert!(m.fast_bin(index(add) as u32, &strict));
        assert!(!m.fast_bin(index(neg) as u32, &strict));
    }

    #[test]
    fn quotients_and_arithmetic_on_possible_infinities_stay_strict() {
        let (mut m, b, x) = module();
        let one = m.f32(1f32.to_bits());
        let div = m.bin(b, Bin::SDiv, one, x);
        let after = m.bin(b, Bin::Mul, div, x);
        let f32t = m.float();
        let i32t = m.int(32);
        let fty = m.func_ty(f32t, vec![i32t, f32t]);
        let log = m.function("dx.op.unary.f32", fty, Some(Attr::ReadNone), false);
        let op = m.i32(23);
        let l = m.call(b, log, vec![op, x]);
        let quarter = m.f32(0.25f32.to_bits());
        let scaled = m.bin(b, Bin::Mul, l, quarter);
        let other = m.bin(b, Bin::Mul, x, quarter);
        let strict = m.strict_fp_insts();
        for v in [div, after, scaled] {
            assert!(strict[index(v)]);
        }
        assert!(!strict[index(other)]);
    }

    #[test]
    fn a_constant_scale_keeps_a_possible_infinity() {
        let (mut m, b, x) = module();
        let one = m.f32(1f32.to_bits());
        let quarter = m.f32(0.25f32.to_bits());
        let inv = m.bin(b, Bin::SDiv, one, x);
        let both = [m.bin(b, Bin::Mul, x, inv), m.bin(b, Bin::Mul, inv, x)];
        for dynamic in both {
            assert!(!m.may_be_non_finite(dynamic, 3));
        }
        let mut value = inv;
        for depth in 1..=4 {
            value = m.bin(b, Bin::Mul, quarter, value);
            assert!(!m.may_be_non_finite(value, depth - 1));
            assert!(m.may_be_non_finite(value, depth));
        }
        let ordinary = m.bin(b, Bin::Mul, quarter, quarter);
        assert!(!m.may_be_non_finite(ordinary, 3));
        for scaled in [m.bin(b, Bin::Mul, inv, quarter), m.bin(b, Bin::Mul, quarter, inv)] {
            assert!(m.may_be_non_finite(scaled, 3));
            let mask = m.bin(b, Bin::Mul, x, scaled);
            let strict = m.strict_fp_insts();
            assert!(strict[index(mask)], "a product with a scaled reciprocal keeps its exact form");
        }
    }

    #[test]
    fn a_nan_test_keeps_its_cone() {
        let (mut m, b, x) = module();
        let two = m.f32(2f32.to_bits());
        let y = m.bin(b, Bin::Mul, x, two);
        let z = m.bin(b, Bin::Add, y, two);
        let _ = m.cmp(b, pred::UNO, z, z);
        let w = m.bin(b, Bin::Add, x, two);
        let strict = m.strict_fp_insts();
        assert!(strict[index(y)] && strict[index(z)]);
        assert!(!strict[index(w)]);
    }

    fn position_and_colour(m: &mut Module, b: usize, values: [V; 2]) -> Vec<bool> {
        let void = m.void();
        let (i32t, i8t, f32t) = (m.int(32), m.int(8), m.float());
        let fty = m.func_ty(void, vec![i32t, i32t, i32t, i8t, f32t]);
        let store = m.function("dx.op.storeOutput.f32", fty, Some(Attr::NoUnwind), false);
        let (op, row, col) = (m.i32(5), m.i32(0), m.i8(0));
        for (sig, v) in values.into_iter().enumerate() {
            let sig = m.i32(sig as u32);
            m.call(b, store, vec![op, sig, row, col, v]);
        }
        m.set_strict_outputs(vec![0]);
        m.strict_fp_insts()
    }

    #[test]
    fn only_the_strict_outputs_cone_stays_strict() {
        let (mut m, b, x) = module();
        let two = m.f32(2f32.to_bits());
        let pos = m.bin(b, Bin::Mul, x, two);
        let colour = m.bin(b, Bin::Add, x, two);
        let strict = position_and_colour(&mut m, b, [pos, colour]);
        assert!(strict[index(pos)]);
        assert!(!strict[index(colour)]);
    }

    #[test]
    fn what_comes_before_a_quotient_leads_to_the_position_too() {
        let (mut m, b, x) = module();
        let [one, two] = [1f32, 2f32].map(|v| m.f32(v.to_bits()));
        let bent = m.bin(b, Bin::Mul, x, two);
        let moved = m.bin(b, Bin::Add, bent, one);
        let near = m.bin(b, Bin::SDiv, one, x);
        let pos = m.bin(b, Bin::Mul, near, moved);
        let colour = m.bin(b, Bin::Sub, x, two);
        let strict = position_and_colour(&mut m, b, [pos, colour]);
        for v in [pos, near, moved, bent] {
            assert!(strict[index(v)]);
        }
        assert!(!strict[index(colour)]);
    }

    #[test]
    fn the_condition_that_chooses_a_position_is_exact_too() {
        let (mut m, b, x) = module();
        let [half, two] = [0.5f32, 2f32].map(|v| m.f32(v.to_bits()));
        let [bent, placed, lit, end] = [(); 4].map(|()| m.new_block());
        let reach = m.bin(b, Bin::Mul, x, two);
        let close = m.cmp(b, pred::OLT, reach, half);
        m.terminate(b, Term::CondBr(close, bent, placed));
        m.terminate(bent, Term::Br(placed));
        let colour = m.bin(placed, Bin::Add, x, half);
        let strict_already = position_and_colour(&mut m, placed, [x, colour]);
        assert!(strict_already[index(reach)] && !strict_already[index(colour)]);
        let shade = m.bin(placed, Bin::Mul, colour, two);
        let bright = m.cmp(placed, pred::OLT, shade, half);
        m.terminate(placed, Term::CondBr(bright, lit, end));
        m.terminate(lit, Term::Br(end));
        m.terminate(end, Term::Ret);
        let strict = m.strict_fp_insts();
        assert!(strict[index(reach)]);
        assert!(!strict[index(shade)] && !strict[index(colour)]);
    }

    #[test]
    fn the_strict_kinds() {
        let kinds: Vec<u32> = (0..32).filter(|&k| super::strict_kind(k)).collect();
        assert_eq!(kinds, [3, 4, 5, 6, 7, 17, 18, 19]);
    }
}
