// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::AtomicBool;

use super::*;

const HOLDS: usize = FIRST as usize + 72;
const LEFT_OVER: u8 = 7;
const HIS: u64 = 0x2_0000_1234;
const IMAGE: u64 = 0x7FF;

struct Told {
    title: Title,
    known: Option<Steps>,
    written: Written,
}

fn posed_at(image: usize) -> [f64; 2] {
    let image = image as f64;
    [3.0 * image, if image > 4.0 { 40.0 - 25.0 * (image - 4.0) } else { 10.0 * image }]
}

fn hung_at(image: usize) -> Vec<Bone> {
    let stands = arm_and_torso(posed_at(image));
    (0..MANY).map(|n| stands[if SLEEVE.contains(&n) { ARM } else { TORSO }].clone()).collect()
}

fn held_at(image: usize) -> Vec<u8> {
    let held = |n: usize| if n < MANY { ((image * 40 + n) % 251) as u8 } else { LEFT_OVER + image as u8 };
    (0..MANY.next_multiple_of(NODE)).map(held).collect()
}

fn at(image: usize) -> u64 {
    RINGS[image % 3] + u64::from(FIRST) * NODE as u64
}

impl Told {
    fn new() -> Told {
        Told { title: Title::new(), known: dressed_in_a_sleeve(), written: Written::NONE }
    }

    fn after(images: usize) -> Told {
        let mut told = Told::new();
        for image in 1..=images {
            told.is_written(image);
            told.goes_on(image, &[]);
        }
        told
    }

    fn puts(&mut self, image: usize, nodes: Range<usize>) {
        let ring = &mut self.title.rings[image % 3];
        let hung = hung_at(image);
        nodes.for_each(|n| ring[FIRST as usize + n] = node(&hung[n]));
        let words = held_at(image).as_chunks::<4>().0.iter().map(|word| u32::from_le_bytes(*word)).collect::<Vec<_>>();
        words.as_chunks::<4>().0.iter().zip(&mut ring[HOLDS..]).for_each(|(held, to)| *to = *held);
    }

    fn is_written(&mut self, image: usize) {
        let begun = self.written.begins(at(image), HIS, image as u32);
        self.puts(image, 0..MANY);
        self.written.ends(begun);
    }

    fn whose(image: usize) -> Whose {
        let [was, now] = [image - 1, image].map(|image| arm_and_torso(posed_at(image)).to_vec().into());
        Whose { part: Some(Part { now, was }), ..whose(POSES, Some(true)) }
    }

    fn people<'a>(&'a self, whose: &'a [Whose]) -> People<'a> {
        People { written: Some(&self.written), is_posed: true, nodes_at_most: Some(usize::MAX), ..people_of(whose) }
    }

    fn told(&mut self, image: usize) -> Seen {
        self.title.seen = [image % 3, (image + 2) % 3];
        self.title.told()
    }

    fn goes_on(&mut self, image: usize, but: &[usize]) -> (Vec<Patch>, [u64; SUMS_KEPT]) {
        let (seen, whose, mut out, mut steps) = (self.told(image), [Told::whose(image)], Vec::new(), None);
        let sums = counted(|| {
            let steps = &mut steps;
            let went = self.title.read(|of| patches(of, &seen, AHEAD, self.known.as_ref(), self.people(&whose), &mut out));
            *steps = Some(went);
        });
        assert!(but.iter().all(|&sum| sums[sum] == 0));
        self.known = steps;
        (out, sums)
    }
}

fn farthest(patch: &Patch, from: &[Bone]) -> f32 {
    nodes_in(&patch.now).iter().zip(from).map(|(one, other)| apart(one, other)).fold(0.0, f32::max)
}

fn half_way(image: usize) -> Vec<Bone> {
    let half: [f64; 2] = from_fn(|n| (posed_at(image)[n] + posed_at(image + 1)[n]) / 2.0);
    let stands = arm_and_torso(half);
    (0..MANY).map(|n| stands[if SLEEVE.contains(&n) { ARM } else { TORSO }].clone()).collect()
}

#[test]
fn a_sheet_goes_half_way_to_where_the_title_has_it_next() {
    let mut told = Told::after(3);
    told.is_written(4);
    told.is_written(5);
    let (patches, sums) = told.goes_on(4, &[NOT_YET, NOT_WRITTEN, UNLIKELY, OF_ANOTHER_STEP]);
    let [nodes, held] = &patches[..] else { panic!("its nodes and how they hold: {}", patches.len()) };
    assert_eq!((sums[AS_NEXT], sums[WHIRLING], nodes.at), (1, 0, at(4)));
    assert!(farthest(nodes, &half_way(4)) < 5e-3, "{}", farthest(nodes, &half_way(4)));
    let as_it_went: Vec<Bone> = {
        let mut told = Told::after(3);
        told.is_written(4);
        let (patches, sums) = told.goes_on(4, &[AS_NEXT, NOT_WRITTEN, UNLIKELY, OF_ANOTHER_STEP]);
        assert_eq!((patches.len(), sums[NOT_YET]), (1, 1));
        nodes_in(&patches[0].now)
    };
    assert!(farthest(nodes, &as_it_went) > 5e-2, "the arm turns back: how it went tells of another place");
    assert_eq!(held.at, RINGS[1] + HOLDS as u64 * NODE as u64);
    let half = held_at(4).into_iter().zip(held_at(5)).enumerate().map(|(n, (now, then))| if n < MANY { now.midpoint(then) } else { now });
    assert_eq!(held.now, half.collect::<Vec<_>>());
    assert!(patches.iter().all(Patch::stays));
}

#[test]
fn a_sheet_half_written_is_never_shown() {
    let mut hung = Told::after(3);
    hung.is_written(4);
    let hung = hung.goes_on(4, &[]).0;
    for nodes in [0, 1, 40, MANY - 1, MANY] {
        let mut told = Told::after(3);
        told.is_written(4);
        let begun = told.written.begins(at(5), HIS, 5);
        told.puts(5, 0..nodes);
        let (patches, sums) = told.goes_on(4, &[AS_NEXT, UNLIKELY]);
        assert_eq!((&patches, sums[NOT_YET]), (&hung, 1), "{nodes} nodes there");
        told.puts(5, 0..MANY);
        assert!(!told.written.ends(begun), "nobody waits for it");
        let steps = told.known.take().expect("an image");
        let (whose, follow) = ([Told::whose(4)], None);
        let again = told.title.read(|image| again_with(image, &steps, &whose, follow, &told.written));
        assert_eq!(again.len(), 2, "whole at last");
        assert!(farthest(&again[0], &half_way(4)) < 5e-3);
    }
}

fn again_with(image: &Image<'_>, steps: &Steps, whose: &[Whose], follows: Option<&Follow>, written: &Written) -> Vec<Patch> {
    posed_again(image, steps, (Some(whose), follows), AHEAD, Some(written))
}

#[test]
fn what_the_title_writes_over_while_it_is_read_is_left() {
    let mut told = Told::after(3);
    told.is_written(4);
    told.is_written(5);
    let seen = told.told(4);
    let whose = [Told::whose(4)];
    let mut out = Vec::new();
    let sums = counted(|| {
        told.title.read(|image| {
            let reads = |asked: &[(u64, usize)], to: &mut [u8]| {
                if asked.iter().any(|&(from, _)| from == at(5)) {
                    told.written.begins(at(5), HIS, 8);
                }
                (image.read_all)(asked, to)
            };
            let image = Image { read_all: &reads, lends: None, ..*image };
            patches(&image, &seen, AHEAD, told.known.as_ref(), told.people(&whose), &mut out);
        });
    });
    assert_eq!((out.len(), sums[AS_NEXT], sums[UNLIKELY]), (1, 0, 1));
    assert_eq!([WHIRLING, GONE_FAR, WHIRLED].map(|of| sums[of]), [0; 3], "neither far nor turned: written over");
}

#[test]
fn a_sheet_the_title_left_out_or_took_far_away_hangs_from_its_limbs() {
    let mut skipped = Told::after(3);
    skipped.is_written(4);
    skipped.written.ends(skipped.written.begins(at(5), HIS, 1));
    assert_eq!(skipped.goes_on(4, &[AS_NEXT, NOT_YET]).1[OF_ANOTHER_STEP], 1, "what is there is four images old");
    let mut others = Told::after(3);
    others.is_written(4);
    others.written.ends(others.written.begins(at(5), HIS + 1, 5));
    others.puts(5, 0..MANY);
    assert_eq!(others.goes_on(4, &[AS_NEXT, NOT_YET]).1[OF_ANOTHER_STEP], 1, "someone else's took its place");
    let mut far = Told::after(3);
    far.is_written(4);
    far.is_written(5);
    far.title.rings[2][FIRST as usize + 30] = node(&about(HIP, [0.0, 0.0, 1.0], 0.0, [3.0, 0.0, 0.0]));
    let (patches, sums) = far.goes_on(4, &[AS_NEXT]);
    assert_eq!((patches.len(), sums[UNLIKELY], sums[GONE_FAR], sums[WHIRLED]), (1, 1, 1, 0));
    let mut untold = Told::after(3);
    untold.puts(4, 0..MANY);
    untold.puts(5, 0..MANY);
    untold.written = Written::NONE;
    assert_eq!(untold.goes_on(4, &[AS_NEXT, NOT_YET]).1[NOT_WRITTEN], 1);
}

#[test]
fn a_hem_that_whirls_does_not_keep_the_sheet_from_its_next_place() {
    let hem = |degrees: f64| about([0.3, 0.1, 0.3], [0.3, 1.0, -0.2], degrees, [0.0; 3]);
    let whirls = |nodes: usize| {
        let mut told = Told::after(3);
        told.is_written(4);
        told.is_written(5);
        for (image, degrees) in [(4, 10.0), (5, 80.0)] {
            told.title.rings[image % 3][FIRST as usize..][..nodes].fill(node(&hem(degrees)));
        }
        told.goes_on(4, &[NOT_YET, NOT_WRITTEN, OF_ANOTHER_STEP])
    };
    for nodes in [1, MANY / ONE_IN_AT_MOST] {
        let (patches, sums) = whirls(nodes);
        assert_eq!((patches.len(), sums[AS_NEXT], sums[WHIRLING], sums[UNLIKELY]), (2, 1, 1, 0), "{nodes} of {MANY}");
        let (shown, half) = (nodes_in(&patches[0].now), half_way(4));
        assert!(shown[..nodes].iter().all(|one| apart(one, &hem(45.0)) < 5e-3), "{nodes} of {MANY}: {:?}", shown[0]);
        assert!(shown[nodes..].iter().zip(&half[nodes..]).all(|(one, other)| apart(one, other) < 5e-3), "{nodes} of {MANY}");
    }
    let (patches, sums) = whirls(MANY / ONE_IN_AT_MOST + 1);
    assert_eq!((patches.len(), sums[AS_NEXT], sums[WHIRLING]), (1, 0, 0), "so many: other nodes stand in their places");
    assert_eq!([UNLIKELY, WHIRLED, GONE_FAR].map(|of| sums[of]), [1, 1, 0]);
}

#[test]
fn a_first_look_leaves_the_cloth_to_the_next_one_and_reads_it_once() {
    let mut told = Told::after(3);
    told.is_written(4);
    let seen = told.told(4);
    let whose = [Told::whose(4)];
    told.known.as_mut().expect("an image").led = true;
    let reads = Cell::new(0);
    let look = |told: &Told, known: Option<&Steps>, seen: &Seen, out: &mut Vec<Patch>| {
        told.title.read(|image| {
            let counts = |asked: &[(u64, usize)], to: &mut [u8]| {
                reads.update(|reads| reads + asked.iter().filter(|&&(from, _)| from == at(4)).count());
                (image.read_all)(asked, to)
            };
            let image = Image { read_all: &counts, lends: None, ..*image };
            patches(&image, seen, AHEAD, known, told.people(&whose), out)
        })
    };
    let [mut first, mut second, mut alone] = [const { Vec::new() }; 3];
    let sums = counted(|| {
        look(&told, told.known.as_ref(), &seen, &mut first);
    });
    assert_eq!((first.len(), sums[PASSED_BY], sums[POSED], sums[IMAGES]), (1, 1, 0, 1));
    assert!(farthest(&first[0], &hung_at(4)) > 1e-2, "it goes on by itself all the same");
    told.known.as_mut().expect("an image").led = false;
    assert_eq!(reads.replace(0), 1);
    told.is_written(5);
    let sums = counted(|| {
        look(&told, told.known.as_ref(), &seen, &mut second);
    });
    assert_eq!((second.len(), sums[AS_NEXT], sums[IMAGES]), (2, 1, 0), "one image, looked at twice");
    assert_eq!(reads.get(), 0, "what was read once is known");
    look(&told, told.known.as_ref(), &told.title.told(), &mut alone);
    assert_eq!(second, alone, "as if it had been looked at once");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comes {
    Never,
    Guessed,
    AfterTheCamera,
    WithTheCamera,
    Undressed,
    ThenDressed,
}

impl Comes {
    const ALL: [Comes; 6] =
        [Comes::WithTheCamera, Comes::Never, Comes::AfterTheCamera, Comes::Guessed, Comes::ThenDressed, Comes::Undressed];

    fn worked_out_at_each_look(self) -> u64 {
        match self {
            Comes::Never => 1,
            Comes::Guessed | Comes::WithTheCamera | Comes::Undressed => 2,
            Comes::AfterTheCamera | Comes::ThenDressed => 3,
        }
    }
}

struct Worn {
    once: bool,
    known: Option<Steps>,
    laid: Vec<Patch>,
    worked_out: u64,
}

impl Worn {
    fn looks(&mut self, told: &Told, (seen, known): (&Seen, Option<&Steps>), whose: &[Whose], [is_posed, comes_again]: [bool; 2]) {
        self.laid.clear();
        let people = People { is_posed, comes_again, once: self.once, ..told.people(whose) };
        let sums = counted(|| {
            self.known = Some(told.title.read(|image| patches(image, seen, AHEAD, known, people, &mut self.laid)));
        });
        self.worked_out += sums[WORKED_OUT];
    }

    fn lays(&mut self, told: &Told, over: impl FnOnce(&Image<'_>, &Steps) -> Vec<Patch>) {
        let (steps, mut out) = (self.known.as_ref().expect("a look"), Vec::new());
        self.worked_out += counted(|| out = told.title.read(|image| over(image, steps)))[WORKED_OUT];
        self.laid.retain(|patch| out.iter().all(|over| over.at != patch.at));
        self.laid.extend(out);
        self.laid.sort_unstable_by_key(|patch| patch.at);
    }
}

#[test]
fn clothes_worked_out_once_as_the_image_leaves_are_those_worked_out_at_each_look() {
    for he_is_known_at_first in [false, true] {
        let mut told = Told::new();
        let mut both = [false, true].map(|once| Worn { once, known: dressed_in_a_sleeve(), laid: Vec::new(), worked_out: 0 });
        told.is_written(1);
        for image in 1..=90 {
            let comes = Comes::ALL[image % Comes::ALL.len()];
            let whose = [Told::whose(image)];
            let at_first = [Whose { part: whose[0].part.clone().filter(|_| he_is_known_at_first), ..whose[0].clone() }];
            let seen = [told.told(image), told.told(image)];
            let mut before = both.each_ref().map(|worn| worn.known.clone());
            for (n, worn) in both.iter_mut().enumerate() {
                worn.worked_out = 0;
                before[n].as_mut().expect("an image").led = he_is_known_at_first;
                worn.looks(&told, (&seen[n], before[n].as_ref()), &at_first, [false, true]);
                before[n].as_mut().expect("an image").led = false;
            }
            if comes == Comes::WithTheCamera {
                told.is_written(image + 1);
            }
            let is_posed = [Comes::WithTheCamera, Comes::Undressed, Comes::ThenDressed].contains(&comes);
            if comes != Comes::Never {
                for (n, worn) in both.iter_mut().enumerate() {
                    worn.looks(&told, (&seen[n], before[n].as_ref()), &whose, [is_posed, false]);
                }
            }
            if [Comes::AfterTheCamera, Comes::ThenDressed].contains(&comes) {
                told.is_written(image + 1);
                for worn in &mut both {
                    worn.lays(&told, |of, steps| again_with(of, steps, &whose, None, &told.written));
                }
            }
            let written = Some(&told.written).filter(|_| is_posed);
            for worn in &mut both {
                worn.lays(&told, |of, steps| as_it_leaves(of, steps, (Some(&whose), None), AHEAD, written));
                learns(worn.known.as_ref().expect("a look"), (Some(&whose), None));
                assert!(!worn.known.as_ref().expect("a look").owes());
            }
            if [Comes::Never, Comes::Guessed, Comes::Undressed].contains(&comes) {
                told.is_written(image + 1);
            }
            let [each, once] = &both;
            assert_eq!(each.laid, once.laid, "image {image}, {comes:?}: another sheet is shown");
            let kept = |worn: &Worn| worn.known.as_ref().expect("a look").kept.clone();
            assert!(kept(each) == kept(once), "image {image}, {comes:?}: it learns otherwise what it hangs from");
            if image > 2 {
                assert!(!once.laid.is_empty());
                assert_eq!([each, once].map(|worn| worn.worked_out), [comes.worked_out_at_each_look(), 1], "image {image}, {comes:?}");
            }
        }
    }
}

#[test]
fn a_sheet_written_as_the_image_leaves_is_shown_there() {
    let mut told = Told::after(3);
    told.is_written(4);
    let (seen, whose, known) = (told.told(4), [Told::whose(4)], told.known.take());
    let mut worn = Worn { once: true, known: None, laid: Vec::new(), worked_out: 0 };
    worn.looks(&told, (&seen, known.as_ref()), &whose, [true, false]);
    assert!(farthest(&worn.laid[0], &hung_at(4)) < 5e-3, "as the title has it, until the image leaves");
    told.is_written(5);
    worn.lays(&told, |of, steps| as_it_leaves(of, steps, (Some(&whose), None), AHEAD, Some(&told.written)));
    assert_eq!((worn.laid.len(), worn.worked_out), (2, 1));
    assert!(worn.laid.iter().any(|patch| patch.at == at(4) && farthest(patch, &half_way(4)) < 5e-3));
}

#[test]
fn what_it_hangs_from_is_learnt_one_image_in_four_and_known_when_the_next_is_not() {
    let mut told = Told::new();
    told.is_written(1);
    let mut learnt = Vec::new();
    for image in 1..=40 {
        told.is_written(image + 1);
        let sums = told.goes_on(image, &[]).1;
        let steps = told.known.as_ref().expect("an image");
        assert_eq!(sums[AS_NEXT], u64::from(image > 2), "image {image}");
        learnt.extend(steps.posed.iter().filter(|posed| posed.hung.get().is_some()).map(|_| image));
    }
    let many = learnt.iter().filter(|&&image| image > 20).count();
    assert_eq!(many, 5, "{learnt:?}");
    let begun = told.written.begins(at(42), HIS, 42);
    let (patches, sums) = told.goes_on(41, &[]);
    told.written.ends(begun);
    assert_eq!((patches.len(), sums[AS_NEXT], sums[NOT_YET]), (1, 0, 1));
    let hung = limbs_told(told.known.as_ref().expect("an image").posed[0].hung());
    assert!(SLEEVE.iter().all(|&n| hung[n] == Some((1, ARM))), "{hung:?}");
}

#[test]
fn how_nodes_hold_goes_back_with_them() {
    let mut told = Told::after(3);
    told.is_written(4);
    told.is_written(5);
    assert_eq!(told.goes_on(4, &[]).0.len(), 2);
    let (seen, mut out) = (told.told(4), Vec::new());
    let mut shown = told.known.take().expect("an image");
    let left: Vec<Patch> = shown.left_where_moved().collect();
    told.title.read(|image| before(image, &seen, &mut shown, &mut out));
    let as_told = |out: &[Patch]| {
        assert_eq!((out.len(), out[0].at, out[1].at), (2, at(4), RINGS[1] + HOLDS as u64 * NODE as u64));
        assert!(farthest(&out[0], &hung_at(4)) < 5e-3);
        assert_eq!(out[1].now, held_at(4));
    };
    as_told(&out);
    as_told(&left);
}

#[test]
fn it_waits_for_what_is_to_come_and_is_told_as_it_comes() {
    let written = Written::NONE;
    let writes = |image: u32| written.ends(written.begins(at(image as usize), HIS, image));
    (1..=4).for_each(|image| _ = writes(image));
    let now = written.whole(at(4)).expect("whole");
    assert_eq!(written.its(now, at(5)), Its::ToCome, "it holds what was drawn two images before");
    assert!(written.awaits(now, at(5)));
    let begun = written.begins(at(5), HIS, 5);
    assert_eq!((written.its(now, at(5)), written.whole(at(5))), (Its::ToCome, None));
    assert!(written.awaits(now, at(5)) && !writes(6), "another one wakes nobody");
    assert!(written.ends(begun), "who waits for it is told");
    assert!(!written.awaits(now, at(5)));
    let Its::Whole(mark) = written.its(now, at(5)) else { panic!("whole") };
    assert!(written.still_holds(mark));
    written.begins(at(8), HIS, 8);
    assert!(!written.still_holds(mark));
    assert_eq!(written.its(now, 0x7777_0000), Its::Unknown);
}

#[test]
fn many_sheets_and_images_later_the_newest_are_still_known() {
    let written = Written::NONE;
    let place = |sheet: u64, image: u32| RINGS[image as usize % 3] + sheet * 0x230;
    for image in 0..2_000 {
        let sheets = |image: u32| (0..40u64).map(move |sheet| sheet + 40 * u64::from(image / 100));
        sheets(image).for_each(|sheet| _ = written.ends(written.begins(place(sheet, image), sheet, image)));
        let known =
            sheets(image).filter(|&sheet| written.whole(place(sheet, image)).is_some_and(|mark| mark & IMAGE == u64::from(image) & IMAGE));
        assert_eq!(known.count(), 40, "image {image}");
    }
}

#[test]
fn no_reader_ever_takes_a_sheet_between_two_images() {
    const LONG: usize = 256;
    let (written, over) = (Written::NONE, AtomicBool::new(false));
    let rings: [Vec<AtomicU64>; 3] = from_fn(|_| (0..LONG).map(|_| AtomicU64::new(0)).collect());
    let (whole, mut left, since) = (AtomicU64::new(0), 0u64, Instant::now());
    std::thread::scope(|threads| {
        threads.spawn(|| {
            for image in 1u32.. {
                let begun = written.begins(at(image as usize), HIS, image);
                rings[image as usize % 3].iter().for_each(|word| word.store(u64::from(image) & IMAGE, Relaxed));
                written.ends(begun);
                if whole.load(Relaxed) > 5_000 && image > 20_000 || since.elapsed().as_secs() > 60 {
                    break;
                }
            }
            over.store(true, Relaxed);
        });
        while !over.load(Relaxed) {
            for ring in 0..3 {
                let Some(now) = written.whole(at(ring)) else { continue };
                let Its::Whole(mark) = written.its(now, at(ring + 1)) else { continue };
                let read: Vec<u64> = rings[(ring + 1) % 3].iter().map(|word| word.load(Relaxed)).collect();
                if written.still_holds(mark) {
                    whole.fetch_add(1, Relaxed);
                    assert!(read.iter().all(|&word| word == mark & IMAGE), "{:?} for {}", &read[..8], mark & IMAGE);
                } else {
                    left += 1;
                }
            }
        }
    });
    println!("== {} whole, {left} left for being written over", whole.load(Relaxed));
    assert!(whole.load(Relaxed) > 5_000);
}

#[test]
#[ignore = "times the clothes of who the camera follows, looked at three times in each image, a second"]
fn what_one_s_own_clothes_take_in_all_looks() {
    const SHEETS: [usize; 3] = [190, 198, 270];
    const LIMBS: usize = 490;
    const HUNG: usize = 40;
    const IMAGES: usize = 600;
    const ROUND: usize = 32;
    let stands = |t: usize| body(LIMBS, 4.0 + 2.0 * (t as f64 * std::f64::consts::TAU / ROUND as f64).sin());
    let parts: Vec<Part> = (0..ROUND).map(|t| Part { now: stands(t), was: stands(t + ROUND - 1) }).collect();
    let first = |sheet: usize| FIRST as usize + SHEETS[..sheet].iter().sum::<usize>();
    let swings = |t: usize, n: usize| (t as f64 * std::f64::consts::TAU / ROUND as f64 + n as f64).sin() * 0.3;
    let own = |t: usize, n: usize| Motion::of(&about([0.0, 0.0, 1.0], [1.0, 0.2, 0.0], swings(t, n), [0.0; 3]));
    let hung = |t: usize, n: usize| node(&Motion::of(&parts[t].now[n % HUNG * 7]).then(&own(t, n)).bone());
    let mut title = Title::new();
    title.rings = from_fn(|_| vec![[0; 4]; first(3) + 8]);
    title.cards = (0..3).map(|sheet| card(first(sheet) as u32, SHEETS[sheet] as u32)).collect();
    title.of = vec![POSES; 3];
    title.away = vec![1.0; 3];
    let nodes: Vec<[Vec<Node>; 3]> = (0..parts.len()).map(|t| from_fn(|sheet| (0..SHEETS[sheet]).map(|n| hung(t, n)).collect())).collect();
    let place = |image: usize, sheet: usize| RINGS[image % 3] + (first(sheet) * NODE) as u64;
    for once in [false, true, false, true] {
        let (written, mut known, mut took) = (Written::NONE, None::<Steps>, [const { Vec::new() }; 5]);
        for image in 0..IMAGES {
            let puts = |title: &mut Title, image: usize| {
                for sheet in 0..3 {
                    let begun = written.begins(place(image, sheet), sheet as u64, image as u32);
                    title.rings[image % 3][first(sheet)..][..SHEETS[sheet]].copy_from_slice(&nodes[image % parts.len()][sheet]);
                    written.ends(begun);
                }
            };
            puts(&mut title, image);
            title.seen = [image % 3, (image + 2) % 3];
            let (seen, whose) = (title.told(), [Whose { part: Some(parts[image % parts.len()].clone()), ..whose(POSES, Some(true)) }]);
            let nobody_known = [Whose { part: None, ..whose[0].clone() }];
            let mut since = Instant::now();
            let mut ends = |of: usize| {
                let now = Instant::now();
                took[of].push((now - since).as_nanos() as f64 / 1e3);
                since = now;
            };
            let look = |whose: &[Whose], comes_again: bool| {
                let people = People { written: Some(&written), once, comes_again, ..people_of(whose) };
                let mut out = Vec::new();
                (title.read(|of| patches(of, &seen, AHEAD, known.as_ref(), people, &mut out)), out.len())
            };
            look(&nobody_known, true);
            ends(0);
            let (steps, _) = look(&whose, false);
            ends(1);
            puts(&mut title, image + 1);
            ends(4);
            let posed = title.read(|of| posed_again(of, &steps, (Some(&whose), None), AHEAD, Some(&written)));
            assert!(image < 3 || posed.len() == 3, "{} of them", posed.len());
            let left = title.read(|of| as_it_leaves(of, &steps, (Some(&whose), None), AHEAD, Some(&written)));
            assert!(left.is_empty(), "all of it was worked out with his pose");
            ends(2);
            learns(&steps, (Some(&whose), None));
            ends(3);
            known = Some(steps);
        }
        let half = took.map(|mut took| {
            took.drain(..200);
            took.sort_by(f64::total_cmp);
            took[took.len() / 2]
        });
        let [first, second, posed, learnt, _] = half;
        println!(
            "== once {once}: the first look {first:.1} us, the second {second:.1}, with his pose {posed:.1}, once the image has left \
             {learnt:.1}; before it leaves {:.1}",
            first + second + posed
        );
    }
}

#[test]
fn who_the_camera_follows_keeps_his_clothes_in_a_crowd_when_his_pose_always_comes_late() {
    let mut title = dressed(3);
    title.away = vec![1.0, 2.0, 30.0];
    title.rings.iter_mut().for_each(|ring| ring.resize(2 * HOLDS + 2 * MANY, [0; 4]));
    let mut stands = [0; POSE];
    assert!(title.read(|image| (image.read_all)(&[(POSES + 2 * STANDS, POSE)], &mut stands)));
    let bones: Arc<[Bone]> = vec![about(HIP, [0.0, 1.0, 0.0], 3.0, [0.0; 3]); 2].into();
    let (early, mut late) = (all_going(3), all_going(3));
    late[2] =
        Whose { stands: Some(bones::turn_and_place(&stands)), part: Some(Part { now: bones.clone(), was: bones }), ..late[2].clone() };
    let (written, mut known) = (Written::NONE, None);
    for image in 0..6 {
        let each: Vec<Bone> = std::iter::repeat_n(hangs(image as f64), 3).flatten().collect();
        title.poses(image, &each);
        let seen = title.told();
        let (reads, his) = (Cell::new(0), RINGS[image % 3] + (u64::from(FIRST) + 2 * MANY as u64) * NODE as u64);
        let look = |whose: &[Whose], out: &mut Vec<Patch>| {
            title.read(|of| {
                let counts = |asked: &[(u64, usize)], to: &mut [u8]| {
                    reads.update(|reads| reads + asked.iter().filter(|&&(from, _)| from == his).count());
                    (of.read_all)(asked, to)
                };
                let people = People { written: Some(&written), minus: Some([0.0; 3]), nodes_at_most: Some(MANY), ..people_of(whose) };
                patches(&Image { read_all: &counts, lends: None, ..*of }, &seen, AHEAD, known.as_ref(), people, out)
            })
        };
        let [mut before, mut after, mut again] = [const { Vec::new() }; 3];
        look(&early, &mut before);
        let steps = look(&late, &mut after);
        let worn = |patches: &[Patch]| patches.iter().map(|patch| patch.at).collect::<Vec<_>>();
        if image > 1 {
            assert_eq!((worn(&before), worn(&after)), (vec![his], vec![his]), "image {image}");
        }
        let read = reads.get();
        look(&late, &mut again);
        assert_eq!((again.len(), reads.get()), (after.len(), read), "image {image}: known once, it is read no more");
        known = Some(steps);
    }
}
