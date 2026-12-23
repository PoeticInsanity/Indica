// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

const FRAMES: &str = "COROQ_SPLIT_PROOF_FRAMES";
const MARK: u32 = 0x5350_4631;

struct Words(std::vec::IntoIter<u32>);

impl Words {
    fn next(&mut self) -> u32 {
        self.0.next().expect("the file ends before its last phase")
    }

    fn some<const N: usize>(&mut self) -> [u32; N] {
        [(); N].map(|()| self.next())
    }

    fn many<T>(&mut self, mut each: impl FnMut(&mut Words) -> T) -> Vec<T> {
        (0..self.next()).map(|_| each(self)).collect()
    }

    fn turn(&mut self) -> Move {
        let texture = self.next() as usize;
        let (shape, sub, [from, to]) = (self.some(), self.some(), self.some());
        Move { texture, shape, sub, from, to }
    }
}

struct Taped {
    phase: usize,
    cuts: Vec<u32>,
    whole: Recorded,
    card: Vec<u64>,
}

impl Taped {
    fn read(w: &mut Words) -> Taped {
        let (phase, cuts) = (w.next() as usize, w.many(Words::next));
        let (mut whole, mut card) = (Recorded::default(), Vec::new());
        for (nth, (list, before)) in w.many(|w| (List { commands: w.next(), moves: w.next() }, w.many(Words::turn))).into_iter().enumerate() {
            whole.lists.push(list);
            whole.before.push((nth, before));
        }
        whole.moves = w.many(Words::turn);
        whole.commands = w.many(|w| {
            let [program, kind, moves] = w.some();
            let at = whole.reads.len() as u32;
            for [name, owner, view, state] in w.many(Words::some) {
                let value = mix(owner.into(), view.into()) | 1;
                whole.reads.push(Read { owner: owner as usize, ..Read::plain(name, value) });
                card.push(if state == u32::MAX { SEVERAL } else { state.into() });
            }
            let reads = Span { at, len: whole.reads.len() as u32 - at };
            Command { key: Key { call: 0, program, kind: kind as u8, nth: 0 }, reads, moves }
        });
        whole.commands.iter_mut().zip(1..).for_each(|(c, call)| c.key.call = call);
        Taped { phase, cuts, whole, card }
    }

    fn parts(&self) -> Vec<Recorded> {
        let end = List { commands: self.whole.commands.len() as u32, moves: self.whole.moves.len() as u32 };
        let list = |nth: usize| self.whole.lists.get(nth).copied().unwrap_or(end);
        let ends = self.cuts[1..].iter().map(|&nth| nth as usize).chain([self.whole.lists.len()]);
        self.cuts.iter().map(|&nth| nth as usize).zip(ends).map(|(first, last)| self.part(first..last, list(first), list(last))).collect()
    }

    fn part(&self, lists: std::ops::Range<usize>, from: List, to: List) -> Recorded {
        let whole = &self.whole;
        let since = |l: &List| List { commands: l.commands - from.commands, moves: l.moves - from.moves };
        let commands = &whole.commands[from.commands as usize..to.commands as usize];
        Recorded {
            commands: commands.iter().map(|c| Command { moves: c.moves - from.moves, ..*c }).collect(),
            reads: whole.reads.clone(),
            lists: whole.lists[lists.clone()].iter().map(since).collect(),
            before: whole.before[lists.clone()].iter().map(|(nth, moves)| (nth - lists.start, moves.clone())).collect(),
            moves: whole.moves[from.moves as usize..to.moves as usize].to_vec(),
            ..Default::default()
        }
    }
}

fn frames() -> Option<Vec<Taped>> {
    let Some(at) = std::env::var_os(FRAMES) else {
        eprintln!("SKIPPED: {FRAMES} names no file of recorded phases");
        return None;
    };
    let bytes = std::fs::read(&at).unwrap_or_else(|e| panic!("{}: {e}", at.display()));
    let words: Vec<u32> = bytes.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
    let mut words = Words(words.into_iter());
    assert_eq!(words.next(), MARK);
    let taped = words.many(Taped::read);
    assert_eq!(words.0.len(), 0);
    Some(taped)
}

fn findings(whole: &Recorded, parts: &[Recorded]) -> Vec<Finding> {
    let mut tally = Tally::default();
    let parts: Vec<&Recorded> = parts.iter().collect();
    for block in 0..40 {
        let split = block % 2 == 1;
        tally.take(0, split, block, if split { &parts } else { std::slice::from_ref(&whole) }, &|_| None);
    }
    tally.findings(0, &STEADY)
}

#[test]
fn a_whole_phase_of_a_real_frame_reads_each_texture_as_the_card_has_it() {
    for taped in frames().into_iter().flatten() {
        let mut tally = Tally::default();
        tally.take(0, false, 0, &[&taped.whole], &|_| None);
        let mut known = 0;
        for command in &taped.whole.commands {
            let first = command.reads.at as usize;
            for (at, seen) in (first..).zip(&tally.phases[0].keys[&command.key].reads) {
                let (read, states, card) = (&taped.whole.reads[at], &seen.sides[0].states, taped.card[at]);
                let said = if states.moving() { SEVERAL } else { states.values[0] };
                known += usize::from(said != 0);
                assert!(
                    said == 0 || said == card,
                    "phase {}, command {}, name {:#x}: said {said:#x}, the card has {card:#x}",
                    taped.phase,
                    command.key.call,
                    read.name
                );
            }
        }
        assert!(known > 300, "phase {}: only {known} states known", taped.phase);
    }
}

#[test]
fn a_real_frame_cut_where_its_lists_begin_changes_no_order() {
    for taped in frames().into_iter().flatten() {
        let mut parts = taped.parts();
        assert!(parts.len() > 1 && parts.iter().map(|p| p.commands.len()).sum::<usize>() == taped.whole.commands.len());
        assert_eq!(findings(&taped.whole, &parts), [], "phase {}", taped.phase);
        parts.last_mut().unwrap().before.clear();
        let found = findings(&taped.whole, &parts);
        assert!(found.iter().any(|f| matches!(f.what, What::Read { kind: Kind::State, .. })), "phase {}: {found:?}", taped.phase);
    }
}
