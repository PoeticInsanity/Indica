// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Host, fresh, lock, thread};
use crate::diag::turns::Turns;
use crate::host::present_queue::halfway;
use crate::presentation::middle_image;
use crate::submission::queue::host_queues::GRAPHICS;

const SWITCH: &str = "COROQ_FRESH_CAMERA_LATER";
const AHEAD: Duration = Duration::from_millis(5);
const LEAST_AHEAD: Duration = Duration::from_millis(2);
const MOST_AHEAD: Duration = Duration::from_millis(12);
const HELD_AT_MOST: Duration = Duration::from_millis(12);
const LOOKS_AGAIN: Duration = Duration::from_millis(2);
const IDLE_ADDS: Duration = Duration::from_millis(1);
const AT_WORK_TAKES: Duration = Duration::from_micros(20);
const NEVER_HELD_TAKES: Duration = Duration::from_micros(100);

static DEPARTS: Mutex<Departs> = Mutex::new(Departs::NEW);

#[derive(Clone, Copy)]
struct Image {
    left: Option<Instant>,
    stood: Duration,
    read: Option<Duration>,
    idle: bool,
}

#[derive(Clone, Copy)]
struct Told {
    held: u32,
    held_idle: u32,
    others: u32,
    others_idle: u32,
    stood: Duration,
    read: u32,
    read_after: Duration,
}

struct Departs {
    lead: Option<Duration>,
    image: Image,
    told: Told,
}

impl Departs {
    const NEW: Departs = Departs { lead: None, image: Image::NEW, told: Told::NONE };

    fn is_over(&mut self, asked: Duration) {
        let Image { left, stood, read, idle } = std::mem::replace(&mut self.image, Image::NEW);
        let held = stood > Duration::ZERO;
        let told = &mut self.told;
        let (images, without_work) =
            if held { (&mut told.held, &mut told.held_idle) } else { (&mut told.others, &mut told.others_idle) };
        *images += 1;
        *without_work += u32::from(idle);
        told.stood += stood;
        if let Some(read) = read.filter(|_| held) {
            told.read += 1;
            told.read_after += read;
        }
        if left.is_some() {
            self.lead = Some(learned(self.lead.unwrap_or(asked), asked, held, idle));
        }
    }
}

impl Image {
    const NEW: Image = Image { left: None, stood: Duration::ZERO, read: None, idle: false };
}

impl Told {
    const NONE: Told =
        Told { held: 0, held_idle: 0, others: 0, others_idle: 0, stood: Duration::ZERO, read: 0, read_after: Duration::ZERO };
}

fn ahead_by(asked: Option<&str>) -> Option<Duration> {
    let ms = match asked?.trim() {
        "1" | "on" | "true" => return Some(AHEAD),
        ms => ms.parse().ok().filter(|ms: &f64| *ms > 0.0 && ms.is_finite())?,
    };
    Some(Duration::from_secs_f64(ms.min(1e3) / 1e3).clamp(LEAST_AHEAD, MOST_AHEAD))
}

fn asked() -> Option<Duration> {
    static ASKED: OnceLock<Option<Duration>> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let ahead = ahead_by(middle_image::given(SWITCH).as_deref());
        if let Some(ahead) = ahead {
            tracing::info!(
                target: "coroq_gpu::host",
                ahead_ms = ahead.as_secs_f64() * 1e3,
                "the camera turned by the mouse: while an image is shown in the middle, the title's next one leaves the processor \
                 that long before the card has room for it, so that its mouse is read as late as it can be ({SWITCH}=0: \
                 at once; or how many ms)"
            );
        }
        ahead
    })
}

fn learned(lead: Duration, asked: Duration, held: bool, idle: bool) -> Duration {
    let lead = match (held, idle) {
        (true, true) => lead + IDLE_ADDS,
        (true, false) => lead.saturating_sub(AT_WORK_TAKES),
        (false, false) => lead.saturating_sub(NEVER_HELD_TAKES),
        (false, true) => lead,
    };
    lead.clamp(asked, MOST_AHEAD.max(asked))
}

fn stands(
    began: Instant, at_most: Duration, lead: Duration, room: impl Fn() -> Option<Instant>,
    mut naps: impl FnMut(Duration) -> Instant,
) -> Duration {
    let mut now = began;
    loop {
        let until = room().and_then(|room| room.checked_sub(lead)).map(|until| until.min(began + at_most));
        let Some(until) = until.filter(|until| *until > now) else { return now - began };
        now = naps((until - now).min(LOOKS_AGAIN));
    }
}

pub(crate) fn stands_before_the_first() {
    static TURNS: Turns = Turns::of(SWITCH);
    let Some(asked) = asked().filter(|_| lock(&super::PICTURE).is_none()) else { return };
    if !TURNS.on() {
        lock(&DEPARTS).lead = None;
        return;
    }
    if !fresh::reads_the_mouse_again() {
        return;
    }
    super::goes_first();
    let (lead, already) = {
        let departs = lock(&DEPARTS);
        (departs.lead.unwrap_or(asked), departs.image.stood)
    };
    let stood = stands(Instant::now(), HELD_AT_MOST.saturating_sub(already), lead, halfway::card_has_room_at, |nap| {
        std::thread::sleep(nap);
        Instant::now()
    });
    thread::stood_for(stood);
    let image = &mut lock(&DEPARTS).image;
    image.stood += stood;
    image.left = Some(Instant::now());
}

pub(super) fn mouse_is_read() {
    if asked().is_some() {
        let image = &mut lock(&DEPARTS).image;
        image.read = image.left.map(|left| left.elapsed());
    }
}

pub(super) fn left() -> (Option<Instant>, Duration) {
    let Image { left, stood, .. } = lock(&DEPARTS).image;
    (left, stood)
}

pub(super) fn sees(host: &Host) {
    if asked().is_some() {
        let sent = host.signalled[GRAPHICS].load(Relaxed);
        let idle = host.completed(&host.fences[GRAPHICS]).is_some_and(|done| done >= sent);
        lock(&DEPARTS).image.idle |= idle;
    }
}

pub(super) fn is_over() {
    if let Some(asked) = asked() {
        lock(&DEPARTS).is_over(asked);
    }
}

pub(super) fn taken() -> String {
    let Some(asked) = asked() else { return String::new() };
    let (told, lead) = {
        let mut departs = lock(&DEPARTS);
        (std::mem::replace(&mut departs.told, Told::NONE), departs.lead.unwrap_or(asked))
    };
    let Told { held, held_idle, others, others_idle, stood, read, read_after } = told;
    let each_ms = |sum: Duration, of: u32| sum.as_secs_f64() * 1e3 / f64::from(of.max(1));
    let [lead, stood, read_after] = [each_ms(lead, 1), each_ms(stood, held), each_ms(read_after, read)];
    format!(
        "; {held} of the title's images stood {stood:.2} ms each before they left the processor, to leave {lead:.1} ms before the \
         card had room for them; the card had run out of work in {held_idle} of them, and in {others_idle} of the {others} others; \
         the mouse was read {read_after:.2} ms after they left ({SWITCH})"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(ms: f64) -> Duration {
        Duration::from_secs_f64(ms / 1e3)
    }

    fn stood(room: impl Fn(Duration) -> Option<f64>, lead: f64) -> Duration {
        let (began, slept) = (Instant::now(), std::cell::Cell::new(Duration::ZERO));
        let room = || room(slept.get()).map(|at| began + ms(at));
        stands(began, HELD_AT_MOST, ms(lead), room, |nap| {
            assert!(nap <= LOOKS_AGAIN);
            slept.set(slept.get() + nap);
            began + slept.get()
        })
    }

    #[test]
    fn it_leaves_that_long_before_the_card_has_room_and_never_waits_when_it_has() {
        assert_eq!(stood(|_| Some(11.0), 5.0), ms(6.0));
        assert_eq!(stood(|_| Some(4.0), 5.0), Duration::ZERO, "it is late already");
        assert_eq!(stood(|_| None, 5.0), Duration::ZERO, "no image in the middle is on its way");
    }

    #[test]
    fn it_leaves_as_soon_as_the_image_before_it_is_drawn_and_in_any_case_in_time() {
        assert_eq!(stood(|slept| (slept < ms(3.0)).then_some(11.0), 5.0), ms(4.0), "seen at the next look");
        assert_eq!(stood(|slept| Some(if slept < ms(3.0) { 11.0 } else { 15.0 }), 5.0), ms(10.0), "it takes longer than thought");
        assert_eq!(stood(|_| Some(900.0), 5.0), HELD_AT_MOST);
    }

    #[test]
    fn a_card_without_work_sends_the_next_ones_sooner_until_it_seldom_happens() {
        let asked = ms(5.0);
        assert_eq!(learned(asked, asked, true, true), ms(6.0));
        assert_eq!(learned(ms(6.0), asked, true, false), ms(5.98));
        assert_eq!(learned(asked, asked, true, false), asked, "never later than asked");
        let needs = ms(7.0);
        let mut idle = 0;
        let settled = (0..2_000).fold(asked, |lead, _| {
            idle += u32::from(lead < needs);
            learned(lead, asked, true, lead < needs)
        });
        assert!((ms(6.9)..ms(8.1)).contains(&settled) && idle <= 45, "{settled:?}, {idle} times in 2000");
        assert_eq!((0..99).fold(asked, |lead, _| learned(lead, asked, true, true)), MOST_AHEAD);
    }

    #[test]
    fn a_bad_moment_is_soon_forgotten_once_no_image_is_held() {
        let asked = ms(5.0);
        assert_eq!((0..70).fold(MOST_AHEAD, |lead, _| learned(lead, asked, false, false)), asked);
        assert_eq!(learned(ms(9.0), asked, false, true), ms(9.0), "it left at once: a later one would do no better");
    }

    #[test]
    fn an_image_counts_once_and_only_teaches_when_it_could_be_held() {
        let (asked, mut departs) = (ms(5.0), Departs::NEW);
        departs.is_over(asked);
        assert_eq!((departs.told.others, departs.lead), (1, None), "the mouse was not read again");
        departs.image = Image { left: Some(Instant::now()), stood: ms(6.0), read: Some(ms(0.4)), idle: true };
        departs.is_over(asked);
        let Told { held, held_idle, stood, read, read_after, .. } = departs.told;
        assert_eq!((held, held_idle, stood, read, read_after, departs.lead), (1, 1, ms(6.0), 1, ms(0.4), Some(ms(6.0))));
        assert!(departs.image.left.is_none() && departs.image.stood.is_zero());
    }

    #[test]
    fn it_is_off_unless_asked_and_takes_a_number_of_milliseconds() {
        assert_eq!([None, Some(""), Some("0"), Some("off"), Some("-3"), Some("NaN")].map(ahead_by), [None; 6]);
        assert_eq!(["1", " on ", "true"].map(|asked| ahead_by(Some(asked))), [Some(AHEAD); 3]);
        assert_eq!(["3", "7.5", "0.5", "400"].map(|asked| ahead_by(Some(asked))), [ms(3.0), ms(7.5), ms(2.0), ms(12.0)].map(Some));
    }
}
