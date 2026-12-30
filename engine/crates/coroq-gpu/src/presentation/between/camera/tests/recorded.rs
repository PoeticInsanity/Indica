// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::*;
use crate::submission::tablefill::Described;

const SWITCH: &str = "COROQ_BETWEEN_IMAGES";
const FIRST_TABLE: u64 = 1 << 44;

pub(in crate::presentation::between) struct Recorded {
    pub(in crate::presentation::between) memory: Memory,
    pub(in crate::presentation::between) tables: Vec<Table>,
    _layouts: Vec<Vec<u8>>,
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, len: usize) -> Vec<u8> {
        let (part, rest) = self.0.split_at(len);
        self.0 = rest;
        part.to_vec()
    }

    fn word(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }
}

pub(in crate::presentation::between) fn load(image: u32) -> Recorded {
    let folder = std::env::var(SWITCH).expect("the folder of the recorded images");
    let bytes = std::fs::read(format!("{folder}/pack-{image}.bin")).expect("a recorded image");
    let mut reader = Reader(&bytes);
    let mut memory = Memory::new();
    let layouts: Vec<Vec<u8>> = (0..reader.word())
        .map(|_| {
            let len = reader.word() as usize;
            let mut layout = reader.take(len);
            layout[11] += std::mem::take(&mut layout[10]);
            layout[13] += std::mem::take(&mut layout[12]);
            layout
        })
        .collect();
    let mut tables = Vec::new();
    for n in 0..u64::from(reader.word()) {
        let layout = &layouts[reader.word() as usize];
        let len = reader.word() as usize;
        let at = FIRST_TABLE + (n << 16);
        memory.insert(at, reader.take(len));
        tables.push(Table { at, described: Described::Transient(layout.as_ptr() as u64) });
    }
    for _ in 0..reader.word() {
        let at = u64::from(reader.word()) | u64::from(reader.word()) << 32;
        let len = reader.word() as usize;
        memory.insert(at, reader.take(len));
    }
    Recorded { memory, tables, _layouts: layouts }
}

impl Recorded {
    pub(in crate::presentation::between) fn taken(self) -> (Memory, Vec<Table>, Vec<Vec<u8>>) {
        (self.memory, self.tables, self._layouts)
    }

    fn seen(&self) -> Seen {
        view(&self.memory, &self.tables, |image| image.seen()).unwrap()
    }

    fn found(&self) -> Vec<Found> {
        view(&self.memory, &self.tables, |image| read(image, given(image, &self.seen()))).unwrap()
    }

    fn eye(&self) -> Eye {
        Eye::main(self.found().iter().filter(|block| sees(block))).unwrap()
    }

    fn patches(&self, ahead: f32, real: Option<&Camera>) -> Result<(Vec<Patch>, Camera), Why> {
        let (seen, mut out) = (self.seen(), Vec::new());
        let camera = view(&self.memory, &self.tables, |image| patches(image, &seen, ahead, real, None, None, &mut out))?;
        Ok((out, camera))
    }

    fn before(&self, drawn: &Camera) -> Result<(Vec<Patch>, Camera), Why> {
        let (seen, mut out) = (self.seen(), Vec::new());
        let camera = view(&self.memory, &self.tables, |image| before(image, &seen, drawn, None, &mut out))?;
        Ok((out, camera))
    }

    fn with(&self, patches: &[Patch]) -> Recorded {
        let mut memory = self.memory.clone();
        apply(&mut memory, patches);
        Recorded { memory, tables: self.tables.clone(), _layouts: Vec::new() }
    }
}

fn apart(a: V, b: V) -> f64 {
    turn::length(from_fn(|n| f64::from(a[n]) - f64::from(b[n])))
}

fn place(eye: &Eye) -> V {
    eye.minus.map(|x| -x)
}

fn former_place(eye: &Eye) -> V {
    let moved = into_world(wide(eye.moved), &eye.former);
    from_fn(|n| (-f64::from(eye.minus[n]) - moved[n]) as f32)
}

#[test]
#[ignore = "reads recorded images from the folder in COROQ_BETWEEN_IMAGES"]
fn recorded_images_move_to_the_camera_before_and_half_way() {
    let (former, image) = (load(11), load(12));
    let (old, now) = (former.eye(), image.eye());

    let (none, camera) = image.patches(0.0, None).unwrap();
    let culls: Vec<u64> = image.found().iter().filter(|block| block.name == CULL).map(|block| block.at).collect();
    assert!(none.iter().all(|patch| culls.iter().any(|at| (at + 0x8C..at + 0xCC).contains(&patch.at))));
    println!("the depth is looked for from the title's own image in {} of {} places", none.len(), culls.len());
    println!("moved {:?}, {} main blocks", camera.moved, camera.blocks.len());
    let sight = camera.step().sight.expect("a lens");
    println!("seen through {:?}, {:?} before", sight.lens, sight.former_scale);
    assert!(sight.lens.depth[1] > 0.0 && sight.lens.off != [0.0; 2]);

    let (back, _) = image.patches(-1.0, None).unwrap();
    let made = image.with(&back).eye();
    assert_eq!(made.blocks, now.blocks);
    assert_eq!(made.now, old.now);
    assert!(apart(place(&made), place(&old)) < 2e-4, "{:?} {:?}", place(&made), place(&old));
    assert!(turn::length(wide(made.moved)) < 1e-5);
    println!("a step back: place off by {:.2e} m, turn to the bit", apart(place(&made), place(&old)));

    for ahead in [-0.5_f32, 0.5] {
        let (patches, camera) = image.patches(ahead, None).unwrap();
        let made = image.with(&patches).eye();
        let wanted: V = from_fn(|n| place(&now)[n] + ahead * (place(&now)[n] - place(&old)[n]));
        let (whole, part) = (turn::angle(&old.now, &now.now), turn::angle(&now.now, &made.now));
        println!("ahead {ahead}: place off by {:.2e} m, angle {part:.3e} of {whole:.3e}, former place off by {:.2e} m", apart(place(&made), wanted), apart(former_place(&made), former_place(&now)));
        assert!(apart(place(&made), wanted) < 2e-4);
        assert!((part - f64::from(ahead.abs()) * whole).abs() < 1e-6);
        assert!(apart(former_place(&made), former_place(&now)) < 2e-4);
        assert_eq!(made.former, now.former);
        assert_eq!(made.blocks, camera.blocks);
        let block = |of: &Recorded| of.found().into_iter().find(|block| now.owns(block) && lens(&block.bytes, PROJECTION) == camera.lenses[0]);
        let off = apart_from_the_titles_matrices(&camera, [&image, &image.with(&patches)].map(|of| block(of).unwrap().bytes.to_vec()));
        println!("ahead {ahead}: seen {off:.2e} of a picture at most from where the title's own matrices put it");
        assert!(off < 1e-5);
    }

    let mut by_name: BTreeMap<u32, [usize; 3]> = BTreeMap::new();
    let (half, _) = image.patches(0.5, None).unwrap();
    let seen = image.seen();
    for (name, block, _) in seen.constants.iter().chain(&seen.views) {
        let found = half.iter().find(|patch| (block.at..block.at + u64::from(block.len)).contains(&patch.at));
        let [all, changed, bytes] = by_name.entry(*name).or_default();
        *all += 1;
        *changed += usize::from(found.is_some());
        *bytes += found.map_or(0, |patch| patch.now.len());
    }
    println!("number: [blocks, changed, bytes] {by_name:?}");

    let mut spent = Vec::new();
    for _ in 0..20 {
        let start = Instant::now();
        view(&image.memory, &image.tables, |image| patches(image, &seen, 0.5, None, None, None, &mut Vec::new())).unwrap();
        spent.push(start.elapsed().as_micros());
    }
    spent.sort();
    println!("{} patches, {} µs (median of 20)", half.len(), spent[10]);

    let mut spent = Vec::new();
    for _ in 0..20 {
        let start = Instant::now();
        let all = view(&image.memory, &image.tables, |image| super::super::super::patches(image, &image.seen()?, 0.5, (None, None), None, None, None).map(|(all, _)| all));
        spent.push((start.elapsed().as_micros(), all.map(|all| (all.len(), all.iter().map(|patch| patch.now.len()).sum::<usize>()))));
    }
    spent.sort_by_key(|(spent, _)| *spent);
    println!("the camera and the objects: µs and Ok((patches, bytes)): {:?}", spent[10]);
}

#[test]
#[ignore = "reads recorded images from the folder in COROQ_BETWEEN_IMAGES"]
fn a_recorded_image_starts_from_the_one_drawn_between() {
    let (first, second, third) = (load(10), load(11), load(12));
    let (_, drawn) = first.patches(0.5, None).unwrap();
    let middle: V = from_fn(|n| place(&first.eye())[n] + drawn.shift[n]);
    let (out, real) = second.before(&drawn).unwrap();
    let made = second.with(&out);
    println!("{} patches, former place off by {:.2e} m", out.len(), apart(former_place(&made.eye()), middle));
    assert!(apart(former_place(&made.eye()), middle) < 2e-4);
    assert_eq!(made.eye().former, drawn.now);
    assert_eq!(made.eye().now, second.eye().now);
    assert!(apart(place(&made.eye()), place(&second.eye())) == 0.0);

    let (plain, untouched) = second.patches(0.5, None).unwrap();
    let (half, again) = made.patches(0.5, Some(&real)).unwrap();
    assert_eq!(again.shift, untouched.shift);
    assert_eq!(again.now, untouched.now);
    let shown = made.with(&half).eye();
    assert_eq!(place(&shown), place(&second.with(&plain).eye()));
    assert!(apart(former_place(&shown), middle) < 2e-4);

    let (still, _) = second.before(&first.patches(0.0, None).unwrap().1).unwrap();
    assert!(still.is_empty());
    assert!(matches!(third.before(&drawn), Err(Why::NoCamera)));
}

#[test]
#[ignore = "reads recorded images from the folder in COROQ_BETWEEN_IMAGES"]
fn a_step_back_gives_the_blocks_of_the_image_before() {
    let (former, image) = (load(11), load(12));
    let (back, _) = image.patches(-1.0, None).unwrap();
    let (made, wanted) = (image.with(&back).found(), former.found());
    let apart = |a: &Found, b: &Found| -> Vec<(usize, f64)> {
        let words = (0..a.bytes.len().min(b.bytes.len()) / 4).map(|n| (4 * n, f64::from(float(&a.bytes, 4 * n)), f64::from(float(&b.bytes, 4 * n))));
        words.filter(|(_, a, b)| a.is_finite() && b.is_finite()).map(|(at, a, b)| (at, (a - b).abs() / (1.0 + b.abs()))).collect()
    };
    let mut left: BTreeMap<u32, (usize, BTreeMap<usize, (usize, f64)>)> = BTreeMap::new();
    let written = |block: &Found| back.iter().any(|patch| patch.at < block.at + block.bytes.len() as u64 && block.at < patch.at + patch.was.len() as u64);
    for block in made.iter().filter(|block| written(block)) {
        let others = wanted.iter().filter(|other| other.name == block.name).map(|other| apart(block, other));
        let nearest = others.min_by(|a, b| a.iter().map(|(_, x)| x).sum::<f64>().total_cmp(&b.iter().map(|(_, x)| x).sum())).unwrap_or_default();
        let (all, places) = left.entry(block.name).or_default();
        *all += 1;
        for (at, x) in nearest.into_iter().filter(|(_, x)| *x > 1e-3) {
            let (count, most) = places.entry(at).or_default();
            *count += 1;
            *most = most.max(x);
        }
    }
    for (name, (all, places)) in &left {
        let places: Vec<String> = places.iter().map(|(at, (count, most))| format!("{at:#x}: {count} by {most:.1e}")).collect();
        println!("{name}: {all} written; still apart from the image before: {}", if places.is_empty() { "nothing".to_owned() } else { places.join(", ") });
    }
    for name in [86, 168, 252] {
        assert!(left[&name].1.is_empty(), "number {name}");
    }
    for name in [711, 854] {
        assert!(left[&name].1.values().all(|(_, most)| *most < 5e-3), "number {name}");
    }
}

#[test]
#[ignore = "reads recorded images from the folder in COROQ_BETWEEN_IMAGES, with COROQ_MIDDLE_IMAGE_TRACED_LIGHTS=1"]
fn recorded_lamps_of_the_rays_stay_in_the_world_and_in_their_cells() {
    let (former, image) = (load(11), load(12));
    let held = |of: &Recorded, name: u32| of.found().into_iter().find(|block| block.name == name).expect("a table of the rays").bytes;
    let eye = |of: &Recorded| wide(place(&of.eye()));
    let lamps = |of: &Recorded| -> Vec<(u16, Wide)> {
        let (bytes, eye) = (held(of, traced::LAMPS), eye(of));
        let lit = (0..).zip(bytes.chunks_exact(traced::LAMP)).filter(|(_, lamp)| traced::lights(lamp));
        lit.map(|(n, lamp)| (n, from_fn(|k| f64::from(float(lamp, 4 * k)) + eye[k]))).collect()
    };
    let found = |of: &Recorded| -> Vec<u16> {
        let (cells, eye) = (held(of, traced::CELLS), eye(of));
        let named = |(n, place): (u16, Wide)| {
            let at = traced::tests::cell_at(traced::tests::own_cell(place, eye))?;
            let cell: Vec<u16> = cells[0x14 * at..][..0x14].chunks_exact(2).map(|id| u16::from_le_bytes([id[0], id[1]]) & 0x7FF).collect();
            cell[..usize::from(cell[8])].contains(&n).then_some(n)
        };
        lamps(of).into_iter().filter_map(named).collect()
    };
    let apart = |a: Wide, b: Wide| turn::length(from_fn(|n| a[n] - b[n]));
    println!("{} lamps, {} of them in their own cell", lamps(&image).len(), found(&image).len());
    assert!(found(&image).len() > 8);
    for ahead in [-1.0, -0.5, 0.25, 0.5, 1.0] {
        let (patches, camera) = image.patches(ahead, None).unwrap();
        let made = image.with(&patches);
        let over = traced::crossed(place(&image.eye()), place(&made.eye()));
        let off = lamps(&image).into_iter().zip(lamps(&made)).map(|((_, was), (_, now))| apart(was, now)).fold(0.0, f64::max);
        println!("ahead {ahead}: moved by {:?}, over {over:?}, lamps off by {off:.2e} m, {} in their own cell", camera.shift, found(&made).len());
        assert!(off < 2e-4);
        assert_eq!(found(&made), found(&image));
    }
    let back = image.with(&image.patches(-1.0, None).unwrap().0);
    let [made, wanted] = [&back, &former].map(|of| held(of, traced::LAMPS));
    let same = made.chunks_exact(traced::LAMP).zip(wanted.chunks_exact(traced::LAMP)).filter(|(made, wanted)| {
        traced::lights(made) && (0..3).all(|n| (float(made, 4 * n) - float(wanted, 4 * n)).abs() < 2e-4)
    });
    println!("{} lamps a step back are where the image before had them", same.count());
}
