// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::room::{AT_DLSS_QUALITY, AT_ITS_OWN_SIZE, ON_SIX_CORES};
use super::*;

const SECONDS: f64 = 600.0;
const DRAWS: [u64; 4] = [7, 11, 23, 41];
const BY_A_RULE: [Steps; 3] = [Steps::Unwatched, Steps::Enough, Steps::Strict];
const BESIDE: [u32; 5] = [0, 1, 2, 3, 5];
const LATER_MS: [f64; 6] = [-3.0, 2.0, 4.6, 6.0, 12.0, 30.0];
const REFRESHES_MS: [f64; 4] = [1e3 / 480.0, 1e3 / 240.0, AT_144_HZ, AT_60_HZ];
const LIMITS_MS: [f64; 6] = [0.0, 0.0, 0.0, 0.0, AT_60_HZ, 1e3 / 40.0];

type Told = (u32, usize, u64, u64, u64);

const TOLD_BEFORE: &[Told] = &[
    (0, 0, 82799, 38, 0x3ad4_cbdd_2000_87cf),
    (0, 1, 90901, 18, 0x7351_705e_686b_25fe),
    (0, 2, 93179, 20, 0xd81a_f83d_d093_b063),
    (1, 0, 94691, 34, 0x334e_0a68_3381_be57),
    (1, 1, 110634, 37, 0x45f0_82b6_b0b8_8837),
    (1, 2, 90897, 6, 0xa366_90ef_0629_7982),
    (2, 0, 108692, 27, 0x5d4c_c9cf_5290_6272),
    (2, 1, 99989, 17, 0x25bb_ae77_0d73_a736),
    (2, 2, 112712, 10, 0xeda8_8477_fec3_e06b),
    (3, 0, 90122, 14, 0xc078_69f0_5c45_972a),
    (3, 1, 97193, 26, 0x655f_22aa_661a_b6c1),
    (3, 2, 103017, 17, 0x9551_048d_43e0_e0a1),
    (5, 0, 109548, 29, 0x5c22_6352_665c_0d32),
    (5, 1, 96528, 24, 0xa37c_1fff_536c_e25d),
    (5, 2, 108915, 18, 0xe5be_9fb9_5f72_0b08),
];

struct Session {
    worth: Worth,
    start: Instant,
    ms: f64,
    dice: u64,
    beside: u32,
    lived: Lived,
    later: f64,
    refresh_ms: f64,
    drawn: bool,
    world: bool,
    lit: bool,
    images: u64,
    turns: u64,
    told: u64,
    verdicts: Vec<Verdict>,
}

impl Session {
    fn new(beside: u32, by_steps: Steps, dice: u64) -> Session {
        let mut session = Session {
            worth: Worth::new(),
            start: Instant::now(),
            ms: 0.0,
            dice,
            beside,
            lived: CALM,
            later: 2.0,
            refresh_ms: REFRESHES_MS[0],
            drawn: true,
            world: true,
            lit: true,
            images: 0,
            turns: 0,
            told: 0xcbf2_9ce4_8422_2325,
            verdicts: Vec::new(),
        };
        (session.worth.led, session.worth.by_steps, session.worth.slower_alone) = (true, by_steps, slower_alone(32));
        session.goes_beside(beside);
        session
    }

    fn draws(&mut self, most: usize) -> usize {
        self.dice = self.dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.dice >> 40) as usize % most
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.draws(all.len())]
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_secs_f64(self.ms / 1e3)
    }

    fn goes_beside(&mut self, generated: u32) {
        let now = self.now();
        self.worth.goes_beside(now, generated);
        (self.worth.always, self.worth.pictures) = (self.worth.led && generated == 0, f64::from(1 + generated));
    }

    fn comes_to_a_scene(&mut self) {
        let (alone, card_alone, with, card, update) = match self.draws(3) {
            0 => self.one_of(&ON_SIX_CORES),
            1 => self.one_of(&AT_DLSS_QUALITY),
            _ => self.one_of(&AT_ITS_OWN_SIZE),
        };
        self.lived = match self.draws(5) {
            0 => self.one_of(&EXPLOSIONS),
            1 => a_player_s(self.one_of(&A_PLAYER_S_FIGHTS)),
            2 => a_player_s(self.one_of(&A_PLAYER_S_CALM)),
            3 => CALM,
            _ => (alone, card_alone, with, card, update, (0.97 * with - card).max(1.0)),
        };
        self.later = self.one_of(&LATER_MS);
        self.refresh_ms = self.one_of(&REFRESHES_MS);
        let limit = self.one_of(&LIMITS_MS);
        self.worth.least = [limit, 2.0 * limit];
        self.drawn = self.draws(12) > 0;
        self.world = self.draws(10) > 0;
        self.lit = self.draws(20) > 0;
        self.worth.slower_alone = slower_alone(self.one_of(&[12, 16, 32]));
        let now = self.now();
        match self.draws(24) {
            0 => {
                let height = self.one_of(&[720, 960, 1440]);
                self.worth.is_set_to(now, ([2560, height], 1, true));
            }
            1 => {
                let steps = self.one_of(&middle_image::STEPS_LEFT);
                self.worth.leaves_at_least(now, steps);
            }
            2 => self.ms += 1.5e3,
            3 => self.worth.held_by_another(now),
            4 => {
                let told = !self.worth.only_told;
                self.worth.is_only_told(now, told);
            }
            5 | 6 if self.beside > 0 => {
                let generated = self.one_of(&BESIDE);
                self.goes_beside(generated);
            }
            7 => {
                self.worth.led = !self.worth.led;
                self.worth.always = self.worth.led && self.worth.beside == 0;
            }
            _ => {}
        }
    }

    fn shows_an_image(&mut self) {
        let (alone, card_alone, with, card, update, second) = self.lived;
        let (on, twice) = (self.worth.on(), self.worth.on() && self.drawn);
        let (step, first, threads) = if twice { (with, card, update) } else { (alone, card_alone, alone.min(1.2 * update)) };
        let longer = 0.94 + 0.0012 * self.draws(100) as f64;
        let step = (step * longer).max(self.worth.least[usize::from(twice)]);
        self.ms += step;
        let now = self.now();
        if self.worth.wants_the_screen(now) {
            self.worth.screen = Some((now, self.refresh_ms));
        }
        if !self.lit {
            self.worth.without_a_world.add(now, 0.0);
        }
        self.worth.update_waits.add(now, step - threads);
        self.worth.in_a_world = self.world;
        let decided = self.worth.presents(now, Some(0.7 * threads));
        let since_the_look = 42.0 * longer + if twice { self.later } else { 0.0 };
        let answered = self.worth.judges_the_delay_by([Some(since_the_look + 17.0), Some(since_the_look)]);
        self.worth.timed(now, first * longer, twice.then_some(second * longer), answered);
        self.worth.shown_after(now, SinceTheLook { ms: since_the_look + 20.0 * longer, one_in_the_middle: twice });
        self.images += 1;
        self.turns += u64::from(on != self.worth.on());
        if self.worth.beside > 0 && !self.verdicts.contains(&self.worth.verdict) {
            self.verdicts.push(self.worth.verdict);
        }
        let Worth { verdict, waits, in_vain, unforeseen, second_of_first, costs_steps, .. } = &self.worth;
        let decided = format!("{decided:?}").replace(", judged_on: None", "");
        let told = format!("{verdict:?} {waits:?} {in_vain} {unforeseen:?} {second_of_first:?} {costs_steps} {decided}");
        self.told = told.bytes().fold(self.told, |told, byte| (told ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    }

    fn lives(mut self) -> Session {
        while self.ms < 1e3 * SECONDS {
            self.comes_to_a_scene();
            let until = self.ms + 1e3 * (3 + self.draws(38)) as f64;
            while self.ms < until {
                self.shows_an_image();
            }
        }
        self
    }
}

fn told_by(set: fn(&mut Worth), seen: &mut Vec<Verdict>) -> Vec<Told> {
    let each = BESIDE.into_iter().flat_map(|beside| BY_A_RULE.map(|by_steps| (beside, by_steps)));
    let rows = each.zip([0, 1, 2].into_iter().cycle()).map(|((beside, by_steps), rule)| {
        let sessions = DRAWS.map(|dice| {
            let mut session = Session::new(beside, by_steps, dice + 100 * u64::from(beside) + rule as u64);
            set(&mut session.worth);
            session.lives()
        });
        sessions.iter().for_each(|session| seen.extend(&session.verdicts));
        let [mut images, mut turns, mut told] = [0; 3];
        for session in &sessions {
            (images, turns, told) = (images + session.images, turns + session.turns, told.rotate_left(17) ^ session.told);
        }
        (beside, rule, images, turns, told)
    });
    rows.collect()
}

#[test]
fn unless_the_switch_is_on_every_image_is_decided_as_before_it_existed() {
    let mut seen = Vec::new();
    let told = told_by(|_| {}, &mut seen);
    for verdict in [
        Verdict::Pays,
        Verdict::CardShort,
        Verdict::TooFewSteps,
        Verdict::ScreenFed,
        Verdict::LimitFed,
        Verdict::NoneDrawn,
        Verdict::Later,
    ] {
        assert!(seen.contains(&verdict), "never {verdict:?} beside a generator: {seen:?}");
    }
    let row = |(beside, rule, images, turns, told): &Told| format!("    ({beside}, {rule}, {images}, {turns}, {told:#018x}),\n");
    assert!(told == TOLD_BEFORE, "\n{}", told.iter().map(row).collect::<String>());
}

#[test]
fn with_the_switch_on_the_same_sessions_beside_a_generator_are_decided_otherwise() {
    let mut seen = Vec::new();
    let told = told_by(|worth| worth.by_gain = true, &mut seen);
    for (now, before) in told.iter().zip(TOLD_BEFORE).filter(|(now, _)| now.0 > 0 && BY_A_RULE[now.1] != Steps::Unwatched) {
        assert_ne!(now, before);
    }
    assert!(seen.contains(&Verdict::AddsTooLittle), "{seen:?}");
}
