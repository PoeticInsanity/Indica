// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod blur;
mod bones;
pub(crate) mod bytes;
mod camera;
mod cloth;
mod culled;
mod given;
pub(crate) mod going;
mod instances;
mod joined;
pub(crate) mod lamps;
pub(crate) mod next_body;
pub(crate) mod noted;
mod objects;
mod points;
pub(crate) mod rays;
pub(crate) mod room;
mod sight;
mod strands;
pub(crate) mod watched;

use std::ops::Range;

use crate::memory::fed_heap::image_heaps;
use crate::submission::tablefill::Described;
pub(crate) use bones::{Drew, OWN_PLACES, Steps, only_its_own as moves_only_its_own, taken as bones_taken};
#[cfg(test)]
pub(crate) use bones::tests::a_body_that_walks;
pub(crate) use bytes::Bytes;
use camera::Camera;
#[cfg(test)]
pub(crate) use camera::tests::followed_among;
pub(crate) use camera::traced::{SWITCH as TRACED_LIGHTS, asked as traced_lights_asked, taken as traced_taken};
pub(crate) use camera::{DIRECTIONS_GO_ON, Foreseen, Foresight, LEAPS_SHOWN, NEARS_AT_ONCE, Off, STARTS_SHOWN, Slows, WHIRLS_ON, Went, ZOOM_GOES_ON,
    as_it_went};
pub(crate) use camera::{astray_taken, directions_taken, follows_the_copy_of, mended_taken, zoomed_taken};
pub(crate) use cloth::next::{WRITTEN as CLOTH_WRITTEN, asked as takes_the_next_cloth};
pub(crate) use cloth::taken as cloth_taken;
pub(crate) use culled::taken as culled_taken;
use given::Given;
pub(crate) use given::Seen;
pub(crate) use instances::taken as instances_taken;
use joined::{joined, together};
use next_body::{Found, How, NextBody};
pub(crate) use points::{Carries, Grown, Points};
pub(crate) use room::Lent;
pub(crate) use sight::{Lens, Sight, Way};

pub(crate) fn may_stay(name: u32) -> bool {
    name == cloth::NOW || camera::traced::may_stay(name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Table {
    pub(crate) at: u64,
    pub(crate) described: Described,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Block {
    pub(crate) at: u64,
    pub(crate) len: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Patch {
    pub(crate) at: u64,
    pub(crate) was: Bytes,
    pub(crate) now: Bytes,
}

impl Patch {
    pub(crate) fn stays(&self) -> bool {
        self.was.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    NoCamera,
    Cut,
    Stops,
    Unread,
}

pub(crate) struct Image<'a> {
    pub(crate) tables: &'a [Table],
    pub(crate) blocks: &'a [Block],
    pub(crate) read_tables: &'a dyn Fn(&[(u64, usize)], &mut [u8]) -> bool,
    pub(crate) read_all: &'a dyn Fn(&[(u64, usize)], &mut [u8]) -> bool,
    pub(crate) lends: Option<&'a dyn Fn(&[(u64, usize)]) -> Option<Lent>>,
}

pub(crate) struct Drawn {
    camera: Camera,
    objects: objects::Shown,
    instances: instances::Shown,
    bones: bones::Steps,
    blurs_less: bool,
    body: Option<Found>,
    with_the_body: Seen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stance {
    pub(crate) turn: [[f32; 3]; 3],
    pub(crate) place: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Next {
    pub(crate) drawn: Stance,
    pub(crate) next: Stance,
    pub(crate) scales: Option<[[f64; 2]; 2]>,
    pub(crate) by_hand: ByHand,
    pub(crate) lasts: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ByHand {
    pub(crate) drawn: [f64; 2],
    pub(crate) half_way: [f64; 2],
    pub(crate) sorted: [f64; 2],
    pub(crate) by_next: [f64; 2],
    pub(crate) arm: [f64; 3],
    pub(crate) stays: bool,
    pub(crate) led: bool,
    pub(crate) looked: Option<[f64; 4]>,
}

impl ByHand {
    pub(crate) const NONE: ByHand = ByHand {
        drawn: [0.0; 2],
        half_way: [0.0; 2],
        sorted: [0.0; 2],
        by_next: [0.0; 2],
        arm: [0.0; 3],
        stays: false,
        led: false,
        looked: None,
    };

    pub(crate) fn at(&self, part: f64) -> [f64; 2] {
        if part == 0.5 { self.half_way } else { std::array::from_fn(|n| self.sorted[n] - part * self.by_next[n]) }
    }
}

pub(crate) type Towards<'a> = (&'a Next, Option<&'a NextBody>);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Goes {
    #[default]
    AsItWent,
    LessFar,
    ToTheNext,
    ShortOfTheNext {
        part: f64,
        left: f64,
    },
}

impl Goes {
    pub(crate) fn towards_the_next(self) -> Option<f64> {
        match self {
            Goes::ToTheNext => Some(0.5),
            Goes::ShortOfTheNext { part, .. } => Some(part),
            Goes::AsItWent | Goes::LessFar => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CameraStep {
    pub(crate) by: [f64; 3],
    pub(crate) turned: [[f64; 3]; 3],
    pub(crate) zoom: [f64; 2],
    pub(crate) sight: Option<Sight>,
}

pub(crate) const UNTURNED: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

impl CameraStep {
    pub(crate) const NONE: CameraStep = CameraStep { by: [0.0; 3], turned: UNTURNED, zoom: [1.0; 2], sight: None };
}

impl Drawn {
    pub(crate) fn ahead(&self) -> f32 {
        self.camera.ahead
    }

    pub(crate) fn goes(&self) -> Goes {
        self.camera.goes
    }

    pub(crate) fn lurches(&self) -> bool {
        self.camera.lurches
    }

    pub(crate) fn short_by(&self) -> f64 {
        self.camera.short_by
    }

    pub(crate) fn only_guesses(&self) -> bool {
        self.camera.only_guesses()
    }

    pub(crate) fn leaps(&self) -> bool {
        self.camera.leaps
    }

    pub(crate) fn is_led(&self) -> bool {
        self.camera.led
    }

    pub(crate) fn once_left_out(&self) -> Drawn {
        Drawn::standing(self.camera.as_the_title_left_it())
    }

    #[cfg(test)]
    pub(crate) fn for_test(leaps: bool) -> Drawn {
        Drawn::standing(camera::Camera { leaps, ahead: 0.5, ..camera::Camera::default() })
    }

    fn standing(camera: camera::Camera) -> Drawn {
        let (objects, instances) = (objects::Shown::default(), instances::Shown::default());
        Drawn { camera, objects, instances, bones: bones::Steps::default(), blurs_less: false, body: None, with_the_body: Seen::default() }
    }

    pub(crate) fn camera_step(&self) -> CameraStep {
        self.camera.step()
    }

    pub(crate) fn stance(&self) -> Stance {
        self.camera.stance()
    }

    pub(crate) fn widest_step(&self) -> f64 {
        self.objects.widest_step().max(self.instances.widest_step())
    }

    pub(crate) fn nears_at_once(&self) -> bool {
        self.camera.nears > 0.0
    }

    pub(crate) fn blurs_less(&self) -> bool {
        self.blurs_less
    }

    pub(crate) fn strode(&self) -> &Steps {
        &self.bones
    }

    pub(crate) fn bones_left(&self) -> Vec<Patch> {
        let mut left = self.bones.left_where_moved();
        left.extend(self.bones.cloth.left_where_moved());
        left.sort_unstable_by_key(|patch| patch.at);
        left
    }

    pub(crate) fn bodies_go_on(&self) -> bool {
        self.bones.bodies_go_on()
    }

    pub(crate) fn body(&self) -> Option<Found> {
        self.body
    }

    pub(crate) fn may_be_posed_again(&self) -> bool {
        self.body.is_some_and(|found| found.how == How::Placed)
    }

    pub(crate) fn awaits_its_cloth(&self) -> bool {
        self.goes_as_posed() && cloth::next::told().is_some_and(|written| self.bones.cloth.awaits_the_next(written))
    }

    pub(crate) fn owes_its_cloth(&self) -> bool {
        self.bones.cloth.owes()
    }

    pub(crate) fn dresses(&self, image: &Image<'_>) -> Vec<Patch> {
        let is_posed = self.body.is_some_and(|found| found.how == How::True);
        let written = cloth::next::told().filter(|_| is_posed);
        let mut out = cloth::as_it_leaves(image, &self.bones.cloth, self.who_wears_it(), self.camera.ahead, written);
        out.sort_unstable_by_key(|patch| patch.at);
        out
    }

    pub(crate) fn learns_its_cloth(&self) {
        cloth::learns(&self.bones.cloth, self.who_wears_it());
    }

    fn who_wears_it(&self) -> (Option<&[bones::Whose]>, Option<&next_body::Follow>) {
        (self.bones.whose.as_deref(), self.camera.body.as_ref())
    }

    pub(crate) fn gains_from_a_pose(&self) -> bool {
        self.may_be_posed_again() || self.gains_its_next_cloth()
    }

    fn gains_its_next_cloth(&self) -> bool {
        self.goes_as_posed() && cloth::next::told().is_some_and(|written| self.bones.cloth.gains_from_the_next(written))
    }

    fn goes_as_posed(&self) -> bool {
        self.body.is_some_and(|found| matches!(found.how, How::Placed | How::True))
    }

    fn with(&self, body: &next_body::Follow, image: &Image<'_>, own: Option<&Own>) -> Option<(Vec<Patch>, objects::Shown)> {
        let (camera, his, mut out) = (&*self.camera.before_the_hand(), &self.with_the_body, Vec::new());
        let own = own.filter(|own| !own.stood);
        let objects = objects::patches(image, his, camera.ahead, camera, own.map(|own| &own.objects), &mut out).ok()?;
        if !objects.has_the_body() {
            return None;
        }
        strands::patches(image, his, camera.ahead, camera, own.map(|own| &own.strands), 0, &mut out).ok()?;
        instances::alone(image, his, &self.instances, (&objects, true), &mut out).ok()?;
        let mut out = together(out);
        out.extend(bones::posed_again(&self.bones, body));
        let (his, whose) = (&self.bones.cloth, self.bones.whose.as_deref());
        out.extend(cloth::posed_again(image, his, (whose, Some(body)), camera.ahead, cloth::next::told()));
        out.sort_unstable_by_key(|patch| patch.at);
        Some((out, objects))
    }

    pub(crate) fn grown(&self, image: &Image<'_>, seen: &Seen) -> Grown {
        points::grown(image, seen, self.camera.ahead, self.camera.body.as_ref())
    }
}

#[cfg(test)]
pub(crate) struct RecordedImage {
    pub(crate) memory: std::collections::BTreeMap<u64, Vec<u8>>,
    pub(crate) tables: Vec<Table>,
    _layouts: Vec<Vec<u8>>,
}

#[cfg(test)]
pub(crate) fn recorded_for_test(image: u32) -> RecordedImage {
    let (memory, tables, _layouts) = camera::tests::recorded::load(image).taken();
    RecordedImage { memory, tables, _layouts }
}

pub(crate) struct Own {
    camera: Camera,
    objects: objects::Own,
    strands: strands::Own,
    instances: instances::Own,
    bones: bones::Steps,
    off: Option<[Off; 2]>,
    stood: bool,
}

impl Own {
    pub(crate) fn off(&self) -> Option<[Off; 2]> {
        self.off
    }

    pub(crate) fn apart(&self, chosen: &Stance) -> Off {
        self.camera.apart(chosen)
    }
}

pub(crate) fn patches(
    image: &Image<'_>, seen: &Seen, ahead: f32, (own, strode): (Option<&Own>, Option<&Steps>), slows: Option<&mut Slows>,
    towards: Option<Towards<'_>>, blurs_since: Option<f32>,
) -> Result<(Vec<Patch>, Drawn), Why> {
    let mut out = Vec::new();
    let mut camera = camera::patches(image, seen, ahead, own.map(|own| &own.camera), slows, towards.map(|(next, _)| next), &mut out)?;
    let mut found = towards.and_then(|(next, body)| Some(next_body::follows(image, seen, &mut camera, next, body?)));
    let (first, moved) = (out.len(), own.filter(|own| !own.stood));
    let mut objects = objects::patches(image, seen, camera.ahead, &camera.before_the_hand(), moved.map(|own| &own.objects), &mut out)?;
    if camera.body.is_some() && !objects.has_the_body() {
        camera.body = None;
        found = found.map(|found| Found { how: How::Elsewhere, nearest: objects.nearest_to_the_body(), ..found });
    }
    let strands = strands::patches(image, seen, camera.ahead, &camera.before_the_hand(), moved.map(|own| &own.strands), first, &mut out)?;
    let instances = instances::patches(image, seen, camera.ahead, camera.moved, moved.map(|own| &own.instances), &mut out)?;
    let alone = instances::alone(image, seen, &instances, (&objects, false), &mut out)?;
    let with_the_body = Seen { objects: objects.with_the_body(), strands, alone, ..Seen::default() };
    culled::patches(image, seen, &camera, &objects, &mut out)?;
    let blurs_less = match blurs_since {
        Some(since) => blur::patches(image, seen, camera.ahead, since, &mut out)?,
        None => false,
    };
    let mut out = joined(out);
    let (known, body) = (moved.map(|own| &own.bones).or(strode), camera.body.as_ref());
    let mut bones = bones::patches(image, seen, camera.ahead, known, body, &mut out);
    let people = cloth::People {
        whose: bones.whose.as_deref(),
        follows: body,
        minus: Some(camera.minus),
        nodes_at_most: None,
        written: cloth::next::told(),
        is_posed: found.is_some_and(|found| found.how == How::True),
        once: cloth::once(),
        comes_again: towards.is_none(),
    };
    bones.cloth = cloth::patches(image, seen, camera.ahead, known.map(|known| &known.cloth), people, &mut out);
    out.sort_unstable_by_key(|patch| patch.at);
    Ok((out, Drawn { camera, objects, instances, bones, blurs_less, body: found, with_the_body }))
}

pub(crate) fn posed_again(
    image: &Image<'_>, seen: &Seen, drawn: &mut Drawn, own: Option<&Own>, (next, body): (&Next, &NextBody),
) -> Option<Vec<Patch>> {
    drawn.body.filter(|_| drawn.gains_from_a_pose() && body.posed)?;
    let placed = drawn.camera.body.take();
    let found = next_body::follows(image, seen, &mut drawn.camera, next, body);
    drawn.camera.body.iter_mut().for_each(next_body::Follow::is_posed_again);
    match drawn.camera.body.as_ref().filter(|_| found.how == How::True).and_then(|body| drawn.with(body, image, own)) {
        Some((patches, objects)) => {
            drawn.objects.once_posed_again(objects);
            drawn.camera.body.iter().for_each(|body| drawn.bones.once_posed_again(body, drawn.camera.ahead));
            drawn.body = Some(found);
            Some(patches)
        }
        None => {
            drawn.camera.body = placed;
            None
        }
    }
}

pub(crate) struct Standing(camera::Standing);

impl Standing {
    pub(crate) fn drawn(&self) -> Drawn {
        Drawn::standing(self.0.camera.clone())
    }

    pub(crate) fn camera_step(&self) -> CameraStep {
        self.0.camera.step()
    }

    pub(crate) fn rays(&self) -> Option<[u8; rays::HEAD]> {
        rays::from_beside(self.0.camera.shift)
    }

    #[cfg(test)]
    pub(crate) fn for_test() -> Standing {
        Standing(camera::Standing::for_test())
    }
}

pub(crate) fn stands(
    image: &Image<'_>, seen: &Seen, known: Option<Standing>, own: Option<&Own>, next: &Next,
) -> Result<(Vec<Patch>, Standing), Why> {
    let mut out = Vec::new();
    let standing = camera::stands(image, seen, known.map(|known| known.0), own.map(|own| &own.camera), next, &mut out)?;
    let first = out.len();
    objects::patches(image, seen, 0.0, &standing.camera, None, &mut out)?;
    strands::patches(image, seen, 0.0, &standing.camera, None, first, &mut out)?;
    Ok((joined(out), Standing(standing)))
}

pub(crate) fn bones_drawn_from(image: &Image<'_>, seen: &Seen) -> Vec<Range<u64>> {
    [bones::drawn_from(image, seen), cloth::drawn_from(image, seen)].concat()
}

pub(crate) fn drawn_from_the_places(image: &Image<'_>, seen: &Seen, steps: Option<&Steps>) -> Vec<Drew> {
    let lots = instances::in_its_own_places(seen, &image_heaps::pieces_in_turn(&(0..u64::MAX)));
    let lots = lots.into_iter().map(|(at, len)| Drew { at, len, of: 0, late: false });
    bones::posed_in_the_places(image, seen, steps).into_iter().chain(lots).collect()
}

pub(crate) fn strode(image: &Image<'_>, seen: &Seen, (own, strode): (Option<&Own>, Option<&Steps>)) -> Option<Steps> {
    bones::strode(image, seen, own.map(|own| &own.bones).or(strode))
}

pub(crate) fn places_of_others(seen: &Seen) -> Vec<Range<u64>> {
    instances::places_of_others(seen, &image_heaps::pieces_in_turn(&(0..u64::MAX)))
}

pub(crate) fn grown(image: &Image<'_>, seen: &Seen) -> Vec<Points> {
    points::points(image, seen, 1.0, None).into_iter().map(|of| Points { on: [0.0; 3], ..of }).collect()
}

pub(crate) fn before(image: &Image<'_>, seen: &Seen, drawn: &mut Drawn, own: &mut Option<Own>) -> Result<Vec<Patch>, Why> {
    let (mut out, mut bones) = (Vec::new(), Vec::new());
    bones::before(image, seen, &mut drawn.bones, &mut bones);
    cloth::before(image, seen, &mut drawn.bones.cloth, &mut bones);
    let camera = match camera::before(image, seen, &drawn.camera, own.as_ref().map(|own| &own.camera), &mut out) {
        Err(Why::NoCamera) if !bones.is_empty() => return Ok(bones),
        camera => camera?,
    };
    let known = own.as_ref();
    let objects = objects::before(image, seen, &camera, &drawn.objects, known.map(|own| &own.objects), &mut out)?;
    let strands = strands::before(image, seen, &camera, &drawn.objects, known.map(|own| &own.strands), &mut out)?;
    let instances = instances::before(image, seen, &drawn.instances, drawn.camera.ahead, &mut out)?;
    match own {
        Some(own) => {
            own.camera.blocks.extend(camera.blocks);
            own.objects.extend(objects);
            own.strands.extend(strands);
            own.instances.extend(instances);
        }
        None => {
            let (off, stood, bones) = (camera.off(&drawn.camera), drawn.camera.stands, drawn.bones.clone());
            *own = Some(Own { camera, objects, strands, instances, bones, off, stood });
        }
    }
    let mut out = joined(out);
    out.append(&mut bones);
    out.sort_unstable_by_key(|patch| patch.at);
    Ok(out)
}
