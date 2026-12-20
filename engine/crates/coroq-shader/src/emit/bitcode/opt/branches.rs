use super::{Module, Op, Term, V, pred};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Branches {
    Off,
    Plain,
    Skinning,
}

impl Branches {
    pub(super) fn for_shader(amd: bool, hash: u64) -> Self {
        Self::for_shader_with(amd, hash, plain_branches())
    }

    fn for_shader_with(amd: bool, hash: u64, plain: bool) -> Self {
        match (amd, hash) {
            (true, 0xdd24ff46af3ae6ee) => Self::Skinning,
            (true, 0x9991e29feaa26e3e) => Self::Plain,
            (true, _) if plain => Self::Plain,
            _ => Self::Off,
        }
    }
}

fn plain_branches_from(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

fn plain_branches() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| plain_branches_from(std::env::var("COROQ_AMD_PLAIN_BRANCHES").ok().as_deref()))
}

impl Module {
    pub(super) fn branch_on_plain_conditions(&mut self) -> bool {
        let mut changed = false;
        for b in 0..self.blocks.len() {
            let Some(Term::CondBr(mut c, mut t, mut f)) = self.blocks[b].term else {
                continue;
            };
            if t == f {
                continue;
            }
            for _ in 0..64 {
                let Some(inner) = self.bool_not(c) else { break };
                c = inner;
                std::mem::swap(&mut t, &mut f);
                changed = true;
            }
            self.blocks[b].term = Some(Term::CondBr(c, t, f));
        }
        changed
    }

    pub(super) fn fold_ped_search(&mut self) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let tree = self.dominator_tree();
        let compare = |test: V, k: u32| {
            let V::Inst(i) = test else { return None };
            let Op::Cmp(op, a, b) = self.insts[i as usize].op else {
                return None;
            };
            if !matches!(op, pred::EQ | pred::NE) {
                return None;
            }
            let constant = Some((32, u64::from(k)));
            if self.int_k(a) == constant {
                Some((b, op == pred::EQ))
            } else if self.int_k(b) == constant {
                Some((a, op == pred::EQ))
            } else {
                None
            }
        };
        for &join in &tree.order {
            let Some(Term::CondBr(test, yes, no)) = self.blocks[join].term else {
                continue;
            };
            let Some((V::Inst(phi), equal)) = compare(test, u32::MAX) else {
                continue;
            };
            let found = if equal { no } else { yes };
            if yes == no || found == 0 || tree.preds[found][..] != [join] || !self.blocks[join].phis.contains(&phi) {
                continue;
            }
            let Op::Phi(incoming) = &self.insts[phi as usize].op else {
                continue;
            };
            let missing = |v| self.int_k(v) == Some((32, u64::from(u32::MAX)));
            if !incoming.iter().any(|&(v, _)| missing(v))
                || incoming.len() != tree.preds[join].len()
                || incoming.iter().any(|&(_, from)| !tree.preds[join].contains(&from))
                || tree.preds[join].iter().any(|p| !incoming.iter().any(|(_, from)| from == p))
            {
                continue;
            }
            let Some(mut arm) =
                incoming.iter().filter_map(|&(v, from)| (!missing(v)).then_some(from)).reduce(|a, b| tree.common(a, b))
            else {
                continue;
            };
            while arm != 0 {
                if let [first] = tree.preds[arm][..]
                    && Self::dominates(&tree.idom, first, join)
                    && !Self::dominates(&tree.idom, arm, join)
                    && let Some(Term::CondBr(c, t, f)) = self.blocks[first].term
                    && t != f
                    && let Some((V::Inst(_), empty)) = compare(c, 0)
                    && arm == (if empty { f } else { t })
                    && let Some((again, t, f)) = tree.order.iter().find_map(|&b| match self.blocks[b].term {
                        Some(Term::CondBr(test, t, f))
                            if test == c && t != f && Self::dominates(&tree.idom, found, b) =>
                        {
                            Some((b, t, f))
                        }
                        _ => None,
                    })
                {
                    let known = self.bool(!empty);
                    self.blocks[again].term = Some(Term::CondBr(known, t, f));
                    return true;
                }
                arm = tree.idom[arm];
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{Branches, plain_branches_from};

    #[test]
    fn plain_branches_cover_every_amd_program_but_skinning() {
        for (hash, expected) in [
            (0xdd24ff46af3ae6ee, Branches::Skinning),
            (0x9991e29feaa26e3e, Branches::Plain),
            (0xd4138679ab986ea5, Branches::Plain),
            (0x4a61ecb2d9d2b19e, Branches::Plain),
            (0, Branches::Plain),
        ] {
            assert_eq!(Branches::for_shader_with(true, hash, true), expected, "{hash:016x}");
            assert_eq!(Branches::for_shader_with(false, hash, true), Branches::Off, "{hash:016x}");
        }
        assert_eq!(Branches::for_shader_with(true, 0x9991e29feaa26e3e, false), Branches::Plain);
        assert_eq!(Branches::for_shader_with(true, 0x4a61ecb2d9d2b19e, false), Branches::Off);
        assert!(plain_branches_from(None) && plain_branches_from(Some("1")) && !plain_branches_from(Some(" 0 ")));
        assert!(crate::SWITCHES.contains(&"COROQ_AMD_PLAIN_BRANCHES"), "out of the cache key");
    }
}
