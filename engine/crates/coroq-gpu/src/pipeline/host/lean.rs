// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum LeanStages {
    None,
    Vertex,
    Pixel,
    All,
}

impl LeanStages {
    pub(super) fn of(self, i: usize) -> bool {
        matches!((self, i), (Self::All, _) | (Self::Vertex, 0) | (Self::Pixel, 1))
    }

    pub(super) fn retry(
        self,
        cost: u32,
        guarded: bool,
        pair: bool,
        promoted: &[bool],
        available: impl Fn(usize) -> bool,
    ) -> Option<Self> {
        if !guarded || cost <= coroq_shader::emit::ROOT_SIGNATURE_DWORDS || !promoted.contains(&true) {
            return None;
        }
        if !pair {
            return (self == Self::None).then_some(Self::All);
        }
        debug_assert_eq!(promoted.len(), 2);
        [Self::Vertex, Self::Pixel, Self::All].into_iter().find(|&candidate| {
            candidate > self
                && promoted
                    .iter()
                    .enumerate()
                    .all(|(i, &has)| !candidate.of(i) || (has && available(i)))
        })
    }
}

pub(super) fn retry_lean(can_reduce: bool, error: &windows::core::Error) -> bool {
    can_reduce && error.code() == windows::Win32::Foundation::E_INVALIDARG
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_budget_checks_cost_and_availability() {
        use LeanStages::{All, None as Normal, Pixel, Vertex};
        for cost in [63, 64, 65, 66] {
            for guard in [false, true] {
                let choose = |available: [bool; 2]| Normal.retry(cost, guard, true, &[true, true], |i| available[i]);
                let over = guard && cost > 64;
                assert_eq!(choose([true, true]), over.then_some(Vertex));
                assert_eq!(choose([false, true]), over.then_some(Pixel));
                assert_eq!(choose([false, false]), None);
            }
        }
        assert_eq!(Pixel.retry(66, true, true, &[true, true], |i| i == 1), None);
        assert_eq!(Normal.retry(66, true, false, &[true], |_| true), Some(All));
        assert_eq!(All.retry(66, true, false, &[true], |_| true), None);
    }

    fn root_budget_chain(promoted: &[bool], mesh: bool, dwords: impl Fn(LeanStages) -> u32) -> Vec<LeanStages> {
        let mut lean = LeanStages::None;
        let mut tried = vec![lean];
        while let Some(next) = lean.retry(dwords(lean), true, !mesh, promoted, |_| true) {
            assert!(tried.len() < 8, "root budget retries must end: {tried:?}");
            lean = next;
            tried.push(lean);
        }
        tried
    }

    #[test]
    fn root_budget_retry_stops_at_the_first_stage_set_that_fits() {
        let max = coroq_shader::emit::ROOT_SIGNATURE_DWORDS;
        let (none, vs, ps, all) = (LeanStages::None, LeanStages::Vertex, LeanStages::Pixel, LeanStages::All);
        let cost = |l: LeanStages| max + 2 - 2 * u32::from(l.of(0)) - 2 * u32::from(l.of(1));
        assert_eq!(root_budget_chain(&[true, true], false, cost), [none, vs]);
        let pixel_heavy = |l: LeanStages| max + 3 - u32::from(l.of(0)) - 4 * u32::from(l.of(1));
        assert_eq!(root_budget_chain(&[true, true], false, pixel_heavy), [none, vs, ps]);
        let both = |l: LeanStages| max + 3 - 2 * u32::from(l.of(0)) - 2 * u32::from(l.of(1));
        assert_eq!(root_budget_chain(&[true, true], false, both), [none, vs, ps, all]);
        assert_eq!(root_budget_chain(&[true, true], false, |_| max + 9), [none, vs, ps, all]);
        assert_eq!(root_budget_chain(&[false, true], false, |_| max + 9), [none, ps]);
        assert_eq!(root_budget_chain(&[true, true], true, |_| max + 9), [none, all]);
        assert_eq!(root_budget_chain(&[true, true], false, |_| max), [none]);
        assert_eq!(root_budget_chain(&[false, false], false, |_| max + 9), [none]);
    }

    #[test]
    fn invalid_layouts_retry_only_while_promotions_remain() {
        use windows::Win32::Foundation::{E_INVALIDARG, E_OUTOFMEMORY};
        assert!(retry_lean(true, &E_INVALIDARG.into()));
        assert!(!retry_lean(false, &E_INVALIDARG.into()));
        assert!(!retry_lean(true, &E_OUTOFMEMORY.into()));
    }
}
