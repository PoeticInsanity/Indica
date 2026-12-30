// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::light::tests::prices::{Clock, WAYS, as_large_as, middle_of, rounds};

const BEHIND: f64 = -12.0;
const GLASS_AT: f32 = 5.0;
const HIDDEN: [u32; 2] = [36, 24];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Open,
    Glass,
    Hidden,
}

impl Kind {
    fn hides(self, [x, y]: [u32; 2]) -> bool {
        self == Kind::Hidden && x % 240 < HIDDEN[0] && y % 135 < HIDDEN[1]
    }
}

const NAMES: [&str; 7] = ["keeps the veil", "keeps", "keeps the glow", "carries the veil", "carries", "around", "carries the glow"];

fn grid_of(points: [u32; 2], cells: [u32; 3]) -> Vec<u8> {
    let mut bytes = grid();
    let sides = [(0x1b8, points[0]), (0x1bc, points[1]), (0x1d0, cells[0]), (0x1d4, cells[1])];
    sides.into_iter().for_each(|(at, side)| bytes[at..at + 4].copy_from_slice(&(side as f32).to_le_bytes()));
    bytes
}

fn prices(device: &ID3D12Device, clock: &Clock, points: [u32; 2], cells: [u32; 3], kind: Kind) -> [Vec<Vec<f64>>; 3] {
    let mut bench = Bench::on(device.clone());
    let [_, _, (_, step), ..] = steps();
    let of_the_step = uploaded(&bench, &told(&step.sight(), step.share() as f32));
    let pass = Pass::on(PASSES.shape(), |_| true, device, of_the_step).expect("the passes");
    let far = |pose: &Pose, x, y| {
        let way = Camera { pose, world: World::on(0.0) }.way(centre([x, y], points));
        ((BEHIND - pose.at[2]) / way[2]) as f32
    };
    let mut twice = |format, value: u32| {
        let made = [(); 2].map(|()| bench.picture(format, points, |x, y| value + (x & 7) + (y & 7)));
        let [made, whole] = made;
        (made, whole)
    };
    let (veil, light) = (tens([0.7, 0.6, 0.5], OLD_ENOUGH), rgb9e5([0.4, 0.5, 0.7]));
    let formats = [(DXGI_FORMAT_R10G10B10A2_UNORM, veil), (DXGI_FORMAT_R32_UINT, light)].repeat(3);
    let mut kept_apart: Vec<_> = formats.into_iter().map(|(format, value)| twice(format, value)).collect();
    let mut volume = |format, value: u32| {
        let [made, whole] = [(); 2].map(|()| bench.volume(format, cells, |[x, y, _]| value + (x & 7) + (y & 7)));
        (made, whole)
    };
    kept_apart.push(volume(DXGI_FORMAT_R10G10B10A2_UNORM, veil));
    kept_apart.push(volume(DXGI_FORMAT_R11G11B10_FLOAT, floats([0.4, 0.5, 0.7])));
    let glass = if kind == Kind::Glass { GLASS_AT } else { NO_GLASS };
    let depths = [&step.title, &step.middle].map(|pose| {
        let hides = |at| std::ptr::eq(pose, &step.title) && kind.hides(at);
        [
            bench.picture(DXGI_FORMAT_R32_FLOAT, points, |x, y| if hides([x, y]) { 2.0 } else { far(pose, x, y) }),
            bench.picture(DXGI_FORMAT_R32_FLOAT, points, |_, _| glass),
        ]
    });
    clock.sends(&bench.list);

    let sizes = [cells, [points[0], points[1], 1], cells];
    let rooms = [Of::Picture, Of::Veil].map(|of| {
        let words = words(of, sizes[of as usize]) + left_aside_words(points);
        (bench.room(4 * words), words)
    });
    let set_of = |of: Of, depths: &[ID3D12Resource; 2]| {
        let set = pass.next_set(of as u32);
        let (kept, words) = &rooms[of.room()];
        pass.sees_kept(set, kept, *words);
        pass.sees_the_other(set, of.other_room().map(|room| (&rooms[room].0, rooms[room].1)));
        let stores = match of {
            Of::Veil => 6..7,
            Of::Glow => 7..8,
            Of::Picture => 0..6,
        };
        if of == Of::Picture {
            depths.iter().zip(0..).for_each(|(texture, at)| read_as(texture, DXGI_FORMAT_R32_FLOAT, &pass, pass.place(set, at)));
        }
        kept_apart[stores].iter().zip(READS..).for_each(|((texture, _), at)| stored_as(texture, &pass, pass.place(set, at)));
        set
    };
    let launches = [Of::Veil, Of::Picture, Of::Glow];
    let sets = depths.each_ref().map(|depths| launches.map(|of| set_of(of, depths)));
    let through = [&step.title, &step.middle].map(|pose| {
        let brightened = [1.0f32; 2].map(f32::to_le_bytes).concat();
        [eye(pose), grid_of(points, cells), brightened, seen_from(pose)].map(|bytes| uploaded(&bench, &bytes))
    });
    let one = |state: D3D12_RESOURCE_STATES, how: Reads| {
        clock.round(|round| {
            round.restores(&kept_apart, state);
            for (n, only) in [IN_THE_TITLE_S, IN_THE_MIDDLE].into_iter().enumerate() {
                for of in launches {
                    let [width, height, deep] = sizes[of as usize];
                    let seen = through[n].each_ref().map(|buffer| unsafe { buffer.GetGPUVirtualAddress() });
                    pass.begins(round.list, sets[n][of as usize], &seen, each(sizes[of as usize], cells));
                    for &(part, _) in of.parts(how).iter().filter(|(_, op)| *op == only) {
                        round.times(|| pass.runs(round.list, part, [width.div_ceil(GROUP), height.div_ceil(GROUP), deep]));
                    }
                }
            }
        })
    };
    let mut all: [Vec<Vec<f64>>; 3] = Default::default();
    let mut state = REST;
    for round in 0..=rounds() {
        for turn in 0..WAYS.len() {
            let n = (round + turn) % WAYS.len();
            let times = one(state, WAYS[n]);
            state = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
            if round > 0 {
                all[n].push(times);
            }
        }
    }
    all
}

#[test]
#[ignore = "times what the fog carried over costs, on a card of this PC, the one of COROQ_PREFERRED_PCI=vendor:device"]
fn what_the_fog_carried_over_costs_the_card() {
    let host = crate::host::host().expect("a card");
    let points = as_large_as([960, 540], [240, 140]);
    let cells = [points[0].div_ceil(6), points[1].div_ceil(6), 68];
    let clock = Clock::on(&host.device);
    println!("== {points:?} and {cells:?}, {} rounds, microseconds, the middle one of each part", rounds());
    for kind in [Kind::Open, Kind::Glass, Kind::Hidden] {
        for (how, rounds) in WAYS.into_iter().zip(prices(&host.device, &clock, points, cells, kind)) {
            let parts = middle_of(&rounds);
            let names = NAMES.into_iter().filter(|name| parts.len() == NAMES.len() || *name != "around");
            let said: Vec<String> = names.zip(&parts).map(|(name, time)| format!("{name} {time:.0}")).collect();
            println!("== {kind:?}, {how:?}: {:.0} in all; {}", parts.iter().sum::<f64>(), said.join(", "));
        }
    }
}
