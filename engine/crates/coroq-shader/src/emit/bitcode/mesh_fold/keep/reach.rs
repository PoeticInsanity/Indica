// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::super::{Module, Ty, V};
use super::super::{NOWHERE, Tree};

pub(super) struct Reach {
    pub(super) at_end: Vec<usize>,
    joins: Vec<usize>,
}

const NOT_YET: usize = 0;
const MADE: usize = 1;

impl Reach {
    pub(super) fn values(&self, m: &mut Module, preds: &[Vec<usize>], ty: Ty, first: V, made: V) -> Vec<V> {
        let mut values = vec![first, made];
        values.extend(self.joins.iter().map(|&b| m.phi(b, ty)));
        for (k, &b) in self.joins.iter().enumerate() {
            let incoming = preds[b].iter().map(|&p| (values[self.at_end[p]], p)).collect();
            m.set_phi(values[k + 2], incoming);
        }
        values
    }
}

impl Module {
    pub(super) fn reach(&self, tree: &Tree, among: &[bool], start: usize, made_in: usize) -> Reach {
        let mut at_end = vec![NOWHERE; self.blocks.len()];
        let mut joins = Vec::new();
        for &b in tree.order.iter().filter(|&&b| among[b]) {
            at_end[b] = if b == made_in {
                MADE
            } else if b == start {
                NOT_YET
            } else {
                let mut came = tree.preds[b].iter().map(|&p| at_end[p]).filter(|&s| s != NOWHERE);
                let first = came.next().unwrap_or(NOT_YET);
                if came.all(|s| s == first) {
                    first
                } else {
                    joins.push(b);
                    joins.len() + 1
                }
            };
        }
        Reach { at_end, joins }
    }
}
