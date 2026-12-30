// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicUsize,
    Ordering::{Acquire, Release},
};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;

use super::title_has;

mod counted;
mod kept;
mod near;
mod sizes;
#[cfg(test)]
mod tests;
mod views;

use counted::Counted;
use kept::{Fate, Kept};
use sizes::{Met, Objects};
use views::{Asked, Held, KINDS, LAMP_SHADOWS, MIRROR, NO_VIEW, PICTURE, REFLECTION, SUN_SHADOWS, Views};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SMALL_OBJECTS";
const VIEWS_SWITCH: &str = "COROQ_SMALL_OBJECTS_IN";
const MOST: f32 = 32.0;

struct Call {
    at: usize,
    bytes: [u8; 5],
    to: usize,
}

const PREPARED: Call = Call { at: 0xA1_C4DC, bytes: [0xE8, 0xBF, 0x0F, 0xA3, 0x04], to: 0x544_D4A0 };
const KEPT: [Call; 2] = [
    Call { at: 0x4F2_C86B, bytes: [0xE8, 0xF0, 0x11, 0x00, 0x00], to: 0x4F2_DA60 },
    Call { at: 0x4F2_C8AD, bytes: [0xE8, 0x6E, 0x1B, 0x00, 0x00], to: 0x4F2_E420 },
];

const BLOCKS: usize = 0x10;
const BLOCKS_OF_A_WALK: usize = 0x1D0;
const BIT_OF_A_BLOCK: usize = 0x718;

type Prepare = unsafe extern "system" fn();
type Keep = unsafe extern "system" fn(usize, usize, usize, u32, usize);

static TITLE: AtomicUsize = AtomicUsize::new(0);
static READY: AtomicBool = AtomicBool::new(false);
static ON: Turns = Turns::of(SWITCH);
static LEFT_OUT: Mutex<(f32, [bool; KINDS])> = Mutex::new((0.0, [false; KINDS]));
static PICTURES: AtomicU32 = AtomicU32::new(0);
static NOW: Mutex<Now> =
    Mutex::new(Now { on: false, held: Held::new(), views: NO_VIEW, met: [Met::NONE; KINDS], counted: Counted::new() });

struct Now {
    on: bool,
    held: Held,
    views: Views,
    met: [Met; KINDS],
    counted: Counted,
}

struct OfAThread {
    picture: u32,
    views: Views,
    met: [Met; KINDS],
}

thread_local! {
    static OF_A_THREAD: RefCell<OfAThread> =
        const { RefCell::new(OfAThread { picture: 0, views: NO_VIEW, met: [Met::NONE; KINDS] }) };
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe extern "system" fn prepared() {
    let base = TITLE.load(Acquire);
    let original: Prepare = unsafe { std::mem::transmute(base + PREPARED.to) };
    unsafe { original() };
    if !READY.load(Acquire) {
        return;
    }
    let ((under, kinds), on) = (*held(&LEFT_OUT), ON.on());
    let shown = coroq_hle::dlss::output_size()[1];
    let asked = Asked { under: if on { under } else { 0.0 }, kinds, shown };
    let points = unsafe { super::sun_shadows::points(base) };
    let mut now = held(&NOW);
    now.on = on && under > 0.0;
    now.views = unsafe { now.held.views(base, &asked, points) };
    near::picture(&now.views);
    PICTURES.store(PICTURES.load(Acquire).wrapping_add(1), Release);
}

impl OfAThread {
    fn follow(&mut self, picture: u32) {
        if self.picture == picture {
            return;
        }
        let mut now = held(&NOW);
        now.met.iter_mut().zip(std::mem::replace(&mut self.met, [Met::NONE; KINDS])).for_each(|(all, one)| *all += one);
        (self.picture, self.views) = (picture, now.views);
    }

    unsafe fn look(&mut self, walked: usize, arrays: usize, count: u32) {
        let objects = unsafe { Objects::of(walked, arrays, count) };
        for bit in unsafe { bits(walked) } {
            if let Some(view) = self.views.get(bit).and_then(Option::as_ref) {
                self.met[view.kind] += unsafe { objects.look(bit, view) };
            }
        }
    }
}

unsafe fn bits(walked: usize) -> impl Iterator<Item = usize> {
    let blocks = unsafe { ((walked + BLOCKS_OF_A_WALK) as *const u32).read() } as usize;
    (0..blocks).map(move |k| {
        let block = unsafe { ((walked + BLOCKS + 8 * k) as *const usize).read() };
        usize::from(unsafe { ((block + BIT_OF_A_BLOCK) as *const u8).read() })
    })
}

unsafe extern "system" fn keep<const WHICH: usize>(walked: usize, list: usize, arrays: usize, count: u32, with: usize) {
    let before = near::looks().then(|| unsafe {
        let objects = Objects::of(walked, arrays, count);
        (kept::how_many(list), objects.away().collect::<Vec<_>>(), objects)
    });
    if READY.load(Acquire) {
        OF_A_THREAD.with_borrow_mut(|thread| {
            thread.follow(PICTURES.load(Acquire));
            unsafe { thread.look(walked, arrays, count) };
        });
    }
    let original: Keep = unsafe { std::mem::transmute(TITLE.load(Acquire) + KEPT[WHICH].to) };
    unsafe { original(walked, list, arrays, count, with) };
    if let Some((before, away, objects)) = before {
        let numbers = unsafe { ((arrays + kept::NUMBERS) as *const usize).read() };
        let kept = Kept { list, before, numbers, objects: with, apart: WHICH == 0 };
        let seen_by = unsafe { bits(walked) }.filter(|bit| *bit < 64).fold(0, |all, bit| all | 1 << bit);
        let away_now: Vec<_> = unsafe { objects.away() }.collect();
        near::look(&objects, seen_by, |k, bit| match [away[k], away_now[k]].map(|away| away >> bit & 1 == 1) {
            [true, _] => Fate::Away,
            [false, true] => Fate::LeftOutByUs,
            [false, false] => unsafe { kept.fate(k, bit) },
        });
    }
}

pub(super) fn drawn(objects: usize) {
    if !READY.load(Acquire) {
        return;
    }
    let mut now = held(&NOW);
    let Now { on, views, met, counted, .. } = &mut *now;
    let met = std::mem::replace(met, [Met::NONE; KINDS]);
    if let Some(line) = counted.picture(Instant::now(), usize::from(*on), objects, &met, views) {
        tracing::info!("small objects: a picture {line}");
    }
}

unsafe fn place(base: usize) -> Result<(), String> {
    let calls = [&PREPARED, &KEPT[0], &KEPT[1]];
    unsafe { title_has(base, &calls.map(|call| (call.at, &call.bytes[..])))? };
    let ours: [*const (); 3] = [prepared as _, keep::<0> as _, keep::<1> as _];
    TITLE.store(base, Release);
    for (Call { at, bytes, .. }, ours) in calls.into_iter().zip(ours) {
        unsafe { coroq_loader::call_site(base + at, bytes, ours as usize) }.map_err(|e| format!("title+{at:#x}: {e}"))?;
    }
    READY.store(true, Release);
    Ok(())
}

fn under(asked: Option<&str>) -> Result<Option<f32>, String> {
    let Some(asked) = asked else { return Ok(None) };
    match asked.trim().to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => Ok(None),
        "count" => Ok(Some(0.0)),
        pixels => match pixels.parse::<f32>() {
            Ok(pixels) if pixels > 0.0 && pixels <= MOST => Ok(Some(pixels)),
            _ => Err(format!("{SWITCH}={asked} is neither count nor a number of pixels up to {MOST}")),
        },
    }
}

fn kinds(asked: Option<&str>) -> Result<[bool; KINDS], String> {
    const KNOWN: [usize; 5] = [PICTURE, SUN_SHADOWS, LAMP_SHADOWS, REFLECTION, MIRROR];
    let mut kinds = [false; KINDS];
    let Some(asked) = asked else {
        KNOWN.into_iter().for_each(|kind| kinds[kind] = true);
        return Ok(kinds);
    };
    for one in asked.split(',').map(str::trim) {
        let kind = KNOWN.into_iter().find(|&kind| counted::name(kind).eq_ignore_ascii_case(one));
        kinds[kind.ok_or_else(|| format!("{VIEWS_SWITCH}={asked}: no such view as {one}"))?] = true;
    }
    Ok(kinds)
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "the title draws every object it finds";
    let [pixels, views, near] = [SWITCH, VIEWS_SWITCH, near::SWITCH].map(|switch| std::env::var(switch).ok());
    let asked = under(pixels.as_deref())
        .and_then(|under| Ok((under, near::within(near.as_deref())?, kinds(views.as_deref())?)));
    let (under, within, kinds) = match asked {
        Ok((None, None, _)) => return,
        Ok((under, within, kinds)) => (under.unwrap_or(0.0), within, kinds),
        Err(why) => return tracing::warn!("small objects: {why}: {AS_BEFORE}"),
    };
    let how = format!("{SWITCH}={}", pixels.as_deref().unwrap_or("count"));
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) {
        tracing::warn!("small objects: not known for this build: {AS_BEFORE} ({how})");
        return;
    }
    *held(&LEFT_OUT) = (under, kinds);
    near::ask(within.unwrap_or(0.0));
    if let Some(metres) = within {
        tracing::info!("objects near the camera: those within {metres} m, once a second, when they change ({})", near::SWITCH);
    }
    match unsafe { place(base) } {
        Ok(()) if under == 0.0 => tracing::info!("small objects: counted in each view, all of them drawn ({how})"),
        Ok(()) => {
            let names = (0..KINDS).filter(|&kind| kinds[kind]).map(counted::name).collect::<Vec<_>>().join(", ");
            tracing::info!(
                "small objects: those under {under} pixels of a view are left out of it ({names}; {VIEWS_SWITCH}), and those \
                 under one pixel of the screen, at most, out of the picture and the mirrors ({how})"
            );
        }
        Err(why) => tracing::warn!("small objects: {why}: {AS_BEFORE} ({how})"),
    }
}
