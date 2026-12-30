// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;

use crate::submission::draw::reach::Touch;

pub(crate) mod proof;
#[cfg(test)]
mod tests;

pub(crate) const MOST: usize = u128::BITS as usize;

pub(crate) struct Pass<'a> {
    pub(crate) touches: &'a [Touch],
    pub(crate) section: u32,
    pub(crate) groups: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Shift {
    pub(crate) texture: u64,
    pub(crate) behind: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) steps: Vec<Vec<usize>>,
    pub(crate) shifts: Vec<usize>,
    pub(crate) head: bool,
    pub(crate) tail: bool,
}

impl Order {
    pub(crate) fn waits(&self) -> u32 {
        (self.steps.len() - 1) as u32 + u32::from(self.head) + u32::from(self.tail)
    }

    pub(crate) fn waits_at(&self, boundary: usize) -> bool {
        match boundary {
            0 => self.head,
            last if last == self.steps.len() => self.tail,
            _ => true,
        }
    }

    pub(crate) fn turned_round(&mut self, met: &[u128]) {
        self.steps.iter_mut().filter(|step| apart(step, met)).for_each(|step| step.reverse());
    }
}

struct Cell {
    from: u64,
    to: u64,
    met: Vec<(u8, Touch)>,
}

fn written(passes: &[Pass]) -> Vec<Cell> {
    let writes = passes.iter().flat_map(|pass| pass.touches).filter(|touch| touch.writes);
    let mut ranges: Vec<(u64, u64)> = writes.map(|touch| (touch.from, touch.to)).collect();
    ranges.sort_unstable();
    let mut cells: Vec<Cell> = Vec::new();
    for (from, to) in ranges {
        match cells.last_mut().filter(|cell| from < cell.to) {
            Some(cell) => cell.to = cell.to.max(to),
            None => cells.push(Cell { from, to, met: Vec::new() }),
        }
    }
    cells
}

pub(crate) fn met(passes: &[Pass]) -> Vec<u128> {
    let mut cells = written(passes);
    let mut each = Vec::with_capacity(passes.len());
    for (n, pass) in passes.iter().enumerate() {
        let mut all = 0u128;
        for touch in pass.touches {
            let first = cells.partition_point(|cell| cell.to <= touch.from);
            for cell in cells[first..].iter_mut().take_while(|cell| cell.from < touch.to) {
                all = cell.met.iter().filter(|(_, met)| met.meets(touch)).fold(all, |all, (by, _)| all | 1 << by);
                cell.met.push((n as u8, *touch));
            }
        }
        each.push(all & !(1 << n));
    }
    each
}

fn apart(step: &[usize], met: &[u128]) -> bool {
    let all = step.iter().fold(0u128, |all, &n| all | 1 << n);
    step.iter().all(|&n| met[n] & all == 0)
}

fn each_of(mut some: u128) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let n = some.trailing_zeros();
        some &= some.wrapping_sub(1);
        (n < u128::BITS).then_some(n as usize)
    })
}

struct Moved {
    texture: u64,
    reached: usize,
    shifted: usize,
}

struct Textures(Vec<Moved>);

impl Textures {
    fn of(shifts: &[Shift]) -> Self {
        let mut named: Vec<u64> = shifts.iter().map(|shift| shift.texture).collect();
        named.sort_unstable();
        named.dedup();
        Textures(named.into_iter().map(|texture| Moved { texture, reached: 0, shifted: 0 }).collect())
    }

    fn shifts(&mut self, texture: u64) -> usize {
        let Some(moved) = self.at(texture) else { return 0 };
        moved.shifted = moved.shifted.max(moved.reached);
        moved.shifted
    }

    fn at(&mut self, texture: u64) -> Option<&mut Moved> {
        let at = self.0.binary_search_by_key(&texture, |moved| moved.texture).ok()?;
        self.0.get_mut(at)
    }
}

pub(crate) fn order(passes: &[Pass], met: &[u128], shifts: &[Shift], sections: u32) -> Option<Order> {
    if !(2..=MOST).contains(&passes.len()) {
        return None;
    }
    let mut textures = Textures::of(shifts);
    let mut levels: Vec<usize> = Vec::with_capacity(passes.len());
    let mut at: Vec<usize> = Vec::with_capacity(shifts.len());
    for (n, pass) in passes.iter().enumerate() {
        while let Some(shift) = shifts.get(at.len()).filter(|shift| shift.behind <= n) {
            at.push(textures.shifts(shift.texture));
        }
        let behind = each_of(met[n]).map(|before| levels[before] + usize::from(passes[before].section < pass.section));
        let mut level = behind.max().unwrap_or(0);
        for touch in pass.touches {
            level = level.max(textures.at(touch.from).map_or(0, |moved| moved.shifted));
        }
        for touch in pass.touches {
            if let Some(moved) = textures.at(touch.from) {
                moved.reached = moved.reached.max(level + 1);
            }
        }
        levels.push(level);
    }
    for shift in &shifts[at.len()..] {
        at.push(textures.shifts(shift.texture));
    }
    let count = 1 + levels.iter().max()?;
    let mut order = Order { steps: vec![Vec::new(); count], shifts: at, head: false, tail: false };
    for (n, &level) in levels.iter().enumerate() {
        order.steps[level].push(n);
    }
    order.head = order.steps[0].iter().any(|&n| passes[n].section > 0);
    if !order.head {
        order.shifts.iter_mut().filter(|at| **at == 0).for_each(|at| *at = 1);
    }
    order.tail = order.shifts.contains(&count) || order.steps[count - 1].iter().any(|&n| passes[n].section < sections);
    for step in order.steps.iter_mut().filter(|step| apart(step, met)) {
        step.sort_by_key(|&n| Reverse(passes[n].groups));
    }
    (order.waits() < sections).then_some(order)
}
