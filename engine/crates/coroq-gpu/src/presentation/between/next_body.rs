// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(test)]
mod tests;

use std::array::from_fn;
use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use super::bones::{self, BONE, Bone, Motion};
use super::camera::Camera;
use super::objects::{Hand, Pose, Turn, Vector, dot, length, less, onward, product};
use super::points::Carries;
use super::{Goes, Image, Next, Seen, Stance};

const SAME_PLACE: f64 = 0.01;
const SAME_TURN: f64 = 2e-3;
const NEAR: f64 = 2.5;
const REACH: f64 = 0.5;
const HELD: f64 = 3e-3;
const CLEARLY: f64 = 2e-4;
const ARM: f64 = 0.3;
const LEAP: f64 = 4.0;
pub(crate) const LATER: f32 = 5e-3;
pub(crate) const BY_NAME: &str = "COROQ_MIDDLE_IMAGE_BONES_BY_NAME";
const TOP: Vector = [0.0, 0.0, 0.65];
pub(crate) const ACROSS: f64 = 2560.0;
const OPENING: f64 = 1.206285;

static THINGS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn things() -> [u64; 2] {
    THINGS.each_ref().map(|things| things.swap(0, Relaxed))
}

fn goes_by_names() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| !std::env::var(BY_NAME).is_ok_and(|asked| ["0", "off", "false"].contains(&asked.trim())))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limb {
    pub joints: [usize; 2],
    pub wide: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Body {
    pub who: usize,
    pub axes: [[f32; 3]; 3],
    pub place: [f64; 3],
    pub bones: Vec<[f32; 12]>,
    pub joints: Vec<[f32; 3]>,
    pub limbs: Vec<Limb>,
    pub head: usize,
    pub drawn: u32,
    pub groups: Vec<[u32; 2]>,
    pub names: Vec<u16>,
}

#[derive(Clone, Debug)]
pub(crate) struct NextBody {
    pub(crate) bodies: [Arc<Body>; 3],
    pub(crate) earlier: Option<Arc<Body>>,
    pub(crate) posed: bool,
    pub(crate) applies: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum How {
    True,
    Placed,
    TurnedOff,
    Undrawn,
    Changed,
    Unnamed,
    Elsewhere,
    Leaps,
    #[default]
    Unread,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Nearest {
    pub(crate) told: Vector,
    pub(crate) found: Vector,
    pub(crate) turned: f64,
    pub(crate) sizes: [f64; 2],
    pub(crate) cards: [usize; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Found {
    pub(crate) how: How,
    pub(crate) nearest: Option<Nearest>,
    pub(crate) later: f32,
    pub(crate) renumbered: bool,
    pub(crate) points: Option<[f32; 2]>,
    pub(crate) in_place: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug)]
struct Carrier {
    went: Motion,
    goes: Motion,
    joint: Vector,
}

#[derive(Clone, Debug)]
pub(super) struct Follow {
    minus: Vector,
    axes: Turn,
    size: f64,
    stands: Vector,
    goes: Motion,
    carriers: Vec<Carrier>,
    groups: Vec<[u32; 2]>,
    bones: Vec<Bone>,
    limbs: Vec<Carries>,
    names: Vec<u16>,
    in_order: bool,
    again: bool,
}

fn standing(axes: &Turn, push: Vector) -> Motion {
    Motion { turn: from_fn(|row| from_fn(|n| axes[n][row])), push }
}

fn faces(axes: &Turn) -> Turn {
    axes.map(|axis| axis.map(|n| n / length(axis)))
}

fn seen_from(Stance { turn, .. }: &Stance, eye: Vector) -> Motion {
    let turn: Turn = from_fn(|n| from_fn(|k| turn[k][n].into()));
    Motion { push: turn.map(|row| -dot(row, eye)), turn }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct TooFar;

fn half_turned(now: &Turn, next: &Turn) -> Option<Turn> {
    let still = |turn: &Turn| Motion { turn: *turn, push: [0.0; 3] };
    let step = still(now).undone()?.then(&still(next));
    let cosine = ((0..3).map(|n| step.turn[n][n]).sum::<f64>() - 1.0) / 2.0;
    match step.part(0.5) {
        Some(half) => Some(still(now).then(&half).turn),
        None => (cosine > 0.999_999).then(|| from_fn(|row| from_fn(|n| (now[row][n] + next[row][n]) / 2.0))),
    }
}

fn bones_of(bones: &[[f32; 12]]) -> Vec<Bone> {
    bones.iter().copied().map(Bone).collect()
}

fn goes_on(now: &[[f32; 12]], before: &[[f32; 12]], ahead: f32) -> Vec<Bone> {
    let mut bones = bones_of(now);
    bones::go_on(&mut bones, &bones_of(before), ahead);
    bones
}

fn half_way(now: &[[f32; 12]], then: &[[f32; 12]]) -> Vec<Bone> {
    let (now, then) = (bones_of(now), bones_of(then));
    let mut half = then.clone();
    bones::go_on(&mut half, &now, -0.5);
    for ((half, now), then) in
        half.iter_mut().zip(&now).zip(&then).filter(|((half, now), then)| half == then && now != then)
    {
        *half = Bone(from_fn(|n| (now.0[n] + then.0[n]) / 2.0));
    }
    half
}

fn step(by: &Motion, at: Vector) -> (Vector, Option<Turn>) {
    (less(by.carries(at), at), Some(from_fn(|k| from_fn(|n| by.turn[n][k]))))
}

fn changed(image: &Image<'_>, seen: &Seen, told: &[[f32; 12]], groups: &[[u32; 2]]) -> Option<f32> {
    let room = bones::room(seen)?;
    let place = |&[first, many]: &[u32; 2]| {
        let (from, len) = (u64::from(first) * BONE as u64, many as usize * BONE);
        (from + len as u64 <= room.len.into()).then_some((room.at + from, len))
    };
    let asked = groups.iter().map(place).collect::<Option<Vec<_>>>()?;
    let mut drawn = vec![Bone([0.0; 12]); groups.iter().map(|&[_, many]| many as usize).sum()];
    if !(image.read_all)(&asked, bones::bytes_of(&mut drawn)) {
        return None;
    }
    Some(farthest(&drawn, told))
}

fn farthest(drawn: &[Bone], told: &[[f32; 12]]) -> f32 {
    let off = |(drawn, told): (&Bone, &[f32; 12])| {
        let [turned, pushed] = drawn.since(&Bone(*told)).squares();
        pushed.sqrt().max(ARM as f32 * turned.sqrt())
    };
    drawn.iter().zip(told).map(off).fold(0.0, |most, off| if off > most || off.is_nan() { off } else { most })
}

fn points_apart(real: Vector, guess: Vector, eye: Vector, opening: f64) -> f32 {
    let (sight, apart) = (less(real, eye), less(real, guess));
    let far = length(sight).max(0.1);
    let along = dot(apart, sight) / far;
    ((dot(apart, apart) - along * along).max(0.0).sqrt() / far * opening * ACROSS / 2.0) as f32
}

impl Body {
    fn turn(&self) -> Turn {
        self.axes.map(|axis| axis.map(f64::from))
    }

    fn stands(&self, minus: Vector) -> Vector {
        from_fn(|n| self.place[n] + minus[n])
    }

    fn of_a_group(&self) -> usize {
        self.groups.iter().map(|&[_, many]| many as usize).sum()
    }

    fn is_alike(&self, other: &Body) -> bool {
        let many = |body: &Body| body.groups.iter().map(|&[_, many]| many).collect::<Vec<_>>();
        self.who == other.who
            && self.bones.len() == other.bones.len()
            && self.head == other.head
            && many(self) == many(other)
    }

    fn is_whole(&self) -> bool {
        let rows = self.axes.as_flattened().iter().chain(self.bones.as_flattened()).chain(self.joints.as_flattened());
        rows.chain(&self.place.map(|n| n as f32)).all(|n| n.is_finite())
            && self.of_a_group() + self.joints.len() == self.bones.len()
            && (self.names.is_empty() || self.names.len() == self.of_a_group())
            && (self.of_a_group()..self.bones.len()).contains(&self.head)
            && self.limbs.iter().all(|limb| limb.wide.is_finite() && limb.joints.iter().all(|&n| n < self.joints.len()))
    }

    fn follows_on(&self, before: &Body) -> bool {
        self.is_alike(before) && self.drawn == before.drawn.wrapping_add(1)
    }

    pub(crate) fn standing_as(&self, next: &Body) -> Body {
        Body { who: next.who, axes: next.axes, place: next.place, drawn: self.drawn.wrapping_add(1), ..self.clone() }
    }

    pub(crate) fn farthest_bone_from(&self, other: &Body) -> f32 {
        match self.numbered_as(other).filter(|_| self.is_alike(other)) {
            Some(bones) => farthest(&bones_of(&other.bones), &bones),
            None => f32::NAN,
        }
    }

    pub(crate) fn numbered_as(&self, other: &Body) -> Option<Cow<'_, [[f32; 12]]>> {
        if self.names == other.names || !goes_by_names() {
            return Some(Cow::Borrowed(&self.bones));
        }
        let mut places = vec![usize::MAX; 1 + usize::from(self.names.iter().copied().max()?)];
        self.names.iter().enumerate().for_each(|(n, &name)| places[usize::from(name)] = n);
        let named = |&name: &u16| self.bones.get(*places.get(usize::from(name))?).copied();
        let mut bones = other.names.iter().map(named).collect::<Option<Vec<_>>>()?;
        bones.extend_from_slice(self.bones.get(self.names.len()..)?);
        Some(Cow::Owned(bones))
    }
}

pub(super) fn follows(image: &Image<'_>, seen: &Seen, camera: &mut Camera, next: &Next, body: &NextBody) -> Found {
    let [before, now, then] = body.bodies.each_ref().map(|body| &**body);
    let not = |how: How, later: f32| Found { how, later, ..Found::default() };
    if camera.goes != Goes::ToTheNext {
        return not(How::Leaps, 0.0);
    }
    if !then.follows_on(now) || !now.is_alike(before) {
        return not(How::Undrawn, 0.0);
    }
    if ![before, now, then].into_iter().all(Body::is_whole) {
        return not(How::Unread, 0.0);
    }
    let Some(later) = changed(image, seen, &now.bones, &now.groups) else { return not(How::Unread, 0.0) };
    if later.is_nan() || later > LATER {
        return not(How::Changed, later);
    }
    let earlier = body.earlier.as_deref().filter(|earlier| before.follows_on(earlier));
    let next_bones = then.numbered_as(now).filter(|_| body.posed);
    let posed = next_bones.is_some();
    let bones = match (next_bones, before.numbered_as(now)) {
        (Some(then), _) => half_way(&now.bones, &then),
        (None, Some(before)) => goes_on(&now.bones, &before, camera.ahead),
        (None, None) => bones_of(&now.bones),
    };
    let Some((follow, [points, in_place])) = Follow::of([before, now, then], earlier, bones, camera, next) else {
        return not(How::Leaps, later);
    };
    camera.body = body.applies.then_some(follow);
    let how = match (body.applies, posed) {
        (false, _) => How::TurnedOff,
        (true, true) => How::True,
        (true, false) if body.posed => How::Unnamed,
        (true, false) => How::Placed,
    };
    let [points, in_place] = [points, in_place].map(|points| points.filter(|_| posed));
    let renumbered = body.posed && then.names != now.names && goes_by_names();
    Found { how, later, renumbered, points, in_place, nearest: None }
}

impl Follow {
    fn of(
        [before, now, then]: [&Body; 3],
        earlier: Option<&Body>,
        bones: Vec<Bone>,
        camera: &Camera,
        next: &Next,
    ) -> Option<(Follow, [Option<[f32; 2]>; 2])> {
        let minus = camera.minus.map(f64::from);
        let [was, stands, will] = [before, now, then].map(|body| body.stands(minus));
        if ![less(stands, was), less(will, stands)].into_iter().all(|step| length(step) <= LEAP) {
            return None;
        }
        let eye: Vector = from_fn(|n| f64::from(next.next.place[n]) - f64::from(next.drawn.place[n]));
        let shift = camera.half_the_way();
        let sees = |turn, eye| seen_from(&Stance { turn, place: [0.0; 3] }, eye);
        let [now_seen, next_seen, middle] =
            [sees(camera.from, [0.0; 3]), sees(next.next.turn, eye), sees(camera.before_the_hand().now, shift)];
        let [root_was, root, root_will] =
            [(before, was), (now, stands), (then, will)].map(|(body, at)| standing(&body.turn(), at));
        let [seen, to] = [root.then(&now_seen), root_will.then(&next_seen)];
        let half =
            Motion { turn: half_turned(&seen.turn, &to.turn)?, push: from_fn(|n| (seen.push[n] + to.push[n]) / 2.0) };
        let root_half = half.then(&middle.undone()?);
        let at = |body: &Body, n: usize| Motion::of(&Bone(body.bones[n]));
        let first = now.of_a_group();
        let carrier = |n: usize| {
            let there = at(now, n).then(&root);
            let joint = root.carries(now.joints[n - first].map(f64::from));
            let went = at(before, n).then(&root_was).undone()?.then(&there);
            Some(Carrier { went, goes: there.undone()?.then(&Motion::of(&bones[n]).then(&root_half)), joint })
        };
        let carriers = (first..now.bones.len()).map(carrier).collect::<Option<Vec<_>>>()?;
        let limb = |&Limb { joints: [from, to], wide }: &Limb| {
            let from_now = at(now, first + from).undone()?;
            let by = |then: &Motion| less_still(&from_now.then(then));
            let (half, back) = (by(&Motion::of(&bones[first + from])), by(&at(before, first + from)));
            Some(Carries { from: now.joints[from], wide, to: now.joints[to], unused: 0.0, half, back })
        };
        let limbs = now.limbs.iter().map(limb).collect::<Option<Vec<_>>>()?;
        let half_head = Motion::of(&bones[now.head]);
        let follow = Follow {
            minus,
            axes: faces(&now.turn()),
            size: length(now.turn()[0]),
            stands,
            goes: root.undone()?.then(&root_half),
            carriers,
            groups: now.groups.clone(),
            bones,
            limbs,
            names: now.names.clone(),
            in_order: before.names == now.names,
            again: false,
        };
        let guessed = guessed([before, now], [was, stands], camera);
        let opening = next.scales.map_or(OPENING, |[drawn, _]| drawn[0].abs());
        let real = [root_half.push, half_head.then(&root_half).carries(TOP)];
        let points = from_fn(|n| points_apart(real[n], guessed[n], shift, opening));
        let in_place = earlier.map(|earlier| {
            heads_ahead([earlier, before, now], camera.ahead).map(|head| {
                let there = Motion::of(&head).then(&root_half).carries(TOP);
                points_apart(real[1], there, shift, opening)
            })
        });
        Some((follow, [Some(points), in_place]))
    }

    fn from_the_eye(&self, pose: &Pose, minus: Vector) -> Vector {
        from_fn(|n| pose.place()[n] - minus[n] + self.minus[n])
    }

    pub(super) fn names(&self) -> &[u16] {
        &self.names
    }

    pub(super) fn keeps_the_order(&self) -> bool {
        self.in_order
    }

    pub(super) fn is_posed_again(&mut self) {
        self.again = true;
    }

    pub(super) fn is_told_again(&self) -> bool {
        self.again
    }

    fn turned_from(&self, pose: &Pose) -> f64 {
        let apart = |(a, b): (&f64, &f64)| (a - b).abs();
        let farther = |one: f64, other: f64| if other.is_nan() { f64::INFINITY } else { one.max(other) };
        faces(&pose.turn()).as_flattened().iter().zip(self.axes.as_flattened()).map(apart).fold(0.0, farther)
    }

    pub(super) fn stands_as(&self, pose: &Pose, minus: Option<Vector>) -> bool {
        minus.is_some_and(|minus| length(less(self.from_the_eye(pose, minus), self.stands)) <= SAME_PLACE)
            && self.turned_from(pose) <= SAME_TURN
    }

    pub(super) fn nearest(&self, all: impl Iterator<Item = (Pose, Option<Vector>)>) -> Option<Nearest> {
        let (mut cards, mut nearest) = ([0; 2], None::<(f64, Nearest)>);
        for (pose, minus) in all {
            cards[0] += 1;
            let Some(minus) = minus else { continue };
            cards[1] += 1;
            let (found, turned) = (self.from_the_eye(&pose, minus), self.turned_from(&pose));
            let off = length(less(found, self.stands)) + turned;
            if nearest.is_none_or(|(least, _)| off < least) {
                let sizes = [self.size, length(pose.turn()[0])];
                nearest = Some((off, Nearest { told: self.stands, found, turned, sizes, cards }));
            }
        }
        nearest.map(|(_, nearest)| Nearest { cards, ..nearest })
    }

    pub(super) fn carries(&self, now: &Pose, before: &Pose, minus: Option<Vector>) -> Option<(Vector, Option<Turn>)> {
        if self.stands_as(now, minus) {
            return Some(step(&self.goes, self.from_the_eye(now, minus?)));
        }
        let held = self.holds(now, before, minus?)?;
        if !self.again {
            THINGS[usize::from(held.is_err())].fetch_add(1, Relaxed);
        }
        held.ok()
    }

    pub(super) fn holds(&self, now: &Pose, before: &Pose, minus: Vector) -> Option<Result<(Vector, Option<Turn>), TooFar>> {
        let at = self.from_the_eye(now, minus);
        if length(less(at, self.stands)) > NEAR || now.same(before) {
            return None;
        }
        let (was, turned, axes) = (self.from_the_eye(before, minus), before.turn(), now.turn());
        let off = |went: &Motion| {
            let turned = (0..3).map(|n| {
                let axis = turned[n].map(|by| by / length(axes[n]));
                length(from_fn(|row| dot(went.turn[row], axis) - axes[n][row] / length(axes[n])))
            });
            length(less(went.carries(was), at)) + ARM * turned.fold(0.0, f64::max)
        };
        let near = |carrier: &Carrier| length(less(at, carrier.joint));
        let explains =
            self.carriers.iter().map(|carrier| (off(&carrier.went), carrier)).filter(|(off, _)| *off <= HELD);
        let (holds, too_far): (Vec<_>, Vec<_>) = explains.partition(|(_, carrier)| near(carrier) <= REACH);
        if holds.is_empty() {
            return (!too_far.is_empty()).then_some(Err(TooFar));
        }
        let least = holds.iter().map(|(off, _)| *off).fold(HELD, f64::min);
        let alike = holds.into_iter().filter(|(off, _)| *off <= least + CLEARLY);
        let (_, carrier) = alike.min_by(|(_, one), (_, other)| near(one).total_cmp(&near(other)))?;
        Some(Ok(step(&carrier.goes, at)))
    }

    pub(super) fn bones(&self, first: u32, many: u32) -> Option<&[Bone]> {
        let mut from = 0;
        for &[group, of] in &self.groups {
            if group <= first && first + many <= group + of {
                return self.bones.get(from + (first - group) as usize..)?.get(..many as usize);
            }
            from += of as usize;
        }
        None
    }

    pub(super) fn wears(&self, wearer: &Pose) -> bool {
        !self.limbs.is_empty() && self.stands_as(wearer, Some(self.minus))
    }

    pub(super) fn limbs(&self) -> &[Carries] {
        &self.limbs
    }
}

fn less_still(by: &Motion) -> [[f32; 4]; 3] {
    let turned = |row: usize, n: usize| by.turn[row][n] - f64::from(u8::from(row == n));
    from_fn(|row| from_fn(|n| if n == 3 { by.push[row] } else { turned(row, n) } as f32))
}

fn heads_ahead(bodies: [&Body; 3], ahead: f32) -> [Bone; 2] {
    let [earlier, before, now] = bodies.map(|body| Bone(body.bones[body.head]));
    let on = |now: Bone, before: Bone, ahead: f32| {
        let mut on = [now];
        bones::go_on(&mut on, &[before], ahead);
        on[0]
    };
    let (straight, expected) = (on(now, before, ahead), on(before, earlier, 1.0));
    [straight, Bone(from_fn(|n| straight.0[n] + ahead * (now.0[n] - expected.0[n])))]
}

fn guessed([before, now]: [&Body; 2], [was, stands]: [Vector; 2], camera: &Camera) -> [Vector; 2] {
    let (now_pose, was_pose) = (Pose::standing(now.axes, stands), Pose::standing(before.axes, was));
    let (push, spin) = onward(&now_pose, &was_pose, camera.ahead.into(), Hand::of(camera).as_ref());
    let axes = spin.map_or(now.turn(), |spin| product(&now.turn(), &spin));
    let root = standing(&axes, from_fn(|n| stands[n] + push[n]));
    let mut head = [Bone(now.bones[now.head])];
    bones::go_on(&mut head, &[Bone(before.bones[before.head])], camera.ahead);
    [root.push, Motion::of(&head[0]).then(&root).carries(TOP)]
}
