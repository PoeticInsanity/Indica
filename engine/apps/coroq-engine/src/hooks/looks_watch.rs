// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::Write;
use std::ops::Range;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use coroq_loader::callhook::{self, Regs};

use super::trees::read_into;
use super::{rain, title_has};

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_SKY_WATCH";

const APPLIED_AT: usize = 0x49_4CA9;
const APPLIES: usize = 0x52A_99C0;
const VALUES: usize = 0xAB4_8D40;
const DRAWN: usize = 0xAB4_A400;
const KNOWN: usize = 0xAB4_6930;
const UNDER_WAY: [(usize, usize); 2] = [(0xAB4_7F60, 0xAB4_7F68), (0xAB4_7F70, 0xAB4_7F78)];

const TIME_OF_DAY: usize = 0xAB5_CDD0;

const CODE: [(usize, &[u8]); 6] = [
    (0x5D_CCBE, &[0x8B, 0x15, 0xCC, 0x94, 0x56, 0x0A, 0x8B, 0x05, 0xCA, 0x94, 0x56, 0x0A, 0xC5, 0xFA, 0x10, 0x05, 0xC6, 0x94, 0x56, 0x0A]),
    (0x49_4CB8, &[0x66, 0x89, 0x35, 0xA9, 0x32, 0x6B, 0x0A, 0x66, 0x89, 0x35, 0xB2, 0x32, 0x6B, 0x0A]),
    (0x52A_98CF, &[0x48, 0x8B, 0x15, 0x8A, 0xE6, 0x89, 0x05]),
    (0x52A_997E, &[0x48, 0x8B, 0x0D, 0xEB, 0xE5, 0x89, 0x05]),
    (0x52A_9E1E, &[0x4C, 0x8B, 0x15, 0x0B, 0xCB, 0x89, 0x05]),
    (
        0x22_9B04,
        &[
            0x48, 0x8D, 0x0D, 0xF5, 0x08, 0x92, 0x0A, 0x48, 0x8D, 0x15, 0x2E, 0xF2, 0x91, 0x0A, 0x41, 0xB8, 0xC0, 0x16, 0x00,
            0x00,
        ],
    ),
];

const LIGHT: Range<usize> = 0..4;
const AIR: Range<usize> = 0x17F..0x1AA;
const FOLLOWED: usize = LIGHT.end - LIGHT.start + AIR.end - AIR.start;

const APART: f32 = 0.25;
const LEAST: f32 = 1e-3;
const MOST_SAID: u32 = 10;
const UNMODIFIED: i32 = -1;
const EVERY: Duration = Duration::from_secs(10);
const AROUND: usize = 4;

type Values = [f32; FOLLOWED];
type Places = u64;

const _: () = assert!(FOLLOWED <= Places::BITS as usize);

#[repr(C)]
struct Queued {
    effect: *const Effect,
    weight: f32,
    order: i32,
    area: [i32; 2],
}

#[repr(C)]
struct Effect {
    kind: u32,
    count: u32,
    sets: *const Set,
    unread: [u64; 3],
    inside: *const Inside,
    inside_count: u16,
    padding: [u16; 3],
    name: u32,
    others: [u32; 6],
    modifier: i32,
}

#[repr(C)]
struct Set {
    rank: i32,
    to: [f32; 2],
}

#[repr(C)]
struct Inside {
    effect: u32,
    weight: f32,
    unread: [u32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    name: u32,
    weight: f32,
    sets: Places,
    modified: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Weather {
    from: i32,
    to: i32,
    mix: f32,
    forced: i32,
    held: i32,
    time: [i32; 3],
}

struct Image {
    base: Values,
    weather: Weather,
    effects: Vec<Seen>,
}

struct Watch {
    images: u64,
    images_told: u64,
    said: u64,
    left: u32,
    spent: Duration,
    told_at: Option<Instant>,
    drawn: Option<Values>,
    around: [Image; AROUND],
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

fn rank(place: usize) -> usize {
    let light = LIGHT.end - LIGHT.start;
    if place < light { LIGHT.start + place } else { AIR.start + place - light }
}

fn place(at: i32) -> Places {
    let place = (0..FOLLOWED).find(|&place| usize::try_from(at) == Ok(rank(place)));
    place.map_or(0, |place| 1 << place)
}

fn apart(was: f32, now: f32) -> bool {
    if was.is_finite() && now.is_finite() {
        (now - was).abs() > (APART * was.abs().max(now.abs())).max(LEAST)
    } else {
        was.to_bits() != now.to_bits()
    }
}

fn changes(was: &Values, now: &Values) -> String {
    let mut out = String::new();
    for (place, (was, now)) in was.iter().zip(now).enumerate().filter(|(_, (was, now))| apart(**was, **now)) {
        let _ = write!(out, "{}{:#x} {was} -> {now}", if out.is_empty() { "" } else { ", " }, rank(place));
    }
    if out.is_empty() { "none".to_owned() } else { out }
}

fn listed(effects: &[Seen]) -> String {
    if effects.is_empty() {
        return "none".to_owned();
    }
    let one = |seen: &Seen| match seen.sets {
        0 => format!("{:#010x} at {:.2}", seen.name, seen.weight),
        sets => {
            let modified = if seen.modified { ", modified" } else { "" };
            format!("{:#010x} at {:.2} (sets {} of them{modified})", seen.name, seen.weight, sets.count_ones())
        }
    };
    effects.iter().map(one).collect::<Vec<_>>().join(", ")
}

fn that_set(effects: &[Seen], places: Places) -> impl Iterator<Item = &Seen> {
    effects.iter().filter(move |seen| seen.sets & places != 0)
}

fn count_as_much(was: &[Seen], now: &[Seen], places: Places) -> bool {
    let as_much = |was: &Seen, now: &Seen| !apart(was.weight, now.weight) && !apart(1.0 - was.weight, 1.0 - now.weight);
    let (mut was, mut now) = (that_set(was, places), that_set(now, places));
    loop {
        match (was.next(), now.next()) {
            (None, None) => return true,
            (Some(was), Some(now)) if was.name == now.name && as_much(was, now) => {}
            _ => return false,
        }
    }
}

impl Image {
    const fn new() -> Self {
        let weather = Weather { from: 0, to: 0, mix: 0.0, forced: 0, held: 0, time: [0; 3] };
        Image { base: [0.0; FOLLOWED], weather, effects: Vec::new() }
    }
}

impl Weather {
    fn told(&self) -> String {
        let [hour, minute, second] = self.time;
        format!(
            "{} to {} at {}, forced {}, held {}, {hour:02}:{minute:02}:{second:02}",
            sky(self.from),
            sky(self.to),
            self.mix,
            self.forced,
            self.held
        )
    }
}

fn sky(weather: i32) -> String {
    let (base, mut types, mut sky) = (BASE.load(Ordering::Acquire), [0; 8], [0; 4]);
    let known = base != 0
        && read_into(base + rain::WEATHER_TYPES_PTR, &mut types)
        && usize::try_from(weather).is_ok_and(|weather| {
            let types = usize::from_le_bytes(types);
            types != 0 && read_into(types + weather * rain::TYPE_STRIDE + rain::TYPE_ATMOSPHERE, &mut sky)
        });
    if known { format!("#{weather} (sky {:#010x})", u32::from_le_bytes(sky)) } else { format!("#{weather}") }
}

impl Watch {
    const fn new() -> Self {
        Watch {
            images: 0,
            images_told: 0,
            said: 0,
            left: MOST_SAID,
            spent: Duration::ZERO,
            told_at: None,
            drawn: None,
            around: [const { Image::new() }; AROUND],
        }
    }

    fn cause(&self, was: &Values, now: &Values) -> &'static str {
        let changed = |place: &usize| apart(was[*place], now[*place]);
        let places: Places = (0..FOLLOWED).filter(changed).map(|place| 1 << place).sum();
        let steps = || self.around.iter().zip(&self.around[1..]);
        let same_base = (0..FOLLOWED).filter(changed).all(|place| steps().all(|(was, now)| !apart(was.base[place], now.base[place])));
        let same_effects = steps().all(|(was, now)| count_as_much(&was.effects, &now.effects, places));
        match (same_base, same_effects) {
            (false, false) => "the title's weather and hour gave others, and the title's effects that set them are others too",
            (false, true) => "the title's weather and hour gave others",
            (true, false) => "the title's effects that set them are others",
            (true, true) if self.around.iter().flat_map(|image| that_set(&image.effects, places)).any(|seen| seen.modified) => {
                "the title's effects that set them are the same, but the title itself changes how much one of them counts"
            }
            (true, true) => "neither the title's weather and hour nor its effects account for it",
        }
    }

    fn image(&mut self, drawn: Values, fill: impl FnOnce(&mut Image)) -> Option<String> {
        self.images += 1;
        self.around.rotate_left(1);
        let newest = &mut self.around[AROUND - 1];
        newest.effects.clear();
        fill(newest);
        let was = self.drawn.replace(drawn).filter(|_| self.images > AROUND as u64);
        was.filter(|was| was.iter().zip(&drawn).any(|(&was, &now)| apart(was, now))).and_then(|was| {
            self.said += 1;
            self.left = self.left.checked_sub(1)?;
            let [first, .., last] = &self.around;
            Some(format!(
                "image {} of the title's look: values of the light and of the air are others at once: {}; {}; before any effect: {}; \
                 its weather: {}; {before} images before: {}; effects under way: {}; {before} images before: {}",
                self.images - 1,
                changes(&was, &drawn),
                self.cause(&was, &drawn),
                changes(&first.base, &last.base),
                last.weather.told(),
                first.weather.told(),
                listed(&last.effects),
                listed(&first.effects),
                before = AROUND - 1
            ))
        })
    }

    fn line(&mut self) -> String {
        let images = self.images - std::mem::replace(&mut self.images_told, self.images);
        self.left = MOST_SAID;
        let each = std::mem::take(&mut self.spent).as_secs_f64() * 1e6 / images.max(1) as f64;
        let [.., before, last] = &self.around;
        let light: Vec<String> = last.base[..LIGHT.end].iter().map(f32::to_string).collect();
        let of_effects = self.drawn.map_or_else(String::new, |drawn| changes(&before.base, &drawn));
        format!(
            "{images} images of the title's look since the last line, {each:.1} us of the processor each; the light {}; its weather: \
             {}; changed by effects: {of_effects}; effects under way: {}; {} changes at once since the start",
            light.join(" "),
            last.weather.told(),
            listed(&last.effects),
            self.said
        )
    }
}

unsafe fn values(at: usize) -> Values {
    std::array::from_fn(|place| unsafe { (at as *const f32).add(rank(place)).read() })
}

unsafe fn weather(base: usize) -> Weather {
    let whole = |rva: usize| unsafe { ((base + rva) as *const i32).read() };
    Weather {
        from: whole(rain::PREV_TYPE_IDX),
        to: whole(rain::NEXT_TYPE_IDX),
        mix: f32::from_bits(whole(rain::INTERP) as u32),
        forced: whole(rain::FORCE_TYPE_IDX),
        held: whole(rain::OVERRIDE_TYPE_IDX),
        time: std::array::from_fn(|n| whole(TIME_OF_DAY + 4 * n)),
    }
}

unsafe fn sets(effect: *const Effect) -> Places {
    let (sets, count) = unsafe { ((*effect).sets, (*effect).count as usize) };
    (0..count).fold(0, |places, n| places | place(unsafe { (*sets.add(n)).rank }))
}

unsafe fn seen(queued: &Queued, known: *const *const Effect) -> Option<Seen> {
    let effect = queued.effect;
    if effect.is_null() || queued.weight <= 0.0 {
        return None;
    }
    let (inside, count) = unsafe { ((*effect).inside, usize::from((*effect).inside_count)) };
    let whole = unsafe { (*effect).modifier } != UNMODIFIED;
    let mut seen = Seen { name: unsafe { (*effect).name }, weight: queued.weight, sets: unsafe { sets(effect) }, modified: false };
    seen.modified = whole && seen.sets > 0;
    for one in (0..count).map(|n| unsafe { &*inside.add(n) }).filter(|one| one.weight > 0.0) {
        let other = unsafe { *known.add(one.effect as usize) };
        if !other.is_null() {
            let more = unsafe { sets(other) };
            seen.sets |= more;
            seen.modified |= more > 0 && (whole || unsafe { (*other).modifier } != UNMODIFIED);
        }
    }
    Some(seen)
}

unsafe fn under_way(base: usize, into: &mut Vec<Seen>) {
    let known = unsafe { *((base + KNOWN) as *const *const *const Effect) };
    for (list, count) in UNDER_WAY {
        let (list, count) = unsafe { (*((base + list) as *const *const Queued), *((base + count) as *const u16)) };
        into.extend((0..usize::from(count)).filter_map(|n| unsafe { seen(&*list.add(n), known) }));
    }
}

unsafe fn look(base: usize) -> Vec<String> {
    let begun = Instant::now();
    let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let drawn = unsafe { values(base + DRAWN) };
    let said = watch.image(drawn, |image| unsafe {
        image.base = values(base + VALUES);
        image.weather = weather(base);
        under_way(base, &mut image.effects);
    });
    let mut lines: Vec<String> = said.into_iter().collect();
    watch.spent += begun.elapsed();
    if watch.told_at.is_none_or(|told| begun - told >= EVERY) {
        watch.told_at = Some(begun);
        lines.push(watch.line());
    }
    lines
}

unsafe extern "C" fn applying(_regs: *mut Regs) {
    for line in unsafe { look(BASE.load(Ordering::Acquire)) } {
        tracing::info!("sky watch: {line}");
    }
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    let on = std::env::var(SWITCH).is_ok_and(|asked| matches!(asked.trim(), "1" | "on" | "true"));
    let known = blake3_hex.eq_ignore_ascii_case(IMAGE);
    if known {
        coroq_hle::diag::title_hour_is_at(base + TIME_OF_DAY);
    }
    if !on || !known {
        tracing::info!(on, "sky watch: the title's own look is not looked at ({SWITCH}=1)");
        return;
    }
    placed(base);
}

fn placed(base: usize) {
    BASE.store(base, Ordering::Release);
    let told = unsafe { title_has(base, &CODE) }
        .and_then(|()| unsafe { callhook::redirect_call(base + APPLIED_AT, base + APPLIES, applying) }.map_err(|e| e.to_string()));
    match told {
        Ok(()) => tracing::info!("sky watch: the values of the title's own look and its effects under way are read in every image"),
        Err(why) => tracing::warn!("sky watch: the title's own look is not looked at: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::title_image;
    use super::*;

    const RAYLEIGH: usize = 4 + 0x18B - 0x17F;
    const OF_THE_AIR: Places = 0b111 << RAYLEIGH;
    const OF_THE_FOG: Places = 1 << (FOLLOWED - 1);

    fn clear() -> Values {
        let mut values = [1.0; FOLLOWED];
        values[RAYLEIGH..RAYLEIGH + 3].copy_from_slice(&[0.1601, 0.3741, 0.9134]);
        values
    }

    fn red() -> Values {
        let mut values = clear();
        values[RAYLEIGH + 1..RAYLEIGH + 3].copy_from_slice(&[0.0, 0.01]);
        values
    }

    fn one(name: u32, weight: f32, sets: Places) -> Seen {
        Seen { name, weight, sets, modified: false }
    }

    fn next(watch: &mut Watch, drawn: Values, base: Values, effects: &[Seen]) -> Option<String> {
        watch.image(drawn, |image| {
            image.base = base;
            image.effects.extend_from_slice(effects);
        })
    }

    fn at_noon(effects: &[Seen]) -> Watch {
        let mut watch = Watch::new();
        for _ in 0..4 {
            assert_eq!(next(&mut watch, clear(), clear(), effects), None);
        }
        watch
    }

    #[test]
    fn an_effect_that_turns_the_sky_red_is_named() {
        let room = one(0x11, 0.5, 0);
        let mut watch = at_noon(&[room]);
        assert_eq!(next(&mut watch, clear(), clear(), &[room, one(0xABCD, 1.0, OF_THE_AIR)]), None);
        let said = next(&mut watch, red(), clear(), &[room, one(0xABCD, 1.0, OF_THE_AIR)]).expect("a line");
        assert!(said.contains("0x18c 0.3741 -> 0, 0x18d 0.9134 -> 0.01"), "{said}");
        assert!(said.contains("the title's effects that set them are others; before any effect: none"), "{said}");
        assert!(said.contains("effects under way: 0x00000011 at 0.50, 0x0000abcd at 1.00 (sets 3 of them)"), "{said}");
        assert!(said.ends_with("3 images before: 0x00000011 at 0.50"), "{said}");
        assert_eq!(next(&mut watch, red(), clear(), &[room]), None, "once");
    }

    #[test]
    fn weather_that_turns_the_sky_red_is_told_from_an_effect() {
        let mut watch = at_noon(&[]);
        assert_eq!(next(&mut watch, clear(), red(), &[]), None);
        let said = next(&mut watch, red(), red(), &[]).expect("a line");
        assert!(said.contains("the title's weather and hour gave others; before any effect: 0x18c 0.3741 -> 0"), "{said}");
        assert!(said.contains("at 0, forced 0, held 0, 00:00:00; 3 images before: #0"), "{said}");
    }

    #[test]
    fn weather_forced_a_little_before_or_after_the_title_draws_with_it_is_still_the_cause() {
        for late in 0..3 {
            let mut watch = at_noon(&[]);
            for _ in 0..late {
                assert_eq!(next(&mut watch, clear(), red(), &[]), None);
            }
            let said = next(&mut watch, red(), red(), &[]).expect("a line");
            assert!(said.contains("the title's weather and hour gave others; "), "{late}: {said}");
        }
    }

    #[test]
    fn weather_that_changes_other_values_does_not_account_for_a_red_sky() {
        let mut watch = at_noon(&[]);
        let mut fog = clear();
        fog[FOLLOWED - 1] = 0.3;
        assert_eq!(next(&mut watch, clear(), fog, &[]), None);
        let said = next(&mut watch, red(), fog, &[]).expect("a line");
        assert!(said.contains("neither the title's weather and hour nor its effects account for it; before any effect: 0x1a9 1 -> 0.3"), "{said}");
    }

    #[test]
    fn a_red_sky_that_nothing_of_the_title_gives_is_said_so() {
        let mut watch = at_noon(&[one(0x11, 0.5, 0)]);
        assert_eq!(next(&mut watch, clear(), clear(), &[one(0x22, 1.0, 0)]), None);
        let said = next(&mut watch, red(), clear(), &[one(0x22, 1.0, 0)]).expect("a line");
        assert!(said.contains("neither the title's weather and hour nor its effects account for it"), "{said}");
    }

    #[test]
    fn an_effect_that_the_title_makes_count_more_is_not_left_out() {
        let stealth = Seen { modified: true, ..one(0x33, 1.0, OF_THE_AIR) };
        let mut watch = at_noon(&[stealth]);
        let said = next(&mut watch, red(), clear(), &[stealth]).expect("a line");
        assert!(said.contains("the title itself changes how much one of them counts"), "{said}");
        assert!(said.contains("0x00000033 at 1.00 (sets 3 of them, modified)"), "{said}");
    }

    #[test]
    fn an_effect_accounts_for_what_it_sets_alone_and_when_its_weight_moves_enough() {
        let cause = |sets: Places, weights: [f32; 2]| {
            let mut watch = at_noon(&[one(0x55, weights[0], sets)]);
            next(&mut watch, red(), clear(), &[one(0x55, weights[1], sets)]).expect("a line")
        };
        let neither = "neither the title's weather and hour nor its effects account for it";
        let effects = "the title's effects that set them are others; ";
        for (sets, weights, told) in [
            (OF_THE_AIR, [0.5, 0.51], neither),
            (OF_THE_FOG, [0.5, 0.51], neither),
            (OF_THE_FOG, [0.0, 1.0], neither),
            (OF_THE_AIR, [0.0, 1.0], effects),
            (OF_THE_AIR | OF_THE_FOG, [0.05, 0.1], effects),
            (OF_THE_AIR, [0.8, 0.95], effects),
        ] {
            let said = cause(sets, weights);
            assert!(said.contains(told), "{sets:#x} {weights:?}: {said}");
        }
        let elsewhere = Seen { modified: true, ..one(0x66, 1.0, OF_THE_FOG) };
        let said = next(&mut at_noon(&[elsewhere]), red(), clear(), &[elsewhere]).expect("a line");
        assert!(said.contains(neither), "{said}");
    }

    #[test]
    fn weather_and_an_effect_that_change_together_are_both_said() {
        let mut watch = at_noon(&[]);
        assert_eq!(next(&mut watch, clear(), red(), &[one(0x44, 1.0, OF_THE_AIR)]), None);
        let said = next(&mut watch, red(), red(), &[one(0x44, 1.0, OF_THE_AIR)]).expect("a line");
        assert!(said.contains("weather and hour gave others, and the title's effects that set them are others too"), "{said}");
    }

    #[test]
    fn a_day_that_goes_by_says_nothing_and_flashes_do_not_fill_the_log() {
        let mut watch = at_noon(&[]);
        let mut air = clear();
        for _ in 0..200 {
            air = air.map(|x| x * 0.98);
            assert_eq!(next(&mut watch, air, air, &[]), None);
        }
        let said = (0..100).filter_map(|n| next(&mut watch, if n % 2 == 0 { red() } else { clear() }, clear(), &[])).count();
        assert_eq!(said, MOST_SAID as usize);
        assert!(watch.line().contains("100 changes at once"), "{}", watch.line());
        assert!(next(&mut watch, red(), clear(), &[]).is_some(), "each line of the whole gives room again");
    }

    fn set(rank: i32) -> Set {
        Set { rank, to: [0.0; 2] }
    }

    fn effect(name: u32, sets: &[Set], inside: &[Inside]) -> Effect {
        Effect {
            kind: 0,
            count: sets.len() as u32,
            sets: sets.as_ptr(),
            unread: [0; 3],
            inside: inside.as_ptr(),
            inside_count: inside.len() as u16,
            padding: [0; 3],
            name,
            others: [0; 6],
            modifier: UNMODIFIED,
        }
    }

    unsafe extern "system" fn sets_the_sky_red(table: u32) {
        let base = BASE.load(Ordering::Acquire);
        let queued = unsafe { *((base + UNDER_WAY[0].1) as *const u16) };
        if table == 0 && queued > 0 {
            unsafe { ((base + VALUES) as *mut f32).add(0x18C).write(0.0) };
        }
    }

    #[test]
    fn the_titles_own_code_calls_it_before_it_applies_its_effects() {
        let code: Vec<(usize, usize)> = CODE.iter().map(|&(rva, bytes)| (rva, bytes.len())).chain([(0x49_4CA0, 0x2C)]).collect();
        let data = [KNOWN, UNDER_WAY[0].0, VALUES, VALUES + 0x6A4, DRAWN, DRAWN + 0x6A4, TIME_OF_DAY, rain::WEATHER_TYPES_PTR];
        let data = [&data[..], &[rain::INTERP, rain::FORCE_TYPE_IDX, rain::OVERRIDE_TYPE_IDX]].concat();
        let Some(base) = title_image::with_code(&code, &data) else { return };
        title_image::jump(base + APPLIES, sets_the_sky_red as *const () as usize);
        placed(base);
        let of_air = [set(0x18C)];
        let red = effect(0xABCD, &of_air, &[]);
        let known = [&raw const red];
        let queue = [Queued { effect: &red, weight: 1.0, order: 0, area: [-1; 2] }];
        let skies: [[u32; rain::TYPE_STRIDE / 4]; 2] = [[0xA; rain::TYPE_STRIDE / 4], [0xB; rain::TYPE_STRIDE / 4]];
        title_image::write(base + rain::WEATHER_TYPES_PTR, &(skies.as_ptr() as usize).to_le_bytes());
        title_image::write(base + rain::NEXT_TYPE_IDX, &1i32.to_le_bytes());
        title_image::write(base + rain::INTERP, &0.5f32.to_le_bytes());
        title_image::write(base + TIME_OF_DAY, &14i32.to_le_bytes());
        title_image::write(base + KNOWN, &(known.as_ptr() as usize).to_le_bytes());
        title_image::write(base + UNDER_WAY[0].0, &(queue.as_ptr() as usize).to_le_bytes());
        let title: unsafe extern "system" fn() = unsafe { std::mem::transmute(base + 0x49_4CA0) };
        for image in 0..6 {
            let values = unsafe { std::slice::from_raw_parts_mut((base + VALUES) as *mut f32, 0x1AA) };
            values.fill(1.0);
            title_image::write(base + UNDER_WAY[0].1, &u16::from(image >= 4).to_le_bytes());
            unsafe { title() };
            assert_eq!(unsafe { *((base + UNDER_WAY[0].1) as *const u16) }, 0, "the title emptied its queue");
            unsafe { std::slice::from_raw_parts_mut((base + DRAWN) as *mut f32, 0x1AA) }.copy_from_slice(values);
        }
        let watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!((watch.images, watch.said), (6, 1));
        let [.., before, last] = &watch.around;
        assert_eq!((before.effects.as_slice(), last.effects.as_slice()), (&[one(0xABCD, 1.0, place(0x18C))][..], &[one(0xABCD, 1.0, place(0x18C))][..]));
        assert_eq!(last.base, [1.0; FOLLOWED], "read before the title's effects");
        let told = "#0 (sky 0x0000000a) to #1 (sky 0x0000000b) at 0.5, forced 0, held 0, 14:00:00";
        assert_eq!(last.weather.told(), told);
    }

    #[test]
    fn the_queue_of_the_title_is_read_with_the_effects_inside_another() {
        let (of_air, of_light, other) = ([set(0x18B), set(0x18C), set(0x28F)], [set(3)], [set(0x28F), set(-1)]);
        let inside = [Inside { effect: 0, weight: 1.0, unread: [0; 2] }, Inside { effect: u32::MAX, weight: 0.0, unread: [0; 2] }];
        let (air, light, both) = (effect(1, &of_air, &[]), effect(2, &of_light, &[]), effect(3, &other, &inside));
        let known = [&raw const air, &raw const light];
        let both_of_air = place(0x18B) | place(0x18C);
        assert_eq!((both_of_air.count_ones(), place(0x28F), place(-1)), (2, 0, 0));
        let queued = |effect: *const Effect, weight| Queued { effect, weight, order: 0, area: [-1; 2] };
        let of = |queued: Queued| unsafe { seen(&queued, known.as_ptr()) };
        assert_eq!(of(queued(&air, 0.5)), Some(one(1, 0.5, both_of_air)));
        assert_eq!(of(queued(&light, 1.0)), Some(one(2, 1.0, place(3))));
        assert_eq!(of(queued(&both, 1.0)), Some(one(3, 1.0, both_of_air)), "one of its two is not there");
        let (as_it_goes, no_air) = (Effect { modifier: 7, ..effect(4, &of_air, &[]) }, Effect { modifier: 7, ..effect(5, &other, &[]) });
        assert_eq!(of(queued(&as_it_goes, 1.0)), Some(Seen { modified: true, ..one(4, 1.0, both_of_air) }));
        assert_eq!(of(queued(&no_air, 1.0)), Some(one(5, 1.0, 0)), "it sets none of them");
        let whole = Effect { modifier: 7, ..effect(6, &other, &inside) };
        assert_eq!(of(queued(&whole, 1.0)), Some(Seen { modified: true, ..one(6, 1.0, both_of_air) }));
        assert_eq!(of(queued(&air, 0.0)), None);
        assert_eq!(of(queued(std::ptr::null(), 1.0)), None);
        assert_eq!((size_of::<Queued>(), size_of::<Set>(), size_of::<Inside>()), (0x18, 0xC, 0x10));
        assert_eq!(std::mem::offset_of!(Effect, sets), 8);
        assert_eq!(std::mem::offset_of!(Effect, inside), 0x28);
        assert_eq!(std::mem::offset_of!(Effect, inside_count), 0x30);
        assert_eq!(std::mem::offset_of!(Effect, name), 0x38);
        assert_eq!(std::mem::offset_of!(Effect, modifier), 0x54);
    }

    #[test]
    fn the_title_reads_and_writes_them_there() {
        for (rva, bytes) in CODE {
            title_image::assert_holds(rva, bytes);
        }
        title_image::assert_holds(APPLIED_AT, &[0xE8, 0x12, 0x4D, 0xE1, 0x04]);
        title_image::assert_aims(&[
            (APPLIES, APPLIED_AT + 1, 0),
            (UNDER_WAY[0].1, 0x49_4CBB, 0),
            (UNDER_WAY[1].1, 0x49_4CC2, 0),
            (UNDER_WAY[0].0, 0x52A_98D2, 0),
            (UNDER_WAY[1].0, 0x52A_9981, 0),
            (KNOWN, 0x52A_9E21, 0),
            (DRAWN, 0x22_9B07, 0),
            (VALUES, 0x22_9B0E, 0),
            (rain::PREV_TYPE_IDX, 0x5D_CCC0, 0),
            (rain::NEXT_TYPE_IDX, 0x5D_CCC6, 0),
            (rain::INTERP, 0x5D_CCCE, 0),
            (TIME_OF_DAY, 0x5D_CC81, 0),
        ]);
    }
}
