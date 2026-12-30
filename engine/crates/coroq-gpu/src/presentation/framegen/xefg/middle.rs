// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::middle::Guides;
use crate::host::vendor_profile;
use crate::presentation::framegen::runtime_middle::{self, Left, only_if_on, unless_off};
use crate::presentation::framegen::{hudless, title_menu_paused, trace};
use crate::presentation::middle_image;

pub(super) const SWITCH: &str = "COROQ_XEFG_MIDDLE";
const PACE_SWITCH: &str = "COROQ_XEFG_MIDDLE_PACE";
const ON_AUTO: &str = "COROQ_MIDDLE_IMAGE_BESIDE_XESS";

static STOOD: Mutex<Stood> = Mutex::new(Stood { called: None, title: Held::NONE, middle: Held::NONE });

#[derive(Clone, Copy)]
struct Held {
    times: u32,
    all: Duration,
    most: Duration,
}

impl Held {
    const NONE: Held = Held { times: 0, all: Duration::ZERO, most: Duration::ZERO };

    fn adds(&mut self, held: Duration) {
        (self.times, self.all, self.most) = (self.times + 1, self.all + held, self.most.max(held));
    }

    fn said(&self) -> Option<String> {
        let ms = |time: Duration| 1e3 * time.as_secs_f64();
        let each = self.all.checked_div(self.times)?;
        Some(format!("{:.1} ms, {:.1} at the most", ms(each), ms(self.most)))
    }
}

struct Stood {
    called: Option<(Instant, bool)>,
    title: Held,
    middle: Held,
}

impl Stood {
    fn returns(&mut self, now: Instant) {
        if let Some((called, middle)) = self.called.take() {
            let kind = if middle { &mut self.middle } else { &mut self.title };
            kind.adds(now.saturating_duration_since(called));
        }
    }

    fn said(&mut self) -> Option<String> {
        let [title, middle] = [&mut self.title, &mut self.middle].map(|held| std::mem::replace(held, Held::NONE).said());
        let middle = middle.map_or(String::new(), |middle| format!("; for the one in the middle {middle}"));
        title.map(|title| format!("for the title's image {title}{middle}"))
    }
}

pub(super) type Middle = runtime_middle::Middle<GoesOn>;

pub(super) struct GoesOn {
    pub(super) handed: dlssfg::Handed,
    pub(super) hudless: Option<Arc<hudless::Picture>>,
    pub(super) number: u32,
    pub(super) interval_ms: f32,
}

pub(crate) fn may_take_the_middle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| unless_off(std::env::var(SWITCH).ok().as_deref()))
}

fn timed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| may_take_the_middle() && middle_image::asked_by_name(SWITCH))
}

fn asked() -> bool {
    middle_image::generated_asked().takes_every_maker() && may_take_the_middle()
}

pub(super) fn paced_by_us() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    let on = || vendor_profile::card().0 != vendor_profile::INTEL && unless_off(std::env::var(PACE_SWITCH).ok().as_deref());
    asked() && middle_image::word() != "0" && *ON.get_or_init(on)
}

pub(super) fn comes() -> bool {
    let on_auto = middle_image::weighed(middle_image::word() == "auto");
    paced_by_us() && !middle_image::turned_off() && (!on_auto || beside_on_auto())
}

pub(super) fn presenting(middle: bool) {
    if timed() {
        held(&STOOD).called = Some((Instant::now(), middle));
    }
}

pub(super) fn returned() {
    if timed() {
        held(&STOOD).returns(Instant::now());
    }
}

pub(super) fn may_come() -> bool {
    asked() && runtime_middle::kept_coming() && middle_image::follows() && serves_the_middle()
}

#[cfg(test)]
pub(crate) static REFUSES_ONE_FOR_TEST: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(crate) static GENERATES_FOR_TEST: AtomicBool = AtomicBool::new(false);

fn generates_now() -> bool {
    #[cfg(test)]
    if GENERATES_FOR_TEST.load(Relaxed) {
        return true;
    }
    generates()
}

fn beside_on_auto() -> bool {
    static BOTH: OnceLock<bool> = OnceLock::new();
    *BOTH.get_or_init(|| only_if_on(std::env::var(ON_AUTO).ok().as_deref()))
}

pub(crate) fn auto_does_without() -> bool {
    generates_now() && !beside_on_auto()
}

pub(crate) fn goes_with_the_middle() -> bool {
    live() && asked() && middle_image::generated_too().takes_every_maker()
}

pub(crate) fn serves_the_middle() -> bool {
    goes_with_the_middle() && crate::host::middle::shown() && dlssfg::requested() && middle_image::room_beside_a_generator()
}

pub(crate) fn follows_the_middle() -> bool {
    serves_the_middle() && {
        let g = held(&GENERATION);
        published(g.on, g.count) > 0 && !g.middle.rests(Instant::now())
    }
}

pub(crate) fn generated_with_the_middle() -> u32 {
    if follows_the_middle() { held(&GENERATION).count } else { 0 }
}

pub(crate) fn takes_the_middle() -> bool {
    live() && held(&GENERATION).middle.follows()
}

pub(crate) fn before_present_middle(shown: Shown, guides: &Guides) -> bool {
    let Some(rt) = RUNTIME.get().and_then(|r| r.as_ref().ok()) else { return false };
    let _zone = coroq_telemetry::zone!("XeSS frame generation: the image in the middle handed over");
    let mut g = held(&GENERATION);
    let taken = hands_over(rt, &mut g, shown, guides);
    g.middle.went(taken.is_ok());
    let count = g.count;
    drop(g);
    runtime_middle::counts(taken);
    if taken.is_ok() {
        behind::begins(count, Place::Second);
        presenting(true);
    }
    taken.is_ok()
}

fn hands_over(rt: &Runtime, g: &mut Generation, shown: Shown, guides: &Guides) -> Result<(), Left> {
    let GoesOn { handed, hudless, number: id, interval_ms } = g.middle.takes().ok_or(Left::NotFollowed)?;
    if !g.on || title_menu_paused() {
        return Err(Left::Paused);
    }
    #[cfg(test)]
    if REFUSES_ONE_FOR_TEST.swap(false, Relaxed) {
        return Err(Left::Refused);
    }
    let f = dlssfg::handed_again(handed, guides)?;
    let shown = Shown { hudless, ..shown };
    let numbered = unsafe { (rt.fg.present_id)(rt.fg_handle as abi::Handle, id) };
    let refused = Some(numbered).filter(|&result| !abi::succeeded(result));
    let refused = refused.or_else(|| tags(rt, id, &f, &shown, interval_ms / 2.0, &mut trace::Frame::of_the_middle()));
    if let Some(result) = refused {
        g.seen.refused += 1;
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 8 {
            let why = abi::fg_words(result);
            tracing::warn!(id, result, "XeSS frame generation: the inputs of an image in the middle refused ({why}): it is not shown");
        }
        return Err(Left::Refused);
    }
    (g.frames, g.handed) = (g.frames + 1, g.handed + 1);
    keeps(g, Arc::new((f.keep, shown.hudless)));
    Ok(())
}

pub(super) fn line() {
    if let Some(told) = runtime_middle::line(SWITCH) {
        tracing::info!("XeSS frame generation, the image in the middle: the last 5 s: {told}");
    }
    dlssfg::mouse_line();
    if let Some(told) = held(&STOOD).said() {
        tracing::info!("XeSS frame generation: the last 5 s: the title's thread stood in Present {told} ({SWITCH})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtime_is_given_them_and_the_engine_paces_its_pictures_unless_told_otherwise() {
        assert!([None, Some(""), Some("1"), Some(" On "), Some("auto"), Some("card")].into_iter().all(unless_off));
        assert!([Some("0"), Some(" off "), Some("False")].into_iter().all(|value| !unless_off(value)));
    }

    #[test]
    fn how_long_the_title_s_thread_stood_in_present_is_told_for_each_kind_of_image() {
        let mut stood = Stood { called: None, title: Held::NONE, middle: Held::NONE };
        let now = Instant::now();
        assert_eq!(stood.said(), None);
        for (middle, ms) in [(false, 2), (true, 1), (false, 85), (true, 4), (false, 3)] {
            stood.called = Some((now, middle));
            (0..2).for_each(|_| stood.returns(now + Duration::from_millis(ms)));
        }
        let told = stood.said().unwrap();
        assert_eq!(told, "for the title's image 30.0 ms, 85.0 at the most; for the one in the middle 2.5 ms, 4.0 at the most");
        assert_eq!(stood.said(), None, "told once");
        stood.called = Some((now, false));
        stood.returns(now);
        assert_eq!(stood.said().unwrap(), "for the title's image 0.0 ms, 0.0 at the most");
    }
}
