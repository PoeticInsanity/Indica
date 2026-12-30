// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write;

use tracing::field::{Field, Visit};
use tracing::{Event, Metadata, span};

pub(super) const SIZE: [u32; 2] = [1280, 720];
pub(super) const FRAMES: u32 = 8;

const CARD: [f32; 2] = [320.0, 240.0];
const FAR: f32 = 10.0;
const NEARER: f32 = 2.0;
const PLANES: [f32; 2] = [0.1, 10_000.0];
const FOCAL: f32 = 1.732;
const INSIDE: f32 = 24.0;

pub(super) struct Camera {
    pub(super) view: [[f32; 4]; 4],
    pub(super) projection: [[f32; 4]; 4],
}

pub(super) struct Scene {
    pub(super) name: &'static str,
    pans: [f32; 2],
    moves: [f32; 2],
}

pub(super) const SCENES: [Scene; 2] = [
    Scene { name: "camera", pans: [-8.0, 0.0], moves: [0.0, 0.0] },
    Scene { name: "object", pans: [0.0, 0.0], moves: [24.0, 6.0] },
];

pub(super) struct Drawn {
    pub(super) render: [u32; 2],
    pub(super) color: Vec<[u8; 4]>,
    pub(super) depth: Vec<[u8; 4]>,
    pub(super) vectors: Vec<[u8; 4]>,
}

pub(super) struct Seen {
    pub(super) called: f64,
    pub(super) ready: f64,
    pub(super) by: std::thread::ThreadId,
    pub(super) held: u32,
    pub(super) texels: Vec<[u8; 4]>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Read {
    pub(super) at: f32,
    pub(super) off: f32,
}

fn chance(seed: u32, x: i32, y: i32) -> f32 {
    let mut v = seed ^ (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    v = (v ^ (v >> 15)).wrapping_mul(0x2C1B_3C6D);
    v = (v ^ (v >> 12)).wrapping_mul(0x297A_2D39);
    ((v ^ (v >> 15)) >> 8) as f32 / 16_777_215.0
}

fn waves(seed: u32, x: f32, y: f32, cell: f32) -> f32 {
    let [x, y] = [x / cell, y / cell];
    let [left, top] = [x.floor(), y.floor()];
    let [u, v] = [x - left, y - top].map(|t| t * t * (3.0 - 2.0 * t));
    let at = |i: i32, j: i32| chance(seed, left as i32 + i, top as i32 + j);
    let [above, under] = [0, 1].map(|j| at(0, j) + (at(1, j) - at(0, j)) * u);
    above + (under - above) * v
}

fn surface(seed: u32, tint: [f32; 3], x: f32, y: f32) -> [f32; 3] {
    let shade = 0.5 * waves(seed, x, y, 37.0) + 0.35 * waves(seed + 1, x, y, 13.0) + 0.15 * waves(seed + 2, x, y, 6.0);
    tint.map(|tint| 255.0 * (0.08 + 0.84 * shade * tint))
}

fn ground(x: f32, y: f32) -> [f32; 3] {
    surface(11, [0.7, 0.9, 1.0], x, y)
}

fn card(x: f32, y: f32) -> [f32; 3] {
    surface(71, [1.0, 0.8, 0.5], x, y)
}

fn half(v: f32) -> [u8; 2] {
    let bits = v.to_bits();
    let (sign, size) = ((bits >> 16 & 0x8000) as u16, bits & 0x7fff_ffff);
    let small = size < 0x3880_0000;
    (sign | if small { 0 } else { ((size - 0x3800_0000) >> 13) as u16 }).to_ne_bytes()
}

impl Scene {
    fn ground_at(&self, t: f32) -> [f32; 2] {
        self.pans.map(|pan| pan * t)
    }

    fn card_moves(&self) -> [f32; 2] {
        [0, 1].map(|i| self.pans[i] * NEARER + self.moves[i])
    }

    fn card_at(&self, t: f32) -> [f32; 2] {
        [0, 1].map(|i| {
            let middle = (SIZE[i] as f32 - CARD[i]) / 2.0;
            middle + self.card_moves()[i] * (t - FRAMES as f32 / 2.0)
        })
    }

    pub(super) fn camera(&self, t: f32) -> Camera {
        let [width, height] = SIZE.map(|v| v as f32);
        let pixels = height / 2.0 * FOCAL / FAR;
        let [x, y] = self.ground_at(t);
        let [near, far] = PLANES;
        let mut view = [[0.0; 4]; 4];
        (0..4).for_each(|i| view[i][i] = 1.0);
        view[3] = [x / pixels, -y / pixels, 0.0, 1.0];
        let projection = [
            [FOCAL * height / width, 0.0, 0.0, 0.0],
            [0.0, FOCAL, 0.0, 0.0],
            [0.0, 0.0, -near / (far - near), 1.0],
            [0.0, 0.0, near * far / (far - near), 0.0],
        ];
        Camera { view, projection }
    }

    pub(super) fn drawn(&self, t: f32) -> Drawn {
        let count = (SIZE[0] * SIZE[1]) as usize;
        let mut drawn = Drawn {
            render: SIZE,
            color: Vec::with_capacity(count),
            depth: Vec::with_capacity(count),
            vectors: Vec::with_capacity(count),
        };
        let [slid, at] = [self.ground_at(t), self.card_at(t)];
        let [near, far] = PLANES;
        let depth = |z: f32| ((near * far / z - near) / (far - near)).to_ne_bytes();
        let back = |by: [f32; 2]| {
            let [x, y] = by.map(|v| half(-v));
            [x[0], x[1], y[0], y[1]]
        };
        let [far, near] = [(depth(FAR), back(self.pans)), (depth(FAR / NEARER), back(self.card_moves()))];
        for y in 0..SIZE[1] {
            for x in 0..SIZE[0] {
                let [x, y] = [x, y].map(|v| v as f32);
                let [u, v] = [x - at[0], y - at[1]];
                let on_card = (0.0..CARD[0]).contains(&u) && (0.0..CARD[1]).contains(&v);
                let color = if on_card { card(u, v) } else { ground(x - slid[0], y - slid[1]) };
                let (depth, vector) = if on_card { near } else { far };
                let [r, g, b] = color.map(|v| (v + 0.5) as u8);
                drawn.color.push([r, g, b, 255]);
                drawn.depth.push(depth);
                drawn.vectors.push(vector);
            }
        }
        drawn
    }

    pub(super) fn read(&self, seen: &Seen) -> Vec<(&'static str, Read)> {
        let mut read = Vec::new();
        if self.pans != [0.0; 2] {
            let rows = (30..190).chain(530..690).step_by(11);
            let places: Vec<[f32; 2]> = rows.flat_map(|y| (40..1240).step_by(29).map(move |x| [x as f32, y as f32])).collect();
            read.push(("ground", closest(|t| {
                let [x, y] = self.ground_at(t);
                apart(seen, places.iter().map(|&[px, py]| ([px, py], ground(px - x, py - y))))
            })));
        }
        read.push(("card", closest(|t| {
            let at = self.card_at(t);
            let [left, top] = at.map(|v| (v + INSIDE).round());
            let [wide, high] = CARD.map(|v| ((v - 2.0 * INSIDE) / 9.0) as i32);
            let places = (0..high).flat_map(|j| (0..wide).map(move |i| [left + 9.0 * i as f32, top + 9.0 * j as f32]));
            apart(seen, places.map(|[x, y]| ([x, y], card(x - at[0], y - at[1]))))
        })));
        read
    }
}

fn apart(seen: &Seen, wanted: impl Iterator<Item = ([f32; 2], [f32; 3])>) -> f32 {
    let (mut sum, mut count) = (0.0, 0);
    for ([x, y], wanted) in wanted {
        if x < 0.0 || y < 0.0 || x >= SIZE[0] as f32 || y >= SIZE[1] as f32 {
            continue;
        }
        let texel = seen.texels[y as usize * SIZE[0] as usize + x as usize];
        sum += (0..3).map(|i| (f32::from(texel[i]) - wanted[i]).abs()).sum::<f32>() / 3.0;
        count += 1;
    }
    sum / count.max(1) as f32
}

fn closest(mut apart: impl FnMut(f32) -> f32) -> Read {
    let mut best = Read { at: f32::NAN, off: f32::INFINITY };
    let mut tries = |times: &mut dyn Iterator<Item = f32>| {
        for at in times {
            let off = apart(at);
            if off < best.off {
                best = Read { at, off };
            }
        }
        best.at
    };
    let about = tries(&mut (-10..FRAMES as i32 * 10 + 10).map(|step| step as f32 / 10.0));
    tries(&mut (-20..=20).map(|step| about + step as f32 / 200.0));
    best
}

impl Seen {
    pub(super) fn is(&self, drawn: &Drawn) -> bool {
        let every = 977;
        let mut pairs = self.texels.iter().step_by(every).zip(drawn.color.iter().step_by(every));
        pairs.all(|(seen, drawn)| (0..3).all(|i| seen[i].abs_diff(drawn[i]) <= 2))
    }

    pub(super) fn picture(&self) -> Vec<u8> {
        let mut file = format!("P6\n{} {}\n255\n", SIZE[0], SIZE[1]).into_bytes();
        file.extend(self.texels.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]));
        file
    }
}

pub(super) struct Said;

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, "{value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}

impl tracing::Subscriber for Said {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::INFO
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut line = Line(String::new());
        event.record(&mut line);
        if ["XeSS", "Xe Low Latency", "XeFG", "host device: card"].iter().any(|word| line.0.contains(word)) {
            println!("{} {}", event.metadata().level(), line.0);
        }
    }

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(texels: Vec<[u8; 4]>) -> Seen {
        Seen { called: 0.0, ready: 0.0, by: std::thread::current().id(), held: 0, texels }
    }

    #[test]
    fn a_picture_tells_the_time_it_was_drawn_at() {
        for scene in &SCENES {
            for t in [3.0, 3.25, 10.0 / 3.0, 3.5, 11.0 / 3.0, 3.75] {
                let picture = seen(scene.drawn(t).color);
                for (what, read) in scene.read(&picture) {
                    println!("{} {what}: {:.3} read, {t:.3} drawn, {:.2} apart", scene.name, read.at, read.off);
                    assert!((read.at - t).abs() < 0.02 && read.off < 1.0, "{} {what}: {read:?} for {t}", scene.name);
                }
            }
        }
    }

    #[test]
    fn two_pictures_laid_over_each_other_are_not_taken_for_one_in_between() {
        for scene in &SCENES {
            let [from, to] = [3.0, 4.0].map(|t| scene.drawn(t));
            assert!(seen(from.color.clone()).is(&from) && !seen(from.color.clone()).is(&to));
            let both = from.color.iter().zip(&to.color);
            let both = both.map(|(a, b)| [0, 1, 2, 3].map(|i| ((u16::from(a[i]) + u16::from(b[i])) / 2) as u8));
            for (what, read) in scene.read(&seen(both.collect())) {
                println!("{} {what}: {:.3} read, {:.2} apart", scene.name, read.at, read.off);
                assert!(read.off > 4.0, "{} {what}: {read:?}", scene.name);
            }
        }
    }
}
