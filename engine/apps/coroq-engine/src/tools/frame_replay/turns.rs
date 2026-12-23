// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io::Write;
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use coroq_hle::tape::{self, OnTheCard, Picture, Player};

use super::{Asked, TIMES, milliseconds, said, table, times_of};

pub(super) const VARIABLE: &str = "COROQ_TURNS";
const MOST_SWITCHES: usize = 4;
const ROUNDS: usize = 10;
const CHANCE: f64 = 0.025;
const LEAST_MS: f64 = 0.01;
const TOLD: usize = 30;
const LONGEST: usize = 12;

pub(super) fn all_named(switches: &[String]) -> String {
    let each: Vec<String> = switches.iter().enumerate().map(|(n, switch)| format!("{switch}:{}f", 1 << n)).collect();
    each.join(",")
}

fn round(switches: usize) -> usize {
    2 << switches
}

pub(super) fn loops(switches: usize, in_short: bool) -> u32 {
    (round(switches) * if in_short { 1 } else { 1 + ROUNDS }) as u32
}

fn off(turn: usize, switches: usize) -> u32 {
    let turn = turn % round(switches);
    (turn ^ (turn >> 1)) as u32 & ((1 << switches) - 1)
}

fn is_on(off: u32, switch: usize) -> bool {
    off >> switch & 1 == 0
}

fn left_out(rounds: usize) -> Option<usize> {
    let (mut one, mut all, mut most) = (0.5f64.powi(rounds as i32), 0.0, None);
    for n in 0..rounds {
        all += one;
        if all > CHANCE {
            break;
        }
        most = Some(n);
        one *= (rounds - n) as f64 / (n + 1) as f64;
    }
    most
}

fn middle(sorted: &[f64]) -> f64 {
    let half = sorted.len() / 2;
    match sorted.len() {
        0 => f64::NAN,
        n if n % 2 == 1 => sorted[half],
        _ => (sorted[half - 1] + sorted[half]) / 2.0,
    }
}

struct Gap {
    off: f64,
    gap: f64,
    ends: Option<[f64; 2]>,
    one_way: bool,
}

impl Gap {
    fn of(loops: &[f64], switches: usize, switch: usize) -> Gap {
        let means = |times: &[f64]| {
            [true, false].map(|on| {
                let these = times.iter().enumerate().filter(|(turn, _)| is_on(off(*turn, switches), switch) == on);
                these.map(|(_, time)| time).sum::<f64>() * 2.0 / times.len() as f64
            })
        };
        let rounds: Vec<[f64; 2]> = loops.chunks_exact(round(switches)).map(means).collect();
        let sorted = |of: fn(&[f64; 2]) -> f64| {
            let mut all: Vec<f64> = rounds.iter().map(of).collect();
            all.sort_unstable_by(f64::total_cmp);
            all
        };
        let gaps = sorted(|[on, off]| on - off);
        let ends = left_out(gaps.len()).map(|n| [gaps[n], gaps[gaps.len() - 1 - n]]);
        let one_way = ends.is_some() && (gaps[0] > 0.0 || gaps[gaps.len() - 1] < 0.0);
        Gap { off: middle(&sorted(|round| round[1])), gap: middle(&gaps), ends, one_way }
    }

    fn sure(&self) -> bool {
        self.ends.is_some_and(|[low, high]| low > 0.0 || high < 0.0)
    }
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Gap { off, gap, ends, .. } = self;
        write!(f, "{off:.3} ms off; on, {gap:+.3} ms ({:+.1} %)", gap * 100.0 / off)?;
        let Some([low, high]) = ends else { return write!(f, ": too few loops to be sure") };
        write!(f, ", between {low:+.3} and {high:+.3}{}", if self.sure() { "" } else { ": nothing sure" })
    }
}

type Parts = HashMap<String, Vec<f64>>;

fn part_took(parts: &mut Parts, turn: usize, name: String, ms: f64) {
    let loops = parts.entry(name).or_default();
    loops.resize(turn, 0.0);
    loops.push(ms);
}

fn by_part(what: &str, parts: &Parts, switches: usize, switch: usize) {
    let gaps = parts.iter().map(|(name, loops)| (name, Gap::of(&loops[round(switches)..], switches, switch)));
    let (mut told, mut others): (Vec<_>, Vec<_>) = gaps.partition(|(_, gap)| gap.one_way && gap.gap.abs() >= LEAST_MS);
    told.sort_by(|(_, a), (_, b)| b.gap.abs().total_cmp(&a.gap.abs()));
    others.sort_by(|(_, a), (_, b)| b.off.total_cmp(&a.off));
    println!("  {what}, where every round says the same way and by {LEAST_MS} ms a frame at least:");
    for (name, gap) in told.iter().take(TOLD) {
        println!("    {:.3} ms off; on, {:+.3} ms: {name}", gap.off, gap.gap);
    }
    let in_all = |these: &[(&String, Gap)]| these.iter().map(|(_, gap)| gap.gap).sum::<f64>();
    match told.len() {
        0 => println!("    none of them"),
        sure => println!("    {sure} of them, {:+.3} ms in all", in_all(&told)),
    }
    if !others.is_empty() {
        println!("    the {} others: {:+.3} ms in all; the longest:", others.len(), in_all(&others));
    }
    for (name, gap) in others.iter().take(LONGEST) {
        println!("    {:.3} ms off, nothing sure: {name}", gap.off);
    }
}

pub(super) fn taken(asked: &Asked, player: &mut Player) -> Result<()> {
    let (switches, frames) = (asked.turns.len(), player.frames());
    let size = round(switches);
    for switch in &asked.turns {
        ensure!(
            tape::takes_turns(switch),
            "{switch} takes no turns in these frames: it may be off here (its own value turns it on), or this engine cannot \
             change it while it runs"
        );
    }
    Player::read_pictures(false);
    player.compare_reads(false);
    player.count_calls(false);
    let mut times: [Vec<f64>; TIMES.len()] = Default::default();
    let (mut passes, mut phases) = (Parts::new(), Parts::new());
    let mut rows = match asked.out.as_ref().map(|folder| folder.join("turns.tsv")) {
        Some(path) => Some(std::fs::File::create(&path).with_context(|| path.display().to_string())?),
        None => None,
    };
    let mut told = |row: String| rows.as_mut().map_or(Ok(()), |rows| rows.write_all(row.as_bytes()));
    told(format!("loop\tswitches off\tframe\t{}\n", TIMES.join("\t")))?;
    let (began, most) = (Instant::now(), asked.time_for_rounds());
    let mut turns = 0;
    for turn in 0..asked.loops() as usize / size * size {
        if turn % size == 0 && most.is_some_and(|most| began.elapsed() >= most) {
            break;
        }
        turns = turn + 1;
        let off = off(turn, switches);
        tape::turn(off);
        player.again(asked.whole)?;
        tape::passes_taken();
        player.count_calls(asked.calls);
        let mut all = [0.0; TIMES.len()];
        for n in 0..frames {
            let of = times_of(&player.frame(n)?);
            all.iter_mut().zip(of).for_each(|(all, time)| *all += time / frames as f64);
            told(format!("{turn}\t{off}\t{}\t{}\n", n + 1, of.map(|time| format!("{time:.4}")).join("\t")))?;
        }
        times.iter_mut().zip(all).for_each(|(times, time)| times.push(time));
        for (name, ms) in tape::passes_taken() {
            part_took(&mut passes, turn, name, ms / frames as f64);
        }
        for cost in player.costs_by_phase() {
            part_took(&mut phases, turn, cost.name.to_owned(), milliseconds(cost.time) / frames as f64);
        }
    }
    player.count_calls(false);
    [&mut passes, &mut phases].into_iter().flat_map(Parts::values_mut).for_each(|loops| loops.resize(turns, 0.0));
    match turns / size {
        0 if asked.unsent => println!("turns: none, and no picture to compare"),
        0 => println!("turns: none, the pictures alone are compared"),
        1 => println!("turns: one round of {size} loops, each switch on and off: nothing is measured"),
        rounds => println!("turns: {rounds} rounds of {size} loops of {frames} frames, the first round not counted"),
    }
    for (n, switch) in asked.turns.iter().enumerate().filter(|_| turns > size) {
        println!("{switch}, a frame:");
        for (at, name) in asked.times() {
            println!("  {name}: {}", Gap::of(&times[at][size..], switches, n));
        }
        if asked.calls {
            by_part("the processor, by phase of the game", &phases, switches, n);
        }
        if asked.passes {
            by_part("the card, by pass", &passes, switches, n);
        }
    }
    if asked.unsent {
        println!("nothing was sent to the card: there is no picture to compare");
        return Ok(());
    }
    alike(asked, player)
}

type Left = (BTreeMap<u64, Picture>, Option<OnTheCard>);

fn alike(asked: &Asked, player: &mut Player) -> Result<()> {
    Player::read_pictures(true);
    let each = asked.turns.iter().enumerate().map(|(n, switch)| (1 << n, format!("{switch} off")));
    let mut first: Vec<Left> = Vec::new();
    let states = [(0, String::new())].into_iter().chain(each).chain([(0, "on again, to know the replay itself".to_owned())]);
    for (off, state) in states {
        tape::turn(off);
        player.again(true)?;
        let mut unlike = 0;
        for n in 0..player.frames() {
            let frame = player.frame(n)?;
            let held = (asked.deep || n + 1 == player.frames()).then(|| player.on_the_card()).transpose()?;
            let Some((pictures, before)) = first.get(n) else {
                let apart = frame.planes.into_iter().filter(|plane| plane.difference().different > 0);
                let apart = apart.map(|plane| plane.played.map(|played| (plane.number, played)).context("a picture was not read back"));
                first.push((apart.collect::<Result<_>>()?, held));
                continue;
            };
            for plane in &frame.planes {
                let was = pictures.get(&plane.number).unwrap_or(&plane.recorded);
                let gap = was.against(plane.played.as_ref());
                if gap.different > 0 {
                    unlike += 1;
                    println!("{state}: frame {} plane {}: {}", frame.frame, plane.number, said(gap));
                }
            }
            if let (Some(held), Some(before)) = (&held, before) {
                let found = held.against(before);
                if !found.all_the_same() {
                    unlike += 1;
                    println!("{state}: after frame {}", frame.frame);
                    table(&found);
                }
            }
        }
        let told = if unlike == 0 { "the pictures and what the card holds are the same to the bit" } else { "NOT the same" };
        if !state.is_empty() {
            println!("{state}: {told}");
        }
    }
    Ok(())
}

pub(super) fn possible(switches: &[String], loops: u32) -> Result<()> {
    let least = round(switches.len());
    ensure!(switches.len() <= MOST_SWITCHES, "at most {MOST_SWITCHES} switches take turns in one replay");
    ensure!(switches.is_empty() || loops as usize >= least, "these switches need {least} loops at least, to be on and off");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_switch_is_on_half_of_a_round_whatever_the_others_and_the_drift() {
        for switches in 1..=MOST_SWITCHES {
            let size = round(switches);
            let states: Vec<u32> = (0..size).map(|turn| off(turn, switches)).collect();
            assert!((0..1 << switches).all(|state| states.iter().filter(|&&of| of == state).count() == 2), "{states:?}");
            let drift: Vec<f64> = (0..3 * size).map(|turn| 5.0 + turn as f64).collect();
            for switch in 0..switches {
                assert_eq!(states.iter().filter(|&&of| is_on(of, switch)).count(), size / 2);
                assert_eq!(Gap::of(&drift, switches, switch).gap, 0.0, "{switch} of {switches}");
            }
        }
        assert_eq!((0..8).map(|turn| off(turn, 1)).collect::<Vec<_>>(), [0, 1, 1, 0, 0, 1, 1, 0]);
        assert_eq!(all_named(&["A".to_owned(), "B".to_owned(), "C".to_owned()]), "A:1f,B:2f,C:4f");
    }

    #[test]
    fn nothing_is_sure_before_six_rounds() {
        let few: Vec<Option<usize>> = (0..=16).map(left_out).collect();
        let [none, one, two, three, four] = [None, Some(0), Some(1), Some(2), Some(3)];
        assert_eq!(few, [none, none, none, none, none, none, one, one, one, two, two, two, three, three, three, four, four]);
    }

    #[test]
    fn a_gap_is_told_from_the_noise() {
        let noise = |n: usize| ((n * 7919 + 13) % 101) as f64 / 101.0 - 0.5;
        let loops: Vec<f64> = (0..10 * round(2))
            .map(|turn| 8.0 + turn as f64 * 0.001 + noise(turn) * 0.1 - if is_on(off(turn, 2), 0) { 0.3 } else { 0.0 })
            .collect();
        let [one, other] = [0, 1].map(|switch| Gap::of(&loops, 2, switch));
        assert!(one.sure() && one.one_way && (one.gap + 0.3).abs() < 0.05, "{one}");
        assert!(!other.sure() && other.gap.abs() < 0.05, "{other}");
        assert!(!Gap::of(&loops[..5 * round(2)], 2, 0).sure(), "five rounds are too few");
        assert!(!one.to_string().contains("nothing sure") && other.to_string().ends_with("nothing sure"), "{one}; {other}");
    }

    #[test]
    fn a_part_that_a_loop_lacks_took_no_time_there() {
        let mut parts = Parts::new();
        for (turn, name, ms) in [(0, "one", 1.0), (2, "one", 3.0), (2, "late", 5.0)] {
            part_took(&mut parts, turn, name.to_owned(), ms);
        }
        assert_eq!((&parts["one"][..], &parts["late"][..]), (&[1.0, 0.0, 3.0][..], &[0.0, 0.0, 5.0][..]));
    }

    #[test]
    fn switches_need_a_whole_round() {
        let two = ["A".to_owned(), "B".to_owned()];
        assert!(possible(&two, 7).is_err() && possible(&two, 8).is_ok());
        assert!(possible(&[], 0).is_ok() && possible(&[const { String::new() }; 5], 1000).is_err());
        assert_eq!([loops(1, true), loops(1, false), loops(2, false)], [4, 44, 88]);
    }
}
