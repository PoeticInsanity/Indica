// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::time::Instant;

use super::tally::{Finding, Grade, Kind, STEADY, Totals, What};
use super::{Cuts, PHASES, record};
use crate::host::FastMap;

const BLOCKS_WANTED: u32 = 25;
const COMPARED_WANTED: f64 = 75.0;
const RARE_BITS: f64 = 9.0;
const LINES_MOST: usize = 24;
const FEW_LINES_MOST: usize = 8;

fn command_says(kind: u8) -> &'static str {
    let kinds = [
        "draw", "indexed draw", "dispatch", "mesh draw", "indirect run", "copy", "clear", "resolve", "wait for a value", "query",
        "written value",
    ];
    kinds.get(usize::from(kind)).copied().unwrap_or("command")
}

fn kind_says(kind: Kind) -> &'static str {
    match kind {
        Kind::Missing => "missing",
        Kind::Link => "unlike the one before",
        Kind::State => "state",
        Kind::Wait => "wait",
        Kind::Chain => "texture",
        Kind::Late => "late",
        Kind::Value | Kind::Word => "value",
    }
}

fn tail_bits(parts: u32, whole: u32, blocks: [u32; 2]) -> f64 {
    let n = parts + whole;
    let share = f64::from(blocks[1]) / f64::from((blocks[0] + blocks[1]).max(1));
    if parts == 0 || share <= 0.0 || share >= 1.0 {
        return 0.0;
    }
    let mut chance = (1.0 - share).powi(n as i32);
    let mut tail = 0.0;
    for k in 0..=n {
        if k >= parts {
            tail += chance;
        }
        chance *= f64::from(n - k) / f64::from(k + 1) * share / (1.0 - share);
    }
    -tail.min(1.0).log2()
}

pub(super) fn rare_in_parts(t: &Totals) -> Vec<Kind> {
    STEADY.iter().zip(t.rare).filter(|(_, [whole, parts])| tail_bits(*parts, *whole, t.blocks) >= RARE_BITS).map(|(&k, _)| k).collect()
}

pub(super) fn verdict(cuts: &Cuts, t: &Totals, findings: &[Finding], rare: &[Kind], lost: u64) -> (String, bool) {
    let count = |grade: Grade| findings.iter().filter(|f| f.grade == grade).count();
    let share = |part: u64, of: u64| if of == 0 { 0.0 } else { part as f64 * 100.0 / of as f64 };
    let per_frame = |side: usize| t.commands[side].checked_div(t.frames[side]).unwrap_or(0);
    let compared = share(t.compared, t.commands[1]);
    let short = t.blocks.iter().any(|&b| b < BLOCKS_WANTED);
    let sure = count(Grade::Sure);
    let mut ends = match sure {
        0 if !rare.is_empty() => "ORDERS CHANGE AT TIMES".to_owned(),
        0 if short => "too short to say yet".to_owned(),
        0 if compared < COMPARED_WANTED => "too few commands compared to say".to_owned(),
        0 => "no order changed".to_owned(),
        n => format!("{n} ORDERS CHANGED"),
    };
    for (n, what) in [(count(Grade::ToCheck), "to check"), (count(Grade::Few), "seen too few times to say")] {
        if n != 0 {
            ends += &format!(", {n} differences {what}");
        }
    }
    let left = match (t.refused, lost) {
        (0, 0) => String::new(),
        (refused, lost) => format!(", {refused} commands or constants and {lost} parts left out"),
    };
    let rare: Vec<String> = STEADY.iter().zip(t.rare).map(|(&k, [whole, parts])| format!("{} {whole}/{parts}", kind_says(k))).collect();
    let text = format!(
        "{}: {} whole and {} split blocks ({} and {} frames), {} and {} commands a frame, {compared:.1}% of the split \
         ones compared{left}: {ends}; blocks with a rare difference, whole/split: {}",
        cuts.phase,
        t.blocks[0],
        t.blocks[1],
        t.frames[0],
        t.frames[1],
        per_frame(0),
        per_frame(1),
        rare.join(", ")
    );
    (text, sure == 0 && !ends.starts_with('O'))
}

fn alike(cuts: &Cuts, a: &Finding, b: &Finding) -> bool {
    let part = |f: &Finding| f.key.map(|k| cuts.part_of(k.call));
    a.grade == b.grade
        && a.in_whole == b.in_whole
        && part(a) == part(b)
        && match (a.what, b.what) {
            (What::Read { name, kind, .. }, What::Read { name: n, kind: k, .. }) => (name, kind) == (n, k),
            (What::Texture { texture, .. }, What::Texture { texture: t, .. }) => texture == t,
            (What::Wait, What::Wait) => true,
            (What::OnlyWhole, What::OnlyWhole) | (What::OnlySplit, What::OnlySplit) => {
                a.key.map(|k| k.call) == b.key.map(|k| k.call)
            }
            _ => false,
        }
}

pub(super) fn lines(cuts: &Cuts, findings: &[Finding]) -> Vec<String> {
    let mut groups: Vec<(&Finding, usize, bool)> = Vec::new();
    for f in findings {
        match groups.iter_mut().find(|g| alike(cuts, g.0, f)) {
            Some(g) => (g.1, g.2) = (g.1 + 1, g.2 || f.new),
            None => groups.push((f, 1, f.new)),
        }
    }
    let said = |g: &&(&Finding, usize, bool)| g.0.grade != Grade::Few && g.2;
    let few = groups.iter().filter(|g| g.0.grade == Grade::Few).take(FEW_LINES_MOST);
    let mut out: Vec<String> = Vec::new();
    for (f, n, _) in groups.iter().filter(said).take(LINES_MOST).chain(few) {
        let more = if *n > 1 { format!(" [{n} commands alike]") } else { String::new() };
        out.push(line(cuts, f) + &more);
    }
    let left = groups.iter().filter(said).count().saturating_sub(LINES_MOST);
    if left > 0 {
        out.push(format!("{}: {left} more differences of other kinds", cuts.phase));
    }
    out
}

fn state_says(state: u64) -> String {
    match state {
        0 => "not set by this phase".to_owned(),
        1..=0x1_0000_0000 => format!("layout {:#x}", state - 1),
        _ => "several layouts".to_owned(),
    }
}

fn read_says(name: u32, kind: Kind, word: u32, [whole, split]: [u64; 2], in_whole: bool) -> String {
    let name = record::says(name);
    let byte = word * 4;
    match kind {
        Kind::Missing if in_whole => format!("{name} is there in the parts, not in the whole phase"),
        Kind::Missing => format!("{name} is there in the whole phase, not in the parts"),
        Kind::Value => format!("{name} is not the same: whole {whole:#x}, parts {split:#x}"),
        Kind::Word => format!("{name}, byte {byte:#x} is not the same: whole {whole:#x}, parts {split:#x}"),
        Kind::Link if in_whole => format!("{name}, byte {byte:#x} is the one the command before read in the parts, not in the whole phase"),
        Kind::Link if whole > u64::from(u32::MAX) || split > u64::from(u32::MAX) => {
            format!("{name} is not the one the command before read, as it is in the whole phase")
        }
        Kind::Link => format!(
            "{name}, byte {byte:#x}: {split:#x}, where the command before read {whole:#x}; the two are the same in the whole \
             phase"
        ),
        Kind::State => format!("the texture of {name} is in another state: whole {}, parts {}", state_says(whole), state_says(split)),
        Kind::Late => format!("the memory of {name} was written after the commands had been handed to the card"),
        Kind::Chain | Kind::Wait => name,
    }
}

fn line(cuts: &Cuts, f: &Finding) -> String {
    let certain = match f.grade {
        Grade::Sure => "",
        Grade::ToCheck => " (to check: which part of it the command reads is not known)",
        Grade::Few => " (too few to say)",
    };
    let count = if f.in_whole {
        format!("in {} of {} whole blocks{certain}", f.blocks, f.of[0])
    } else {
        format!("in {} of {} split blocks{certain}", f.blocks, f.of[1])
    };
    let place = f.key.map_or_else(
        || cuts.phase.to_owned(),
        |k| {
            let nth = match k.nth {
                0 => String::new(),
                n => format!(", number {} of this call", n + 1),
            };
            let program = match record::program_says(k.program) {
                says if says.is_empty() => String::new(),
                says => format!(" ({says})"),
            };
            let part = match k.call {
                super::AT_START => "start of the phase".to_owned(),
                super::AT_START_AGAIN => "start of a part".to_owned(),
                call => format!("part {}, title+{call:#x}", cuts.part_of(call)),
            };
            format!("{} {part}, {}{program}{nth}", cuts.phase, command_says(k.kind))
        },
    );
    match f.what {
        What::OnlyWhole => format!("{place}: made by the whole phase, never by the parts, {count}"),
        What::OnlySplit => format!("{place}: made by the parts, never by the whole phase, {count}"),
        What::Wait => format!("{place}: a wait for earlier work the whole phase makes before it is missing, {count}"),
        What::Texture { texture, sub, before, from } => format!(
            "{place}: texture {texture:#x}, subresources {sub:x?}, is taken from layout {from:#x} where the phase had put it \
             in {before:#x}, {count}"
        ),
        What::Read { at, name, kind, word, whole, split } => {
            format!("{place}, input {at}: {}, {count}", read_says(name, kind, word, [whole, split], f.in_whole))
        }
    }
}

#[derive(Default)]
pub(super) struct Fills {
    frames: [u64; 2],
    seen: BTreeMap<(usize, u32, &'static str), u64>,
    said: usize,
}

impl Fills {
    pub(super) fn add(&mut self, cuts: &Cuts, split: bool, fills: impl Iterator<Item = (u32, u32)>) {
        let side = usize::from(split);
        self.frames[side] += 1;
        for (block, call) in fills {
            *self.seen.entry((side, block, cuts.part_of(call))).or_insert(0) += 1;
        }
    }

    pub(super) fn line(&mut self) -> Option<String> {
        if self.seen.len() == self.said {
            return None;
        }
        self.said = self.seen.len();
        let of = |side: usize| {
            let of = self.seen.iter().filter(|(k, _)| k.0 == side);
            let all: Vec<String> =
                of.map(|((_, block, part), n)| format!("{block:#x} {part} {}%", n * 100 / self.frames[side].max(1))).collect();
            if all.is_empty() { "none".to_owned() } else { all.join(", ") }
        };
        Some(format!("shared tables it is the first to bind, whole: {}; in parts: {}", of(0), of(1)))
    }
}

#[derive(Default)]
struct Spent {
    calls: FastMap<u32, (u64, u64)>,
    frames: u64,
}

pub(super) struct Times {
    spent: [FastMap<(usize, usize), Spent>; PHASES],
    since: (Instant, u64),
}

impl Default for Times {
    fn default() -> Times {
        Times { spent: Default::default(), since: (Instant::now(), super::ticks()) }
    }
}

impl Times {
    pub(super) fn add(&mut self, phase: usize, part: (usize, usize), times: &[(u32, u64, u32)]) {
        let spent = self.spent[phase].entry(part).or_default();
        spent.frames += 1;
        for &(call, ticks, n) in times {
            let entry = spent.calls.entry(call).or_default();
            entry.0 += ticks;
            entry.1 += u64::from(n);
        }
    }

    pub(super) fn lines(&mut self, phase: usize, cuts: &Cuts) -> Vec<String> {
        let (at, from) = self.since;
        let per_ms = super::ticks().saturating_sub(from) as f64 / (at.elapsed().as_secs_f64() * 1000.0).max(1.0);
        let mut parts: Vec<((usize, usize), Spent)> = self.spent[phase].drain().collect();
        parts.sort_by_key(|p| p.0);
        parts.iter().map(|((of, part), spent)| part_line(cuts, (*of, *part), spent, per_ms.max(1.0))).collect()
    }
}

fn part_line(cuts: &Cuts, (of, part): (usize, usize), spent: &Spent, per_ms: f64) -> String {
    const LEAST: f64 = 0.1;
    let mut calls: Vec<(u32, f64, u64)> =
        spent.calls.iter().map(|(&call, &(ticks, n))| (call, ticks as f64 / per_ms / spent.frames as f64, n / spent.frames.max(1))).collect();
    calls.sort_by_key(|c| c.0);
    let all: f64 = calls.iter().map(|c| c.1).sum();
    let mut so_far = 0.0;
    let mut said = Vec::new();
    for (call, ms, n) in calls {
        so_far += ms;
        if ms >= LEAST {
            said.push(format!("{} {call:#x} {ms:.2} ms ({n} commands, {so_far:.2} so far)", cuts.part_of(call)));
        }
    }
    let which = if of <= 1 { "whole phase".to_owned() } else { format!("part {} of {of}", part + 1) };
    format!("{which}, {all:.2} ms over {} frames, by the body's calls: {}", spent.frames, said.join("; "))
}

#[cfg(test)]
mod tests {
    use super::super::tally::Key;
    use super::*;

    const CUTS: Cuts = Cuts {
        phase: "lighting",
        first: 0x100,
        parts: &[(0x100, "A1"), (0x200, "A2"), (0x300, "B")],
        end: 0x500,
        last: 0x540,
    };

    fn totals(blocks: u32) -> Totals {
        let frames = u64::from(blocks) * 8;
        Totals { blocks: [blocks; 2], frames: [frames; 2], commands: [frames * 700; 2], compared: frames * 693, ..Default::default() }
    }

    fn finding(what: What, grade: Grade) -> Finding {
        let key = Some(Key { call: 0x212, program: 0, kind: 5, nth: 1 });
        Finding { key, what, in_whole: false, blocks: 40, of: [41, 42], grade, new: grade != Grade::Few }
    }

    #[test]
    fn the_verdict_says_no_order_changed_or_how_many() {
        let (text, right) = verdict(&CUTS, &totals(100), &[], &[], 0);
        assert!(right);
        assert_eq!(
            text,
            "lighting: 100 whole and 100 split blocks (800 and 800 frames), 700 and 700 commands a frame, 99.0% of the split \
             ones compared: no order changed; blocks with a rare difference, whole/split: missing 0/0, unlike the one before \
             0/0, state 0/0, wait 0/0, texture 0/0, late 0/0"
        );
        assert!(verdict(&CUTS, &totals(12), &[], &[], 0).0.contains(": too short to say yet;"));
        let half = Totals { compared: 800 * 350, ..totals(100) };
        assert!(verdict(&CUTS, &half, &[], &[], 0).0.contains(": too few commands compared to say;"));
        let some = [Grade::Sure, Grade::ToCheck, Grade::Few].map(|g| finding(What::OnlySplit, g));
        let (text, right) = verdict(&CUTS, &totals(100), &some, &[], 3);
        assert!(!right);
        let said = "0 commands or constants and 3 parts left out: 1 ORDERS CHANGED, 1 differences to check, 1 differences seen \
                    too few times to say;";
        assert!(text.contains(said), "{text}");
        assert!(verdict(&CUTS, &totals(100), &some[1..], &[], 0).1, "only the sure ones refuse the split");
        let (text, right) = verdict(&CUTS, &totals(100), &[], &[Kind::Link], 0);
        assert!(!right && text.contains("ORDERS CHANGE AT TIMES"));
    }

    #[test]
    fn rare_differences_count_only_when_the_parts_have_more_of_them() {
        let with = |whole: u32, parts: u32| rare_in_parts(&Totals { rare: [[0; 2], [whole, parts], [0; 2], [0; 2], [0; 2], [0; 2]], ..totals(170) });
        assert_eq!(with(0, 0), []);
        assert_eq!(with(0, 8), []);
        assert_eq!(with(0, 9), [Kind::Link]);
        assert_eq!(with(40, 48), [], "the scene alone gives as many");
        assert_eq!(with(40, 90), [Kind::Link]);
        assert_eq!(with(90, 40), []);
        assert!((tail_bits(9, 0, [170, 170]) - 9.0).abs() < 1e-9);
        assert!(tail_bits(340, 0, [340, 340]) > 300.0);
    }

    #[test]
    fn a_finding_names_the_phase_the_part_and_the_address() {
        assert_eq!(
            line(&CUTS, &finding(What::OnlySplit, Grade::Sure)),
            "lighting part A2, title+0x212, copy, number 2 of this call: made by the parts, never by the whole phase, in 40 of \
             42 split blocks"
        );
        let read = What::Read { at: 3, name: 3 << 24 | 0x2A, kind: Kind::Word, word: 68, whole: 0x3F80_0000, split: 0 };
        assert!(line(&CUTS, &finding(read, Grade::Few)).ends_with(
            "input 3: the constants of name 0x2a, byte 0x110 is not the same: whole 0x3f800000, parts 0x0, in 40 of 42 split \
             blocks (too few to say)"
        ));
        let missing = What::Read { at: 0, name: 1 << 24 | 7, kind: Kind::Missing, word: 0, whole: 0, split: 5 };
        assert!(line(&CUTS, &Finding { in_whole: true, ..finding(missing, Grade::Sure) }).ends_with(
            "input 0: the view of name 0x7 is there in the parts, not in the whole phase, in 40 of 41 whole blocks"
        ));
    }

    #[test]
    fn differences_alike_are_told_once() {
        let read = |name, call| {
            let what = What::Read { at: 0, name, kind: Kind::Missing, word: 0, whole: 1, split: 0 };
            Finding { key: Some(Key { call, program: 0, kind: 0, nth: 0 }), ..finding(what, Grade::Sure) }
        };
        let found = [read(7, 0x210), read(7, 0x220), read(8, 0x210), read(7, 0x310), finding(What::Wait, Grade::Few)];
        let told = lines(&CUTS, &found);
        assert_eq!(told.len(), 4, "{told:?}");
        assert!(told[0].ends_with(" [2 commands alike]") && told[2].contains("part B, title+0x310"));
        let old: Vec<Finding> = found.iter().map(|f| Finding { new: false, ..*f }).collect();
        assert_eq!(lines(&CUTS, &old).len(), 1, "what was told is not told again");
        let many: Vec<Finding> = (0..40).map(|n| read(n, 0x210)).collect();
        assert_eq!(lines(&CUTS, &many).last().unwrap(), "lighting: 16 more differences of other kinds");
    }

    #[test]
    fn the_first_binds_of_the_shared_tables_are_told_when_they_change() {
        let mut fills = Fills::default();
        for frame in 0..10 {
            fills.add(&CUTS, false, [(0x2E, 0x110)].into_iter());
            fills.add(&CUTS, true, (frame < 5).then_some((0x2E, 0x220)).into_iter().chain([(4, 0x310)]));
        }
        assert_eq!(
            fills.line().unwrap(),
            "shared tables it is the first to bind, whole: 0x2e A1 100%; in parts: 0x4 B 100%, 0x2e A2 50%"
        );
        assert_eq!(fills.line(), None);
    }

    #[test]
    fn the_time_of_a_part_is_told_by_the_calls_of_the_body() {
        let mut times = Times::default();
        times.add(0, (1, 0), &[(0x310, 3000, 4), (0x110, 1000, 2)]);
        times.add(0, (1, 0), &[(0x310, 5000, 4), (0x210, 100, 1)]);
        let spent = &times.spent[0][&(1, 0)];
        assert_eq!(
            part_line(&CUTS, (1, 0), spent, 1000.0),
            "whole phase, 4.55 ms over 2 frames, by the body's calls: A1 0x110 0.50 ms (1 commands, 0.50 so far); B 0x310 4.00 \
             ms (4 commands, 4.55 so far)"
        );
        assert!(!times.lines(0, &CUTS).is_empty());
        assert!(times.lines(0, &CUTS).is_empty(), "told once, then counted again");
    }
}
