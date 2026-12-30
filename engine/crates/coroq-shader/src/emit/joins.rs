// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};

use super::{Parts, SPLIT_JOINS, UniformJoins, all_lane_blocks, exec_clear_loops, plain_wave_form, split_joins_checked, widen_joins_on_host};
use crate::native::StageIo;
use crate::resource::{Address, Role, Site, Source};

pub(super) type Alike = RefCell<HashMap<(*const Source, usize), bool>>;

#[derive(Default)]
pub(super) struct Known {
    whole: OnceCell<Option<Vec<bool>>>,
    uniform: OnceCell<Option<UniformJoins>>,
}

pub(super) struct Joins<'l> {
    pub(super) x: &'l Parts<'l>,
    pub(super) rpo: &'l [usize],
    pub(super) scalar: &'l HashMap<Site, Address>,
    pub(super) descriptors: &'l HashMap<(Site, bool), &'l Source>,
    pub(super) known: &'l Known,
    pub(super) alike: &'l Alike,
    pub(super) own: &'l dyn Fn(Site) -> bool,
}

#[cfg(test)]
thread_local! {
    pub(super) static TEST_WALKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn split_ahead(x: &Parts, known: &Known) -> Option<Vec<usize>> {
    #[cfg(test)]
    if TEST_WALKED.get() {
        return None;
    }
    let chosen = |src: &Source| matches!(src, Source::Phi { .. } | Source::Select { .. });
    if !split_joins_checked() || SPLIT_JOINS.get() || !x.res.descriptors.iter().any(|d| chosen(&d.source)) {
        return None;
    }
    let mut rpo = vec![usize::MAX; x.p.blocks.len()];
    for (n, &b) in crate::ir::reverse_postorder(&x.p.blocks).iter().enumerate() {
        rpo[b] = n;
    }
    let scalar = x.res.scalar.iter().copied().collect();
    let descriptors: HashMap<(Site, bool), &Source> =
        x.res.descriptors.iter().map(|d| ((d.site, d.role == Role::Sampler), &d.source)).collect();
    let joins = Joins {
        x,
        rpo: &rpo,
        scalar: &scalar,
        descriptors: &descriptors,
        known,
        alike: &Alike::default(),
        own: &|_| false,
    };
    if !joins.widens() || !exec_clear_loops(x.p, x.st, &[]).is_empty() {
        return None;
    }
    let needs: BTreeSet<usize> = descriptors
        .iter()
        .filter(|(key, src)| chosen(src) && rpo[key.0.0] != usize::MAX)
        .flat_map(|(key, src)| joins.split(src, key.0.0).unwrap_or_default())
        .collect();
    (!needs.is_empty()).then(|| needs.into_iter().collect())
}

impl Joins<'_> {
    fn is_whole(&self, b: usize) -> bool {
        self.whole().is_some_and(|w| w.get(b).copied().unwrap_or(false))
    }

    fn is_reached(&self, b: usize) -> bool {
        self.rpo[b] != usize::MAX
    }

    fn whole(&self) -> Option<&[bool]> {
        self.known.whole.get_or_init(|| all_lane_blocks(self.x.st)).as_deref()
    }

    fn uniform(&self) -> Option<&UniformJoins> {
        if !plain_wave_form(self.x) {
            return None;
        }
        self.known
            .uniform
            .get_or_init(|| {
                self.whole()?;
                Some(UniformJoins::of(self.x, self.scalar, self.descriptors))
            })
            .as_ref()
    }

    fn widens(&self) -> bool {
        let wave = if self.x.native.wave64 { 64 } else { 32 };
        matches!(self.x.native.io, StageIo::Cs(cs) if cs.threads.iter().product::<u32>() <= wave)
            && plain_wave_form(self.x)
            && widen_joins_on_host()
            && self.whole().is_some()
    }

    pub(super) fn split(&self, src: &Source, at: usize) -> Option<Vec<usize>> {
        if !split_joins_checked() || self.is_alike(src, at) {
            return None;
        }
        let mut preds = Vec::new();
        if self.widens() && !SPLIT_JOINS.get() {
            self.collect(src, at, &mut HashSet::new(), &mut preds);
        }
        Some(preds)
    }

    fn collect(&self, src: &Source, at: usize, visited: &mut HashSet<(*const Source, usize)>, out: &mut Vec<usize>) {
        if !visited.insert((src as *const Source, at)) || self.is_alike(src, at) {
            return;
        }
        match src {
            Source::Phi { block, args } => {
                for (&q, arg) in self.x.p.blocks[*block].preds.iter().zip(args).filter(|(q, _)| self.is_reached(**q)) {
                    if !self.is_whole(q) {
                        out.push(q);
                    }
                    self.collect(arg, q, visited, out);
                }
            }
            Source::Select { args, .. } => {
                args.iter().for_each(|a| self.collect(a, at, visited, out));
            }
            _ => {}
        }
    }

    fn is_alike(&self, src: &Source, at: usize) -> bool {
        let key = (src as *const Source, at);
        if let Some(&answer) = self.alike.borrow().get(&key) {
            return answer;
        }
        let answer = match src {
            Source::Phi { block, args } => {
                let preds = &self.x.p.blocks[*block].preds;
                let join_ok = preds.iter().filter(|q| self.is_reached(**q)).all(|&q| self.is_whole(q))
                    || self.uniform().is_some_and(|uj| {
                        uj.is_uniform_join(self.x.p, self.x.st, *block, at) && self.leaves_are_uniform(src, uj)
                    });
                join_ok && preds.iter().zip(args).all(|(&q, a)| !self.is_reached(q) || self.is_alike(a, q))
            }
            Source::Select { scc, args } => {
                let scc_ok = self.is_whole(at) || self.uniform().is_some_and(|uj| uj.wave_uniform.contains(scc));
                scc_ok && args.iter().all(|a| self.is_alike(a, at))
            }
            Source::Fetched { .. } | Source::Lanes { .. } | Source::LanePhi { .. } => false,
            Source::Loaded { load, .. } => !self.x.res.waterfall.loads.contains(load) && !(self.own)(*load),
            Source::Built { .. } | Source::Constant(_) => true,
        };
        self.alike.borrow_mut().insert(key, answer);
        answer
    }

    fn leaves_are_uniform(&self, src: &Source, uj: &UniformJoins) -> bool {
        match src {
            Source::Phi { args, .. } => args.iter().all(|a| self.leaves_are_uniform(a, uj)),
            Source::Select { scc, args } => uj.wave_uniform.contains(scc) && args.iter().all(|a| self.leaves_are_uniform(a, uj)),
            Source::Loaded { load, .. } => {
                !self.x.res.waterfall.loads.contains(load)
                    && !(self.own)(*load)
                    && self.scalar.get(load).is_some_and(|a| a.dynamic.is_none_or(|d| uj.wave_uniform.contains(&d)))
            }
            Source::Built { address, .. } => address.dynamic.is_none_or(|d| uj.wave_uniform.contains(&d)),
            Source::Constant(_) => true,
            Source::Fetched { .. } | Source::Lanes { .. } | Source::LanePhi { .. } => false,
        }
    }
}
