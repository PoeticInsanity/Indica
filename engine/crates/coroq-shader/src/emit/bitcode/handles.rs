// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Const, Module, Op, V};

pub(super) const UAV: i64 = 1 << 12;

impl Module {
    pub(super) fn intrinsic(&self, value: V) -> Option<(i64, &[V])> {
        let V::Inst(i) = value else { return None };
        let Op::Call(_, args) = &self.insts[i as usize].op else {
            return None;
        };
        Some((self.int_value(*args.first()?)?, &args[1..]))
    }

    pub(super) fn properties(&self, handle: V) -> Option<(i64, V)> {
        let (216, [_, V::Const(p)]) = self.intrinsic(handle)? else {
            return None;
        };
        let Const::Aggregate(fields) = &self.consts[*p as usize].1 else {
            return None;
        };
        Some((self.int_value(V::Const(fields[0]))?, V::Const(fields[1])))
    }

    pub(super) fn read_only(&self, handle: V) -> bool {
        self.properties(handle).is_some_and(|(kind, _)| kind & UAV == 0)
    }
}
