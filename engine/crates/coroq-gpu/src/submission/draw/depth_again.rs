// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod pass;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use self::pass::{Around, MADE_IN, MOST_LEVELS, Pass, SETS, Sizes, plain_map};
use super::middle_carried::copy_seen;
use super::{DEPTH_WRITE, Root, State};
use crate::diag::turns::Turns;
use crate::host::HostList;
use crate::host::middle::hashed;
use crate::memory::alias_pool::seats::Said;
use crate::submission::barriers::{LAYOUT_DEPTH_STENCIL_WRITE, WHOLE};
use crate::submission::descriptor::View;
use crate::submission::descriptor::host::made_at;
use crate::textures::resource::HostTexture;

const SWITCH: &str = "COROQ_DEPTH_MAP_AGAIN";
const TREES: &str = ": g-buffer, trees";
const DEPTH: (usize, u64) = (1, 1);
const FIRST_LEVEL: (usize, u64) = (1, 2);
const SIDES: usize = 2;
const LIVES: u64 = 2;
const MAPS: usize = 4;
const IMAGES_ON_THEIR_WAY: usize = 4;

const _: () = assert!(SETS as usize >= 2 * MAPS * IMAGES_ON_THEIR_WAY);

const MAKERS: [(u64, [u32; 2]); 9] = [
    (0x3102_e95d_21de_2555, [2, 2]),
    (0xadce_5d70_0b5d_62ff, [2, 3]),
    (0x0600_53cd_2600_4855, [2, 4]),
    (0xcaf8_b94c_0aac_f773, [3, 2]),
    (0x2dc6_0219_2abf_6288, [3, 3]),
    (0x57e2_2fc8_9b75_3d80, [3, 4]),
    (0x4933_8bee_b3dd_ee9f, [4, 2]),
    (0x422b_8982_321f_5205, [4, 3]),
    (0x731d_3da2_c35a_9194, [4, 4]),
];

fn taps_of(program: u64) -> Option<[u32; 2]> {
    #[cfg(test)]
    if let Some(taps) = for_test::taps_of(program) {
        return Some(taps);
    }
    MAKERS.iter().find(|(maker, _)| *maker == program).map(|&(_, taps)| taps)
}

static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());
static MADE: AtomicU64 = AtomicU64::new(0);
static LEFT: Mutex<BTreeMap<&'static str, u64>> = Mutex::new(BTreeMap::new());

#[derive(Debug, PartialEq, Eq)]
enum Which {
    None,
    Trees,
    Phases(Vec<u32>),
}

impl Which {
    fn asked(value: &str) -> Which {
        match value.trim() {
            "" | "0" | "off" => Which::None,
            "1" | "on" => Which::Trees,
            phases => {
                let phases: Result<_, _> = phases.split(',').map(|phase| phase.trim().parse()).collect();
                phases.map_or(Which::None, Which::Phases)
            }
        }
    }

    fn has(&self, phase: &str) -> bool {
        match self {
            Which::None => false,
            Which::Trees => phase.ends_with(TREES),
            Which::Phases(phases) => {
                let number = phase.strip_prefix("phase ").and_then(|rest| rest.split(':').next()?.parse().ok());
                number.is_some_and(|number| phases.contains(&number))
            }
        }
    }
}

fn which() -> &'static Which {
    static WHICH: OnceLock<Which> = OnceLock::new();
    WHICH.get_or_init(|| {
        let which = Which::asked(&std::env::var(SWITCH).unwrap_or_default());
        if !matches!(which, Which::None) {
            tracing::info!(
                ?which,
                "the map of depths made again: at the end of the lists of these phases, the title's map of the farthest \
                 depths is made again from what is drawn by then, so that the sorts that follow leave out more of what \
                 is hidden ({SWITCH}: 1 after the trees; 76,69 after these phases; 0 as the title makes it, the default)"
            );
        }
        which
    })
}

#[inline]
pub fn on() -> bool {
    !matches!(which(), Which::None)
}

struct Known {
    depth: Weak<HostTexture>,
    map: Weak<HostTexture>,
    sizes: Sizes,
    set: u32,
    frame: u64,
}

impl Known {
    fn is_of(&self, depth: &Arc<HostTexture>, map: &Arc<HostTexture>, sizes: Sizes) -> bool {
        let same = |seen: &Weak<HostTexture>, now: &Arc<HostTexture>| std::ptr::eq(seen.as_ptr(), Arc::as_ptr(now));
        self.sizes == sizes && same(&self.depth, depth) && same(&self.map, map)
    }

    fn is_recent(&self, frame: u64) -> bool {
        frame.saturating_sub(self.frame) <= LIVES
    }

    fn textures(&self) -> Option<(Arc<HostTexture>, Arc<HostTexture>)> {
        self.depth.upgrade().zip(self.map.upgrade())
    }
}

struct Found {
    depth: Arc<HostTexture>,
    map: Arc<HostTexture>,
    sizes: Sizes,
    set: u32,
}

fn found(drawn_onto: impl Fn(&Arc<HostTexture>) -> bool) -> Result<Found, &'static str> {
    let frame = crate::submission::frame::current();
    let mut why = "the title has not made its map yet";
    for known in lock(&KNOWN).iter().rev() {
        if !known.is_recent(frame) {
            why = "the title no longer makes its map";
        } else if let Some((depth, map)) = known.textures() {
            if drawn_onto(&depth) {
                return Ok(Found { depth, map, sizes: known.sizes, set: known.set });
            }
            why = "the depth of the map is not drawn onto in this list";
        } else {
            why = "the title's map is gone";
        }
    }
    Err(why)
}

#[derive(Default)]
pub(super) struct Due {
    phase: usize,
    due: bool,
}

impl Due {
    pub(super) fn worked(&mut self) {
        let phase = crate::diag::card_time::guest_phase();
        let now = phase.map_or(0, |name| name.as_ptr() as usize);
        if self.phase != now {
            self.phase = now;
            self.due |= phase.is_some_and(|name| which().has(name));
        }
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

fn pass() -> Option<&'static Pass> {
    static ASKED: AtomicBool = AtomicBool::new(false);
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    let make = || {
        let refused = |e: &windows::core::Error| tracing::warn!("the map of depths made again: its passes are not made ({e})");
        _ = PASS.set(crate::host::host().and_then(|host| Pass::new(&host.device).inspect_err(refused).ok()));
    };
    if !ASKED.swap(true, Relaxed) {
        let aside = || std::thread::Builder::new().name("coroq-depth-map".into()).spawn(make);
        if cfg!(test) || aside().is_err() {
            make();
        }
    }
    PASS.get()?.as_ref()
}

fn left(why: &'static str) {
    *lock(&LEFT).entry(why).or_default() += 1;
}

impl State {
    pub(super) fn depth_map_made(&self, program: &str) {
        if !on() {
            return;
        }
        if let Some(taps) = hashed(program).and_then(taps_of) {
            self.learns_the_map(taps).unwrap_or_else(left);
        }
    }

    fn learns_the_map(&self, taps: [u32; 2]) -> Result<(), &'static str> {
        let views = self.view_read(DEPTH).zip(self.view_read(FIRST_LEVEL));
        let (read, written) = views.ok_or("one of the views of the title's map is not there")?;
        let copies = copy_seen(&read).zip(copy_seen(&written));
        let (depth, map) = copies.ok_or("one of the views of the title's map is not of a texture")?;
        let desc = unsafe { map.texture.GetDesc() };
        let levels = u32::from(desc.MipLevels);
        if !plain_map(&desc) || !(1..=MOST_LEVELS).contains(&levels) || !of_the_first_level(&written) {
            return Err("the title's map is not one that can be made again");
        }
        let sizes = Sizes { depth: depth.size(), map: map.size(), taps, levels };
        if !self.told_these_sides(&sizes) {
            return Err("the title does not read its whole depth");
        }
        let pass = pass().ok_or("its passes are not made")?;
        let frame = crate::submission::frame::current();
        let mut known = lock(&KNOWN);
        if let Some(same) = known.iter_mut().find(|known| known.is_of(&depth, &map, sizes)) {
            same.frame = frame;
            return Ok(());
        }
        known.retain(|known| known.is_recent(frame) && known.textures().is_some());
        if known.len() == MAPS {
            return Err("the title makes more maps than are followed");
        }
        let set = pass.next_set();
        if pass.sees(set, |at| made_at(&read, at), &map.texture, levels).as_ref() != Some(&depth.texture) {
            return Err("the title reads its depth through another texture");
        }
        pass.keeps_that_set();
        known.push(Known { depth: Arc::downgrade(&depth), map: Arc::downgrade(&map), sizes, set, frame });
        Ok(())
    }

    fn told_these_sides(&self, sizes: &Sizes) -> bool {
        let Some(Root::Constants(words)) = self.roots_ref(true).get(SIDES) else { return false };
        let sides = [sizes.map, sizes.depth].concat();
        let inverse = |(&word, &side): (&u32, &u32)| (f32::from_bits(word) * side as f32 - 1.0).abs() < 1e-5;
        words.len() >= sides.len() && words.iter().zip(&sides).all(inverse)
    }

    pub(crate) fn depth_map_at_close(&mut self, list: &HostList) {
        static TURNS: Turns = Turns::of(SWITCH);
        if std::mem::take(&mut self.depth_map.due) && TURNS.on() {
            self.depth_map_again(list).unwrap_or_else(left);
        }
    }

    pub(crate) fn depth_map_again(&mut self, list: &HostList) -> Result<(), &'static str> {
        let drawn_onto = |depth: &_| list.last_use(depth) == Some(DEPTH_WRITE) || !list.stated_of(depth).is_empty();
        let Found { depth, map, sizes, set } = found(drawn_onto)?;
        let every = |texture: &HostTexture| 0..texture.shape().iter().product();
        if every(&depth).any(|at| list.layout_for_copy(&depth, at) != LAYOUT_DEPTH_STENCIL_WRITE) {
            return Err("the depth of the map is not where it is drawn");
        }
        if every(&map).any(|at| list.layout_here(&map, at) != MADE_IN) {
            return Err("the title's map is not where it is read");
        }
        let pass = pass().ok_or("its passes are not made")?;
        crate::diag::card_time::own(list, "the title's map of depths, made again");
        list.keep(&depth.texture);
        list.keep(&map.texture);
        let around = Around { depth: depth.texture.clone(), map: map.texture.clone() };
        list.list.call(move |list| pass.record(list, set, sizes, &around));
        list.stated(&map, WHOLE, MADE_IN, Said { taken: false, written: true });
        self.after_foreign(list);
        MADE.fetch_add(1, Relaxed);
        Ok(())
    }
}

fn of_the_first_level(written: &View) -> bool {
    match written {
        View::Unordered(_, _, None) => true,
        View::Unordered(_, _, Some(words)) => words[2] == 0,
        _ => false,
    }
}

#[cfg(test)]
pub(crate) mod for_test {
    use super::{Mutex, Sizes, lock, tests};

    static MAKERS: Mutex<Vec<(u64, [u32; 2])>> = Mutex::new(Vec::new());

    pub(crate) fn makes(program: &str, taps: [u32; 2]) {
        lock(&MAKERS).push((u64::from_str_radix(program, 16).expect("the hash of a program"), taps));
    }

    pub(super) fn taps_of(program: u64) -> Option<[u32; 2]> {
        lock(&MAKERS).iter().find(|(maker, _)| *maker == program).map(|&(_, taps)| taps)
    }

    pub(crate) fn map_of(texels: &[f32], [depth, map, taps]: [[u32; 2]; 3], levels: u32) -> Vec<f32> {
        tests::as_the_title_makes_it(&Sizes { depth, map, taps, levels }, texels).concat()
    }
}

pub(crate) fn report() {
    if !on() {
        return;
    }
    static SINCE: AtomicU64 = AtomicU64::new(0);
    let now = crate::submission::frame::current();
    let frames = now.saturating_sub(SINCE.swap(now, Relaxed)).max(1) as f64;
    let made = MADE.swap(0, Relaxed) as f64 / frames;
    let left = std::mem::take(&mut *lock(&LEFT));
    tracing::info!(as_the_title_made_it = ?left, "the map of depths made again ({SWITCH}): {made:.2} a frame");
}
