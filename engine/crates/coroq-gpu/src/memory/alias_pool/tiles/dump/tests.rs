// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::super::seats::{Seat, Sharing};
use super::super::super::{One, PAGE, Seen, bytes_of, common_bytes, crowded_pages, formats, in_blocks, rules};
use super::super::{Asked, Plan, TILE, class, is_buffer, plan, seats_of, under_buffers};
use super::*;

const FIRST: usize = 1 << 32;

struct Pool {
    seen: Vec<Seen>,
    maps: Vec<Map>,
    one_heap: bool,
    out: HashMap<usize, String>,
    let_in: HashSet<usize>,
}

fn numbers(text: &str) -> Vec<Option<usize>> {
    let run = |run: &str| -> Vec<Option<usize>> {
        if let Some(none) = run.strip_prefix('~') {
            return vec![None; none.parse().expect("how many")];
        }
        let (first, last) = run.split_once('-').unwrap_or((run, run));
        (first.parse().expect("a page")..=last.parse().expect("a page")).map(Some).collect()
    };
    if text == "-" { Vec::new() } else { text.split(',').flat_map(run).collect() }
}

fn hex(text: &str) -> usize {
    usize::from_str_radix(text.trim_start_matches("0x"), 16).expect("a number")
}

fn member(line: &str) -> (Seen, Map) {
    let mut words = line.split_whitespace();
    let mut word = || words.next().expect("a word");
    let (address, bytes) = word().split_once('+').expect("where");
    let address = FIRST + hex(address);
    let after = |word: &str| word[1..].parse::<i32>().expect("a number");
    let dimension = after(word());
    let sides: Vec<u64> = word().split('x').map(|side| side.parse().expect("a side")).collect();
    let (format, samples, layout) = (after(word()), after(word()), after(word()));
    let flags = hex(word()) as i32;
    let (size, alignment) = word().split_once('/').expect("a size");
    let _heap = word();
    let page = |number: usize| [0, number];
    let pages = numbers(word())
        .into_iter()
        .enumerate()
        .filter_map(|(k, number)| Some(((address & !(PAGE - 1)) + k * PAGE, page(number?))))
        .collect();
    let map = match word() {
        "whole" => None,
        tiles => Some(numbers(tiles).into_iter().map(|number| number.map(page)).collect()),
    };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION(dimension),
        Width: sides[0],
        Height: sides[1] as u32,
        DepthOrArraySize: sides[2] as u16,
        MipLevels: sides[3] as u16,
        Format: DXGI_FORMAT(format),
        SampleDesc: DXGI_SAMPLE_DESC { Count: samples as u32, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT(layout),
        Flags: D3D12_RESOURCE_FLAGS(flags),
        ..Default::default()
    };
    let (size, alignment) = (size.parse().expect("bytes"), alignment.parse().expect("bytes"));
    let end = address + hex(bytes);
    (Seen { address, end, desc, size, alignment, pages, title: None, casts: Box::default() }, map)
}

fn read_back(log: &str) -> Vec<Pool> {
    let mut pools: Vec<Pool> = Vec::new();
    for line in log.lines() {
        if let Some((_, said)) = line.split_once("alias pool members: ") {
            pools.push(Pool {
                seen: Vec::new(),
                maps: Vec::new(),
                one_heap: said.contains("one heap for every kind"),
                out: HashMap::new(),
                let_in: HashSet::new(),
            });
            continue;
        }
        let (Some((_, said)), Some(pool)) = (line.split_once("alias pool member "), pools.last_mut()) else { continue };
        if let Some((at, why)) = said.strip_prefix("at ").and_then(|said| said.split_once(": kept out, ")) {
            pool.out.insert(FIRST + hex(at), why.trim().to_owned());
        } else if let Some(at) = said.trim().strip_suffix(" let in") {
            pool.let_in.insert(at.parse().expect("a member"));
        } else if let Some((_, line)) = said.split_once(": ") {
            let (seen, map) = member(line);
            pool.seen.push(seen);
            pool.maps.push(map);
        }
    }
    pools
}

impl Pool {
    fn gathered(&self, with: impl Fn(usize) -> bool) -> (Gathered, Vec<Map>) {
        let of = |seen: &Seen| Seen { pages: seen.pages.clone(), title: None, casts: Box::default(), ..*seen };
        let kept: Vec<usize> = (0..self.seen.len()).filter(|&i| with(i)).collect();
        let seen: Vec<Seen> = kept.iter().map(|&i| of(&self.seen[i])).collect();
        let crowded = if rules::whole_pages() {
            crowded_pages(seen.iter().map(|seen| (seen.address, seen.end)))
        } else {
            HashSet::new()
        };
        let members = seen.len();
        (Gathered::of(seen, &crowded, self.one_heap, members), kept.iter().map(|&i| self.maps[i].clone()).collect())
    }

    fn goes_on(&self, i: usize) -> bool {
        self.let_in.contains(&i) || self.out.contains_key(&self.seen[i].address)
    }
}

fn asked_as(there: &Gathered, maps: &[Map], buffers: Buffers) -> Vec<Asked> {
    there
        .ones
        .iter()
        .zip(&there.console)
        .zip(maps)
        .map(|((one, console), map)| {
            let part = |&(page, from, to): &(Page, usize, usize)| Part { page, from: from as u32, to: to as u32 };
            let class = class(one, buffers);
            match map {
                None => Asked {
                    class,
                    whole: Some((one.alignment / TILE) as u32),
                    parts: (0..(one.size / TILE) as usize).map(|k| console.on_pages.get(k).map(part)).collect(),
                },
                Some(map) => {
                    let on = |page: &Page| console.on_pages.iter().find(|on| on.0 == *page).map(part);
                    Asked { class, whole: None, parts: map.iter().map(|page| page.as_ref().and_then(on)).collect() }
                }
            }
        })
        .collect()
}

fn sharing(there: &Gathered, together: &[Vec<bool>], buffers: Buffers) -> Vec<bool> {
    let seats = seats_of(&there.ones, &there.console, together, buffers);
    let lets_in = |(i, one): (usize, &One)| Seat::new(&seats, i).lets_a_keeper_in(Sharing::UnderWhole, one.desc.Flags.0 as u32);
    let lets_in: Vec<bool> = there.ones.iter().enumerate().map(lets_in).collect();
    let common = common_bytes(&there.console);
    for i in (0..lets_in.len()).filter(|&i| lets_in[i]) {
        let whole = there.console[i].on_pages.iter().map(|&(_, from, to)| (to - from) as u64).sum();
        for j in (0..lets_in.len()).filter(|&j| j != i && together[i][j]) {
            assert!(common[i][j] >= whole, "{j} covers {i} in part");
            assert!(!is_buffer(&there.ones[j]) || buffers == Buffers::Everywhere, "no barrier says when {j} is written over {i}");
        }
    }
    lets_in
}

struct Taken {
    pool: u64,
    own: u64,
    under: [u64; 2],
}

impl Taken {
    fn text(&self) -> String {
        let [pool, own, buffers, both] = [self.pool, self.own, self.under[0], self.under[1]].map(|bytes| bytes >> 20);
        format!("{:>5} MB: pool {pool}, {own} beside it; {buffers} under buffers, {both} of them under textures too", pool + own)
    }
}

impl Pool {
    fn beside(&self, among: impl Fn(usize) -> bool) -> u64 {
        (0..self.seen.len()).filter(|&i| self.goes_on(i) && among(i)).map(|i| self.seen[i].size).sum()
    }

    fn in_pages(&self, policy: &formats::Policy, buffers: Buffers, without: &HashSet<usize>) -> (Taken, HashSet<usize>) {
        let (there, maps) = self.gathered(|i| !without.contains(&i));
        let kept: Vec<usize> = (0..self.seen.len()).filter(|i| !without.contains(i)).collect();
        let asked = asked_as(&there, &maps, buffers);
        let most = usize::try_from(super::super::blocks::most() / TILE).unwrap_or(usize::MAX);
        let Plan { shares, laid, .. } = plan(&there, policy, &asked, most);
        assert!(laid.respects(&asked, &shares, most));
        let lets_in = sharing(&there, &laid.together(), buffers);
        let out: HashSet<usize> =
            kept.iter().zip(&lets_in).filter(|&(&i, &lets_in)| self.goes_on(i) && !lets_in).map(|(&i, _)| i).collect();
        let own = self.beside(|i| out.contains(&i) || without.contains(&i));
        (Taken { pool: laid.tiles() as u64 * TILE, own, under: under_buffers(&there.ones, &laid) }, out)
    }

    fn in_blocks(&self, policy: &formats::Policy, without: &HashSet<usize>, apart_first: bool) -> Taken {
        let (mut there, _) = self.gathered(|i| !without.contains(&i));
        if apart_first {
            let buffer: Vec<bool> = there.ones.iter().map(is_buffer).collect();
            for (i, row) in there.table.shares.iter_mut().enumerate() {
                row.iter_mut().zip(&buffer).filter(|&(_, &other)| other != buffer[i]).for_each(|(share, _)| *share = false);
            }
        }
        Taken { pool: bytes_of(&there.ones, &in_blocks(&there, policy).placed), own: self.beside(|_| true), under: [0; 2] }
    }

    fn told(&self) -> Vec<String> {
        let size = |with: &dyn Fn(usize) -> bool| -> (usize, u64) {
            let those: Vec<u64> = (0..self.seen.len()).filter(|&i| with(i)).map(|i| self.seen[i].size).collect();
            (those.len(), those.iter().sum::<u64>() >> 20)
        };
        let title = self.seen.iter().flat_map(|seen| seen.pages.iter().map(|page| page.1)).collect::<HashSet<_>>().len();
        let buffer = |i: usize| self.seen[i].desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
        let out = |i: usize| self.out.contains_key(&self.seen[i].address);
        let mut told = vec![format!(
            "{:?} members and MB, over {} MB of the title's pages; buffers {:?}, kept out {:?}, let in {:?}",
            size(&|_| true),
            (title * PAGE) >> 20,
            size(&buffer),
            size(&out),
            size(&|i| self.let_in.contains(&i))
        )];
        let goes_on: HashSet<usize> = (0..self.seen.len()).filter(|&i| self.goes_on(i)).collect();
        let policy = formats::Policy::current();
        let [alike, every] = policy.short_of_room(true).try_into().map(|two: [_; 2]| two.map(|one| one.0)).expect("two");
        for (name, policy) in [("its own formats apart", policy), ("alike", &alike), ("every", &every)] {
            for (without, those) in [("", &HashSet::new()), (", those kept out not laid out", &goes_on)] {
                for (first, apart_first) in [("", false), (", buffers apart from the start", true)] {
                    told.push(format!("blocks, {name}{without}{first}: {}", self.in_blocks(policy, those, apart_first).text()));
                }
            }
        }
        for buffers in [Buffers::Apart, Buffers::WhereNoneGoesOn, Buffers::Everywhere] {
            let mut without = HashSet::new();
            for round in 0..4 {
                let (taken, out) = self.in_pages(&alike, buffers, &without);
                told.push(format!("pages, buffers {buffers:?}, {round} times without those kept out: {}", taken.text()));
                if out.is_empty() {
                    break;
                }
                without.extend(out);
            }
        }
        told
    }
}

struct Numbers(u64);

impl Numbers {
    fn below(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

fn made_up(seed: u64) -> Pool {
    const WRITTEN: D3D12_RESOURCE_FLAGS = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
    let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15 ^ (seed * 77 + 1));
    let (mut seen, mut maps, mut at) = (Vec::new(), Vec::new(), FIRST);
    let (mut out, mut let_in) = (HashMap::new(), HashSet::new());
    for i in 0..90 {
        let tiles = 1 + numbers.below(70);
        let head = if numbers.below(6) == 0 { 4096 * (1 + numbers.below(8)) } else { 0 };
        let (address, end) = (at + head, at + tiles * PAGE - numbers.below(3) * 4096);
        let first = numbers.below(1200);
        let step = 1 + numbers.below(2);
        let pages: Vec<(usize, Page)> = (0..tiles)
            .filter(|k| k % 17 != 11 || seed % 2 == 0)
            .map(|k| (at + k * PAGE, [1 + (first + k * step) / 1000, (first + k * step) % 1000]))
            .collect();
        let buffer = numbers.below(5) == 0;
        let desc = if buffer {
            super::super::super::buffer_desc((end - address) as u64)
        } else {
            D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: 256 * (1 + tiles as u64),
                Height: 128,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: [DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16_FLOAT][numbers.below(3)],
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: WRITTEN,
                ..Default::default()
            }
        };
        let mapped = !buffer && numbers.below(4) != 0;
        maps.push(mapped.then(|| pages.iter().map(|page| Some(page.1)).chain([None]).collect::<Vec<_>>()));
        match numbers.below(6) {
            0 if !buffer => drop(out.insert(address, "read first".to_owned())),
            1 if !buffer => drop(let_in.insert(i)),
            _ => {}
        }
        let size = (tiles as u64 + u64::from(mapped)) * TILE;
        seen.push(Seen { address, end, desc, size, alignment: TILE, pages, title: None, casts: Box::default() });
        at += (tiles + 3) * PAGE;
    }
    Pool { seen, maps, one_heap: true, out, let_in }
}

#[test]
fn a_pool_in_the_log_is_read_back_as_it_was() {
    for seed in 0..12 {
        let pool = made_up(seed);
        let (there, maps) = pool.gathered(|_| true);
        let mut log = String::from("2026-12-24T08:37:25.791Z  info   alias pool members: 90 of 0x0+0x0, one heap for every kind\n");
        for (n, line) in lines(&there, FIRST, &maps).iter().enumerate() {
            log += &format!("2026-12-24T08:37:25.791Z  info   alias pool member {n}: {line}\r\n");
        }
        for (at, why) in &pool.out {
            log += &format!("info   alias pool member at {:#x}: kept out, {why}\r\n", at - FIRST);
        }
        for at in &pool.let_in {
            log += &format!("info   alias pool member {at} let in\n");
        }
        let [read] = read_back(&log).try_into().ok().expect("one pool");
        assert_eq!((&read.out, &read.let_in, read.one_heap), (&pool.out, &pool.let_in, true));
        let (again, maps_again) = read.gathered(|_| true);
        let number: HashMap<Page, usize> = {
            let mut pages: Vec<Page> = there.all.iter().flatten().copied().collect();
            pages.sort_unstable();
            pages.dedup();
            pages.into_iter().enumerate().map(|(n, page)| (page, n)).collect()
        };
        let page = |page: Page| [0, number[&page]];
        assert_eq!(again.table.shares, there.table.shares);
        assert_eq!(again.table.any, there.table.any);
        for (i, (a, b)) in again.ones.iter().zip(&there.ones).enumerate() {
            let of = |one: &One| (one.address, one.size, one.alignment, one.heap, one.desc.Format, one.desc.Flags, one.desc.Width);
            assert_eq!(of(a), of(b), "{seed} {i}");
            assert_eq!(a.start, b.start.map(|(at, from)| (page(at), from)));
            assert_eq!(again.under[i].blocks, there.under[i].blocks);
            let on = |c: &[(Page, usize, usize)]| c.iter().map(|&(at, from, to)| (page(at), from, to)).collect::<Vec<_>>();
            assert_eq!(again.console[i].on_pages, on(&there.console[i].on_pages));
            let map: Map = maps[i].as_ref().map(|map| map.iter().map(|at| at.map(page)).collect());
            assert_eq!(maps_again[i], map);
        }
        assert_eq!(read.told(), pool.told(), "{seed}");
    }
}

#[test]
fn buffers_on_the_pages_of_the_textures_take_less_and_let_out_no_more_than_they_should() {
    let alike = formats::Policy::current().short_of_room(true).swap_remove(0).0;
    for seed in 0..12 {
        let pool = made_up(seed);
        let taken = |buffers| pool.in_pages(&alike, buffers, &HashSet::new());
        let [(apart, _), (some, out_some), (every, out_every)] =
            [Buffers::Apart, Buffers::WhereNoneGoesOn, Buffers::Everywhere].map(taken);
        assert_eq!(apart.under[1], 0);
        assert!(some.under[1] > 0 && some.pool == every.pool && some.under == every.under, "the same pages");
        assert!(every.pool < apart.pool, "{seed}: {} against {}", every.pool >> 20, apart.pool >> 20);
        assert!(out_every.is_subset(&out_some) && some.own >= every.own, "{seed}");
    }
}

#[test]
#[ignore = "reads the pools written in a log by COROQ_ALIAS_POOL_DUMP=1 (POOL_LOG) and says what each layout would take"]
fn what_the_pools_of_a_log_take() {
    let log = std::fs::read(std::env::var("POOL_LOG").expect("POOL_LOG")).expect("a log");
    for (n, pool) in read_back(&String::from_utf8_lossy(&log)).iter().enumerate() {
        pool.told().iter().for_each(|line| println!("pool {n}| {line}"));
    }
}
