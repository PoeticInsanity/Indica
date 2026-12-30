// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use super::*;
use crate::presentation::between::objects::POSE;
use crate::presentation::between::{camera, patches};

const POSES: usize = 2 * POSE;
const OF_HIM: usize = 42;
const JOINTS: usize = 160;
const ROOM_OF_ALL: usize = 10 << 20;
const MADE_ROOM: u64 = 0x7000_0000_0000;
const TIMES: usize = 40;

fn half_of_them(mut spent: Vec<f64>) -> f64 {
    spent.sort_by(f64::total_cmp);
    spent[spent.len() / 2]
}

#[test]
#[ignore = "reads recorded images from the folder in COROQ_BETWEEN_IMAGES"]
fn a_recorded_body_is_posed_again_in_far_less_time_than_its_image_is_placed() {
    let (mut memory, tables, _layouts) = camera::tests::recorded::load(12).taken();
    let mut seen = view(&memory, &tables, |image| image.seen()).expect("its tables");
    if bones::room(&seen).is_none() {
        let turned = |n: usize| Motion { turn: round(0.02 * n as f64), push: [0.0, 0.0, 1e-4 * n as f64] }.bone().0;
        let made = (0..ROOM_OF_ALL / BONE).flat_map(turned).flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
        seen.bodies.push((bones::NAMES[0], Block { at: MADE_ROOM, len: made.len() as u32 }, 0));
        memory.insert(MADE_ROOM, made);
    }
    let read = |at: u64, len: usize| {
        let (from, bytes) = memory.range(..=at).next_back().expect("a block");
        bytes[(at - from) as usize..][..len].to_vec()
    };
    view(&memory, &tables, |image| {
        let (_, drawn) = patches(image, &seen, 0.5, (None, None), None, None, None).expect("it goes on");
        let minus = drawn.camera.minus.map(f64::from);
        let main = |view: &u64| drawn.camera.blocks.contains(view);
        let cards = seen.objects.iter().filter(|(_, card, view)| card.len as usize >= POSES && main(view));
        let poses =
            cards.map(|(_, card, _)| read(card.at, POSES)).map(|card| [Pose::of(&card), Pose::of(&card[POSES / 2..])]);
        let whole = |pose: &Pose| pose.turn().iter().all(|axis| (length(*axis) - 1.0).abs() < 1e-3);
        let away = |[now, _]: &[Pose; 2]| (length(now.place()) - 3.0).abs();
        let him =
            poses.filter(|both| both.iter().all(whole)).min_by(|a, b| away(a).total_cmp(&away(b))).expect("a body");
        let mut moving = bones::that_move_for_test(image, &seen);
        moving.sort_by_key(|&[_, _, many]| std::cmp::Reverse(many));
        moving.truncate(OF_HIM);
        let room = bones::room(&seen).expect("the bones").at;
        let bone = |n: u32| -> [f32; 12] {
            let bytes = read(room + u64::from(n) * BONE as u64, BONE);
            from_fn(|n| f32::from_le_bytes(from_fn(|k| bytes[4 * n + k])))
        };
        let joint = |n: usize| [0.0, 0.0, n as f32 / 90.0];
        let body = |pose: &Pose, on: f64, which: usize, drawn: u32| {
            let place = pose.place();
            let of_a_group = moving.iter().flat_map(|group| (0..group[2]).map(|n| bone(group[which] + n)));
            let carries = (0..JOINTS).map(|n| Motion { turn: round(0.01 * n as f64), push: [0.0; 3] }.bone().0);
            Arc::new(Body {
                who: 7,
                axes: pose.turn().map(|axis| axis.map(|n| n as f32)),
                place: from_fn(|n| place[n] - minus[n] + if n == 0 { on } else { 0.0 }),
                bones: of_a_group.chain(carries).collect(),
                joints: (0..JOINTS).map(joint).collect(),
                limbs: vec![Limb { joints: [7; 2], wide: 0.12 }],
                head: moving.iter().map(|group| group[2] as usize).sum::<usize>() + 7,
                drawn,
                groups: moving.iter().map(|&[now, _, many]| [now, many]).collect(),
                names: Vec::new(),
            })
        };
        let bodies = [body(&him[1], 0.0, 1, 1), body(&him[0], 0.0, 0, 2), body(&him[0], 0.05, 1, 3)];
        let posed = NextBody { bodies, earlier: None, posed: true, applies: true };
        let guessed = NextBody { bodies: posed.bodies.clone(), earlier: None, posed: false, applies: true };
        let stands = Stance { turn: drawn.camera.from, place: drawn.camera.minus.map(|n| -n) };
        let there = Stance { place: from_fn(|n| stands.place[n] + drawn.camera.moved[n]), ..stands };
        let next = Next { drawn: stands, next: there, scales: None, by_hand: ByHand::NONE, lasts: 1.0 };
        let (mut whole, mut again) = (Vec::new(), Vec::new());
        let mut told = String::new();
        for _ in 0..TIMES {
            let since = Instant::now();
            let towards = Some((&next, Some(&guessed)));
            let (all, mut drawn) = patches(image, &seen, 0.5, (None, None), None, towards, None).expect("it goes on");
            let (grown, rays) = (drawn.grown(image, &seen), drawn.rays());
            whole.push(since.elapsed().as_secs_f64() * 1e3);
            assert!(drawn.may_be_posed_again(), "{:?} {:?}", drawn.body, drawn.camera.goes);
            let since = Instant::now();
            let his = posed_again(image, &seen, &mut drawn, None, (&next, &posed)).expect("he is posed");
            let (grown_again, rays_again) = (drawn.grown(image, &seen), drawn.rays());
            again.push(since.elapsed().as_secs_f64() * 1e3);
            assert_eq!((grown.points.len(), rays.len()), (grown_again.points.len(), rays_again.len()));
            let bytes = |patches: &[Patch]| patches.iter().map(|patch| patch.now.len()).sum::<usize>() as f64 / 1024.0;
            told = format!(
                "{} places ({:.0} KB) for the whole image, {} ({:.0} KB) for him: {} cards, {} groups of bones",
                all.len(),
                bytes(&all),
                his.len(),
                bytes(&his),
                drawn.with_the_body.objects.len() + drawn.with_the_body.alone.len(),
                moving.len()
            );
        }
        let [whole, again] = [whole, again].map(half_of_them);
        println!("{told}; {whole:.2} ms to find the whole of it, {again:.2} ms to find him alone again");
        assert!(again < whole / 2.0);
    });
}
