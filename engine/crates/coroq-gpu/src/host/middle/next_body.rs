// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{late_pose, lock, next_camera, pace};
use crate::diag::turns::Turns;
use crate::host::frame_time::counter;
use crate::presentation::between::Next;
use crate::presentation::between::next_body::{ACROSS, BY_NAME, Body, Found, How, LATER, Nearest, NextBody, things};
use crate::presentation::middle_image;

pub(super) const SWITCH: &str = "COROQ_MIDDLE_IMAGE_NEXT_BODY";
const KEPT: usize = 8;
const MOST: usize = 4096;
const FAR: f32 = 0.95;
const NOWHERE_EVERY: u32 = 100;
const EACH_SAID: u32 = 20;
const AGREED: u32 = 32;
const CHECKED: u32 = 8;

static TURNS: Turns = Turns::of(SWITCH);
static TOLD: Mutex<Told> = Mutex::new(Told::NONE);
static SUMS: Mutex<Sums> = Mutex::new(Sums::NONE);
static NOWHERE: AtomicU32 = AtomicU32::new(0);
static RENUMBERED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

enum Its {
    ToCome(Body),
    Posed(Arc<Body>, f32),
    Drawn(Arc<Body>),
    Unknown,
}

struct Told {
    bodies: VecDeque<(u32, Its)>,
    posed_as_drawn: bool,
    agreed: u32,
    read_twice: u32,
    posed_twice: u32,
    images: u32,
    time: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Drawn(How),
    Untold,
    LateCamera,
}

struct Sums {
    ways: Vec<(Way, u32)>,
    was_true: Option<bool>,
    changes: u32,
    later: f32,
    otherwise: u32,
    posed_apart: f32,
    came: [Vec<f32>; 2],
    points: [Vec<f32>; 2],
    in_place: [Vec<f32>; 2],
}

pub(super) fn asked() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let on = middle_image::brings(SWITCH);
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: the player's body goes half way to where the title has it in the next image, place, turn and \
                 bones, once the camera of that image is known ({SWITCH}=0: guessed)"
            );
        }
        on
    })
}

fn farther(one: f32, other: f32) -> f32 {
    if other.is_nan() { f32::INFINITY } else { one.max(other) }
}

impl Told {
    const NONE: Told = Told {
        bodies: VecDeque::new(),
        posed_as_drawn: false,
        agreed: 0,
        read_twice: 0,
        posed_twice: 0,
        images: 0,
        time: Duration::ZERO,
    };

    fn has(&self, image: u32) -> bool {
        self.bodies.back().is_some_and(|(last, _)| *last == image)
    }

    fn begins(&mut self, image: u32, stands: Option<Body>) {
        if self.bodies.len() == KEPT {
            self.bodies.pop_front();
        }
        self.bodies.push_back((image, stands.map_or(Its::Unknown, Its::ToCome)));
    }

    fn its(&mut self, image: u32) -> Option<&mut Its> {
        self.bodies.iter_mut().rev().find(|(told, _)| *told == image).map(|(_, its)| its)
    }

    fn is_to_be_drawn(&mut self, image: u32) -> bool {
        matches!(self.its(image), Some(Its::ToCome(_) | Its::Posed(..)))
    }

    fn waits_for(&mut self, image: u32) -> bool {
        if (1..=2).any(|n| self.was(image.wrapping_sub(n)).is_none()) {
            return false;
        }
        let posed_as_drawn = self.posed_as_drawn;
        match self.its(image) {
            Some(Its::ToCome(_)) => true,
            Some(Its::Posed(..)) => !posed_as_drawn,
            _ => false,
        }
    }

    fn poses(&mut self, image: u32, body: Body) {
        let is_his = |was: &Body| was.numbered_as(&body).is_some_and(|bones| *bones == body.bones);
        if self.was(image.wrapping_sub(1)).is_some_and(|was| is_his(&was)) {
            return;
        }
        let Some(its) = self.its(image) else { return };
        let [before, apart] = match its {
            Its::ToCome(_) => [0.0; 2],
            Its::Posed(last, apart) => [*apart, farther(*apart, last.farthest_bone_from(&body))],
            _ => return,
        };
        *its = Its::Posed(Arc::new(body), apart);
        self.posed_twice += u32::from(before == 0.0 && apart > 0.0);
    }

    fn goes_by_its_pose(&mut self, image: u32) -> bool {
        self.agreed >= AGREED
            && !image.is_multiple_of(CHECKED)
            && self.its(image).is_some_and(|its| matches!(its, Its::Posed(_, apart) if *apart == 0.0))
    }

    fn draws_as_posed(&mut self, image: u32, drawn: Option<Body>) {
        let Some(its) = self.its(image) else { return };
        let Its::Posed(posed, _) = std::mem::replace(its, Its::Unknown) else { return };
        let Some(drawn) = drawn else { return };
        let Some(bones) = posed.numbered_as(&drawn).map(Cow::into_owned) else { return };
        let Body { who, joints, limbs, head, groups, .. } = Arc::unwrap_or_clone(posed);
        let many = |groups: &[[u32; 2]]| groups.iter().map(|&[_, many]| many).collect::<Vec<_>>();
        if who == drawn.who && many(&groups) == many(&drawn.groups) {
            *its = Its::Drawn(Arc::new(Body { bones, joints, limbs, head, ..drawn }));
        }
    }

    fn was_not_what_the_card_has(&mut self) {
        if std::mem::take(&mut self.agreed) >= AGREED {
            let drawn = self.bodies.iter_mut().filter(|(_, its)| matches!(its, Its::Drawn(_)));
            drawn.for_each(|(_, its)| *its = Its::Unknown);
        }
    }

    fn draws(&mut self, image: u32, body: Option<Body>) -> Option<f32> {
        let its = self.its(image)?;
        let posed = match std::mem::replace(its, Its::Unknown) {
            Its::Posed(posed, apart) => Some((posed, apart)),
            _ => None,
        };
        let drawn = body?;
        let apart = posed.map(|(posed, apart)| farther(apart, posed.farthest_bone_from(&drawn)));
        self.read_twice += u32::from(apart.is_some());
        self.posed_as_drawn = apart.is_some_and(|apart| apart <= LATER);
        match apart {
            Some(_) if self.posed_as_drawn => self.agreed += 1,
            Some(_) => self.was_not_what_the_card_has(),
            None => self.agreed = 0,
        }
        *self.its(image)? = Its::Drawn(Arc::new(drawn));
        apart
    }

    fn was(&mut self, image: u32) -> Option<Arc<Body>> {
        match self.its(image)? {
            Its::Drawn(body) => Some(body.clone()),
            _ => None,
        }
    }

    fn around(&mut self, next: u32) -> Option<([Arc<Body>; 3], bool)> {
        let [before, now] = [self.was(next.wrapping_sub(2))?, self.was(next.wrapping_sub(1))?];
        let posed_as_drawn = self.posed_as_drawn;
        let (then, posed) = match self.its(next)? {
            Its::Drawn(body) => (body.clone(), true),
            Its::Posed(body, _) if posed_as_drawn => (body.clone(), true),
            Its::Posed(body, _) => (Arc::new(now.standing_as(body)), false),
            Its::ToCome(stands) => (Arc::new(now.standing_as(stands)), false),
            Its::Unknown => return None,
        };
        Some(([before, now, then], posed))
    }
}

impl Sums {
    const NONE: Sums = Sums {
        ways: Vec::new(),
        was_true: None,
        changes: 0,
        later: 0.0,
        otherwise: 0,
        posed_apart: 0.0,
        came: [const { Vec::new() }; 2],
        points: [const { Vec::new() }; 2],
        in_place: [const { Vec::new() }; 2],
    };

    fn came(&mut self, drawn: bool, ms: f32) {
        let came = &mut self.came[usize::from(drawn)];
        if came.len() < MOST {
            came.push(ms);
        }
    }

    fn was_posed(&mut self, apart: f32) {
        let as_drawn = apart <= LATER;
        self.otherwise += u32::from(!as_drawn);
        self.posed_apart = self.posed_apart.max(if apart.is_finite() { apart } else { 0.0 });
    }

    fn sees(&mut self, way: Way, found: Option<Found>) {
        match self.ways.iter_mut().find(|(seen, _)| *seen == way) {
            Some((_, many)) => *many += 1,
            None => self.ways.push((way, 1)),
        }
        let is_true = way == Way::Drawn(How::True);
        self.changes += u32::from(self.was_true.replace(is_true).is_some_and(|was| was != is_true));
        if let Some(Found { later, points, in_place, .. }) = found {
            self.later = self.later.max(later);
            let puts = |all: &mut [Vec<f32>; 2], points: Option<[f32; 2]>| {
                let each = all.iter_mut().zip(points.into_iter().flatten());
                each.filter(|(all, _)| all.len() < MOST).for_each(|(all, one)| all.push(one));
            };
            puts(&mut self.points, points);
            puts(&mut self.in_place, in_place);
        }
    }

    fn many(&self, way: Way) -> u32 {
        self.ways.iter().find(|(seen, _)| *seen == way).map_or(0, |(_, many)| *many)
    }

    fn said(mut self, each: Duration, [twice, read_twice]: [u32; 2], [held, too_far]: [u64; 2]) -> String {
        let of = |how| self.many(Way::Drawn(how));
        let all: u32 = self.ways.iter().map(|(_, many)| many).sum();
        let ways = format!(
            "; the player's body went half way to its true next place and pose in {} images, to its true next place with a guessed pose \
             in {}, and was guessed in {} (the next camera was not known in time in {}, no next body was told in {}, it was not drawn \
             in a row in {}, its bones on the card were not the ones told in {}, one of them had no name in the next image in {}, nothing stood where it was told in {}, it leapt in {}, \
             its bones were not read in {}, switched off in {}), {} changes from a true pose to another, {:.1} mm at most between the \
             bones told and the ones on the card; {held} cards of things went with a bone of his, {too_far} that one explained stood \
             too far from it and went on by themselves",
            of(How::True),
            of(How::Placed),
            all - of(How::True) - of(How::Placed),
            self.many(Way::LateCamera),
            self.many(Way::Untold),
            of(How::Undrawn),
            of(How::Changed),
            of(How::Unnamed),
            of(How::Elsewhere),
            of(How::Leaps),
            of(How::Unread),
            of(How::TurnedOff),
            self.changes,
            1e3 * self.later,
        );
        let compared = self.points[0].len();
        let [posed, drawn] = [0, 1].map(|n| self.came[n].len());
        let [[pose, late_pose], [draw, late_draw]] = self.came.each_mut().map(|all| mean_and_far(all));
        let [[trunk, trunk_far], [head, head_far]] = self.points.each_mut().map(|all| mean_and_far(all));
        let [[straight, straight_far], [bent, bent_far]] = self.in_place.each_mut().map(|all| mean_and_far(all));
        ways + &format!(
            "; the guess is {trunk:.1} points from the truth at the hips on average ({trunk_far:.1} at the 95th) and {head:.1} at the \
             head ({head_far:.1}) in a picture {ACROSS} across, {compared} images compared; at his true place, the head guessed from his last step would be {straight:.1} \
             points off ({straight_far:.1}), and {bent:.1} ({bent_far:.1}) from his last two; the title posed it {pose:.2} ms after it \
             chose its camera ({late_pose:.2} at the 95th, {posed} images) and drew it {draw:.2} ms after ({late_draw:.2}, {drawn}), \
             otherwise than posed {} times ({:.1} mm at most), and posed it more than once in {twice} images; read in {:.0} us an image, his bones twice in {read_twice} of them: {SWITCH}",
            self.otherwise,
            1e3 * self.posed_apart,
            each.as_secs_f64() * 1e6
        )
    }
}

fn both_places(Nearest { told, found, turned, sizes, cards: [cards, seen] }: &Nearest) -> String {
    let apart = told.iter().zip(found).map(|(told, found)| (told - found).powi(2)).sum::<f64>().sqrt();
    let [told, found] = [told, found].map(|[x, y, z]| format!("({x:.3}, {y:.3}, {z:.3})"));
    format!(
        "told {told} m from the eye at the size {:.3}; the nearest of {seen} cards stands at {found}, {apart:.3} m from there, its axes \
         {turned:.4} apart, at the size {:.3}; {} cards had no eye to place them",
        sizes[0],
        sizes[1],
        cards - seen
    )
}

fn stands_nowhere(found: Option<&Found>) -> Option<String> {
    let found = found.filter(|found| found.how == How::Elsewhere)?;
    if !NOWHERE.fetch_add(1, Relaxed).is_multiple_of(NOWHERE_EVERY) {
        return None;
    }
    Some(found.nearest.as_ref().map_or_else(|| "no card at all could be placed".to_owned(), both_places))
}

fn another_order(found: Option<&Found>) -> Option<String> {
    let found = found.filter(|found| found.renumbered)?;
    let all = found.how != How::Unnamed;
    let many = 1 + RENUMBERED[usize::from(all)].fetch_add(1, Relaxed);
    let what =
        if all { "each was found by its name" } else { "one was not found by its name, and his pose is guessed" };
    (many <= EACH_SAID || many.is_multiple_of(NOWHERE_EVERY)).then(|| format!("{what} ({many} times since the start)"))
}

fn mean_and_far(all: &mut [f32]) -> [f32; 2] {
    if all.is_empty() {
        return [f32::NAN; 2];
    }
    all.sort_unstable_by(f32::total_cmp);
    [all.iter().sum::<f32>() / all.len() as f32, all[((all.len() - 1) as f32 * FAR).round() as usize]]
}

pub fn middle_image_takes_the_next_body() -> bool {
    super::asked() && asked()
}

pub fn title_will_draw_its_body(stands: impl FnOnce() -> Option<Body>) {
    if !middle_image_takes_the_next_body() {
        return;
    }
    let image = pace::now();
    if !lock(&TOLD).has(image) {
        let stands = stands();
        let mut told = lock(&TOLD);
        told.begins(image, stands);
        told.images += 1;
    }
}

pub fn title_posed_its_body(body: impl FnOnce() -> Option<Body>) {
    let image = pace::now();
    if !middle_image_takes_the_next_body() || !lock(&TOLD).is_to_be_drawn(image) {
        return;
    }
    if read(body, |told, body| body.map(|body| told.poses(image, body))).is_some() {
        came(image, false);
    }
}

pub fn title_drew_its_body(body: impl FnOnce(bool) -> Option<Body>) {
    let image = pace::now();
    if !middle_image_takes_the_next_body() || !lock(&TOLD).is_to_be_drawn(image) {
        return;
    }
    if lock(&TOLD).goes_by_its_pose(image) {
        read(
            || body(false),
            |told, body| {
                told.draws_as_posed(image, body);
                None::<()>
            },
        );
    } else if let Some(apart) = read(|| body(true), |told, body| told.draws(image, body)) {
        lock(&SUMS).was_posed(apart);
    }
    came(image, true);
}

fn read<T>(body: impl FnOnce() -> Option<Body>, put: impl FnOnce(&mut Told, Option<Body>) -> Option<T>) -> Option<T> {
    let began = Instant::now();
    let body = body();
    let mut told = lock(&TOLD);
    let put = put(&mut told, body);
    told.time += began.elapsed();
    put
}

fn came(image: u32, drawn: bool) {
    let now = counter();
    if let Some((chosen, _)) = next_camera::chosen(image) {
        lock(&SUMS).came(drawn, next_camera::in_ms(now - chosen));
    }
    late_pose::came(image);
    super::look_again();
}

fn image_after(next: &Next) -> Option<u32> {
    let image = next_camera::next_image()?;
    let is_of = |image, stance| next_camera::chosen(image).is_some_and(|(_, chosen)| chosen == stance);
    (is_of(image, next.next) && is_of(image.wrapping_sub(1), next.drawn)).then_some(image)
}

pub(super) fn comes_after_the_camera() -> bool {
    asked() && TURNS.on()
}

pub(super) fn is_to_come(next: &Next) -> bool {
    comes_after_the_camera() && image_after(next).is_some_and(|image| lock(&TOLD).waits_for(image))
}

pub(super) fn has_its_pose(image: u32) -> bool {
    lock(&TOLD).around(image).is_some_and(|(_, posed)| posed)
}

pub(super) fn known(next: &Next) -> Option<NextBody> {
    if !asked() {
        return None;
    }
    let next = image_after(next)?;
    let mut told = lock(&TOLD);
    let (bodies, posed) = told.around(next)?;
    Some(NextBody { bodies, earlier: told.was(next.wrapping_sub(3)), posed, applies: TURNS.on() })
}

pub(super) fn drawn(towards: bool, found: Option<Found>) {
    if !asked() {
        return;
    }
    let way = match found {
        _ if !towards => Way::LateCamera,
        Some(found) => Way::Drawn(found.how),
        None => Way::Untold,
    };
    let found = found.filter(|_| towards);
    if let Some(places) = stands_nowhere(found.as_ref()) {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: nothing stood where the player's body was {places} (said once every {NOWHERE_EVERY} such images; \
             {SWITCH})"
        );
    }
    if let Some(what) = another_order(found.as_ref()) {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: the bones of the player's body come in another order in the next image: {what}; {BY_NAME}=0 \
             takes them by their number, as before"
        );
    }
    if way == Way::Drawn(How::Changed) {
        lock(&TOLD).was_not_what_the_card_has();
    }
    lock(&SUMS).sees(way, found);
}

pub(super) fn taken() -> String {
    if !asked() {
        return String::new();
    }
    let (each, twice) = {
        let mut told = lock(&TOLD);
        let each = std::mem::take(&mut told.time) / std::mem::take(&mut told.images).max(1);
        (each, [std::mem::take(&mut told.posed_twice), std::mem::take(&mut told.read_twice)])
    };
    let was_true = lock(&SUMS).was_true;
    let sums = std::mem::replace(&mut *lock(&SUMS), Sums { was_true, ..Sums::NONE });
    if sums.ways.is_empty() { String::new() } else { sums.said(each, twice, things()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(drawn: u32) -> Body {
        let (axes, place) = ([[0.0; 3]; 3], [0.0; 3]);
        Body { who: 1, axes, place, drawn, ..Body::default() }
    }

    fn found(how: How, points: Option<[f32; 2]>) -> Option<Found> {
        Some(Found {
            how,
            later: 0.002,
            points,
            in_place: points.map(|[_, head]| [head, head / 2.0]),
            ..Found::default()
        })
    }

    #[test]
    fn bodies_are_paired_by_the_number_of_their_image() {
        let mut told = Told::NONE;
        for image in [4, 5, 6, 7] {
            assert!(!told.has(image) && !told.waits_for(image));
            told.begins(image, Some(Body::default()));
            assert!(
                told.has(image) && told.waits_for(image) == (image > 5),
                "nobody waits for a body not seen in the two before"
            );
            assert_eq!(told.draws(image, Some(body(100 + image))), None);
            assert!(!told.waits_for(image) && told.was(image).is_some());
        }
        let mut drawn = |next| told.around(next).map(|(bodies, posed)| (bodies.map(|body| body.drawn), posed));
        assert_eq!([drawn(7), drawn(6)], [Some(([105, 106, 107], true)), Some(([104, 105, 106], true))]);
        assert_eq!([drawn(8), drawn(5)], [None, None]);
        assert!(told.has(7));
    }

    #[test]
    fn an_image_without_a_body_is_not_filled_with_the_one_before() {
        let mut told = Told::NONE;
        for image in 1..=4 {
            told.begins(image, (image != 4).then(Body::default));
        }
        for (image, its) in [(1, Some(body(1))), (2, None), (3, Some(body(3))), (4, Some(body(4))), (9, Some(body(9)))]
        {
            if told.is_to_be_drawn(image) {
                told.draws(image, its);
            }
        }
        assert!(told.around(3).is_none() && told.was(3).is_some());
        assert!([2, 4, 9].into_iter().all(|image| told.was(image).is_none() && !told.waits_for(image)));
    }

    #[test]
    fn the_pose_of_the_image_before_is_not_the_next_one() {
        let mut told = Told::NONE;
        let posed = |drawn: u32, push: f32| Body { bones: vec![[push; 12]], groups: vec![[drawn, 1]], ..body(drawn) };
        for image in 1..=3 {
            told.begins(image, Some(Body { who: 1, ..Body::default() }));
            told.poses(image, posed(image, image as f32));
            told.draws(image, Some(posed(image, image as f32)));
        }
        told.begins(4, Some(Body { who: 1, ..Body::default() }));
        told.poses(4, posed(4, 3.0));
        assert!(told.waits_for(4), "nothing moved him yet");
        assert!(told.around(4).is_some_and(|(_, posed)| !posed));
        told.poses(4, posed(4, 4.0));
        assert!(!told.waits_for(4));
        let (bodies, posed) = told.around(4).expect("the two before were drawn");
        assert_eq!((bodies[2].bones[0][0], posed), (4.0, true));
    }

    #[test]
    fn a_pose_told_before_it_is_drawn_is_believed_once_one_was_drawn_as_told() {
        let mut told = Told::NONE;
        let posed = |drawn: u32, push: f32| {
            let bones = vec![[1.0, 0.0, 0.0, push, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]];
            Body { bones, groups: vec![[drawn, 1]], ..body(drawn) }
        };
        let stands = |x: f64| Body { who: 1, place: [x, 0.0, 0.0], ..Body::default() };
        let then = |told: &mut Told, image: u32| {
            let ([_, _, then], posed) = told.around(image).expect("the two before were drawn");
            (then.place[0], then.bones[0][3], then.drawn, posed)
        };
        for image in 1..=2 {
            told.begins(image, Some(stands(0.0)));
            told.draws(image, Some(posed(image, image as f32)));
        }
        told.begins(3, Some(stands(7.0)));
        assert_eq!(then(&mut told, 3), (7.0, 2.0, 3, false), "his true place, and the pose he had");
        told.poses(3, Body { place: [7.0, 0.0, 0.0], ..posed(3, 3.0) });
        assert_eq!(then(&mut told, 3), (7.0, 2.0, 3, false), "no pose was drawn as told yet");
        assert!(told.waits_for(3));
        assert_eq!(told.draws(3, Some(posed(3, 3.001))).map(|apart| apart < LATER), Some(true));
        told.begins(4, Some(stands(8.0)));
        assert!(told.waits_for(4));
        told.poses(4, Body { place: [8.0, 0.0, 0.0], ..posed(4, 4.0) });
        assert_eq!(then(&mut told, 4), (8.0, 4.0, 4, true));
        assert!(!told.waits_for(4) && told.is_to_be_drawn(4));
        assert_eq!(told.draws(4, Some(posed(4, 4.5))), Some(0.5));
        told.begins(5, Some(stands(9.0)));
        told.poses(5, posed(5, 5.0));
        assert!(told.waits_for(5), "the last one was drawn otherwise");
        told.draws(5, Some(posed(5, 5.0)));
        told.begins(6, Some(stands(9.0)));
        told.poses(6, posed(6, 5.5));
        assert!(!told.waits_for(6));
        told.poses(6, posed(6, 6.0));
        assert_eq!(
            (told.draws(6, Some(posed(6, 6.0))), told.posed_twice),
            (Some(0.5), 1),
            "the first one was not the last"
        );
        told.begins(7, Some(stands(9.0)));
        told.poses(7, posed(7, 7.0));
        assert!(told.waits_for(7), "it may be posed once more");
    }

    #[test]
    fn once_he_is_always_drawn_as_posed_his_bones_are_read_again_in_one_image_of_eight() {
        let mut told = Told::NONE;
        let posed = |image: u32, first: u32| Body {
            bones: vec![[image as f32; 12]],
            joints: vec![[1.0; 3]],
            groups: vec![[first, 1]],
            place: [image.into(), 0.0, 0.0],
            ..body(image)
        };
        let mut light = 0;
        for image in 1..=80 {
            told.begins(image, Some(body(image)));
            assert!(!told.goes_by_its_pose(image), "not posed yet");
            told.poses(image, posed(image, image));
            if told.goes_by_its_pose(image) {
                assert!(image > AGREED && !image.is_multiple_of(CHECKED), "{image}");
                let drawn = Body { bones: Vec::new(), joints: Vec::new(), ..posed(image, image + 1) };
                told.draws_as_posed(image, Some(drawn));
                light += 1;
            } else {
                assert_eq!(told.draws(image, Some(posed(image, image + 1))), Some(0.0));
            }
            assert_eq!(*told.was(image).expect("drawn"), posed(image, image + 1), "whole, with where the card has it");
        }
        assert_eq!(light, 80 - AGREED - (80 - AGREED) / CHECKED);
        told.begins(81, Some(body(81)));
        told.poses(81, posed(81, 81));
        told.poses(81, Body { bones: vec![[0.5; 12]], ..posed(81, 81) });
        assert!(!told.goes_by_its_pose(81), "posed otherwise since");
        told.draws(81, Some(posed(81, 82)));
        told.begins(82, Some(body(82)));
        told.poses(82, posed(82, 82));
        assert!(!told.goes_by_its_pose(82), "it was not drawn as posed");
        for (agreed, kept) in [(AGREED - 1, true), (AGREED, false)] {
            told.begins(82, Some(body(82)));
            told.draws(82, Some(posed(82, 83)));
            told.agreed = agreed;
            told.was_not_what_the_card_has();
            assert_eq!((told.was(82).is_some(), told.agreed), (kept, 0), "one the card belies is forgotten");
            told.begins(82, Some(body(82)));
            told.draws(82, Some(posed(82, 83)));
            told.agreed = agreed;
            told.begins(83, Some(body(83)));
            told.poses(83, posed(83, 83));
            told.draws(83, Some(posed(99, 84)));
            assert_eq!(
                (told.was(82).is_some(), told.agreed),
                (kept, 0),
                "nor is one believed before a pose drawn otherwise"
            );
            assert_eq!(*told.was(83).expect("read whole"), posed(99, 84));
        }
        told.agreed = AGREED;
        told.begins(84, Some(body(84)));
        told.draws(84, Some(posed(84, 85)));
        assert_eq!((told.was(83).is_some(), told.agreed), (true, 0), "a pose that was not told belies nothing");
        for drawn in
            [None, Some(Body { who: 9, ..posed(82, 83) }), Some(Body { groups: vec![[83, 2]], ..posed(82, 83) })]
        {
            told.begins(83, Some(body(83)));
            told.poses(83, posed(83, 83));
            told.draws_as_posed(83, drawn);
            assert!(told.was(83).is_none());
        }
    }

    #[test]
    fn a_body_drawn_in_another_order_than_posed_is_kept_in_the_order_drawn() {
        let mut told = Told::NONE;
        let of = |drawn: u32, names: &[u16]| Body {
            bones: names.iter().map(|&name| [f32::from(name) + drawn as f32; 12]).chain([[9.0; 12]]).collect(),
            joints: vec![[0.0; 3]],
            head: names.len(),
            groups: vec![[drawn, names.len() as u32]],
            names: names.to_vec(),
            ..body(drawn)
        };
        for (image, names) in [(1, [3, 5, 8]), (2, [8, 3, 5]), (3, [8, 3, 6])] {
            told.begins(image, Some(Body { who: 1, ..Body::default() }));
            told.poses(image, of(image, &[3, 5, 8]));
            told.draws_as_posed(image, Some(Body { bones: Vec::new(), joints: Vec::new(), ..of(image, &names) }));
            let was = told.was(image);
            assert_eq!(was.as_deref(), (image < 3).then(|| of(image, &names)).as_ref(), "{image}");
        }
        let mut told = Told::NONE;
        for (image, names) in [(1, [3, 5, 8]), (2, [8, 3, 5])] {
            told.begins(image, Some(Body { who: 1, ..Body::default() }));
            told.poses(image, of(1, &names));
            assert_eq!(matches!(told.its(image), Some(Its::Posed(..))), image == 1, "the pose he had is no new one");
            told.draws_as_posed(image, Some(of(1, &names)));
        }
        let [posed, drawn] = [[3, 5, 8], [8, 3, 5]].map(|names| of(1, &names));
        assert_eq!(posed.farthest_bone_from(&drawn), 0.0, "it is the same pose");
    }

    #[test]
    fn another_order_of_the_bones_is_said_each_time_then_once_in_a_hundred() {
        let one = |how| Found { renumbered: true, ..found(how, None).unwrap() };
        assert!(another_order(found(How::True, None).as_ref()).is_none() && another_order(None).is_none());
        let said: Vec<_> = (0..200).filter_map(|_| another_order(Some(&one(How::True)))).collect();
        assert_eq!(said.len() as u32, EACH_SAID + 2);
        assert_eq!(said[1], "each was found by its name (2 times since the start)");
        let said = another_order(Some(&one(How::Unnamed))).unwrap();
        assert_eq!(said, "one was not found by its name, and his pose is guessed (1 times since the start)");
    }

    #[test]
    fn where_he_was_told_and_what_stood_nearest_are_said_once_in_a_hundred() {
        let near = Nearest {
            told: [1.0, 2.0, -1.4],
            found: [1.0, 2.0, -1.15],
            turned: 0.058,
            sizes: [1.0, 0.942],
            cards: [414, 412],
        };
        let mut found = found(How::Elsewhere, None).unwrap();
        found.nearest = Some(near);
        let said: Vec<_> = (0..201).map(|_| stands_nowhere(Some(&found))).collect();
        assert_eq!(said.iter().flatten().count(), 3);
        assert_eq!(
            said[100].as_deref(),
            Some(
                "told (1.000, 2.000, -1.400) m from the eye at the size 1.000; the nearest of 412 cards stands at (1.000, 2.000, \
                 -1.150), 0.250 m from there, its axes 0.0580 apart, at the size 0.942; 2 cards had no eye to place them"
            )
        );
        assert!(stands_nowhere(None).is_none());
    }

    #[test]
    fn what_was_true_and_what_was_guessed_are_counted_apart() {
        let mut sums = Sums::NONE;
        sums.sees(Way::Drawn(How::True), found(How::True, Some([1.0, 3.0])));
        sums.sees(Way::LateCamera, None);
        sums.sees(Way::Drawn(How::True), found(How::True, Some([2.0, 5.0])));
        sums.sees(Way::Drawn(How::Changed), found(How::Changed, None));
        sums.sees(Way::Untold, None);
        sums.sees(Way::Drawn(How::Placed), None);
        [(false, 1.0), (false, 2.0), (true, 3.5)].into_iter().for_each(|(drawn, ms)| sums.came(drawn, ms));
        [0.001, 0.02, f32::NAN].into_iter().for_each(|apart| sums.was_posed(apart));
        assert_eq!(sums.changes, 3);
        let said = sums.said(Duration::from_micros(12), [1, 7], [40, 3]);
        assert!(
            said.contains("next place and pose in 2 images, to its true next place with a guessed pose in 1, "),
            "{said}"
        );
        assert!(said.contains("and was guessed in 3 "), "{said}");
        assert!(said.contains("no next body was told in 1,"), "{said}");
        assert!(said.contains("were not the ones told in 1,"), "{said}");
        assert!(
            said.contains(
                "1.5 points from the truth at the hips on average (2.0 at the 95th) and 4.0 at the head (5.0)"
            ),
            "{said}"
        );
        assert!(said.contains("2 images compared; at his true place, the head guessed from his last step would be 4.0 points off (5.0), and 2.0 (2.5) from his last two; the title posed it 1.50 ms after it chose its camera (2.00 at the 95th, 2 images) and drew it 3.50 ms after (3.50, 1), otherwise than posed 2 times (20.0 mm at most), and posed it more than once in 1 images; read in 12 us"), "{said}");
        assert!(said.contains("40 cards of things went with a bone of his, 3 that one explained"), "{said}");
    }
}
