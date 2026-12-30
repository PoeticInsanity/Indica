// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::super::super::camera;
use super::super::super::joined::joined;
use super::*;

const SWITCH: &str = "COROQ_RECORDED_LAMPS";
const KIND: [usize; 4] = [0x18, 0x1C, 0x24, 0x2C];

struct Words<'a>(&'a [u8]);

impl<'a> Words<'a> {
    fn take(&mut self, len: usize) -> &'a [u8] {
        let (part, rest) = self.0.split_at(len);
        self.0 = rest;
        part
    }

    fn word(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }

    fn place(&mut self) -> V {
        row(self.take(12), 0)
    }

    fn stance(&mut self) -> Stance {
        Stance { place: self.place(), aim: self.place(), across: self.place() }
    }

    fn many<T>(&mut self, mut one: impl FnMut(&mut Self) -> T) -> Vec<T> {
        (0..self.word()).map(|_| one(self)).collect()
    }
}

struct Halo {
    kind: [u8; 16],
    centre: V,
}

struct Recorded {
    memory: Memory,
    seen: Seen,
    lamps: Lamps,
    before: Vec<V>,
    after: Vec<V>,
    halos: [Vec<Halo>; 2],
}

fn load() -> Recorded {
    let file = std::env::var(SWITCH).expect("the file of the recorded lamps");
    let bytes = std::fs::read(file).expect("the recorded lamps");
    let mut words = Words(&bytes);
    let (mut memory, mut seen, mut halos) = (Memory::new(), Seen::default(), Vec::new());
    for (name, at, bytes) in words.many(|words| {
        let (name, at, len) = (words.word(), u64::from(words.word()) | u64::from(words.word()) << 32, words.word());
        (name, at, words.take(len as usize).to_vec())
    }) {
        let block = Block { at, len: bytes.len() as u32 };
        match name {
            0 => halos.push(block),
            camera::BLOCK => seen.constants.push((name, block, at)),
            _ => seen.views.push((name, block, 0)),
        }
        memory.insert(at, bytes);
    }
    let taken = words.many(|words| TitleLamp { rank: words.word() as usize, now: words.stance(), before: words.stance() });
    let (before, after) = (words.many(Words::place), words.many(Words::place));
    let halo = |words: &mut Words<'_>| Halo { kind: words.take(16).try_into().unwrap(), centre: words.place() };
    let around = [words.many(halo), words.many(halo)];
    assert!(words.0.is_empty());
    Recorded { memory, seen, lamps: Lamps { taken, halos }, before, after, halos: around }
}

impl Recorded {
    fn camera(&self, ahead: f32) -> (Vec<Patch>, Camera) {
        let mut out = Vec::new();
        let camera = look(&self.memory, |image| camera::patches(image, &self.seen, ahead, None, None, None, &mut out)).unwrap();
        (joined(out), camera)
    }

    fn with_lamps(&self, camera: &Camera, patches: Vec<Patch>) -> (Vec<Patch>, Option<Count>) {
        let drawn = Drawn { camera: camera.clone(), objects: Default::default(), instances: Default::default(), bones: Default::default(), blurs_less: false, body: None, with_the_body: Seen::default() };
        look(&self.memory, |image| drawn.with_lamps(image, &self.seen, std::slice::from_ref(&self.lamps), patches, true))
    }

    fn ahead(&self, ahead: f32) -> (Vec<Patch>, Memory, Count, Camera) {
        let (patches, camera) = self.camera(ahead);
        let (patches, count) = self.with_lamps(&camera, patches);
        let memory = applied(&self.memory, &patches);
        (patches, memory, count.expect("the lamps of this image"), camera)
    }

    fn named(&self, name: u32) -> impl Iterator<Item = Block> {
        self.seen.views.iter().filter(move |(of, ..)| *of == name).map(|(_, block, _)| *block)
    }

    fn halos(&self, memory: &Memory) -> Vec<(Halo, bool)> {
        let of = |memory: &'_ Memory, at: u64| memory[&at].chunks_exact(HALO).map(<[u8]>::to_vec).collect::<Vec<_>>();
        let all = self.lamps.halos.iter().flat_map(|block| of(memory, block.at).into_iter().zip(of(&self.memory, block.at)));
        let halo = |now: &[u8]| Halo { kind: from_fn(|n| now[KIND[n / 4] + n % 4]), centre: row(now, CENTRE) };
        all.map(|(now, was)| (halo(&now), now != was)).collect()
    }
}

fn off(a: V, b: V) -> f64 {
    length(less(wide(a), wide(b)))
}

fn said(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!("{:.4} m in the middle, {:.4} at most", all[all.len() / 2], all[all.len() - 1])
}

fn nearest(halo: &Halo, all: &[Halo]) -> f64 {
    all.iter().filter(|other| other.kind == halo.kind).map(|other| off(other.centre, halo.centre)).fold(f64::INFINITY, f64::min)
}

#[test]
#[ignore = "reads the recorded lamps from the file in COROQ_RECORDED_LAMPS"]
fn a_step_back_puts_recorded_lamps_and_halos_where_they_were() {
    let recorded = load();
    let (_, memory, count, camera) = recorded.ahead(-1.0);
    let taken = recorded.lamps.taken.iter();
    println!("{} lamps, {count:?} moved, the camera moved by {:?}", recorded.lamps.taken.len(), camera.moved);
    let (mut lamps, mut volumes) = (0, 0);
    for (lamp, before) in taken.zip(&recorded.before).filter(|(_, before)| before[0].is_finite()) {
        for table in recorded.named(TABLE) {
            assert!(same(row(&memory[&table.at], LAMP * lamp.rank), *before), "lamp {}", lamp.rank);
            lamps += 1;
        }
        for block in recorded.named(VOLUMES) {
            for (was, now) in recorded.memory[&block.at].chunks_exact(VOLUME).zip(memory[&block.at].chunks_exact(VOLUME)) {
                let place: V = from_fn(|n| lamp.now.place[n] + camera.minus[n]);
                if off(row(was, 0), place) < SAME_PLACE && same(row(was, AIM), lamp.now.aim) {
                    let eye: V = from_fn(|n| camera.shift[n] - camera.minus[n]);
                    assert!(off(row(now, 0), from_fn(|n| before[n] - eye[n])) < 2e-3, "volume of lamp {}", lamp.rank);
                    assert!(same(row(now, AIM), lamp.before.aim) && same(row(now, ACROSS), lamp.before.across));
                    volumes += 1;
                }
            }
        }
    }
    println!("{lamps} entries of the lamps' tables and {volumes} volumes are as in the image before");
    let halos = recorded.halos(&memory);
    let back = |moved: bool| -> Vec<f64> {
        let halos = halos.iter().filter(|(_, went)| *went == moved);
        halos.map(|(halo, _)| nearest(halo, &recorded.halos[0])).filter(|off| off.is_finite()).collect()
    };
    let [moved, stayed] = [true, false].map(back);
    println!("{} halos moved, off by {}", moved.len(), said(moved.clone()));
    println!("{} halos stayed, off by {}", stayed.len(), said(stayed.clone()));
    assert!(lamps > 0 && volumes > 0 && moved.len() == count.halos);
    assert!(moved.into_iter().chain(stayed).all(|off| off < 0.005));
}

#[test]
#[ignore = "reads the recorded lamps from the file in COROQ_RECORDED_LAMPS"]
fn half_a_step_on_is_half_way_to_the_next_recorded_image() {
    let recorded = load();
    let (patches, memory, count, _) = recorded.ahead(0.5);
    let half = |a: V, b: V| from_fn(|n| 0.5 * (a[n] + b[n]));
    let (mut stood, mut went) = (Vec::new(), Vec::new());
    let lamps = recorded.lamps.taken.iter().zip(&recorded.after);
    for (lamp, after) in lamps.filter(|(lamp, after)| lamp.now != lamp.before && after[0].is_finite()) {
        let middle = half(lamp.now.place, *after);
        for table in recorded.named(TABLE) {
            let shown = row(&memory[&table.at], LAMP * lamp.rank);
            stood.push(off(lamp.now.place, middle));
            went.push(off(shown, middle));
        }
    }
    let nearer = went.iter().zip(&stood).all(|(went, stood)| went < stood);
    println!("lamps, from half way to the next image: {} as the title has them, {} half a step on", said(stood), said(went));
    assert!(nearer);
    let as_it_was = recorded.halos(&recorded.memory);
    let (mut stood, mut went) = (Vec::new(), Vec::new());
    for ((shown, _), (was, _)) in recorded.halos(&memory).iter().zip(&as_it_was).filter(|((_, moved), _)| *moved) {
        let next = recorded.halos[1].iter().filter(|other| other.kind == was.kind);
        let ahead: V = from_fn(|n| 2.0 * shown.centre[n] - was.centre[n]);
        let Some(next) = next.min_by(|a, b| off(a.centre, ahead).total_cmp(&off(b.centre, ahead))) else { continue };
        let middle = half(was.centre, next.centre);
        stood.push(off(was.centre, middle));
        went.push(off(shown.centre, middle));
    }
    println!("{} halos, from there: {} as the title has them, {} half a step on", went.len(), said(stood), said(went.clone()));
    assert!(went.iter().all(|off| *off < 0.05));
    let bytes: usize = patches.iter().map(|patch| patch.now.len()).sum();
    let (_, camera) = recorded.camera(0.5);
    let mut spent: Vec<u128> = (0..41)
        .map(|_| {
            let since = Instant::now();
            assert!(recorded.with_lamps(&camera, Vec::new()).1.is_some());
            since.elapsed().as_micros()
        })
        .collect();
    spent.sort();
    println!("{count:?}, {} patches with the camera's, {bytes} bytes, {} µs for the lamps and halos", patches.len(), spent[20]);
}
