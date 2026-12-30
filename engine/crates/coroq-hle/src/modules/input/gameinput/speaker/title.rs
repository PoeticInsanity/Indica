// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use coroq_game::hooks::{GuestFunction, PadMix, PadSpeaker, SpeakerGroup};

use super::super::title_mix::{self, Mixer, read};
use super::super::{hook_stop, pins};
use super::{Live, playing};

const BUSES: usize = 8;
const NO_GROUP: u32 = u32::MAX;

pub(super) struct Placed {
    pub base: usize,
    pub sites: PadSpeaker,
    mix: PadMix,
    group: AtomicU32,
    lines: [AtomicU64; BUSES],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Marked,
    Line { by_phone: bool },
    Scanner,
}

static PLACED: OnceLock<Placed> = OnceLock::new();

pub(super) fn placed() -> Option<&'static Placed> {
    PLACED.get()
}

fn placed_or_stop(site: &'static str) -> &'static Placed {
    PLACED.get().unwrap_or_else(|| hook_stop::unplaced(site))
}

pub(super) unsafe fn place(base: usize, sites: PadSpeaker, mix: PadMix) -> Result<(), String> {
    unsafe { check(base, &sites) }?;
    if PLACED.set(Placed::new(base, sites, mix)).is_err() {
        return Err("placed twice".into());
    }
    unsafe { title_mix::place(base, mix) }?;
    let hooks = [
        (sites.group.call, group_made as *const () as usize),
        (sites.route.call, routed as *const () as usize),
        (sites.lines.call, line_given as *const () as usize),
    ];
    for (call, hook) in hooks {
        unsafe { coroq_loader::call_site(base + call.rva, &call.bytes, hook) }
            .map_err(|e| format!("the call at title+{:#x}: {e}", call.rva))?;
    }
    Ok(())
}

unsafe fn check(base: usize, sites: &PadSpeaker) -> Result<(), String> {
    let PadSpeaker { group, route, lines, pins, reads, .. } = sites;
    let functions = [&group.next, &group.make, &group.keep, &route.route, &route.send, &lines.give];
    let code = functions.map(|function| (function.rva, function.entry));
    let fields = reads.iter().map(|read| (read.rva, read.bytes));
    unsafe {
        pins::held(base, pins)?;
        pins::there(base, code.into_iter().chain(fields))?;
    }
    for (call, function) in [(group.call, group.next), (route.call, route.route), (lines.call, lines.give)] {
        if !coroq_loader::callhook::is_call_to(&call.bytes, call.rva, function.rva) {
            return Err(format!("the call at title+{:#x} does not go to title+{:#x}", call.rva, function.rva));
        }
    }
    Ok(())
}

impl Placed {
    pub fn new(base: usize, sites: PadSpeaker, mix: PadMix) -> Placed {
        Placed { base, sites, mix, group: AtomicU32::new(NO_GROUP), lines: [const { AtomicU64::new(0) }; BUSES] }
    }

    fn at(&self, function: &GuestFunction) -> usize {
        self.base.wrapping_add(function.rva)
    }

    pub unsafe fn part(&self, at: usize, index: usize) -> Option<Part> {
        if self.group.load(Ordering::Relaxed) as usize == index {
            return Some(Part::Marked);
        }
        if usize::from(unsafe { read::<u16>(self.base + self.sites.taps.scanner) }) == index {
            return Some(Part::Scanner);
        }
        unsafe { self.line_on(at) }.map(|by_phone| Part::Line { by_phone })
    }

    unsafe fn buses(&self) -> impl Iterator<Item = usize> {
        let lines = &self.sites.lines;
        let (list, count) = unsafe {
            (
                read::<usize>(self.base + lines.buses + lines.list_at),
                read::<u16>(self.base + lines.buses + lines.count_at),
            )
        };
        let count = if list == 0 { 0 } else { usize::from(count).min(BUSES) };
        (0..count).map(move |bus| list + bus * lines.bus_size)
    }

    unsafe fn line_on(&self, group: usize) -> Option<bool> {
        let lines = &self.sites.lines;
        let (bus, at) = unsafe { self.buses() }
            .enumerate()
            .find(|(_, at)| unsafe { read::<usize>(at + lines.bus_group_at) } == group)?;
        let (used, owner) = unsafe { (read::<u8>(at + lines.bus_used_at), read::<u32>(at + lines.bus_owner_at)) };
        let line = self.lines[bus].load(Ordering::Relaxed);
        Some(used == 1 && (line >> 32) as u32 == owner && lines.by_phone.contains(&(line as u32)))
    }

    unsafe fn line_given(&self, line: usize) {
        let lines = &self.sites.lines;
        let (owner, route) = unsafe { (read::<u32>(line + lines.owner_at), read::<u32>(line + lines.route_at)) };
        for (bus, at) in unsafe { self.buses() }.enumerate() {
            if unsafe { read::<u8>(at + lines.bus_used_at) == 1 && read::<u32>(at + lines.bus_owner_at) == owner } {
                self.lines[bus].store(u64::from(owner) << 32 | u64::from(route), Ordering::Relaxed);
            }
        }
        said_route(route, lines.by_phone.contains(&route));
    }

    unsafe fn make_group(&self) -> Result<u32, String> {
        let group = &self.sites.group;
        let manager: usize = unsafe { read(self.base + self.mix.manager) };
        if manager == 0 {
            return Err("it has no mixer yet".into());
        }
        let [made, room, kept] =
            [self.mix.count_at, group.room_at, group.kept_at].map(|at| unsafe { read::<u32>(manager + at) });
        if !fits(group, made, room, kept) {
            return Err(format!("{made} groups made out of {room}, {kept} kept"));
        }
        let make: Make = unsafe { std::mem::transmute(self.at(&group.make)) };
        let at = unsafe { make(manager, c"Pad".as_ptr().addr(), 1, 1, 0, -1) };
        let ours = unsafe { Mixer { base: self.base, mix: self.mix }.group(at) };
        let index = ours.ok_or("what it made is not in its list")?.index as u32;
        let keep: Keep = unsafe { std::mem::transmute(self.at(&group.keep)) };
        unsafe { keep(manager, at) };
        self.group.store(index, Ordering::Relaxed);
        Ok(index)
    }

    unsafe fn sound(&self, call: &Call) -> Option<Sound> {
        let route = &self.sites.route;
        if call.selector == route.headset {
            return Some(Sound::Headset);
        }
        let marked = call.selector == route.instead_of_pad
            && unsafe { read::<u8>(call.settings + route.own_at) } == route.pad;
        marked.then_some(Sound::Marked)
    }

    unsafe fn plan(&self, call: &Call, sound: Sound, live: Live) -> Option<Copied> {
        let route = &self.sites.route;
        let group = self.group.load(Ordering::Relaxed);
        if group == NO_GROUP {
            return None;
        }
        let gain = match sound {
            Sound::Headset => call.own,
            Sound::Marked => unsafe {
                let scaled = read::<u8>(call.settings + route.flags_at) & route.scaled != 0;
                let scale = if scaled { read::<f32>(call.settings + route.scale_at) } else { 1.0 };
                call.dry * read::<f32>(call.place + route.gain_at) * scale
            },
        };
        let selector = if sound == Sound::Marked && live.alone { u32::from(route.pad) } else { call.selector };
        Some(Copied { selector, group, gain })
    }

    unsafe fn send(&self, copied: &Copied, sends: usize) {
        let route = &self.sites.route;
        let room = [route.sends_at, route.rows_at].map(|at| unsafe { read::<u32>(sends + at) } < route.most_sends);
        if room == [true; 2] && copied.gain.is_finite() && copied.gain > 0.0 {
            let feed: Feed = unsafe { std::mem::transmute(self.at(&route.send)) };
            unsafe { feed(copied.group, copied.gain, sends, 0) };
        }
    }
}

fn fits(group: &SpeakerGroup, made: u32, room: u32, kept: u32) -> bool {
    made.saturating_add(1 + group.still_to_make) <= room.min(group.most_made) && kept < group.most_kept()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sound {
    Marked,
    Headset,
}

struct Call {
    settings: usize,
    place: usize,
    selector: u32,
    dry: f32,
    own: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Copied {
    selector: u32,
    group: u32,
    gain: f32,
}

type Next = unsafe extern "system" fn() -> usize;
type Make = unsafe extern "system" fn(usize, usize, u32, u8, u8, i32) -> usize;
type Keep = unsafe extern "system" fn(usize, usize) -> usize;
type Feed = unsafe extern "system" fn(u32, f32, usize, u32) -> usize;
type Give = unsafe extern "system" fn(usize, u32) -> usize;
type Route = unsafe extern "system" fn(usize, usize, usize, usize, usize, u32, f32, f32, f32, usize) -> usize;

unsafe extern "system" fn group_made() -> usize {
    let placed = placed_or_stop("group_made");
    let next: Next = unsafe { std::mem::transmute(placed.at(&placed.sites.group.next)) };
    let result = unsafe { next() };
    let _ = std::panic::catch_unwind(|| match unsafe { placed.make_group() } {
        Ok(group) => tracing::info!(group, "DualSense speaker: the title's mix has a group for the sounds it marks for the pad"),
        Err(why) => tracing::warn!(
            "DualSense speaker: the title's mix has no group for the sounds it marks for the pad ({why}): only the PC plays them"
        ),
    });
    result
}

unsafe extern "system" fn line_given(line: usize, preset: u32) -> usize {
    let placed = placed_or_stop("line_given");
    let give: Give = unsafe { std::mem::transmute(placed.at(&placed.sites.lines.give)) };
    let given = unsafe { give(line, preset) };
    let _ = std::panic::catch_unwind(|| unsafe { placed.line_given(line) });
    given
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn routed(
    engine: usize,
    settings: usize,
    pan: usize,
    levels: usize,
    place: usize,
    selector: u32,
    dry: f32,
    wet: f32,
    own: f32,
    sends: usize,
) -> usize {
    let placed = placed_or_stop("routed");
    let route: Route = unsafe { std::mem::transmute(placed.at(&placed.sites.route.route)) };
    let call = Call { settings, place, selector, dry, own };
    let copied = std::panic::catch_unwind(|| {
        let sound = unsafe { placed.sound(&call) }?;
        said_sound(sound);
        let live = playing().filter(|live| live.phone)?;
        unsafe { placed.plan(&call, sound, live) }
    })
    .ok()
    .flatten();
    let selector = copied.map_or(selector, |copied| copied.selector);
    let result = unsafe { route(engine, settings, pan, levels, place, selector, dry, wet, own, sends) };
    if let Some(copied) = copied {
        let _ = std::panic::catch_unwind(|| unsafe { placed.send(&copied, sends) });
    }
    result
}

fn said_sound(sound: Sound) {
    static SEEN: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
    let seen = &SEEN[sound as usize];
    if !seen.load(Ordering::Relaxed) && !seen.swap(true, Ordering::Relaxed) {
        tracing::info!(
            ?sound,
            "DualSense speaker: the title's first sound of this kind (marked: for the pad's speaker, headset: for an earpiece)"
        );
    }
}

fn said_route(route: u32, by_phone: bool) {
    static SEEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if seen.len() < 64 && !seen.contains(&route) {
        seen.push(route);
        tracing::info!(by_phone, "DualSense speaker: the title's first line heard through a device, route {route:#x}");
    }
}

#[cfg(test)]
pub(super) mod fake {
    use coroq_game::hooks::{SpeakerLines, SpeakerTaps};

    use super::super::super::title_mix::fake::{Title, put};
    use super::*;

    const SCANNER: usize = 0x210;
    const POOL: usize = 0x240;

    pub const PAD: usize = 1;
    pub const POLICE: usize = 3;
    pub const FIRST_BUS: usize = 4;

    pub fn sites() -> PadSpeaker {
        coroq_game::hooks::find_build_hooks(pins::file::TITLE).unwrap().pad_speaker.unwrap()
    }

    pub struct Speaking {
        pub title: Title,
        pub placed: Placed,
        list: Vec<u64>,
    }

    impl Speaking {
        pub fn new() -> Speaking {
            let recorded = sites();
            let sites = PadSpeaker {
                lines: SpeakerLines { buses: POOL, ..recorded.lines },
                taps: SpeakerTaps { scanner: SCANNER, ..recorded.taps },
                ..recorded
            };
            let mut title = Title::new(FIRST_BUS + BUSES);
            let mut list = vec![0u64; BUSES * sites.lines.bus_size / 8];
            for bus in 0..BUSES {
                put(&mut list, bus * sites.lines.bus_size + sites.lines.bus_group_at, title.at(FIRST_BUS + bus));
            }
            put(&mut title.image, SCANNER, POLICE as u16);
            put(&mut title.image, POOL + sites.lines.list_at, list.as_ptr().addr());
            put(&mut title.image, POOL + sites.lines.count_at, BUSES as u16);
            for group in 0..FIRST_BUS + BUSES {
                title.set(group, title.mix.channels_at, 1u32);
            }
            let placed = Placed::new(title.mixer().base, sites, title.mix);
            placed.group.store(PAD as u32, Ordering::Relaxed);
            Speaking { title, placed, list }
        }

        pub fn give(&mut self, bus: usize, owner: u32, route: u32) {
            let lines = self.placed.sites.lines;
            self.own(bus, owner, 1);
            let mut line = vec![0u64; 0x1000 / 8];
            put(&mut line, lines.owner_at, owner);
            put(&mut line, lines.route_at, route);
            unsafe { self.placed.line_given(line.as_ptr().addr()) };
        }

        pub fn own(&mut self, bus: usize, owner: u32, used: u8) {
            let lines = self.placed.sites.lines;
            put(&mut self.list, bus * lines.bus_size + lines.bus_owner_at, owner);
            put(&mut self.list, bus * lines.bus_size + lines.bus_used_at, used);
        }

        pub fn without_buses(&mut self) {
            put(&mut self.title.image, POOL + self.placed.sites.lines.list_at, 0usize);
        }

        pub fn frame(&mut self, number: u32) {
            put(&mut self.title.manager, self.placed.sites.taps.frame_at, number);
        }

        pub fn goes(&mut self, function: fn(&mut PadSpeaker) -> &mut GuestFunction, to: *const ()) {
            function(&mut self.placed.sites).rva = to.addr().wrapping_sub(self.placed.base);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::ffi::{CStr, c_char};
    use std::sync::LazyLock;

    use super::super::super::title_mix::fake::put;
    use super::fake::{FIRST_BUS, PAD, POLICE, Speaking, sites};
    use super::*;

    #[test]
    fn a_line_is_the_phones_while_the_bus_it_was_given_is_still_its_own() {
        let mut title = Speaking::new();
        let part = |title: &Speaking, group: usize| unsafe { title.placed.part(title.title.at(group), group) };
        assert_eq!(part(&title, PAD), Some(Part::Marked));
        assert_eq!(part(&title, POLICE), Some(Part::Scanner));
        assert_eq!(part(&title, 0), None);
        let line = |by_phone| Some(Part::Line { by_phone });
        assert_eq!(part(&title, FIRST_BUS), line(false), "no line yet");
        let phone = sites().lines.by_phone;
        title.give(0, 71, phone[0]);
        title.give(5, 72, phone[1]);
        title.give(6, 73, 0x1234);
        for (bus, by_phone) in [(0, true), (1, false), (5, true), (6, false)] {
            assert_eq!(part(&title, FIRST_BUS + bus), line(by_phone), "bus {bus}");
        }
        title.own(0, 71, 0);
        title.own(5, 80, 1);
        assert_eq!(part(&title, FIRST_BUS), line(false), "given back");
        assert_eq!(part(&title, FIRST_BUS + 5), line(false), "taken by something else");
        title.give(5, 81, phone[0]);
        assert_eq!(part(&title, FIRST_BUS + 5), line(true));
        title.without_buses();
        assert_eq!(part(&title, FIRST_BUS + 5), None, "no bus was made");
    }

    #[test]
    fn a_group_is_made_only_where_every_one_of_the_titles_still_fits() {
        let group = sites().group;
        assert!(fits(&group, 127, 132, 14));
        assert!(fits(&group, 127, 512, 14));
        assert!(fits(&group, 129, 132, 17));
        assert!(!fits(&group, 130, 512, 14), "the title makes two more");
        assert!(!fits(&group, 126, 128, 14));
        assert!(!fits(&group, 127, 132, 18));
        assert!(!fits(&group, u32::MAX, u32::MAX, 0));
    }

    fn live(alone: bool) -> Live {
        Live { pad: 0, phone: true, radio: false, alone, wireless: false }
    }

    #[test]
    fn a_sound_marked_for_the_pad_is_sent_to_it_at_the_titles_own_gain() {
        let title = Speaking::new();
        let route = title.placed.sites.route;
        let (mut settings, mut place) = (vec![0u64; 0x600 / 8], vec![0u64; 0x130 / 8]);
        put(&mut settings, route.own_at, route.pad);
        put(&mut settings, route.scale_at, 0.5f32);
        put(&mut place, route.gain_at, 0.8f32);
        let call = |settings: &Vec<u64>, selector| Call {
            settings: settings.as_ptr().addr(),
            place: place.as_ptr().addr(),
            selector,
            dry: 0.5,
            own: 0.3,
        };
        let plan = |call: Call, alone| unsafe {
            let sound = title.placed.sound(&call)?;
            title.placed.plan(&call, sound, live(alone))
        };
        let marked = Copied { selector: 2, group: PAD as u32, gain: 0.4 };
        assert_eq!(plan(call(&settings, 2), false), Some(marked));
        assert_eq!(plan(call(&settings, 2), true), Some(Copied { selector: 6, ..marked }), "the PC does not play it");
        put(&mut settings, route.flags_at, 0x21u8);
        assert_eq!(plan(call(&settings, 2), false), Some(Copied { gain: 0.2, ..marked }));
        assert_eq!(plan(call(&settings, 1), true), None);
        let headset = Copied { selector: 0x5A, group: PAD as u32, gain: 0.3 };
        for alone in [false, true] {
            assert_eq!(plan(call(&settings, 0x5A), alone), Some(headset), "the PC keeps it");
        }
        put(&mut settings, route.own_at, 0u8);
        assert_eq!(plan(call(&settings, 2), true), None, "a sound the title does not mark");
        put(&mut settings, route.own_at, route.pad);
        title.placed.group.store(NO_GROUP, Ordering::Relaxed);
        assert_eq!(plan(call(&settings, 2), true), None, "nowhere to send it: the PC plays it");
    }

    thread_local! {
        static SAID: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    fn say(what: String) -> usize {
        SAID.with_borrow_mut(|said| said.push(what));
        0
    }

    fn said() -> Vec<String> {
        SAID.take()
    }

    unsafe extern "system" fn make(manager: usize, name: usize, channels: u32, a: u8, b: u8, c: i32) -> usize {
        let name = unsafe { CStr::from_ptr(name as *const c_char) }.to_string_lossy();
        say(format!("make {name} {channels} {a} {b} {c}"));
        let count = (manager + 0x14) as *mut u32;
        let groups: usize = unsafe { read(manager + 0x18) };
        unsafe {
            *count += 1;
            groups + (*count as usize - 1) * 0x820
        }
    }

    unsafe extern "system" fn keep(manager: usize, group: usize) -> usize {
        let groups: usize = unsafe { read(manager + 0x18) };
        say(format!("keep {}", (group - groups) / 0x820))
    }

    unsafe extern "system" fn feed(group: u32, gain: f32, sends: usize, channel: u32) -> usize {
        say(format!("feed {group} {gain} {channel} {}", sends != 0))
    }

    #[test]
    fn the_group_is_made_kept_and_fed_as_the_title_does_its_own() {
        let mut title = Speaking::new();
        title.placed.group.store(NO_GROUP, Ordering::Relaxed);
        title.goes(|sites| &mut sites.group.make, make as *const ());
        title.goes(|sites| &mut sites.group.keep, keep as *const ());
        title.goes(|sites| &mut sites.route.send, feed as *const ());
        let (mix, group, route) = (title.placed.mix, title.placed.sites.group, title.placed.sites.route);
        put(&mut title.title.manager, mix.count_at, 11u32);
        put(&mut title.title.manager, group.room_at, 132u32);
        put(&mut title.title.manager, group.kept_at, 18u32);
        assert!(unsafe { title.placed.make_group() }.unwrap_err().contains("11 groups made out of 132, 18 kept"));
        assert!(said().is_empty() && title.placed.group.load(Ordering::Relaxed) == NO_GROUP);
        put(&mut title.title.manager, group.kept_at, 14u32);
        assert_eq!(unsafe { title.placed.make_group() }, Ok(11));
        assert_eq!(said(), ["make Pad 1 1 0 -1", "keep 11"]);
        assert_eq!(unsafe { title.placed.part(title.title.at(11), 11) }, Some(Part::Marked));

        let mut sends = [0u64; 0x60 / 8];
        let mut fed = |[count, rows]: [u32; 2], gain| {
            put(&mut sends, route.sends_at, count);
            put(&mut sends, route.rows_at, rows);
            let copied = Copied { selector: 2, group: 11, gain };
            unsafe { title.placed.send(&copied, sends.as_ptr().addr()) };
            said()
        };
        assert_eq!(fed([0, 0], 0.4), ["feed 11 0.4 0 true"]);
        assert_eq!(fed([14, 14], 1.0), ["feed 11 1 0 true"]);
        for (counts, gain) in [([15, 0], 0.4), ([0, 15], 0.4), ([0, 0], 0.0), ([0, 0], -1.0), ([0, 0], f32::NAN), ([0, 0], f32::INFINITY)] {
            assert!(fed(counts, gain).is_empty(), "{counts:?} {gain}");
        }
    }

    #[test]
    fn the_places_are_those_of_the_title_image_on_this_machine() {
        static SITES: LazyLock<PadSpeaker> = LazyLock::new(sites);
        let Some(file) = pins::file::here() else {
            return;
        };
        let PadSpeaker { group, route, lines, pins, reads, .. } = &*SITES;
        file.holds(pins.iter().map(|pin| (pin.rva, pin.bytes)));
        file.holds(reads.iter().map(|read| (read.rva, read.bytes)));
        file.holds(
            [group.next, group.make, group.keep, route.route, route.send, lines.give]
                .map(|function| (function.rva, function.entry)),
        );
        file.holds([&group.call, &route.call, &lines.call].map(|call| (call.rva, &call.bytes[..])));
    }
}
