// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::host::HostList;
use crate::host::middle::{Around, Guides};
use crate::presentation::framegen::runtime_middle::{self, Left, RestsUntil};
use crate::presentation::middle_image;
use std::sync::atomic::AtomicU32;

pub(super) const SWITCH: &str = "COROQ_SL_MIDDLE";
const KEPT: usize = 64;

pub(super) struct GoesOn {
    handed: dlssfg::Handed,
    copy: Option<Arc<crate::presentation::framegen::hudless::Picture>>,
    index: u32,
}

pub(super) type Middle = runtime_middle::Middle<GoesOn>;

pub(super) struct Numbers {
    newest: u64,
    left: VecDeque<u64>,
    past: u64,
}

impl Numbers {
    pub(super) const fn new() -> Numbers {
        Numbers { newest: 0, left: VecDeque::new(), past: 0 }
    }

    pub(super) fn of(&mut self, frame: u64, one_after: bool) -> u32 {
        if frame > self.newest {
            self.newest = frame;
            if one_after {
                self.left.push_back(frame);
            }
            if self.left.len() > KEPT {
                self.left.pop_front();
                self.past += 1;
            }
        }
        self.index(frame)
    }

    fn index(&self, frame: u64) -> u32 {
        let left = self.left.iter().filter(|&&left| left < frame).count() as u64;
        ((frame + self.past + left) as u32).max(1)
    }

    fn after(&self, frame: u64) -> Option<u32> {
        self.left.contains(&frame).then(|| self.index(frame) + 1)
    }
}

static GENERATED: AtomicU32 = AtomicU32::new(0);
static RESTS_UNTIL: RestsUntil = RestsUntil::NEVER;
static NUMBERS: Mutex<Numbers> = Mutex::new(Numbers::new());

pub(super) fn index_of(frame: u64) -> u32 {
    let one_after = may_come();
    held(&NUMBERS).of(frame, one_after)
}

pub(crate) fn may_take_the_middle() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = runtime_middle::only_if_on(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "frame generation through Streamline: the images in the middle are {} ({SWITCH})",
            if on { "given to it, each with a number of its own" } else { "not given to it" }
        );
        on
    })
}

fn by_what_is_asked(asked: middle_image::Generated) -> bool {
    asked.goes_with(Generator::Dlss, asked_count() <= 1, middle_image::Takes { dlss: may_take_the_middle(), fsr: false, xess: false })
}

fn may_come() -> bool {
    runtime_middle::kept_coming() && middle_image::follows() && serves_the_middle()
}

pub(crate) fn goes_with_the_middle() -> bool {
    live() && by_what_is_asked(middle_image::generated_too())
}

pub(crate) fn serves_the_middle() -> bool {
    goes_with_the_middle() && crate::host::middle::shown() && dlssfg::requested() && middle_image::room_beside_a_generator()
}

pub(crate) fn follows_the_middle() -> bool {
    serves_the_middle() && ON.load(Relaxed) && !RESTS_UNTIL.rests(Instant::now())
}

pub(crate) fn generated_with_the_middle() -> u32 {
    if follows_the_middle() { GENERATED.load(Relaxed) } else { 0 }
}

pub(super) fn goes_on_with(generated: u32) {
    GENERATED.store(generated, Relaxed);
}

pub(super) fn forgets(g: &mut Generation) {
    g.middle = Middle::NONE;
    RESTS_UNTIL.told_by(&g.middle);
}

pub(crate) fn takes_the_middle() -> bool {
    live() && held(&GENERATION).middle.follows()
}

#[derive(Clone, Copy)]
pub(super) struct Came {
    pub(super) after_one: bool,
    pub(super) anew: bool,
}

pub(super) fn title_comes(g: &mut Generation, around: Around) -> Came {
    if let Some(came) = g.title_came {
        return came;
    }
    let after_one = g.middle.title_comes(Instant::now());
    RESTS_UNTIL.told_by(&g.middle);
    let came = Came { after_one, anew: runtime_middle::begins_anew(around, after_one) };
    g.title_came = Some(came);
    came
}

pub(super) fn counts(g: &mut Generation, generated: u32, it_generates: bool) {
    if !it_generates {
        return g.middle.not_counted();
    }
    if let Some((made, rests_for)) = g.middle.counted(generated, g.generated, Instant::now()) {
        RESTS_UNTIL.told_by(&g.middle);
        tracing::warn!(
            generated = made.generated,
            asked = made.asked,
            rests_s = rests_for.as_secs(),
            "frame generation through Streamline: too few pictures generated with the images in the middle: none of those is \
             shown for a while ({SWITCH})"
        );
    }
}

pub(super) fn goes_on_from(g: &mut Generation, frame: u64, handed: dlssfg::Handed, drawn: Option<&bare::Drawn>) {
    let copy = drawn.and_then(|drawn| drawn.copy.clone());
    let index = held(&NUMBERS).after(frame);
    g.middle.goes_on_from(index.map(|index| GoesOn { handed, copy, index }));
}

pub(crate) fn copy_for_the_middle() -> Option<Arc<crate::presentation::framegen::hudless::Picture>> {
    held(&GENERATION).middle.left()?.copy.clone()
}

pub(crate) fn hands_over_the_middle(list: &HostList, buffers: [u32; 2], rect: [u32; 4], guides: &Guides) -> Option<u32> {
    let _zone = coroq_telemetry::zone!("frame generation through Streamline: the image in the middle handed over");
    let drawn = bare::take().map(|drawn| drawn.filter(|drawn| drawn.size == buffers));
    let sl = SL.get()?;
    let mut g = held(&GENERATION);
    let shown = Shown { rect, own: [rect[2], rect[3]], hudless: None };
    let taken = hands_over(sl, &mut g, list, drawn, &shown, guides);
    g.middle.went(taken.is_ok());
    drop(g);
    runtime_middle::counts(taken.as_ref().map(drop).map_err(|&left| left));
    taken.ok()
}

fn hands_over(
    sl: &Sl,
    g: &mut Generation,
    list: &HostList,
    drawn: Option<Option<bare::Drawn>>,
    shown: &Shown,
    guides: &Guides,
) -> Result<u32, Left> {
    let GoesOn { handed, index, .. } = g.middle.takes().ok_or(Left::NotFollowed)?;
    if !g.on || !g.tagged || rearm::menu_pause_active() || rearm::settings_pause_active() {
        return Err(Left::Paused);
    }
    let f = dlssfg::handed_again(handed, guides)?;
    let token = token_at(sl, index).ok_or(Left::Refused)?;
    let on_list = tags_on_list().then_some(list);
    let viewport = abi::Viewport::new(VIEWPORT);
    let set = unsafe { (sl.set_constants)(&constants(&f), token, &viewport) };
    let tagged = tag(sl, token, &f, shown, drawn.as_ref(), on_list);
    for texture in on_list.iter().flat_map(|_| [&f.depth, &f.vectors]) {
        list.keep(texture);
    }
    if recovery::frame_error(set, tagged).is_some() {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 8 {
            tracing::warn!(
                index,
                "frame generation through Streamline: the constants {} and tags {} of an image in the middle: it is not \
                 shown (said 8 times at most)",
                abi::result_name(set),
                abi::result_name(tagged)
            );
        }
        return Err(Left::Refused);
    }
    let keep: Arc<dyn Any + Send + Sync> = Arc::new((f.keep, drawn.flatten()));
    hold(&mut g.kept, keep, window(self::buffers().unwrap_or(BUFFERS)), crate::host::retire);
    Ok(index)
}

pub(crate) fn presents_the_middle<R>(index: u32, present: impl FnOnce() -> R) -> R {
    marks(index, abi::MARKER_PRESENT_START);
    let result = present();
    marks(index, abi::MARKER_PRESENT_END);
    result
}

fn marks(index: u32, marker: u32) {
    if let Some((sl, features)) = reflex()
        && let Some(token) = token_at(sl, index)
    {
        unsafe { (features.pcl_set_marker)(marker, token) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_are_the_title_s_own_as_long_as_no_image_comes_between() {
        let mut numbers = Numbers::new();
        assert_eq!([1, 2, 3, 19, 20].map(|frame| numbers.of(frame, false)), [1, 2, 3, 19, 20]);
        assert_eq!(numbers.after(20), None);
        assert_eq!(numbers.of(0, false), 1, "never 0");
    }

    #[test]
    fn an_image_in_the_middle_has_a_number_between_the_two_around_it() {
        let mut numbers = Numbers::new();
        numbers.of(1, false);
        let shown: Vec<u32> = (2..=5)
            .flat_map(|frame| {
                let title = numbers.of(frame, true);
                assert_eq!(numbers.of(frame, false), title, "told once and for all, whoever asks again");
                [title, numbers.after(frame).unwrap()]
            })
            .collect();
        assert_eq!(shown, [2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!([6, 7].map(|frame| numbers.of(frame, false)), [10, 11], "it stops: no number is left out");
        assert_eq!([3, 2].map(|frame| numbers.of(frame, false)), [4, 2], "one still on its way keeps its number");
    }

    #[test]
    fn the_numbers_go_on_rising_after_many_images() {
        let mut numbers = Numbers::new();
        let mut last = 0;
        for frame in 1..1_000 {
            let title = numbers.of(frame, frame % 3 != 0);
            assert!(title > last, "{frame}: {title} after {last}");
            last = numbers.after(frame).unwrap_or(title);
        }
        assert_eq!(last, 999 + 666);
    }
}
