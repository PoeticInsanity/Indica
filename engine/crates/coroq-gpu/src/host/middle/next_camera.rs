// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use super::{film, fresh, gesture, lock, mouse, next_body, pace};
use crate::diag::turns::Turns;
use crate::host::frame_time::counter;
use crate::presentation::between::{ByHand, Foreseen, Foresight, Next, Off, Own, Stance, Went, as_it_went};
use crate::presentation::framewarp::input::{self, Input};
use crate::presentation::middle_image;

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_NEXT_CAMERA";
pub(super) const FORESEEN: &str = "COROQ_MIDDLE_IMAGE_FORESEEN";
const STAYS: &str = "COROQ_MIDDLE_IMAGE_STAYS";
const KEPT: usize = 16;
const MOST: usize = 4096;
const WORST: f32 = 0.9;
const WORST_WITHOUT: f32 = 0.95;
const ANOTHER_SHOT: [f64; 2] = [10.0, 40.0];

static SEEN: Mutex<Seen> = Mutex::new(Seen::NONE);

#[derive(Clone, Copy)]
struct Chosen {
    image: u32,
    at: i64,
    stance: Stance,
    scale: Option<[f64; 2]>,
    hand: Input,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Aim {
    pub(super) next: Next,
    pub(super) hand: Option<[Input; 2]>,
}

struct Before {
    next: Option<u32>,
    presented: i64,
    timed_as: Option<u64>,
    chosen: Option<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Foresees {
    Never,
    WhenLate,
    Always,
}

struct Without {
    image: u32,
    seen: Stance,
    foreseen: bool,
}

#[derive(Default)]
struct Apart {
    shown: Vec<f32>,
    as_it_went: Vec<f32>,
}

#[derive(Default)]
struct Told {
    since: i64,
    without: [Apart; 2],
    stayed: (usize, Option<u32>),
    images: usize,
    after_the_present: Vec<f32>,
    before_its_lists: Vec<f32>,
    before_the_card: Vec<f32>,
    centimetres: Vec<f32>,
    degrees: Vec<f32>,
}

struct Seen {
    chosen: VecDeque<Chosen>,
    before: VecDeque<Before>,
    without: VecDeque<Without>,
    told: Option<Told>,
    foresight: Foresight,
}

fn kept<T>(all: &mut VecDeque<T>, one: T) {
    if all.len() == KEPT {
        all.pop_front();
    }
    all.push_back(one);
}

fn put(all: &mut Vec<f32>, one: f32) {
    if all.len() < MOST {
        all.push(one);
    }
}

fn middle_and_worst(all: &mut [f32], worst: f32) -> [f32; 2] {
    if all.is_empty() {
        return [f32::NAN; 2];
    }
    all.sort_unstable_by(f32::total_cmp);
    [0.5, worst].map(|part| all[((all.len() - 1) as f32 * part).round() as usize])
}

fn turned_by_the_hand(to: Next, next: u32, by_next: [f64; 2], seconds: f64) -> Next {
    Next { by_hand: fresh::between(next.wrapping_sub(1), [&to.drawn, &to.next], by_next, seconds), ..to }
}

impl Seen {
    const NONE: Seen = Seen {
        chosen: VecDeque::new(),
        before: VecDeque::new(),
        without: VecDeque::new(),
        told: None,
        foresight: Foresight::NEW,
    };

    fn told(&mut self) -> &mut Told {
        self.told.get_or_insert_with(|| Told { since: counter(), ..Told::default() })
    }

    fn chosen_for(&self, image: u32) -> Option<Chosen> {
        self.chosen.iter().rev().find(|chosen| chosen.image == image).copied()
    }

    fn next(&self) -> Option<Next> {
        let next = self.before.back()?.next?;
        let (drawn, next) = self.chosen_for(next.wrapping_sub(1)).zip(self.chosen_for(next))?;
        let scales = drawn.scale.zip(next.scale).map(<[_; 2]>::from);
        let seconds = |image: u32| pace::tick(image).map(|(_, seconds)| f64::from(seconds)).filter(|&seconds| seconds > 0.0);
        let lasts = seconds(next.image).zip(seconds(drawn.image)).map_or(1.0, |(next, drawn)| next / drawn);
        Some(Next { drawn: drawn.stance, next: next.stance, scales, by_hand: ByHand::NONE, lasts })
    }

    fn known(&self) -> Option<Next> {
        let (next, image) = (self.next()?, self.before.back()?.next?);
        let to = turned_by_the_hand(next, image, mouse::turned(image).radians, pace::a_step_lately(image).unwrap_or(0.0));
        Some(if self.is_led_to(image) { Next { by_hand: self.led(image, to.by_hand), ..to } } else { to })
    }

    fn is_led_to(&self, image: u32) -> bool {
        let went = || {
            let [first, second, third] = [2, 1, 0].map(|before| self.went(image.wrapping_sub(before)));
            Some([first?, second?, third?])
        };
        gesture::starts_are_shown()
            && went().is_some_and(|[first, second, third]| {
                let hand = gesture::Hand { mouse: third.by_hand, seconds: third.seconds };
                self.foresight.goes_on_its_way([&first, &second, &third]) && gesture::explains(image, second.turned_to(&third), hand)
            })
    }

    fn led(&self, image: u32, by_hand: ByHand) -> ByHand {
        let arm = if fresh::laid(image.wrapping_sub(1)).is_some() { by_hand.arm } else { self.foresight.arm() };
        ByHand { led: true, arm, ..by_hand }
    }

    fn still_known(&self, placed: &Next) -> Option<Next> {
        Some(Next { by_hand: placed.by_hand, ..self.next()? })
    }

    fn goes_without(&mut self, seen: Stance, foreseen: bool) {
        if let Some(next) = self.before.back().and_then(|before| before.next).filter(|_| !self.is_fresh()) {
            kept(&mut self.without, Without { image: next.wrapping_sub(1), seen, foreseen });
            self.sees_how_far_off();
        }
    }

    fn sees_how_far_off(&mut self) {
        for Without { image, seen, foreseen } in std::mem::take(&mut self.without) {
            let [before, now, next] = [image.wrapping_sub(1), image, image.wrapping_add(1)].map(|image| self.chosen_for(image));
            let Some(((before, now), next)) = before.zip(now).zip(next) else {
                if now.is_some() && before.is_some() {
                    self.without.push_back(Without { image, seen, foreseen });
                }
                continue;
            };
            let [metres, degrees] = [next.stance.metres_from(&now.stance), next.stance.degrees_from(&now.stance)];
            if metres > ANOTHER_SHOT[0] || degrees > ANOTHER_SHOT[1] {
                continue;
            }
            let seconds = |image| pace::tick(image).map_or(1.0, |(_, seconds)| seconds.into());
            let went = |chosen: &Chosen| Went { stance: chosen.stance, by_hand: [0.0; 2], seconds: seconds(chosen.image) };
            let half = now.stance.half_way_to(&next.stance);
            let goes_on = now.stance.half_way_to(&as_it_went([&went(&before), &went(&now)], seconds(next.image) / seconds(image)));
            let off = &mut self.told().without[usize::from(foreseen)];
            put(&mut off.shown, seen.degrees_from(&half) as f32);
            put(&mut off.as_it_went, goes_on.degrees_from(&half) as f32);
        }
    }

    fn went(&self, image: u32) -> Option<Went> {
        let (Chosen { stance, .. }, (_, seconds)) = self.chosen_for(image).zip(pace::tick(image))?;
        Some(Went { stance, by_hand: mouse::turned(image).radians, seconds: seconds.into() })
    }

    fn learns(&mut self, image: u32) {
        let [first, second, third] = [2, 1, 0].map(|before| self.went(image.wrapping_sub(before)));
        if let Some((second, third)) = second.as_ref().zip(third.as_ref()) {
            fresh::learns(&second.stance, &third.stance, third.by_hand);
            let hand = gesture::Hand { mouse: third.by_hand, seconds: third.seconds };
            gesture::learns(image, second.turned_to(third), hand);
        }
        if let [Some(first), Some(second), Some(third)] = [first, second, third] {
            self.foresight.sees(image, [&first, &second, &third]);
        }
    }

    fn turned_once_more(&self) -> Option<Next> {
        let image = self.before.back()?.next?;
        let stance = self.chosen_for(image)?.stance;
        let laid = fresh::turns(image, &stance, self.foresight.arm())?;
        let by_hand = ByHand { half_way: laid.by_hand, arm: laid.arm, ..ByHand::NONE };
        Some(Next { drawn: stance, next: stance, scales: None, by_hand, lasts: 1.0 })
    }

    fn turns_now(&self) -> Option<u32> {
        self.before.back()?.next.filter(|&image| self.chosen_for(image).is_some())
    }

    fn is_fresh(&self) -> bool {
        self.before.back().and_then(|before| fresh::laid(before.next?.wrapping_sub(1))).is_some()
    }

    fn foresees(&mut self, by_the_mouse: bool) -> Option<Aim> {
        let next = self.before.back()?.next?;
        let may_stay = stays_after_a_leap();
        if !by_the_mouse && !(may_stay && self.foresight.leapt(next.wrapping_sub(1))) {
            return None;
        }
        let (before, now) = self.went(next.wrapping_sub(2)).zip(self.went(next.wrapping_sub(1)))?;
        let read = self.chosen_for(next.wrapping_sub(1))?.hand;
        let seconds = pace::tick(next).map_or(now.seconds, |(_, seconds)| seconds.into());
        let (turned, after) = if by_the_mouse { mouse::to_come(next) } else { (mouse::Turned::default(), 0) };
        let hands = [now.by_hand, turned.radians];
        let [read_by_now, by_hand] = if may_stay { fresh::as_the_title_takes_them(hands) } else { hands };
        let now = Went { by_hand: read_by_now, ..now };
        let (known, anyway) = (by_the_mouse.then_some(by_hand), self.is_fresh());
        let Foreseen { stance, stays } = self.foresight.tries(next, [&before, &now], known, seconds, anyway, may_stay)?;
        self.told().stays(next, stays);
        let to = Next { drawn: now.stance, next: stance, scales: None, by_hand: ByHand::NONE, lasts: seconds / now.seconds };
        let lately = pace::a_step_lately(next).or_else(|| pace::a_step_lately(next.wrapping_sub(1)));
        let to = turned_by_the_hand(to, next, turned.radians, lately.unwrap_or(seconds));
        let next = Next { by_hand: ByHand { stays, ..to.by_hand }, ..to };
        Some(Aim { next, hand: Some([read, read.moved_on(turned.counts, after)]) })
    }

    fn first_list(&mut self, now: i64, ms: impl Fn(i64) -> f32) {
        let Some(&Before { next, presented, chosen: None, .. }) = self.before.back() else { return };
        self.told().images += 1;
        let Some(Chosen { at, .. }) = next.and_then(|next| self.chosen_for(next)) else { return };
        if let Some(before) = self.before.back_mut() {
            before.chosen = Some(at);
        }
        let told = self.told();
        put(&mut told.after_the_present, ms(at - presented));
        put(&mut told.before_its_lists, ms(now - at));
    }

    fn off_the_card(&mut self, timed_as: u64, ended: i64, ms: impl Fn(i64) -> f32) {
        let before = self.before.iter().find(|before| before.timed_as == Some(timed_as));
        if let Some(at) = before.and_then(|before| before.chosen) {
            put(&mut self.told().before_the_card, ms(ended - at));
        }
    }

    fn drawn(&mut self, off: impl Fn(&Stance) -> Off) {
        let chosen = self.before.back().and_then(|before| self.chosen_for(before.next?));
        if let Some(Chosen { stance, .. }) = chosen {
            let Off { metres, degrees } = off(&stance);
            let told = self.told();
            put(&mut told.centimetres, 100.0 * metres as f32);
            put(&mut told.degrees, degrees as f32);
        }
    }
}

impl Told {
    fn stays(&mut self, next: u32, stays: bool) {
        let (times, last) = &mut self.stayed;
        if stays && last.replace(next) != Some(next) {
            *times += 1;
        }
    }

    fn without_it(&mut self) -> String {
        let seconds = (in_ms(counter() - self.since) / 1e3).max(1e-3);
        let said = |off: &mut Apart, how: &str| {
            if off.shown.is_empty() {
                return String::new();
            }
            let [shown, worst] = middle_and_worst(&mut off.shown, WORST_WITHOUT);
            let [as_it_went, farthest] = middle_and_worst(&mut off.as_it_went, WORST_WITHOUT);
            format!(
                "; {} images in the middle ({:.2} a second) {how}: {shown:.3} degrees from half way ({worst:.3} in the \
                 worst twentieth), {as_it_went:.3} ({farthest:.3}) by its last step alone",
                off.shown.len(),
                off.shown.len() as f32 / seconds
            )
        };
        let [went_on, foreseen] = &mut self.without;
        let stayed = match self.stayed {
            (0, _) => String::new(),
            (times, _) => format!("; its eye stayed where it was {times} times, as the title's had just leapt ({STAYS})"),
        };
        said(went_on, "went on as before") + &said(foreseen, "went where the mouse turned it") + &stayed
    }

    fn said(mut self) -> String {
        let without = self.without_it();
        let known = self.after_the_present.len();
        let [after, latest] = middle_and_worst(&mut self.after_the_present, WORST);
        let [lists, tightest] = middle_and_worst(&mut self.before_its_lists, 1.0 - WORST);
        let [card, shortest] = middle_and_worst(&mut self.before_the_card, 1.0 - WORST);
        let [centimetres, farthest] = middle_and_worst(&mut self.centimetres, WORST);
        let [degrees, widest] = middle_and_worst(&mut self.degrees, WORST);
        format!(
            "the title chose the camera of the next image {after:.1} ms after it presented the one before ({latest:.1} in the \
             latest tenth), {lists:.1} ms before the first list of that next image ({tightest:.1} in the tightest tenth) and \
             {card:.1} ms before the card was done with the one before ({shortest:.1} in the tightest tenth, {} images timed); \
             it is {centimetres:.2} cm and {degrees:.4} degrees from the one drawn ({farthest:.2} and {widest:.4} in the worst \
             tenth, {} images compared); known in {known} images of {}{without}",
            self.before_the_card.len(),
            self.degrees.len(),
            self.images
        )
    }
}

pub(super) fn counters_a_second() -> i64 {
    static PER_SECOND: OnceLock<i64> = OnceLock::new();
    *PER_SECOND.get_or_init(|| {
        let mut per_second = 0;
        unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut per_second) };
        per_second.max(1)
    })
}

pub(super) fn in_ms(ticks: i64) -> f32 {
    (ticks as f64 * 1e3 / counters_a_second() as f64) as f32
}

pub(super) fn wanted() -> bool {
    static TURNS: Turns = Turns::of(SWITCH);
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| middle_image::brings(SWITCH)) && TURNS.on()
}

pub(super) fn next_image() -> Option<u32> {
    lock(&SEEN).before.back()?.next
}

pub(super) fn chosen(image: u32) -> Option<(i64, Stance)> {
    lock(&SEEN).chosen_for(image).map(|chosen| (chosen.at, chosen.stance))
}

fn foresees_by(value: Option<&str>) -> Foresees {
    match value.map(str::trim) {
        Some("1" | "on" | "true") => Foresees::Always,
        Some("late") => Foresees::WhenLate,
        _ => Foresees::Never,
    }
}

fn asked_to_foresee() -> Foresees {
    static ASKED: OnceLock<Foresees> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = foresees_by(middle_image::given(FORESEEN).as_deref());
        let when = match asked {
            Foresees::Never => return asked,
            Foresees::WhenLate => "where the title has not chosen the camera of the next image by the time it has to leave",
            Foresees::Always => "until the title has chosen the camera of the next image",
        };
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: {when}, it goes half way to where the mouse turns it, by what it did since the title read it \
             last ({FORESEEN}=0: never)"
        );
        asked
    })
}

pub(super) fn stays_after_a_leap() -> bool {
    static TURNS: Turns = Turns::of(STAYS);
    static ASKED: OnceLock<bool> = OnceLock::new();
    let asked = *ASKED.get_or_init(|| {
        let asked = middle_image::brings(STAYS);
        if asked {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: where the title's eye has just leapt and its next camera is not known, its own eye stays \
                 where the last image was seen from, and a mouse the title leaves aside twice in a row turns nothing until it is \
                 followed again ({STAYS}=0: it goes on by as much again, and the mouse turns it)"
            );
        }
        asked
    });
    asked && TURNS.on() && wanted()
}

pub(super) fn foresees_at_the_last() -> bool {
    static TURNS: Turns = Turns::of(FORESEEN);
    wanted() && asked_to_foresee() != Foresees::Never && TURNS.on() && mouse::turns_the_view()
}

pub(super) fn foresees() -> bool {
    asked_to_foresee() == Foresees::Always && foresees_at_the_last()
}

pub(super) fn looks_at_the_last() -> bool {
    foresees_at_the_last() || is_fresh()
}

fn is_fresh() -> bool {
    wanted() && fresh::fresh_camera_asked() && lock(&SEEN).is_fresh()
}

pub(super) fn foreseen() -> Option<Aim> {
    let by_the_mouse = foresees() || !next_body::asked() && is_fresh();
    if by_the_mouse || stays_after_a_leap() { lock(&SEEN).foresees(by_the_mouse) } else { None }
}

pub(super) fn foreseen_by(the_last_look: bool, card_is_free: bool) -> Option<Aim> {
    match (the_last_look, card_is_free) {
        (_, true) if looks_at_the_last() => lock(&SEEN).foresees(true),
        (true, _) => foreseen(),
        _ => None,
    }
}

pub(super) fn known() -> Option<Aim> {
    if wanted() { lock(&SEEN).known().map(|next| Aim { next, hand: None }) } else { None }
}

pub(super) fn still_known(placed: &Next) -> Option<Aim> {
    if wanted() { lock(&SEEN).still_known(placed).map(|next| Aim { next, hand: None }) } else { None }
}

pub(super) fn went_without_it(seen: Stance, foreseen: bool) {
    if wanted() {
        lock(&SEEN).goes_without(seen, foreseen);
    }
}

pub(super) fn turned_once_more() -> Option<Next> {
    if wanted() && fresh::fresh_camera_asked() { lock(&SEEN).turned_once_more() } else { None }
}

pub(super) fn a_list_was_refused() {
    if wanted() && fresh::fresh_camera_on() {
        lock(&SEEN).turns_now().into_iter().for_each(fresh::a_list_was_refused);
    }
}

pub(super) fn may_be_turned_once_more() -> bool {
    let on = fresh::fresh_camera_on();
    if !on && fresh::fresh_camera_asked() && wanted() {
        lock(&SEEN).turns_now().into_iter().for_each(fresh::begins_without);
    }
    on
}

pub fn the_eye_goes_round(whatever_turns_it: bool) -> Option<[f64; 3]> {
    let goes = whatever_turns_it || fresh::fresh_camera_on() && fresh::eye_goes_round();
    goes.then(|| lock(&SEEN).foresight.whole_arm()).flatten()
}

pub fn title_chose_its_camera(turn: [[f32; 3]; 3], place: [f32; 3], scale: Option<[f64; 2]>) {
    if !super::asked() && !film::wanted() {
        return;
    }
    let known = turn.as_flattened().iter().chain(&place).all(|n| n.is_finite()) && scale.iter().flatten().all(|n| n.is_finite());
    if !known {
        return;
    }
    let (image, at) = (pace::now(), counter());
    let follows = asked_to_foresee() != Foresees::Never || fresh::fresh_camera_asked();
    {
        let mut seen = lock(&SEEN);
        if seen.chosen.back().is_some_and(|last| last.image == image) {
            return;
        }
        kept(&mut seen.chosen, Chosen { image, at, stance: Stance { turn, place }, scale, hand: input::sample() });
        seen.sees_how_far_off();
        if follows {
            seen.learns(image);
        }
    }
    mouse::follow(follows);
    crate::presentation::lead::chose_its_camera();
    if wanted() {
        super::look_again();
    }
}

pub(super) fn hand_of(image: u32) -> Option<Input> {
    lock(&SEEN).chosen_for(image).map(|chosen| chosen.hand)
}

pub(super) fn presented(timed_as: Option<u64>) {
    kept(&mut lock(&SEEN).before, Before { next: pace::next(), presented: counter(), timed_as, chosen: None });
}

pub(super) fn first_list() {
    lock(&SEEN).first_list(counter(), in_ms);
}

pub(in crate::host) fn off_the_card(timed_as: u64, ended: i64) {
    lock(&SEEN).off_the_card(timed_as, ended, in_ms);
}

pub(super) fn drawn(own: &Own) {
    lock(&SEEN).drawn(|stance| own.apart(stance));
}

pub(super) fn taken() -> String {
    let told = lock(&SEEN).told.take();
    match told {
        Some(told) if told.images > 0 => told.said(),
        told => "the title has not chosen a camera yet".to_owned() + &told.map(|mut told| told.without_it()).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering::Relaxed;

    use super::super::Why;
    use super::super::ahead::Ahead;
    use super::*;
    use crate::submission::queue::host_queues::GRAPHICS;

    fn stance(image: u32) -> Stance {
        Stance { turn: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], place: [image as f32, 0.0, 0.0] }
    }

    fn chosen(image: u32, at: i64) -> Chosen {
        Chosen { image, at, stance: stance(image), scale: Some([f64::from(image); 2]), hand: Input::default() }
    }

    fn before(next: u32, presented: i64) -> Before {
        Before { next: Some(next), presented, timed_as: Some(u64::from(next) + 100), chosen: None }
    }

    #[test]
    fn each_camera_is_told_for_the_image_it_was_chosen_for() {
        let ms = |ticks: i64| ticks as f32;
        let mut seen = Seen::NONE;
        kept(&mut seen.chosen, chosen(7, 13));
        kept(&mut seen.before, before(7, 10));
        kept(&mut seen.chosen, chosen(8, 21));
        seen.first_list(22, ms);
        seen.first_list(30, ms);
        seen.drawn(|Stance { place: [image, ..], .. }| Off { metres: f64::from(*image), degrees: 0.5 });
        seen.off_the_card(107, 25, ms);
        seen.off_the_card(106, 26, ms);
        kept(&mut seen.before, before(9, 40));
        seen.first_list(45, ms);
        seen.off_the_card(109, 50, ms);
        let Told { images, after_the_present, before_its_lists, before_the_card, centimetres, degrees, .. } = seen.told.take().unwrap();
        assert_eq!(images, 2);
        assert_eq!([after_the_present, before_its_lists, before_the_card], [[3.0], [9.0], [12.0]]);
        assert_eq!([centimetres, degrees], [[700.0], [0.5]]);
    }

    #[test]
    fn a_camera_known_before_the_present_is_told_as_such() {
        let mut seen = Seen::NONE;
        kept(&mut seen.chosen, chosen(3, 8));
        kept(&mut seen.before, before(3, 10));
        seen.first_list(20, |ticks| ticks as f32);
        assert_eq!(seen.told.unwrap().after_the_present, [-2.0]);
    }

    #[test]
    fn no_camera_is_told_for_an_image_no_one_followed() {
        let mut seen = Seen::NONE;
        kept(&mut seen.chosen, chosen(0, 8));
        kept(&mut seen.before, Before { next: None, presented: 10, timed_as: Some(100), chosen: None });
        assert_eq!(seen.next(), None);
        seen.first_list(20, |ticks| ticks as f32);
        seen.drawn(|_| Off { metres: 1.0, degrees: 1.0 });
        seen.off_the_card(100, 25, |ticks| ticks as f32);
        let told = seen.told.unwrap();
        let known = [&told.after_the_present, &told.centimetres, &told.before_the_card].map(Vec::len);
        assert_eq!((told.images, known), (1, [0; 3]));
    }

    fn alone(name: &str) -> bool {
        alone_with(name, &[])
    }

    fn alone_with(name: &str, others: &[(&str, &str)]) -> bool {
        const CHILD: &str = "COROQ_TEST_NEXT_CAMERA";
        if std::env::var_os(CHILD).is_some() {
            return true;
        }
        let name = format!("{}::{name}", module_path!().split_once("::").expect("a module").1);
        let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", &name, "--nocapture", "--test-threads=1"])
            .envs([CHILD, "COROQ_MIDDLE_IMAGE", SWITCH, STAYS, fresh::SWITCH, "COROQ_FRESH_CAMERA_SHARE"].map(|switch| (switch, "1")))
            .envs(others.iter().copied())
            .output()
            .expect("the test in a process of its own");
        let said = String::from_utf8_lossy(&output.stdout);
        let failed = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success() && said.contains("1 passed"), "{}\n{said}\n{failed}", output.status);
        false
    }

    #[test]
    fn a_camera_without_a_number_is_as_none_and_the_hand_is_learned_again_after_it() {
        if !alone("a_camera_without_a_number_is_as_none_and_the_hand_is_learned_again_after_it") {
            return;
        }
        mouse::READ_AT_ANY_TIME_FOR_TEST.get_or_init(|| ());
        let ahead = Stance { turn: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]], place: [0.0; 3] };
        let mut seen = Vec::new();
        for n in 0..14 {
            let without = [(4, 0), (7, 1), (10, 2)].into_iter().find_map(|(image, what)| (image == n).then_some(what));
            pace::title_clock_moved(0.033);
            mouse::title_mouse_moved([100, 0]);
            mouse::title_camera_took_the_mouse([100, 0]);
            mouse::title_mouse_turns_by([1e-3; 2]);
            let Stance { mut turn, mut place } = ahead.turned([0.1 * f64::from(n), 0.0], [0.0; 3]);
            let mut scale = Some([1.0; 2]);
            match without {
                Some(0) => turn = [[f32::NAN; 3]; 3],
                Some(1) => place[1] = f32::INFINITY,
                Some(_) => scale = Some([1.0, f64::NAN]),
                None => {}
            }
            fresh::title_looks_beyond([60.0; 4]);
            title_chose_its_camera(turn, place, scale);
            let image = pace::now();
            if lock(&SEEN).chosen_for(image).is_some() {
                seen.push(n);
            }
            if let Some(turned) = turned_once_more() {
                assert!(turned.next.turn.as_flattened().iter().all(|n| n.is_finite()), "image {n}: {turned:?}");
                fresh::is_laid();
            }
            pace::image_built(image.into());
            pace::image_presented(image.into());
            pace::half_way_to_the_next();
            presented(None);
        }
        assert_eq!(seen, [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 13]);
    }

    #[test]
    fn the_part_of_the_hand_taken_is_the_same_whether_the_next_camera_is_foreseen_or_known() {
        if !alone("the_part_of_the_hand_taken_is_the_same_whether_the_next_camera_is_foreseen_or_known") {
            return;
        }
        const HAND: f64 = 0.1;
        const IMAGES: usize = 8;
        mouse::READ_AT_ANY_TIME_FOR_TEST.get_or_init(|| ());
        let ahead = Stance { turn: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]], place: [0.0; 3] };
        let mut heading = 0.0;
        for (taken, share) in [(1.0, 1.0), (0.6, 0.75), (0.4, 0.5), (0.2, 0.25)] {
            let mut both = None;
            for n in 1..=IMAGES {
                pace::title_clock_moved(0.033);
                mouse::title_mouse_moved([100, 0]);
                mouse::title_camera_took_the_mouse([100, 0]);
                mouse::title_mouse_turns_by([1e-3; 2]);
                let foreseen = (n == IMAGES).then(|| {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    foreseen_by(true, true).expect("foreseen by the hand").next
                });
                heading += taken * HAND;
                let Stance { turn, place } = ahead.turned([heading, 0.0], [0.0; 3]);
                fresh::title_looks_beyond([60.0; 4]);
                title_chose_its_camera(turn, place, None);
                both = foreseen.map(|foreseen| (foreseen, known().expect("chosen by the title").next));
                if turned_once_more().is_some() {
                    fresh::is_laid();
                }
                let image = pace::now();
                pace::image_built(image.into());
                pace::image_presented(image.into());
                pace::half_way_to_the_next();
                presented(None);
            }
            let (foreseen, known) = both.expect("the last of them");
            let off = |one: [f64; 2], other: [f64; 2]| (one[0] - other[0]).hypot(one[1] - other[1]);
            assert!(off(known.by_hand.half_way, [0.5 * share * HAND, 0.0]) < 1e-6, "{taken}: {known:?}");
            assert!(off(foreseen.by_hand.half_way, known.by_hand.half_way) < 1e-6, "{taken}: {foreseen:?}, {known:?}");
            assert!(off(foreseen.by_hand.by_next, known.by_hand.by_next) < 1e-6, "{taken}: {foreseen:?}, {known:?}");
            assert!(off(foreseen.next.looks(), known.next.looks()) < 1e-4, "{taken}: {foreseen:?}, {known:?}");
        }
    }

    const ONE_CAMERA: &str = "COROQ_FRESH_CAMERA_WHOLE";

    #[derive(Clone, Copy, PartialEq)]
    enum Begins {
        WithTheMouseNotRead,
        OffAsItIsTaken,
        OffAsItIsTold,
        RefusedForACut,
        NotSeen,
    }

    fn turned_after_it_begins(begins: Begins, name: &str, one_camera: &str) -> Option<[bool; 3]> {
        const HAND: i32 = 100;
        let told = [(ONE_CAMERA, one_camera)];
        if !alone_with(name, &told[..usize::from(!one_camera.is_empty())]) {
            return None;
        }
        if begins != Begins::WithTheMouseNotRead {
            mouse::READ_AT_ANY_TIME_FOR_TEST.get_or_init(|| ());
        }
        let ahead = Stance { turn: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]], place: [0.0; 3] };
        let mut turned = [false; 3];
        for n in 1..=8 {
            pace::title_clock_moved(0.033);
            mouse::title_mouse_moved([HAND, 0]);
            mouse::title_camera_took_the_mouse([HAND, 0]);
            mouse::title_mouse_turns_by([1e-3; 2]);
            let Stance { turn, place } = ahead.turned([1e-3 * f64::from(n * HAND), 0.0], [0.0; 3]);
            fresh::title_looks_beyond([60.0; 4]);
            title_chose_its_camera(turn, place, None);
            if n == 8 && begins == Begins::WithTheMouseNotRead {
                std::thread::sleep(std::time::Duration::from_millis(130));
            }
            fresh::OFF_FOR_TEST.store(n == 8 && matches!(begins, Begins::OffAsItIsTaken | Begins::OffAsItIsTold), Relaxed);
            mouse::title_mouse_moved([HAND / 2, 0]);
            turned[0] = match begins {
                Begins::OffAsItIsTaken if n == 8 => Ahead::default().takes(2, GRAPHICS, &[]).is_some(),
                Begins::RefusedForACut if n == 8 => Ahead::default().is_turned_for_test(Why::Cut),
                Begins::NotSeen if n == 8 => Ahead::default().is_turned_for_test(Why::NoCamera),
                _ => turned_once_more().is_some(),
            };
            fresh::OFF_FOR_TEST.store(false, Relaxed);
            if n == 8 {
                pace::title_clock_moved(0.033);
                mouse::title_camera_took_the_mouse([HAND / 2, 0]);
                turned[1] = turned_once_more().is_some();
                if turned[1] {
                    fresh::is_laid();
                }
                turned[2] = turned_once_more().is_some();
                if begins == Begins::RefusedForACut {
                    Ahead::default().is_turned_for_test(Why::Apart);
                }
                break;
            }
            assert!(turned[0] || n < 7, "the hand turns image {n}");
            if turned[0] {
                fresh::is_laid();
            }
            mouse::title_mouse_moved([-HAND / 2, 0]);
            let image = pace::now();
            pace::image_built(image.into());
            pace::image_presented(image.into());
            pace::half_way_to_the_next();
            presented(None);
        }
        let told = fresh::taken();
        println!("{told}");
        let refused = "1 had a list refused before the mouse turned any, 1 of them turned after it all the same, and 1 lists were";
        assert_eq!(told.contains(refused), begins == Begins::RefusedForACut, "{told}");
        assert_eq!(told.contains("a list refused"), begins == Begins::RefusedForACut, "{told}");
        Some(turned)
    }

    #[test]
    fn an_image_begun_with_the_titles_camera_keeps_it_to_its_end() {
        let name = "an_image_begun_with_the_titles_camera_keeps_it_to_its_end";
        if let Some(turned) = turned_after_it_begins(Begins::WithTheMouseNotRead, name, "") {
            assert_eq!(turned, [false; 3], "one image, one camera");
        }
    }

    #[test]
    fn an_image_begun_before_coroq_flow_comes_back_keeps_its_camera() {
        let name = "an_image_begun_before_coroq_flow_comes_back_keeps_its_camera";
        if let Some(turned) = turned_after_it_begins(Begins::OffAsItIsTaken, name, "") {
            assert_eq!(turned, [false; 3], "its first list was not looked at");
        }
    }

    #[test]
    fn an_image_during_whose_first_list_coroq_flow_goes_keeps_its_camera() {
        let name = "an_image_during_whose_first_list_coroq_flow_goes_keeps_its_camera";
        if let Some(turned) = turned_after_it_begins(Begins::OffAsItIsTold, name, "") {
            assert_eq!(turned, [false; 3], "its first list was looked at, and not turned");
        }
    }

    #[test]
    fn an_image_turned_after_a_list_refused_for_a_cut_is_counted() {
        let name = "an_image_turned_after_a_list_refused_for_a_cut_is_counted";
        if let Some(turned) = turned_after_it_begins(Begins::RefusedForACut, name, "") {
            assert_eq!(turned, [false, true, true]);
        }
    }

    #[test]
    fn a_list_without_a_camera_is_not_one_refused() {
        if let Some(turned) = turned_after_it_begins(Begins::NotSeen, "a_list_without_a_camera_is_not_one_refused", "") {
            assert_eq!(turned, [false, true, true]);
        }
    }

    #[test]
    fn an_image_begun_before_coroq_flow_comes_back_may_be_drawn_with_two_cameras_where_it_is_asked_for() {
        let name = "an_image_begun_before_coroq_flow_comes_back_may_be_drawn_with_two_cameras_where_it_is_asked_for";
        if let Some(turned) = turned_after_it_begins(Begins::OffAsItIsTaken, name, "0") {
            assert_eq!(turned, [false, true, true], "as before");
        }
    }

    #[test]
    fn an_image_may_be_drawn_with_two_cameras_where_it_is_asked_for() {
        let name = "an_image_may_be_drawn_with_two_cameras_where_it_is_asked_for";
        if let Some(turned) = turned_after_it_begins(Begins::WithTheMouseNotRead, name, "0") {
            assert_eq!(turned, [false, true, true], "its first lists as the title turned it, the others as the mouse did");
        }
    }

    fn the_title_looks_for_a_quick_hand(others: &[(&str, &str)], name: &str) -> Option<[Option<[f64; 4]>; 3]> {
        the_title_looks_for_a_hand_that_moves_by(100, others, name)
    }

    fn the_title_looks_for_a_hand_that_moves_by(
        counts: i32,
        others: &[(&str, &str)],
        name: &str,
    ) -> Option<[Option<[f64; 4]>; 3]> {
        use crate::presentation::{framewarp, middle_image};
        if !alone_with(name, others) {
            return None;
        }
        mouse::READ_AT_ANY_TIME_FOR_TEST.get_or_init(|| ());
        let ahead = Stance { turn: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]], place: [0.0; 3] };
        let mut read_again = None;
        for n in 1..=8 {
            pace::title_clock_moved(0.033);
            mouse::title_mouse_moved([counts, 0]);
            mouse::title_camera_took_the_mouse([counts, 0]);
            mouse::title_mouse_turns_by([1e-3; 2]);
            let Stance { turn, place } = ahead.turned([1e-3 * f64::from(n * counts), 0.0], [0.0; 3]);
            title_chose_its_camera(turn, place, None);
            let image = pace::now();
            pace::image_built(image.into());
            pace::image_presented(image.into());
            presented(None);
            middle_image::may_follow(true);
            read_again = fresh::fresh_camera_will_turn();
        }
        framewarp::moves_them_for_test();
        let moved_by_frame_warp = fresh::fresh_camera_will_turn();
        middle_image::may_follow(false);
        Some([read_again, moved_by_frame_warp, fresh::fresh_camera_will_turn()])
    }

    #[test]
    fn the_title_looks_as_far_as_the_hand_goes_where_the_mouse_is_not_read_again() {
        let name = "the_title_looks_as_far_as_the_hand_goes_where_the_mouse_is_not_read_again";
        let Some(looked) = the_title_looks_for_a_quick_hand(&[("COROQ_FRAME_WARP", "1"), ("COROQ_VIEW_MARGIN_IN_USE", "0")], name) else {
            return;
        };
        let [Some(read_again), Some(moved_by_frame_warp), None] = looked else { panic!("{looked:?}") };
        assert!(read_again.iter().sum::<f64>() > 0.01, "{read_again:?}");
        assert!(moved_by_frame_warp.iter().sum::<f64>() > 0.01, "{moved_by_frame_warp:?}");
    }

    #[test]
    fn the_title_looks_eight_degrees_aside_while_the_mouse_is_in_use() {
        let name = "the_title_looks_eight_degrees_aside_while_the_mouse_is_in_use";
        let Some(looked) = the_title_looks_for_a_quick_hand(&[("COROQ_FRAME_WARP", "1")], name) else { return };
        let [Some(read_again), Some(moved_by_frame_warp), None] = looked else { panic!("{looked:?}") };
        for [left, right, up, down] in [read_again, moved_by_frame_warp].map(|sides| sides.map(f64::to_degrees)) {
            assert!(left > 7.99 && right > 7.99 && up.min(down) < 7.99, "{left} {right} {up} {down}");
        }
    }

    fn beside_a_hand_that_quickens(asked: &str, name: &str) -> Option<[f64; 2]> {
        let looked = the_title_looks_for_a_hand_that_moves_by(3, &[("COROQ_VIEW_MARGIN_QUICKENS", asked)], name)?;
        let [Some([left, right, ..]), ..] = looked else { panic!("{looked:?}") };
        Some([left, right].map(f64::to_degrees))
    }

    #[test]
    fn the_title_looks_further_to_the_side_of_a_hand_that_quickens() {
        let name = "the_title_looks_further_to_the_side_of_a_hand_that_quickens";
        let Some([left, right]) = beside_a_hand_that_quickens("25", name) else { return };
        assert!((left - 25.0).abs() < 1e-6 && (right - 8.0).abs() < 0.01, "{left} {right}");
    }

    #[test]
    fn a_hand_that_quickens_is_not_looked_for_further_unless_it_is_asked_for() {
        let name = "a_hand_that_quickens_is_not_looked_for_further_unless_it_is_asked_for";
        let Some([left, right]) = beside_a_hand_that_quickens("", name) else { return };
        assert!(left < 24.0 && (right - 8.0).abs() < 0.01, "{left} {right}");
    }

    #[test]
    fn the_title_looks_as_far_as_its_own_last_turn_when_the_hand_is_left_out() {
        let name = "the_title_looks_as_far_as_its_own_last_turn_when_the_hand_is_left_out";
        let without = [("COROQ_FRAME_WARP", "1"), ("COROQ_VIEW_MARGIN_HAND", "0"), ("COROQ_VIEW_MARGIN_IN_USE", "0")];
        let Some(looked) = the_title_looks_for_a_quick_hand(&without, name) else { return };
        assert!(matches!(looked, [Some(_), None, None]), "{looked:?}");
    }

    fn what_the_hand_did() {
        mouse::READ_AT_ANY_TIME_FOR_TEST.get_or_init(|| ());
        let ahead = Stance { turn: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]], place: [0.0; 3] };
        title_chose_its_camera(ahead.turn, ahead.place, None);
        for n in 1..=8 {
            pace::title_clock_moved(0.033);
            mouse::title_mouse_moved([100, 0]);
            mouse::title_camera_took_the_mouse([100, 0]);
            mouse::title_mouse_turns_by([1e-3; 2]);
            let Stance { turn, place } = ahead.turned([0.1 * f64::from(n), 0.0], [0.0; 3]);
            title_chose_its_camera(turn, place, None);
            fresh::fresh_camera_will_turn().expect("the mouse turns the view");
            fresh::title_looks_beyond([20.0, 21.0, 2.0, 3.0]);
            let image = pace::now();
            if known().is_some() {
                fresh::between_is_drawn(image - 1, None, 1.5);
            }
            mouse::title_mouse_moved([20, 0]);
            assert_eq!(turned_once_more().is_some(), n > 1, "the first of them follows none");
            fresh::is_laid();
            pace::image_built(image.into());
            pace::image_presented(image.into());
            pace::half_way_to_the_next();
            presented(None);
        }
        crate::diag::frame_file::flush();
    }

    fn led_by_the_hand(asked: &str, name: &str) -> Option<Vec<(&'static str, bool)>> {
        if !alone_with(name, &[("COROQ_MIDDLE_IMAGE_STARTS", asked)]) {
            return None;
        }
        mouse::READ_AT_ANY_TIME_FOR_TEST.get_or_init(|| ());
        let ahead = Stance { turn: [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]], place: [0.0; 3] };
        let (mut heading, mut along) = (0.0, 0.0);
        let mut goes = |counts: i32, lean: f32, degrees: f64, leaps: f32| {
            pace::title_clock_moved(0.033);
            mouse::title_mouse_moved([counts, 0]);
            mouse::title_camera_took_the_mouse([counts, 0]);
            mouse::title_mouse_turns_by([1e-3; 2]);
            mouse::title_stick_leans([lean, 0.0]);
            (heading, along) = (heading + f64::to_radians(degrees), along + leaps);
            let Stance { turn, place } = ahead.turned([heading, 0.0], [0.0; 3]);
            fresh::title_looks_beyond([40.0; 4]);
            title_chose_its_camera(turn, [place[0] + along, place[1], place[2]], None);
            let led = known().is_some_and(|aim| aim.next.by_hand.led);
            if turned_once_more().is_some() {
                fresh::is_laid();
            }
            let image = pace::now();
            pace::image_built(image.into());
            pace::image_presented(image.into());
            pace::half_way_to_the_next();
            presented(None);
            led
        };
        const COUNTS: i32 = 454;
        const TURNS: f64 = 26.012;
        let mut led = Vec::new();
        for (what, counts, lean, degrees, leaps) in [
            ("the mouse turns it", COUNTS, 0.0, TURNS, 0.0),
            ("the mouse turns it back", -COUNTS, 0.0, -TURNS, 0.0),
            ("another shot", 0, 0.0, TURNS, 0.0),
            ("another shot while the mouse moves", COUNTS, 0.0, -2.0 * TURNS, 0.0),
            ("set down elsewhere", COUNTS, 0.0, TURNS, 3.0),
            ("in a car, seen from further", 100, 0.0, 5.73, 4.0),
            ("a stick that never turned it", 0, 1.0, 17.0, 0.0),
        ] {
            (0..8).for_each(|_| _ = goes(0, 0.0, 0.0, 0.0));
            led.push((what, goes(counts, lean, degrees, leaps)));
        }
        for (what, lean, degrees, leaps) in [
            ("the stick turns it", 1.0, 17.0, 0.0),
            ("the stick turns it back", -1.0, -17.0, 0.0),
            ("another shot while the stick leans", 1.0, 60.0, 0.0),
            ("set down elsewhere while the stick leans", 1.0, 17.0, 3.0),
        ] {
            (0..8).for_each(|_| _ = goes(0, 1.0, 17.0, 0.0));
            (0..8).for_each(|_| _ = goes(0, 0.0, 0.0, 0.0));
            led.push((what, goes(0, lean, degrees, leaps)));
        }
        Some(led)
    }

    #[test]
    fn a_turn_the_hand_accounts_for_leads_the_image_in_the_middle_and_no_other() {
        let name = "a_turn_the_hand_accounts_for_leads_the_image_in_the_middle_and_no_other";
        let Some(led) = led_by_the_hand("1", name) else { return };
        let by_the_hand = ["the mouse turns it", "the mouse turns it back", "the stick turns it", "the stick turns it back"];
        led.iter().for_each(|(what, led)| assert_eq!(*led, by_the_hand.contains(what), "{what}"));
        assert_eq!(led.len(), 11);
    }

    #[test]
    fn no_turn_leads_the_image_in_the_middle_unless_it_is_asked() {
        let Some(led) = led_by_the_hand("0", "no_turn_leads_the_image_in_the_middle_unless_it_is_asked") else { return };
        assert!(led.iter().all(|(_, led)| !led), "{led:?}");
    }

    #[test]
    fn what_the_hand_did_in_each_image_is_written_as_the_game_ends() {
        let path = std::env::temp_dir().join(format!("coroq-shown-hands-{}.csv", std::process::id()));
        let name = "what_the_hand_did_in_each_image_is_written_as_the_game_ends";
        if alone_with(name, &[("COROQ_SHOWN_HANDS", path.to_str().expect("a path"))]) {
            return what_the_hand_did();
        }
        let written = std::fs::read_to_string(&path).expect("written as it ended");
        std::fs::remove_file(&path).expect("removed");
        let mut lines = written.lines().skip(1);
        let names: Vec<&str> = lines.next().expect("the names").split(',').collect();
        let images: Vec<Vec<f64>> =
            lines.map(|line| line.split(',').map(|cell| cell.parse().unwrap_or(f64::NAN)).collect()).collect();
        assert_eq!(images.len(), 8, "{written}");
        for (n, cells) in images.iter().enumerate().skip(1) {
            let of = |name: &str| cells[names.iter().position(|one| *one == name).expect(name)];
            let near = |name: &str, degrees: f64| assert!((of(name) - degrees).abs() < 1e-3, "{n}: {name} {}\n{written}", of(name));
            for in_turn in ["began", "read", "foreseen", "looked", "turned"].windows(2) {
                assert!(of(in_turn[0]) <= of(in_turn[1]), "{n}: {in_turn:?}\n{written}");
            }
            near("looks_right", 21.0);
            near("count_x", 1e-3_f64.to_degrees());
            near("moved_x", 120.0 * n as f64 + 100.0);
            near("hand_x", 0.02_f64.to_degrees());
            assert!(of("wants_left") >= of("will_x") && of("not_turned").is_nan(), "{n}\n{written}");
            if n + 1 < images.len() {
                assert!(of("between") >= of("turned") && of("drawn") >= of("placed"), "{n}\n{written}");
                near("short_by", 1.5);
                near("next_x", 0.1_f64.to_degrees());
            }
        }
    }

    #[test]
    fn the_next_camera_is_known_once_both_were_chosen() {
        let mut seen = Seen::NONE;
        kept(&mut seen.chosen, chosen(6, 1));
        assert_eq!(seen.next(), None);
        kept(&mut seen.before, before(7, 10));
        assert_eq!(seen.next(), None, "the title has not chosen it yet");
        let seventh = Next { drawn: stance(6), next: stance(7), scales: Some([[6.0; 2], [7.0; 2]]), by_hand: ByHand::NONE, lasts: 1.0 };
        kept(&mut seen.chosen, chosen(7, 13));
        assert_eq!(seen.next(), Some(seventh));
        kept(&mut seen.chosen, chosen(8, 15));
        assert_eq!(seen.next(), Some(seventh), "the title is two images ahead");
        let placed = Next { next: stance(5), by_hand: ByHand { half_way: [0.1, 0.2], ..ByHand::NONE }, ..seventh };
        assert_eq!(seen.still_known(&placed), Some(Next { by_hand: placed.by_hand, ..seventh }), "the hand it was placed with stays");
        kept(&mut seen.before, before(10, 20));
        kept(&mut seen.chosen, chosen(10, 21));
        assert_eq!(seen.next(), None, "nothing tells which camera was drawn");
    }

    #[test]
    fn how_far_an_image_without_it_was_is_told_once_the_camera_is_there() {
        let mut seen = Seen::NONE;
        let turned = |image: u32, heading: f32| {
            let (sine, cosine) = heading.to_radians().sin_cos();
            Chosen { stance: Stance { turn: [[cosine, -sine, 0.0], [sine, cosine, 0.0], [0.0, 0.0, 1.0]], place: [0.0; 3] }, ..chosen(image, 0) }
        };
        kept(&mut seen.chosen, turned(5, 0.0));
        kept(&mut seen.chosen, turned(6, 2.0));
        kept(&mut seen.before, before(7, 10));
        seen.goes_without(turned(0, 3.0).stance, false);
        seen.goes_without(turned(0, 6.5).stance, true);
        assert!(seen.told.is_none(), "nothing tells it yet");
        kept(&mut seen.chosen, turned(7, 12.0));
        seen.sees_how_far_off();
        let off = seen.told().without.each_ref().map(|off| [off.shown[..].to_vec(), off.as_it_went[..].to_vec()].map(|all| all[0]));
        assert!((off[0][0] - 4.0).abs() < 1e-2 && (off[1][0] - 0.5).abs() < 1e-2 && off.iter().all(|off| (off[1] - 4.0).abs() < 1e-2), "{off:?}");
        assert!(seen.without.is_empty());
        kept(&mut seen.before, before(8, 20));
        seen.goes_without(turned(0, 13.0).stance, false);
        kept(&mut seen.chosen, turned(8, 170.0));
        seen.sees_how_far_off();
        assert_eq!(seen.told().without[0].shown.len(), 1, "another shot tells nothing");
        assert!(seen.told().without_it().contains("1 images in the middle"));
    }

    #[test]
    fn it_foresees_only_as_asked() {
        let by = |value| foresees_by(value);
        assert_eq!([by(None), by(Some("0")), by(Some("yes"))], [Foresees::Never; 3]);
        assert_eq!([by(Some(" late ")), by(Some("1"))], [Foresees::WhenLate, Foresees::Always]);
    }

    #[test]
    fn the_middle_and_the_worst_tenth_are_told() {
        let mut all: Vec<f32> = (0..=100).rev().map(|n| n as f32).collect();
        assert_eq!(middle_and_worst(&mut all, WORST), [50.0, 90.0]);
        assert_eq!(middle_and_worst(&mut all, 1.0 - WORST), [50.0, 10.0]);
        assert!(middle_and_worst(&mut [], WORST)[0].is_nan());
    }

    #[test]
    fn no_more_is_kept_than_wanted() {
        let mut seen = Seen::NONE;
        (0..100).for_each(|n| kept(&mut seen.chosen, chosen(n, 0)));
        assert_eq!((seen.chosen.len(), seen.chosen_for(83).is_none(), seen.chosen_for(84).is_some()), (KEPT, true, true));
    }
}
