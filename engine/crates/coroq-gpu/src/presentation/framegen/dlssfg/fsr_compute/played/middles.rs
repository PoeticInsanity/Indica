// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::{Around, Guides};
use crate::presentation::between::CameraStep;

const GIVEN: &str = "COROQ_TEST_GIVEN_BY";
const GENERATES: &str = "COROQ_TEST_GENERATES";
const SWITCHES: [(&str, &str); 2] = [("COROQ_MIDDLE_IMAGE", "1"), ("COROQ_MIDDLE_IMAGE_GENERATED", "1")];
const CAMERA_GOES: f32 = 0.25;
const ACROSS_THE_CUT: i32 = 40;
const IN_A_ROW: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Titles,
    Share,
    Vectors,
    WrongShare,
}

impl By {
    const ALL: [By; 4] = [By::Titles, By::Share, By::Vectors, By::WrongShare];

    fn word(self) -> &'static str {
        match self {
            By::Titles => "titles",
            By::Share => "share",
            By::Vectors => "vectors",
            By::WrongShare => "wrong share",
        }
    }

    fn here() -> By {
        let word = std::env::var(GIVEN).expect("a way to give the motion");
        By::ALL.into_iter().find(|by| by.word() == word).expect("a known way to give the motion")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Given,
    Refused,
    Missed,
    Cut,
}

#[derive(Clone, Copy, Debug)]
struct Drawn {
    place: i32,
    leads_to: i32,
    told: i32,
    middle: bool,
    one_before: bool,
    missed: bool,
    cut: bool,
    apart: bool,
    hurried: bool,
}

impl Drawn {
    fn share(&self) -> f32 {
        (self.place - self.leads_to) as f32 / (self.place - self.told) as f32
    }
}

fn story() -> Vec<Drawn> {
    use After::{Cut, Given, Missed, Refused};
    let slowly = [vec![Given; 7], vec![Refused, Given, Given, Missed, Given, Given, Cut], vec![Given; 4]].concat();
    let (mut story, mut place, mut told, mut last) = (Vec::new(), 0, -2, Refused);
    for (n, after) in slowly.iter().copied().chain([Given; IN_A_ROW]).enumerate() {
        let of_the_title = Drawn {
            place,
            leads_to: told,
            told,
            middle: false,
            one_before: last != Refused,
            missed: last == Missed,
            cut: last == Cut,
            apart: (slowly.len() - 2..slowly.len()).contains(&n),
            hurried: n >= slowly.len(),
        };
        story.push(of_the_title);
        if matches!(after, Given | Cut) {
            story.push(Drawn { place: place + 1, leads_to: place, middle: true, missed: false, cut: false, ..of_the_title });
        }
        (told, place) = match after {
            Refused => (place, place + 2),
            Given | Missed => (place + 1, place + 2),
            Cut => (place + 2 + ACROSS_THE_CUT, place + 2 + ACROSS_THE_CUT),
        };
        last = after;
    }
    story
}

fn back_by(places: i32) -> u32 {
    const HALVES_OF_0_2_4_AND_6_BACK: [u32; 4] = [0, 0xC000, 0xC400, 0xC600];
    HALVES_OF_0_2_4_AND_6_BACK[places as usize]
}

struct Player {
    title: Title,
    by: By,
    slot: usize,
    bare: Option<Arc<hudless::Picture>>,
    exact: ID3D12Resource,
}

impl Player {
    fn of(mut title: Title) -> Player {
        let exact = texture(&flat(title.render, DXGI_FORMAT_R16G16_FLOAT), INPUT_REST).expect("a texture");
        title.writes(&[(&exact, INPUT_REST, &|_, _| back_by(1))]);
        Player { title, by: By::here(), slot: 0, bare: None, exact }
    }

    fn draws_again(&self, drawn: &Drawn) -> bool {
        drawn.middle && self.by != By::Titles
    }

    fn draws(&mut self, drawn: &Drawn) {
        let again = self.draws_again(drawn);
        if !again {
            self.slot = 1 - self.slot;
            self.title.apart = drawn.apart;
            self.bare = None;
            self.bare = (!drawn.apart).then(|| self.title.without_interface(self.slot));
        }
        let back = drawn.place - if again { drawn.told } else { drawn.leads_to };
        self.title.draws(self.slot, self.bare.as_deref(), drawn.place, &|_, _| back_by(back));
    }

    fn gives(&mut self, drawn: &Drawn) -> bool {
        self.title.holds_the_compute_queue(!drawn.hurried);
        if self.draws_again(drawn) { self.gives_the_middle(drawn) } else { self.gives_the_titles(drawn) }
    }

    fn gives_the_titles(&mut self, drawn: &Drawn) -> bool {
        let alone = self.by == By::Titles;
        self.title.stands = CAMERA_GOES * drawn.place as f32;
        let reset = drawn.cut || (alone && drawn.missed);
        *held(&SUBMITTED) = Some(Some(Inputs { reset, ..self.title.inputs() }));
        let around = if alone { Around::default() } else { Around { one_before: drawn.one_before, one_after: true } };
        self.title.presents_among(self.slot as u32, around)
    }

    fn gives_the_middle(&self, drawn: &Drawn) -> bool {
        let guides = Guides {
            share: if self.by == By::WrongShare { 1.0 } else { drawn.share() },
            vectors: (self.by == By::Vectors).then(|| self.exact.clone()),
            ..Guides::for_test(CameraStep { by: [CAMERA_GOES.into(), 0.0, 0.0], ..CameraStep::NONE })
        };
        let title = &self.title;
        present_middle(title.host, &title.shown[self.slot], title.over().as_slice(), &guides).is_ok()
    }
}

fn plays(title: Title) {
    let (mut player, story) = (Player::of(title), story());
    until("the first picture", || {
        player.title.lets_the_compute_queue_go();
        player.draws(&story[0]);
        player.gives(&story[0]).then_some(())
    });
    for (at, drawn) in story.iter().enumerate() {
        assert!(at == 0 || player.gives(drawn), "{drawn:?}");
        let next = story.get(at + 1);
        let at_once = next.filter(|next| drawn.hurried || player.draws_again(next));
        match at_once {
            Some(next) => player.draws(next),
            None => player.title.draws_over(player.slot),
        }
        if !drawn.hurried {
            player.title.landed();
        }
        player.title.lets_the_compute_queue_go();
        if !drawn.hurried || next.is_none() {
            player.title.tells(drawn.place as u32);
            let view = held(&PRESENTING).as_ref().and_then(|p| p.earlier).expect("the camera it was seen from");
            println!("camera {:02}: {:?}", drawn.place, view.to_world);
        }
        if let Some(next) = next.filter(|_| at_once.is_none()) {
            player.draws(next);
        }
    }
    println!("resets: {}", RESETS.load(Relaxed));
    player.title.ends();
}

fn the_same_motion(test: &str, queues: &[&str], each: usize) {
    let many = each.to_string();
    let seen = |by: By, queue: &str| {
        let alone = [(SOFTWARE, "1"), ("COROQ_D3D12_DEBUG", "1"), (GIVEN, by.word()), (GENERATES, &many)];
        let switches = if by == By::Titles { &[] } else { &SWITCHES[..] };
        let (said, ended_well) = in_a_process_of_its_own(module_path!(), test, queue, &[&alone, switches].concat());
        assert!(ended_well, "{by:?}, {SWITCH}={queue}");
        ["picture ", "camera ", "resets: "]
            .map(|of| said.lines().filter(|line| line.starts_with(of)).map(str::to_owned).collect::<Vec<_>>())
    };
    let story: Vec<_> = story().into_iter().filter(|drawn| !drawn.hurried).collect();
    let titles = seen(By::Titles, "0");
    let [pictures, cameras, resets] = &titles;
    assert_eq!([pictures.len(), cameras.len()], [each * (story.len() + 1), story.len() + 1]);
    assert_eq!(resets[..], ["resets: 3"]);
    for queue in queues {
        assert_eq!(seen(By::Share, queue), titles, "{SWITCH}={queue}");
    }
    assert_eq!(seen(By::Vectors, "0"), titles);
    let [wrong, ..] = seen(By::WrongShare, "0");
    for (drawn, (wrong, right)) in story.iter().zip(wrong.chunks(each).zip(pictures.chunks(each))) {
        assert!(!drawn.middle || drawn.share() == 1.0 || wrong != right, "the trial sees no wrong share: {drawn:?}");
    }
}

#[test]
fn the_story_tells_each_motion_twice() {
    let story = story();
    assert!(story.iter().all(|drawn| (0..=3).contains(&(drawn.place - drawn.told)) && drawn.leads_to <= drawn.place));
    let shares: Vec<f32> = story.iter().filter(|drawn| drawn.middle).map(Drawn::share).collect();
    assert_eq!([1.0 / 3.0, 0.5, 1.0].map(|share| shares.contains(&share)), [true; 3]);
    assert_eq!(story.iter().filter(|drawn| drawn.cut || drawn.missed).count(), 2);
}

#[test]
#[ignore = "makes pictures with the FidelityFX folder of COROQ_FSR_PATH on the software card, two or three minutes"]
fn fsr_makes_the_same_pictures_of_a_motion_with_images_in_the_middle() {
    if std::env::var_os(CHILD).is_some() {
        let title = Title::new(card(), SIZE, RENDER);
        asked_for_fsr();
        return plays(title);
    }
    the_same_motion("fsr_makes_the_same_pictures_of_a_motion_with_images_in_the_middle", &["0", "1", "high"], 1);
}

#[test]
fn dlss_makes_the_same_pictures_of_a_motion_with_images_in_the_middle() {
    if std::env::var_os(CHILD).is_some() {
        return plays(asking_a_stand_in());
    }
    the_same_motion("dlss_makes_the_same_pictures_of_a_motion_with_images_in_the_middle", &["0"], 1);
}

#[test]
fn dlss_6x_makes_the_same_five_pictures_with_images_in_the_middle() {
    if std::env::var_os(CHILD).is_some() {
        let each = std::env::var(GENERATES).ok().and_then(|each| each.parse().ok()).expect("how many for each image");
        return plays(asking_a_stand_in_for(each));
    }
    the_same_motion("dlss_6x_makes_the_same_five_pictures_with_images_in_the_middle", &["0"], 5);
}
