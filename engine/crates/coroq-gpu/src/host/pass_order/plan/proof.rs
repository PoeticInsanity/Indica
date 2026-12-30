// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{Order, Pass, Shift};

fn shares(a: &Pass, b: &Pass) -> bool {
    a.touches.iter().any(|x| b.touches.iter().any(|y| (x.writes || y.writes) && x.from < y.to && y.from < x.to))
}

fn places(count: usize, order: &Order) -> Result<Vec<(usize, usize)>, &'static str> {
    let mut places = vec![None; count];
    for (step, launched) in order.steps.iter().enumerate() {
        for (at, &n) in launched.iter().enumerate() {
            if places.get_mut(n).ok_or("a pass that is not there")?.replace((step, at)).is_some() {
                return Err("a pass launched twice");
            }
        }
    }
    places.into_iter().collect::<Option<_>>().ok_or("a pass left out")
}

pub(crate) fn keeps(passes: &[Pass], shifts: &[Shift], sections: u32, order: &Order) -> Result<(), &'static str> {
    let place = places(passes.len(), order)?;
    let last = order.steps.len();
    let waits = |from: usize, to: usize| (from..=to).any(|at| order.waits_at(at));
    for (n, pass) in passes.iter().enumerate() {
        for (before, other) in passes[..n].iter().enumerate().filter(|(_, other)| shares(other, pass)) {
            if other.section < pass.section && place[before].0 >= place[n].0 {
                return Err("no wait between two passes that share something");
            }
            if place[before] >= place[n] {
                return Err("two passes that share something the other way round");
            }
        }
        if pass.section > 0 && !waits(0, place[n].0) {
            return Err("no wait before a pass that had one");
        }
        if pass.section < sections && !waits(place[n].0 + 1, last) {
            return Err("no wait behind a pass that had one");
        }
    }
    if order.shifts.len() != shifts.len() {
        return Err("a change of layout left out");
    }
    for (k, (shift, &at)) in shifts.iter().zip(&order.shifts).enumerate() {
        if at > last || !order.waits_at(at) {
            return Err("a layout that changes in no wait");
        }
        let names = |pass: &Pass| pass.touches.iter().any(|touch| touch.from == shift.texture);
        if passes.iter().enumerate().any(|(n, pass)| names(pass) && (n >= shift.behind) != (place[n].0 >= at)) {
            return Err("a pass on the other side of a change of layout");
        }
        if shifts[..k].iter().zip(&order.shifts).any(|(other, &earlier)| other.texture == shift.texture && earlier > at) {
            return Err("two changes of one layout the other way round");
        }
    }
    Ok(())
}
