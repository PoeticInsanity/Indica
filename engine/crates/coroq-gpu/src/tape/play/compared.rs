// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::Result;

use super::super::record::{COPIES, FINALS, HANDLES, HEAP, LENT, PIECES, TEXTURES};
use super::Player;
use crate::memory::shadow::recorded as copies;
use crate::memory::streamed::card_pieces::recorded as pieces;
use crate::memory::{fed_heap, finals, regions};
use crate::raytracing::structures::recorded as structures;
use crate::textures::events::recorded as streamed;
use crate::textures::mips::recorded as handles;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compared {
    pub table: &'static str,
    pub same: usize,
    pub missing: usize,
    pub added: usize,
    pub different: usize,
    pub examples: Vec<String>,
}

impl Compared {
    pub fn all_the_same(&self) -> bool {
        self.missing + self.added + self.different == 0
    }

    fn example(&mut self, what: &str, rows: &[&[u64]]) {
        if self.examples.len() < EXAMPLES {
            let rows: Vec<String> = rows.iter().map(|row| format!("{row:x?}")).collect();
            self.examples.push(format!("{what} {}", rows.join(", now ")));
        }
    }
}

const EXAMPLES: usize = 4;

type Named = ([u64; 2], Vec<u64>);

fn compared(table: &'static str, then: Vec<Named>, now: Vec<Named>) -> Compared {
    let mut found = Compared { table, ..Compared::default() };
    let mut now: BTreeMap<[u64; 2], Vec<u64>> = now.into_iter().collect();
    for (name, row) in then {
        match now.remove(&name) {
            Some(there) if there == row => found.same += 1,
            Some(there) => {
                found.different += 1;
                found.example("different", &[&[&name[..], &row].concat(), &there]);
            }
            None => {
                found.missing += 1;
                found.example("missing", &[&[&name[..], &row].concat()]);
            }
        }
    }
    found.added = now.len();
    for (name, row) in now.into_iter().take(EXAMPLES) {
        found.example("added", &[&[&name[..], &row].concat()]);
    }
    found
}

fn rows<const N: usize>(words: &[u64], read: impl Fn(&[u64; N]) -> Option<Named>) -> Vec<Named> {
    words.as_chunks::<N>().0.iter().filter_map(read).collect()
}

fn copy(row: &[u64; copies::ROW], object: impl Fn(u64) -> u64) -> Option<Named> {
    let [start, end, resource, flags, a, b, c, of] = *row;
    let name = if copies::loose_one(row) { !end } else { object(resource) };
    Some(([start, name], vec![end, flags, a, b, c, of & 0xffff_ffff]))
}

fn texture(row: &[u64; streamed::ROW], hosted: impl Fn(u64) -> u64) -> Option<Named> {
    let mut rest = vec![hosted(row[1]), row[2]];
    rest.extend_from_slice(&row[4..]);
    (!streamed::waits(row)).then_some(([row[0], 0], rest))
}

fn handle(row: &[u64; handles::ROW], hosted: impl Fn(u64) -> u64) -> Option<Named> {
    let mut rest = vec![hosted(row[1])];
    rest.extend_from_slice(&row[2..5]);
    rest.extend_from_slice(&row[6..]);
    Some(([row[0], 0], rest))
}

fn piece(row: &[u64; pieces::ROW]) -> Option<Named> {
    Some(([row[0], 0], row[1..].to_vec()))
}

fn ended(row: &[u64; 4]) -> Option<Named> {
    Some(([row[1], row[0]], row[2..].to_vec()))
}

fn lent(row: &[u64; 3]) -> Option<Named> {
    Some(([row[0], 0], row[1..].to_vec()))
}

fn structure(rows: &[structures::Row]) -> Vec<Named> {
    rows.iter().map(structures::Row::told).map(|[name, rest @ ..]| ([name, 0], rest.to_vec())).collect()
}

fn heap(words: &[u64]) -> Vec<Named> {
    let own = |own: &[u64; 2]| Some((*own, Vec::new()));
    words.split_first_chunk::<2>().map_or(Vec::new(), |(flags, ranges)| {
        let mut named = rows(ranges, own);
        named.push(([u64::MAX; 2], flags.to_vec()));
        named
    })
}

impl Player {
    pub fn compared(&self, frame: usize) -> Result<Vec<Compared>> {
        let then = |table: u64| self.rows(table, frame as u64);
        let same = |n: u64| n;
        let object = |address: u64| if address == 0 { 0 } else { self.program.live_at(address).unwrap_or(u64::MAX) };
        let hosted = |name: u64| if name == 0 { 0 } else { self.streamed.get(&name).map_or(u64::MAX, |hosted| Arc::as_ptr(hosted) as u64) };
        super::standing::sent()?;
        Ok(vec![
            self.memory_after(frame as u64)?,
            self.textures_after(frame as u64)?,
            self.buffers_after(frame as u64)?,
            compared("buffers", rows(&then(COPIES)?, |row| copy(row, object)), rows(&copies::rows().0, |row| copy(row, same))),
            compared("streamed geometry", rows(&then(PIECES)?, piece), rows(&pieces::rows().0, piece)),
            compared("streamed textures", rows(&then(TEXTURES)?, |row| texture(row, hosted)), rows(&streamed::rows().0, |row| texture(row, same))),
            compared("texture handles", rows(&then(HANDLES)?, |row| handle(row, hosted)), rows(&handles::rows().0, |row| handle(row, same))),
            compared("ranges written for good", rows(&then(FINALS)?, ended), rows(&finals::recorded(), ended)),
            compared("ranges lent", rows(&then(LENT)?, lent), rows(&regions::recorded(), lent)),
            compared("the title's heap", heap(&then(HEAP)?), heap(&fed_heap::recorded::facts())),
            compared(
                "ray tracing structures",
                structure(&self.structures(frame as u64)?),
                structure(&structures::Row::all(&structures::rows(false).0).unwrap_or_default()),
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_told_apart_by_their_names() {
        let row = |name: u64, value: u64| ([name, 0], vec![value]);
        let then = vec![row(1, 10), row(2, 20), row(3, 30)];
        let now = vec![row(3, 31), row(1, 10), row(4, 40), row(5, 50)];
        let found = compared("rows", then.clone(), now);
        assert_eq!([found.same, found.missing, found.added, found.different], [1, 1, 2, 1]);
        assert_eq!(found.examples, ["missing [2, 0, 14]", "different [3, 0, 1e], now [1f]", "added [4, 0, 28]", "added [5, 0, 32]"]);
        assert!(!found.all_the_same() && compared("rows", then.clone(), then).all_the_same());
    }

    #[test]
    fn two_copies_from_the_same_place_are_two_rows() {
        let [object, loose] = [[0x1000, 0x2000, 0, 0xc, 0x1000, 0x1000, 0, 19], [0x1000, 0x9000, 0, 0x18, 0, 0, 0, 20]];
        let rows = |of: &[[u64; copies::ROW]]| of.iter().filter_map(|row| copy(row, |resource| resource)).collect::<Vec<_>>();
        assert!(compared("buffers", rows(&[object, loose]), rows(&[loose, object])).all_the_same());
        let found = compared("buffers", rows(&[object, loose]), rows(&[loose]));
        assert_eq!([found.same, found.missing, found.added, found.different], [1, 1, 0, 0]);
    }
}
