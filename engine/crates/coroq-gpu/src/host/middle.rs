// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod above;
mod ahead;
mod answers;
mod aside;
mod by_address;
mod calls;
pub(crate) mod carried;
mod checked;
mod compiled;
mod cost;
mod departs;
mod counters;
pub(crate) mod far;
pub(super) mod film;
pub(crate) mod fog;
mod fresh;
mod gates;
mod gesture;
mod hand;
mod hand_film;
mod histories;
mod holds;
mod lamps;
mod last_look;
mod late_pose;
mod layouts;
pub(crate) mod light;
mod mixed;
mod mouse;
mod next_body;
mod next_camera;
mod next_cloth;
mod notes;
mod on_time;
mod own_lists;
mod pace;
pub(crate) mod panes;
pub(crate) mod pieces;
mod queued;
mod shared;
pub(crate) mod smears;
mod steps;
mod still;
mod stood;
mod strands;
mod thread;
mod timed;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D12::{ID3D12CommandList, ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::core::Interface;

use super::asked_device::{self, Asked};
use super::deferred::Stored;
use super::flights::{Flight, Late, Line, RELAY_MOVED, line};
use super::frame_time::Origin;
use super::sends::park_prologue;
use super::submit::turn::{self, Turn};
use super::submit::STARTED;
use super::{Host, HostList, fail, fail_hr};
use crate::diag::long_present;
use crate::diag::turns::Turns;
use crate::memory::shadow::Shadow;
use crate::presentation::between::{CameraStep, Goes, takes_the_next_cloth};
use crate::presentation::middle_image::{self, FSR4, FSR4_LIGHT, RECONSTRUCTION, Stopped, unsupported};
use crate::presentation::upscale::middle_motion;
use crate::raytracing::structures::ahead as structures;
use crate::submission::barriers::card_writes::{Before, finish};
use crate::submission::barriers::record_on;
use crate::submission::queue::host_queues::GRAPHICS;
use crate::textures::resource::HostTexture;
use ahead::{Added, Ahead, Moved};
use ahead::Again;
use last_look::{Awaits, LastLook, When};
pub(super) use ahead::Aside as ReadAside;
pub(crate) use ahead::reads_are_noted;
pub(crate) use ahead::{TurnedByHand, title_looked_at, title_turned_by};
pub(super) use answers::{answered, answered_on_the_screen};
pub(crate) use by_address::stores_by_address;
pub(super) use calls::{Noted, before_this_one};
#[cfg(test)]
pub(crate) use calls::a_call_came_early_for_test;
pub(crate) use calls::{Asked as AskedAgain, Because, Call, not_made, time_since, upscaler_called_in_turn};
pub(crate) use checked::slot_shows_again;
pub(crate) use cost::led_by_the_title;
pub(crate) use film::{given_to_the_generator, middle_given_to_the_generator};
pub(super) use cost::{cost, paces_a_tick};
use gates::Gates;
pub(super) use gates::Look;
pub(crate) use hand::{Hand, presented as hand_presented};
pub(crate) use hand_film::hands_are_written;
pub(super) use fresh::mouse_is_read_again;
pub use fresh::{fresh_camera_will_turn, middle_image_stays_within, title_looks_at_most, title_looks_beyond};
pub use lamps::{middle_image_moves_lamps, title_drew_halos, title_took_its_lamps};
pub use mouse::{
    title_camera_took_the_mouse, title_let_the_mouse_go, title_mouse_is_followed, title_mouse_moved, title_mouse_turns_by,
    title_stick_leans,
};
pub(super) use carried::CarriedOver;
#[cfg(test)]
pub(crate) use aside::TELLS_AT_ONCE_FOR_TEST;
#[cfg(test)]
pub(crate) use fresh::{ARM_FOR_TEST, STOPS_FOR_TEST};
#[cfg(test)]
pub(crate) use last_look::{LAST_LOOK_IS_DUE_FOR_TEST, looks_once_more_for_test};
#[cfg(test)]
pub(crate) use late_pose::awaits_its_pose_past_the_last_look_for_test;
#[cfg(test)]
pub(crate) use mouse::READ_AT_ANY_TIME_FOR_TEST;
pub(super) use above::Read;
pub(crate) use above::{is_read_again, keeps_tops, note_read};
pub(super) use still::Alike;
pub(crate) use still::by_lamp;
pub(super) use still::by_lamp::{Notes as LampNotes, moved_by_us as a_lamps_twin_moves, read as a_lamp_is_read};
pub use next_body::{middle_image_takes_the_next_body, title_drew_its_body, title_posed_its_body, title_will_draw_its_body};
pub use next_camera::{the_eye_goes_round, title_chose_its_camera};
pub use next_cloth::{middle_image_takes_the_next_cloth, title_writes_cloth, title_wrote_cloth};
pub(super) use next_camera::off_the_card;
pub use pace::title_clock_moved;
pub use pieces::{pieces_sorted_since_the_last_line, title_looks_from};
pub(crate) use pace::{image_built, image_presented};
use queued::{Behind, Part};
pub(super) use shared::Followed;
#[cfg(test)]
pub(crate) use shared::GIVES_NOTHING_BACK_FOR_TEST;
pub(crate) use shared::{Class, asked_for as goes_with_shared_memory, asks_each_time, follows, keeps_aside};
use steps::Care;
pub(crate) use still::{
    Fills, Once, Word, begins_a_list_of_marks, carries_over, class_of, clears_again, drawn_once, hashed, keeps_shapes, once, onto_a_depth_cleared, onto_what_is_filled_once,
    runs_once,
    shares_its_memory, shares_the_memory_of_others, stands_where_read, stores_alone,
};
#[cfg(test)]
pub(crate) use ahead::{BESIDE_FOR_TEST, BODIES_GO_ON_FOR_TEST, CAMERA_FOR_TEST, GOINGS_FOR_TEST, LOOK_FAILS_FOR_TEST, MOVES_FOR_TEST, ONLY_GUESSES_FOR_TEST, RAYS_FOR_TEST, WIDEST_STEP_FOR_TEST, read_all_for_test, read_tables};
#[cfg(test)]
pub(crate) use ahead::{ONCE_MADE_FOR_TEST, ONCE_READ_FOR_TEST, bones_back_said_for_test};
#[cfg(test)]
pub(crate) use histories::for_test::writes_over_its_last as writes_over_its_last_for_test;
#[cfg(test)]
pub(crate) use lamps::halos_for_test;
#[cfg(test)]
pub(crate) use pace::presents_for_test;
#[cfg(test)]
pub(crate) use queued::BEHIND_FOR_TEST;
#[cfg(test)]
pub(crate) use still::{BUFFERS_SHARED_FOR_TEST, SHARED_FOR_TEST};
#[cfg(test)]
pub(crate) use still::kept::for_test::{
    grows as grows_hair_for_test, kept as kept_for_test, stands as stands_for_test, stands_for as stands_for_the_title_s_for_test,
};
use stood::Stood;
pub(super) use notes::are_taken as notes_are_taken;
pub(crate) use thread::is_over;
pub(crate) use departs::stands_before_the_first;
pub(super) use pace::presenting;
pub(super) use on_time::{asked as refreshes_are_wanted, held as title_image_was_held, is_drawn as title_image_is_drawn, middle_goes, middle_is_drawn, stands as refreshes_are_foreseen, waits as image_waits};
pub(super) use thread::{goes_first, lists_are_sent, stood_on_this_thread};

const SWITCH: &str = "COROQ_MIDDLE_IMAGE";
const UPSCALED_SWITCH: &str = "COROQ_MIDDLE_IMAGE_UPSCALED";
const UPSCALERS: [&str; 6] = ["dlss", RECONSTRUCTION, "fsr", FSR4, FSR4_LIGHT, "xess"];
const LOOK_AGAIN: Duration = Duration::from_millis(2);
const EVERY: Duration = Duration::from_secs(5);
const KNOWN_LOST_AFTER: Duration = Duration::from_secs(5);
const LOOKS: u32 = 5;
const RESTS_SWITCH: &str = "COROQ_MIDDLE_IMAGE_RESTS_AFTER";
const RESTS_AFTER: u32 = 240;
const UPSCALED_FOR_GOOD: u32 = 60;

static TURNS: Turns = Turns::of(SWITCH);
static PICTURE: Mutex<Option<Picture>> = Mutex::new(None);
static GATES: Mutex<Gates> = Mutex::new(Gates::new());
static DRAWN: AtomicU64 = AtomicU64::new(0);
static LEFT: [AtomicU64; Why::ALL.len()] = [const { AtomicU64::new(0) }; Why::ALL.len()];
static MOVED: AtomicU64 = AtomicU64::new(0);
static STOOD: Mutex<Stood> = Mutex::new(Stood::new());
static UPSCALED: AtomicBool = AtomicBool::new(false);
static UPSCALED_IN_A_ROW: AtomicU32 = AtomicU32::new(0);
static LAST_ASKED: AtomicUsize = AtomicUsize::new(UPSCALERS.len());
static EVER_ASKED: AtomicUsize = AtomicUsize::new(0);
static KEPT_AWAY: AtomicU32 = AtomicU32::new(0);
static DRAWN_AGAIN: AtomicBool = AtomicBool::new(false);
static BEFORE: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static REACHED: OnceLock<Event> = OnceLock::new();

struct Event(HANDLE);

unsafe impl Send for Event {}
unsafe impl Sync for Event {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    Elsewhere,
    AtOnce,
    Waited,
    Stood,
    Sizeless,
    GoesOn,
    Room,
    Card,
    Counters,
    NoCamera,
    Cut,
    Stops,
    Unread,
    Apart,
    Upscaled,
    Answered,
    Anywhere,
    Learnt,
    Shared,
    NotApart,
    Mixed,
    Gone,
    WrittenPast,
    Early,
    Sending,
}

impl Why {
    const ALL: [Why; 25] = [
        Why::Elsewhere,
        Why::AtOnce,
        Why::Waited,
        Why::Stood,
        Why::Sizeless,
        Why::GoesOn,
        Why::Room,
        Why::Card,
        Why::Counters,
        Why::NoCamera,
        Why::Cut,
        Why::Stops,
        Why::Unread,
        Why::Apart,
        Why::Upscaled,
        Why::Answered,
        Why::Anywhere,
        Why::Learnt,
        Why::Shared,
        Why::NotApart,
        Why::Mixed,
        Why::Gone,
        Why::WrittenPast,
        Why::Early,
        Why::Sending,
    ];

    fn in_the_menu(self) -> Stopped {
        match self {
            Why::Room => Stopped::NoRoom,
            Why::Card => Stopped::CardLate,
            Why::Upscaled => Stopped::Upscaled,
            _ => Stopped::NoneDrawn,
        }
    }

    fn said(self) -> &'static str {
        match self {
            Why::Elsewhere => "a submission of it went to another queue",
            Why::AtOnce => "a submission of it was waited for at once",
            Why::Waited => "the layer had to wait for its lists",
            Why::Stood => "the title stood still behind its fences",
            Why::Sizeless => "the card writes a range of no known size, or a very big one, in the title's graphics heap",
            Why::GoesOn => "the card writes in the title's graphics heap where it wrote for the image before",
            Why::Room => "no room for what it takes",
            Why::Card => "the card had not finished it in time",
            Why::Counters => "what the card writes over was not back as the title left it",
            Why::NoCamera => "no camera was found in what the title gives the card",
            Why::Cut => "the camera is not where it was going",
            Why::Stops => "the camera is coming to a stop",
            Why::Unread => "what the title gives the card could not be read",
            Why::Apart => "its camera or one of its objects lies outside the title's graphics heap",
            Why::Upscaled => "its upscaler keeps a history of its own and answers once an image",
            Why::Answered => "its upscaler gave no second answer, or had already answered the next image",
            Why::Anywhere => "a program of it writes by address, where is not known",
            Why::Learnt => "it clears a texture that was not yet known to be filled in the title's image only",
            Why::Shared => "a texture or a buffer filled lately in the title's image only shares its memory with others",
            Why::NotApart => "it reads what the title's image only fills, whose memory others share, and that was not kept apart yet",
            Why::Mixed => "a program that runs again stores where one of the title's image only does",
            Why::Gone => "what its lists read may be gone",
            Why::WrittenPast => "one of its lists, to be written a second time, had a part written past the packets it is kept in",
            Why::Early => "one of its lists was recorded before it was known to come",
            Why::Sending => "a submission of it was still on its way to the card",
        }
    }
}

struct Picture {
    first: u64,
    on: bool,
    written: Vec<(u64, u64)>,
    begun_anew: Vec<usize>,
    alike: Alike,
    stored: Vec<Stored>,
    groups: Vec<Part>,
    counters: counters::Left,
    layouts: layouts::Layouts,
    histories: histories::Histories,
    carried: CarriedOver,
    read_again: Vec<usize>,
    taken_back: Vec<usize>,
    followed: Followed,
    calls: Vec<calls::Called>,
    own: own_lists::OwnLists,
    reads: checked::Reads,
    once: calls::Once,
    above: above::Above,
    ahead: Option<Ahead>,
    telling: Option<Telling>,
    care: Care,
    upscaled: bool,
    fills_shared_pages: bool,
    noted: bool,
    refused: Option<Why>,
}

unsafe impl Send for Picture {}

enum Telling {
    Aside(aside::Aside),
    Here(Option<Added>),
}

impl Picture {
    fn at(first: u64, care: Option<Care>) -> Picture {
        let on = care.is_some();
        let as_the_last = [(upscaled_once(), Why::Upscaled), (still::on_shared_pages(), Why::Shared)];
        Picture {
            first,
            on,
            written: Vec::new(),
            begun_anew: Vec::new(),
            alike: Alike::default(),
            stored: Vec::new(),
            groups: Vec::new(),
            counters: counters::Left::default(),
            layouts: layouts::Layouts::default(),
            histories: histories::Histories::default(),
            carried: CarriedOver::default(),
            read_again: Vec::new(),
            taken_back: Vec::new(),
            followed: Followed::default(),
            calls: Vec::new(),
            own: own_lists::OwnLists::default(),
            reads: checked::Reads::begun(),
            once: calls::Once::default(),
            above: above::Above::default(),
            ahead: moves().then(Ahead::begun),
            telling: None,
            care: care.unwrap_or(Care::Usual),
            upscaled: false,
            fills_shared_pages: false,
            noted: true,
            refused: as_the_last.into_iter().find(|(refused, _)| on && *refused).map(|(_, why)| why),
        }
    }

    fn carries(&self) -> still::Carries {
        let whole = self.carried.whole();
        if !whole.light || !self.taken_back.iter().any(|texture| self.read_again.contains(texture)) {
            return whole;
        }
        light::not_followed("the title took one of its textures back, whose memory others share");
        still::Carries { light: false, ..whole }
    }

    fn is_drawn_again(&self) -> bool {
        self.on && self.refused.is_none()
    }

    fn asked(&self, moved: Option<&Moved>, by: f32) -> calls::Asked {
        let ahead = moved.and_then(Moved::ahead).unwrap_or(by);
        calls::Asked {
            share: self.ahead.as_ref().map_or(0.0, |told| told.share(ahead)),
            by,
            camera: moved.map_or(CameraStep::NONE, Moved::camera),
        }
    }

    fn leads_from_one(&self) -> bool {
        matches!(self.telling, Some(Telling::Aside(_))) || self.ahead.as_ref().is_some_and(Ahead::leads_from_one)
    }

    fn begins_to_tell(&mut self, (number, queue): (u64, usize), runs: &[&HostList]) {
        let Some(mut ahead) = self.ahead.take() else { return };
        self.telling = Some(match ahead.takes(number, queue, runs) {
            Some(added) if aside::wanted(added) => Telling::Aside(aside::takes(ahead, number, added)),
            added => {
                self.ahead = Some(ahead);
                Telling::Here(added)
            }
        });
    }

    fn tells(&mut self, host: &Host, (number, queue): (u64, usize), runs: &[&HostList]) {
        let telling = self.telling.take();
        if let Some(Telling::Aside(aside)) = telling {
            let aside::Back { ahead, said, .. } = aside.over();
            self.ahead.insert(ahead).goes_with(host, number, said);
            return;
        }
        let Some(ahead) = self.ahead.as_mut() else { return };
        let added = match telling {
            Some(Telling::Here(added)) => added,
            _ => ahead.takes(number, queue, runs),
        };
        added.into_iter().for_each(|added| ahead.sends(host, number, added));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Around {
    pub(crate) one_before: bool,
    pub(crate) one_after: bool,
}

pub(crate) fn around() -> Around {
    if !shown() {
        return Around::default();
    }
    let may_follow = super::middle_image_refused().is_none();
    lock(&PICTURE).as_ref().map_or_else(Around::default, |picture| Around {
        one_before: picture.leads_from_one(),
        one_after: may_follow && picture.is_drawn_again(),
    })
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wanted {
    Nothing,
    Price,
    Moved,
    Shown,
}

fn wanted_by(value: Option<&str>) -> Wanted {
    match value.map(str::trim) {
        Some("1" | "on" | "true" | "auto") => Wanted::Shown,
        Some("price") => Wanted::Price,
        Some("moved") => Wanted::Moved,
        _ => Wanted::Nothing,
    }
}

fn wanted() -> Wanted {
    static WANTED: OnceLock<Wanted> = OnceLock::new();
    *WANTED.get_or_init(|| {
        let wanted = wanted_by(Some(middle_image::word()));
        match wanted {
            Wanted::Nothing => match middle_image::kept_out() {
                Some(middle_image::Stopped::CardLost) if middle_image::lost_too_often().is_some() => tracing::info!(
                    target: "coroq_gpu::host",
                    lost = middle_image::lost_too_often(),
                    "the image in the middle: not asked for by itself with this version of Coroq and this driver, the card was lost that \
                     many times while it ran ({SWITCH}=auto: asked for)"
                ),
                Some(middle_image::Stopped::CardLost) => tracing::info!(
                    target: "coroq_gpu::host",
                    "the image in the middle: not asked for by itself in the session after a card lost while it ran \
                     ({SWITCH}=auto: asked for)"
                ),
                Some(why) => tracing::info!(
                    target: "coroq_gpu::host",
                    ?why,
                    "the image in the middle: not asked for by itself, what the game starts with would keep it away all along \
                     ({SWITCH}=auto: asked for)"
                ),
                None => {}
            },
            Wanted::Price => tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: each image's lists go to the card a second time once it has presented them, to \
                 read what that costs; nothing of the second one is shown ({SWITCH}=price)"
            ),
            Wanted::Moved => tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: each image's lists go to the card a second time once it has presented them, with what \
                 moves half a step on; nothing of the second one is shown ({SWITCH}=moved)"
            ),
            Wanted::Shown => tracing::info!(
                target: "coroq_gpu::host",
                by_itself = middle_image::comes_by_itself(),
                losses_counted_for = middle_image::this_pc(),
                "the image in the middle: each image's lists go to the card a second time once it has presented them, and the \
                 second one is shown between two of the title's ({SWITCH}=0: never)"
            ),
        }
        wanted
    })
}

pub(crate) fn asked() -> bool {
    wanted() != Wanted::Nothing
}

pub(crate) fn runs_again() -> bool {
    asked() && comes()
}

pub(crate) fn not_again(list: &HostList) {
    list.note_holds_no_words();
}

fn comes() -> bool {
    if super::present::middle::by_itself() {
        return middle_image::follows();
    }
    !middle_image::turned_off() && rests_after().is_none_or(|images| KEPT_AWAY.load(Ordering::Relaxed) < images)
}

fn rests_after_by(value: Option<&str>) -> Option<u32> {
    Some(value.and_then(|value| value.trim().parse().ok()).unwrap_or(RESTS_AFTER)).filter(|&images| images != 0)
}

fn rests_after() -> Option<u32> {
    static AFTER: OnceLock<Option<u32>> = OnceLock::new();
    *AFTER.get_or_init(|| rests_after_by(std::env::var(RESTS_SWITCH).ok().as_deref()))
}

fn note_kept_away() {
    let away = shown() && super::middle_image_refused().is_some();
    let images = if away { KEPT_AWAY.load(Ordering::Relaxed).saturating_add(1) } else { 0 };
    KEPT_AWAY.store(images, Ordering::Relaxed);
    if Some(images) == rests_after() && !super::present::middle::by_itself() {
        tracing::info!(
            target: "coroq_gpu::host",
            images,
            "the image in the middle: kept away for that many images, so nothing more is asked of the card for it until it can come \
             back ({RESTS_SWITCH}: how many, 0 never)"
        );
    }
}

pub(super) fn upscaled_once() -> bool {
    UPSCALED.load(Ordering::Relaxed)
}

fn note_upscaled(once: bool) {
    let in_a_row = if once { UPSCALED_IN_A_ROW.load(Ordering::Relaxed).saturating_add(1) } else { 0 };
    UPSCALED_IN_A_ROW.store(in_a_row, Ordering::Relaxed);
    UPSCALED.store(once, Ordering::Relaxed);
}

pub(super) fn stopped_by_the_upscaler() -> Stopped {
    let upscaler = last_upscaler();
    match upscaler {
        _ if asked_too(upscaler) && UPSCALED_IN_A_ROW.load(Ordering::Relaxed) < UPSCALED_FOR_GOOD => Stopped::UpscaledOnce,
        FSR4 | FSR4_LIGHT => Stopped::Fsr4,
        _ => Stopped::Upscaled,
    }
}

pub(super) fn on_shared_pages() -> bool {
    #[cfg(test)]
    if ON_SHARED_PAGES_FOR_TEST.load(Ordering::Relaxed) {
        return true;
    }
    still::on_shared_pages()
}

#[cfg(test)]
pub(super) static ON_SHARED_PAGES_FOR_TEST: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(super) fn upscaled_for_test(once: bool) {
    note_upscaled(once);
}

pub(super) fn moves() -> bool {
    matches!(wanted(), Wanted::Moved | Wanted::Shown)
}

pub(crate) fn shown() -> bool {
    wanted() == Wanted::Shown
}

fn upscaled_by(value: Option<&str>, unsupported: impl Fn(&str) -> bool) -> Vec<&'static str> {
    let all = value.map(str::trim).filter(|value| !value.is_empty()).map(|value| wanted_by(Some(value)) == Wanted::Shown);
    UPSCALERS.into_iter().filter(|upscaler| all.unwrap_or_else(|| !unsupported(upscaler))).collect()
}

pub(crate) fn upscaled_too(upscaler: &str) -> bool {
    let at = UPSCALERS.iter().position(|named| *named == upscaler).unwrap_or(UPSCALERS.len());
    LAST_ASKED.store(at, Ordering::Relaxed);
    let too = asked_too(upscaler);
    let new = |seen: usize| seen >> at & 1 == 0;
    if too && new(EVER_ASKED.load(Ordering::Relaxed)) && new(EVER_ASKED.fetch_or(1 << at, Ordering::Relaxed)) {
        tracing::info!(
            target: "coroq_gpu::host",
            upscaler,
            "the image in the middle: this upscaler answers for it, for the first time"
        );
    }
    too
}

pub(crate) fn last_upscaler() -> &'static str {
    UPSCALERS.get(LAST_ASKED.load(Ordering::Relaxed)).unwrap_or(&"none")
}

fn asked_too(upscaler: &str) -> bool {
    static BY: OnceLock<Vec<&'static str>> = OnceLock::new();
    let by = || {
        let by = upscaled_by(std::env::var(UPSCALED_SWITCH).ok().as_deref(), unsupported);
        tracing::info!(
            target: "coroq_gpu::host",
            by = %by.join(", "),
            "the image in the middle: these upscalers are asked again for it between the two parts of the title's list, no image \
             goes with the others (COROQ_MIDDLE_IMAGE_FSR, COROQ_MIDDLE_IMAGE_FSR4, COROQ_MIDDLE_IMAGE_XESS and \
             COROQ_MIDDLE_IMAGE_RR: 1 for one with it too, light for FSR 4 Light alone; {UPSCALED_SWITCH}: 1 for all of \
             them, 0 for none)"
        );
        by
    };
    asked() && BY.get_or_init(by).contains(&upscaler)
}

fn with_an_upscaler() -> bool {
    UPSCALERS.into_iter().any(asked_too)
}

#[cfg(test)]
pub(crate) fn calls_ended_after_an_answer_for_test() -> u64 {
    calls::ended_after_an_answer_for_test()
}

#[cfg(test)]
pub(crate) static MEANWHILE_FOR_TEST: OnceLock<fn()> = OnceLock::new();

#[cfg(test)]
pub(crate) static AT_WORK_FOR_TEST: OnceLock<fn() -> bool> = OnceLock::new();

#[cfg(test)]
pub(crate) fn lands_meanwhile() {
    lock(&GATES).lets_go_all_but_the_sent();
    RELAY_MOVED.notify_one();
    let until = Instant::now() + patience();
    while super::finished() + 1 < super::started() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[cfg(test)]
pub(crate) static MISSES_FOR_TEST: OnceLock<fn() -> bool> = OnceLock::new();

#[cfg(test)]
fn misses_for_test() -> bool {
    MISSES_FOR_TEST.get().is_some_and(|misses| misses())
}

#[cfg(test)]
fn for_test(what: &str) -> bool {
    std::env::var("COROQ_MIDDLE_IMAGE_FOR_TEST").is_ok_and(|v| v == what)
}

#[cfg(not(test))]
fn for_test(_: &str) -> bool {
    false
}

fn no_room_for_test() -> bool {
    static ASKED: AtomicU64 = AtomicU64::new(0);
    for_test("room") && matches!(ASKED.fetch_add(1, Ordering::Relaxed) % 14, 0 | 2 | 5 | 9)
}

pub(crate) fn goes_to_the_next_camera() -> bool {
    next_camera::wanted() && middle_image::shown()
}

pub(crate) fn foresees_the_next_camera() -> bool {
    next_camera::foresees()
}

fn reached() -> &'static Event {
    REACHED.get_or_init(|| match unsafe { CreateEventW(None, false, false, None) } {
        Ok(event) => Event(event),
        Err(e) => fail(format_args!("no event to wait for an image to be drawn again ({e})")),
    })
}

fn look_again() {
    if let Some(event) = REACHED.get() {
        _ = unsafe { SetEvent(event.0) };
    }
}

fn on_the_software_card() -> bool {
    asked_device::asked() == Asked::Software
}

fn patience() -> Duration {
    if on_the_software_card() && !for_test("stands") { Duration::from_secs(60) } else { Duration::from_millis(50) }
}

fn patience_with_the_card() -> Duration {
    match on_the_software_card() {
        _ if for_test("in vain") => Duration::from_millis(50),
        true => Duration::from_secs(1200),
        false => Duration::from_secs(2),
    }
}

pub(super) fn stands_at() -> Option<String> {
    let host = super::host()?;
    calls::stands_at(host.completed(&host.fences[GRAPHICS])?)
}

pub(super) fn stood() -> String {
    let done = super::made().and_then(|host| host.completed(&host.fences[GRAPHICS]));
    let done = done.or_else(|| super::queue_trail::last_seen(super::queue_trail::Fence::Graphics));
    let left = done.and_then(calls::left_after).unwrap_or_else(|| "what was sent for them is not known".to_owned());
    format!("{}; {left}", middle_image::stood())
}

fn stands_in_it(stood: holds::Stood) -> ! {
    middle_image::stopped_in_it();
    fail(format_args!(
        "the image in the middle: the card had not finished a part of the title's image after {} ms, and the parts before it had \
         gone again; {}",
        stood.after.as_millis(),
        stood.seen
    ))
}

#[cfg(test)]
pub(crate) fn the_card_is_through_for_test() {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Direct3D12::{D3D12_FENCE_FLAG_NONE, ID3D12Fence};

    super::issue::drain(super::issue::Why::Own);
    let host = crate::host::host().expect("the software card");
    unsafe {
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("a fence");
        host.queues[GRAPHICS].Signal(&fence, 1).expect("signalled");
        fence.SetEventOnCompletion(1, HANDLE::default()).expect("done");
    }
}

#[cfg(test)]
pub(crate) fn waits_in_vain() {
    _ = crate::host::host().expect("the software card").waits_for_the_title(u64::MAX - 1);
}

fn left(why: Why) {
    if why == Why::NoCamera {
        super::present::middle::shows_no_world();
    }
    middle_image::missed(why.in_the_menu());
    let count = LEFT[why as usize].fetch_add(1, Ordering::Relaxed) + 1;
    if count.is_power_of_two() {
        tracing::info!(target: "coroq_gpu::host", count, "the image in the middle: not drawn, {} ({SWITCH})", why.said());
    }
}

pub(super) fn times_the_lists() -> usize {
    if asked() { 3 } else { 1 }
}

pub(super) fn begins(number: u64, theirs: bool, late: bool, queue: usize) {
    if !asked() || !theirs {
        return;
    }
    if queue != GRAPHICS {
        fresh::another_queue_works();
    } else {
        super::host().into_iter().for_each(departs::sees);
    }
    let mut picture = lock(&PICTURE);
    if picture.is_none() {
        if !late {
            return;
        }
        ahead::another_title_image_begins();
        let whole = notes::image_begins();
        let on = whole
            && TURNS.on_in_flight()
            && !lock(&STOOD).rests(Instant::now())
            && (!shown() || super::middle_image_refused().is_none());
        let begun = Picture::at(number, on.then(steps::next).flatten());
        DRAWN_AGAIN.store(begun.is_drawn_again(), Ordering::Relaxed);
        middle_image::title_image_begins(begun.is_drawn_again());
        if begun.is_drawn_again() {
            lock(&GATES).close(number);
        }
        *picture = Some(begun);
        next_camera::first_list();
    }
    let why = if queue != GRAPHICS { Some(Why::Elsewhere) } else { (!late).then_some(Why::AtOnce) };
    if let (Some(picture), Some(why)) = (picture.as_mut(), why) {
        refuse(picture, why);
    }
}

fn refuse(picture: &mut Picture, why: Why) {
    if picture.is_drawn_again() {
        picture.refused = Some(why);
        picture.groups.clear();
        picture.own = own_lists::OwnLists::default();
        picture.calls.iter_mut().for_each(calls::Called::given_up);
        lock(&GATES).open(picture.first);
        RELAY_MOVED.notify_one();
    }
}

pub(super) fn begins_to_tell(of: (u64, usize), runs: &[&HostList]) {
    if asked()
        && aside::asked()
        && let Some(picture) = lock(&PICTURE).as_mut()
    {
        picture.begins_to_tell(of, runs);
    }
}

pub(super) fn goes_at_once(runs: &[&HostList]) {
    if asked() {
        for run in runs {
            let mut work = run.deferred();
            let nobody_waits_for = (work.read_aside.take(), work.called_again.take());
            drop(work);
            drop(nobody_waits_for);
        }
    }
}

pub(super) fn closes(list: &HostList) {
    if DRAWN_AGAIN.load(Ordering::Relaxed) {
        ahead::closes(list);
    }
}

pub(super) fn goes(list: &HostList) {
    if asked()
        && let Some(picture) = lock(&PICTURE).as_mut().filter(|picture| picture.is_drawn_again())
    {
        picture.layouts.note(list);
    }
}

pub(super) fn sends(host: &Host, (number, queue): (u64, usize), runs: &[&HostList], lists: &[Option<ID3D12CommandList>], ends: &[usize]) {
    if !asked() {
        return;
    }
    let mut picture = lock(&PICTURE);
    let Some(picture) = picture.as_mut() else { return };
    picture.tells(host, (number, queue), runs);
    if let Some(ahead) = &picture.ahead {
        pieces::follow_the_hand(runs, ahead.laid_by_the_hand());
    }
    if number == picture.first && picture.is_drawn_again() {
        picture.histories.found(host, number, &picture.layouts);
    }
    let before = lock(&BEFORE);
    for run in runs {
        let noted = notes::a_list_goes(run.is_noted());
        picture.noted &= noted;
        let mut work = run.deferred();
        let call = work.called_again.take();
        picture.written.extend(counters::places(&work.heap_writes));
        picture.upscaled |= work.goes_only_once;
        picture.fills_shared_pages |= work.fills_shared_pages;
        picture.histories.note(&work.histories);
        picture.carried = picture.carried.with(work.carried);
        picture.alike = picture.alike.with(work.alike);
        picture.read_again.extend_from_slice(&work.read_again);
        picture.taken_back.extend_from_slice(&work.taken_back);
        picture.followed.then(&mut work.followed);
        if work.goes_in_the_first_image {
            picture.once.note(run);
        }
        picture.above.note(run, &work);
        if picture.is_drawn_again() {
            picture.begun_anew.extend_from_slice(&work.begun_anew);
            picture.stored.extend_from_slice(&work.stored);
            let kept = match (picture.upscaled, work.stores_anywhere) {
                (true, _) => Err(Why::Upscaled),
                (_, true) => Err(Why::Anywhere),
                _ if work.holds_no_words || !noted => Err(Why::Early),
                _ => picture.counters.keep(&work.heap_writes, &before),
            };
            drop(work);
            let called = kept.and_then(|()| call.map(|call| calls::Called::of(run, call, lists)).transpose());
            match called {
                Ok(called) => picture.calls.extend(called),
                Err(why) => refuse(picture, why),
            }
        } else if picture.on && on_the_software_card() {
            counters::say(&work.heap_writes, &before);
        }
    }
    if !picture.is_drawn_again() {
        return;
    }
    if let Err(why) = picture.own.ask(runs, lists) {
        refuse(picture, why);
        return;
    }
    picture.reads.sends(number, runs);
    let mut from = 0;
    for end in ends.iter().copied().filter(|&end| end < lists.len()).chain([lists.len()]) {
        if end > from {
            picture.groups.push(Part { of: number, lists: lists[from..end].to_vec() });
            from = end;
        }
    }
}

pub(super) fn reads_behind(host: &Host, number: u64) -> Option<ID3D12CommandList> {
    if !asked() || !ahead::looks_at_the_card() {
        return None;
    }
    lock(&PICTURE).as_mut()?.ahead.as_mut()?.reads_behind(host, number)
}

pub(super) fn look(line: &Line, landable: usize, done: u64) -> Look {
    if !asked() {
        return Look::Land(landable);
    }
    let numbers = line.line[..landable].iter().map(|item| match item {
        Late::Run(flight) => Some(flight.number),
        _ => None,
    });
    ahead::landed(done);
    lock(&GATES).look(numbers, landable, done)
}

#[derive(Default)]
pub(super) struct Patience {
    of: (u64, usize),
    since: Option<Instant>,
}

impl Patience {
    fn over(&mut self, of: (u64, usize), all_done: bool, now: Instant, most: Duration) -> bool {
        if !all_done || self.of != of {
            *self = Patience { of, since: all_done.then_some(now) };
            return false;
        }
        now.saturating_duration_since(*self.since.get_or_insert(now)) >= most
    }

    pub(super) fn stand(&mut self, line: MutexGuard<'static, Line>, first: u64, landable: usize) -> MutexGuard<'static, Line> {
        let items = line.line.len();
        if self.over((first, items), items == landable, Instant::now(), patience()) && lock(&GATES).let_go(first) {
            left_behind(first, Why::Stood);
            if let Some(rest) = lock(&STOOD).one_more(Instant::now()) {
                tracing::warn!(
                    target: "coroq_gpu::host",
                    "the image in the middle: none is drawn for {} s, the title stood still behind {} images within {} s ({SWITCH})",
                    rest.as_secs(),
                    stood::MOST,
                    stood::WITHIN.as_secs()
                );
            }
            return line;
        }
        RELAY_MOVED.wait_timeout(line, LOOK_AGAIN).unwrap_or_else(|e| e.into_inner()).0
    }
}

fn left_behind(first: u64, why: Why) {
    match lock(&PICTURE).as_mut() {
        Some(picture) if picture.first == first && picture.refused.is_none() => {
            picture.refused = Some(why);
            picture.groups.clear();
            picture.own = own_lists::OwnLists::default();
            picture.calls.iter_mut().for_each(calls::Called::given_up);
        }
        _ => left(why),
    }
}

pub(super) fn waited_for(line: &Line) {
    if !asked() || line.settling {
        return;
    }
    let oldest = line.line.iter().find_map(|item| match item {
        Late::Run(flight) => Some(flight.number),
        _ => None,
    });
    let gone = oldest.and_then(|oldest| lock(&GATES).let_go_at(oldest));
    if let Some(first) = gone {
        left_behind(first, Why::Waited);
        RELAY_MOVED.notify_one();
    }
}

pub(crate) struct ToShow {
    pub(crate) texture: Arc<HostTexture>,
    pub(crate) over: Vec<Arc<HostTexture>>,
    pub(crate) frame: u64,
}

#[cfg(test)]
pub(crate) static CAMERAS_FOR_TEST: Mutex<Vec<(TurnedByHand, Option<CameraStep>)>> = Mutex::new(Vec::new());

struct Given {
    picture: Picture,
    by: f32,
    to_show: Option<ToShow>,
}

pub(crate) struct Guides {
    pub(crate) camera: CameraStep,
    pub(crate) hand: Hand,
    pub(crate) share: f32,
    pub(crate) vectors: Option<ID3D12Resource>,
    pub(crate) depth: Option<ID3D12Resource>,
    pub(crate) leads_to_the_title: bool,
}

impl Guides {
    fn of(picture: &Picture, moved: Option<&Moved>, by: f32) -> Guides {
        let calls::Asked { share, camera, .. } = picture.asked(moved, by);
        let as_shown = || hand::half_way(None, Goes::AsItWent, 0.0);
        let hand = moved.map_or_else(as_shown, |moved| moved.hand(by));
        let (vectors, leads_to_the_title) = (middle_motion::of_this_image(), middle_motion::leads_to_the_title());
        Guides { camera, hand, share, vectors, depth: middle_motion::depth_of_this_image(), leads_to_the_title }
    }

    #[cfg(test)]
    pub(crate) fn for_test(camera: CameraStep) -> Guides {
        let hand = hand::half_way(None, Goes::ToTheNext, 0.5);
        Guides { camera, hand, share: 1.0, vectors: None, depth: None, leads_to_the_title: false }
    }
}

pub(crate) fn again(to_show: Option<ToShow>) {
    if !asked() {
        return;
    }
    note_kept_away();
    #[cfg(test)]
    lock(&CAMERAS_FOR_TEST).push((title_turned_by(), None));
    let by = pace::half_way_to_the_next();
    next_camera::presented(super::host().and_then(Host::frame_now));
    let Some(mut picture) = lock(&PICTURE).take() else { return };
    departs::is_over();
    notes::image_ends(picture.noted);
    picture.ahead.iter().for_each(Ahead::is_shown);
    *lock(&BEFORE) = std::mem::take(&mut picture.written);
    picture.histories.ends();
    note_upscaled(picture.upscaled);
    let followed = shared::follows().then(|| shared::judged(std::mem::take(&mut picture.followed)));
    still::shared_pages_filled(followed.map_or(picture.fills_shared_pages, |judged| judged.reads_the_last));
    if picture.telling.is_some() {
        refuse(&mut picture, Why::Sending);
    } else if still::filled_once(&picture.begun_anew) {
        refuse(&mut picture, Why::Learnt);
    } else if still::on_shared_pages() {
        refuse(&mut picture, Why::Shared);
    } else if followed.is_some_and(|judged| !judged.fits) {
        refuse(&mut picture, Why::NotApart);
    } else if picture.alike.goes_both_ways() || mixed::stores(&mut picture.stored) {
        refuse(&mut picture, Why::Mixed);
    } else {
        let Picture { ahead, stored, .. } = &mut picture;
        ahead.iter_mut().for_each(|ahead| ahead.judges_the_lamps(stored));
    }
    #[cfg(test)]
    if for_test("missed") && misses_for_test() {
        refuse(&mut picture, Why::Learnt);
    }
    if !picture.is_drawn_again() {
        picture.refused.into_iter().for_each(left);
        pace::shown().into_iter().for_each(fresh::between_was_not_shown);
        super::host().into_iter().for_each(|host| host.puts_back(&picture));
        return;
    }
    let to_show = to_show.filter(|_| shown() && super::middle_image_refused().is_none());
    if let Some(given) = thread::takes(Given { picture, by, to_show }) {
        given.goes();
    }
}

impl Given {
    fn goes(mut self) {
        let Some(host) = super::host() else { return };
        let image = pace::shown();
        middle_motion::begins();
        let Some(drawn) = host.sent_again(&mut self.picture, self.by) else {
            image.into_iter().for_each(fresh::between_was_not_shown);
            return;
        };
        let (mut guides, mut at_once) = (None, false);
        match drawn {
            Ok(moved) => {
                DRAWN.fetch_add(1, Ordering::Relaxed);
                let told = Guides::of(&self.picture, moved.as_ref(), self.by);
                #[cfg(test)]
                lock(&CAMERAS_FOR_TEST).last_mut().into_iter().for_each(|last| last.1 = Some(told.camera));
                guides = Some(told);
                ahead::drawn(moved);
                at_once = steps::drawn();
            }
            Err(why) => left(why),
        }
        said(at_once);
        let is_shown = guides.zip(self.to_show.as_ref()).is_some_and(|(guides, to_show)| {
            let ToShow { texture, over, frame } = to_show;
            host.present_middle(texture, over, *frame, &guides)
        });
        if !is_shown {
            image.into_iter().for_each(fresh::between_was_not_shown);
        }
    }
}

fn said(at_once: bool) {
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut since = lock(&SINCE);
        let now = Instant::now();
        let each = at_once || cfg!(test) || on_the_software_card();
        if !each && now.saturating_duration_since(*since.get_or_insert(now)) < EVERY {
            return;
        }
        *since = Some(now);
    }
    let drawn = DRAWN.swap(0, Ordering::Relaxed);
    let left: Vec<String> = Why::ALL
        .into_iter()
        .map(|why| (why, LEFT[why as usize].load(Ordering::Relaxed)))
        .filter(|(_, count)| *count > 0)
        .map(|(why, count)| format!("{count} as {}", why.said()))
        .collect();
    let [ranges, bytes, alike, in_another_order, apart, own, own_apart] = counters::taken();
    tracing::info!(
        target: "coroq_gpu::host",
        "the image in the middle: {drawn} drawn since the last line; not drawn since the start: {}; ranges the card writes \
         in the title's graphics heap: {ranges} put back ({bytes} bytes), {own} of the card's own left as they were, \
         {alike} ended as in the first image, {in_another_order} with the same words in another order, {apart} apart \
         ({own_apart} of them the card's own); {} texture ranges back in the layout they began in; {}; {}; {}{}{} ({SWITCH})",
        if left.is_empty() { "none".to_owned() } else { left.join(", ") },
        MOVED.swap(0, Ordering::Relaxed),
        still::recorded(),
        checked::taken(),
        if moves() {
            let exact = if with_an_upscaler() {
                format!("{}; {}; ", calls::taken(), middle_motion::taken())
            } else {
                String::new()
            };
            format!("{}; {}; {}; {exact}{}", ahead::taken(), pace::taken(), next_camera::taken(), histories::taken())
        } else {
            String::new()
        },
        cost::taken(),
        format_args!(
            "{}{}{}{}{}{}{}",
            thread::taken(),
            aside::taken(drawn),
            queued::taken(),
            last_look::taken() + &late_pose::taken() + &fresh::taken() + &on_time::taken() + &departs::taken() + &answers::taken(),
            own_lists::taken(drawn),
            still::taken_alike() + &shared::taken() + &above::taken(),
            smears::taken()
        ),
    );
    if let Some(ranges) = counters::not_compared() {
        tracing::info!(
            target: "coroq_gpu::host",
            "the image in the middle: ranges of the card's own left as they were and NOT compared since the last line: {ranges} \
             ({SWITCH})"
        );
    }
}

impl Host {
    fn sent_again(&self, picture: &mut Picture, by: f32) -> Option<Result<Option<Moved>, Why>> {
        let mut moved = match picture.ahead.as_ref().map(|ahead| ahead.moved(by)).transpose() {
            Ok(moved) => moved,
            Err(why) => {
                let owes = picture.ahead.as_ref().is_some_and(Ahead::owes);
                let mut submitted = owes.then(|| turn::take(&self.submitted));
                let ours = if picture.ahead.as_ref().is_some_and(Ahead::owes_bones) {
                    let ours = lock(&GATES).take(picture.first);
                    let ends = submitted.as_mut().map_or(0, |submitted| self.sends_back(submitted, picture, ours));
                    if ours {
                        lock(&GATES).opens_at(picture.first, ends);
                    }
                    ours
                } else {
                    let ours = lock(&GATES).let_go(picture.first);
                    if let Some(submitted) = submitted.as_mut().filter(|_| ours) {
                        self.sends_back(submitted, picture, true);
                    }
                    ours
                };
                drop(submitted);
                RELAY_MOVED.notify_one();
                return ours.then_some(Err(why));
            }
        };
        let mut submitted = turn::take(&self.submitted);
        if !lock(&GATES).take(picture.first) {
            if picture.ahead.as_ref().is_some_and(Ahead::owes_bones) {
                self.sends_back(&mut submitted, picture, false);
            }
            return None;
        }
        let (ends, drawn, last) = self.sent_in_our_turn(&mut submitted, picture, moved.as_mut(), by);
        ahead::went_back(ends);
        moved.iter_mut().for_each(|moved| moved.is_over_at(ends, drawn.is_ok()));
        lock(&GATES).opens_at(picture.first, ends);
        drop(submitted);
        RELAY_MOVED.notify_one();
        moved.iter().for_each(Moved::learns_its_cloth);
        last.into_iter().for_each(|last| self.learns_from(last));
        Some(drawn.map(|()| moved))
    }

    fn puts_back(&self, picture: &Picture) {
        if picture.ahead.as_ref().is_some_and(Ahead::owes) {
            self.sends_back(&mut turn::take(&self.submitted), picture, true);
        }
    }

    fn sends_back(&self, turn: &mut Turn<'_>, picture: &Picture, title_waits: bool) -> u64 {
        match picture.ahead.as_ref().filter(|ahead| ahead.owes()) {
            Some(ahead) => {
                let ends = self.sent_beside(turn, |number, send| send(&ahead.back(self, number, title_waits)));
                ahead::went_back(ends);
                ends
            }
            None => 0,
        }
    }

    fn learns_from(&self, mut last: LastLook) {
        let there = last.has_yet_to_see().and_then(|fence| Some((fence, self.waits_for_the_title(fence)?)));
        there.into_iter().for_each(|(fence, at)| last.sees(fence, at));
        last.is_over();
    }

    fn sent_in_our_turn(
        &self, turn: &mut Turn<'_>, picture: &mut Picture, mut moved: Option<&mut Moved>, by: f32,
    ) -> (u64, Result<(), Why>, Option<LastLook>) {
        let widest = |moved: Option<&Moved>| moved.map_or(0.0, Moved::widest_step);
        let bodies_go_on = |moved: Option<&Moved>| moved.is_some_and(Moved::bodies_go_on);
        let whole = picture.carries();
        let carries = |moved: Option<&Moved>| if moved.is_some_and(Moved::carries_over) { whole } else { still::Carries::default() };
        let lamps = |moved: Option<&Moved>| moved.map_or(0, Moved::lamps_kept);
        let mut left = still::Left::out(widest(moved.as_deref()), bodies_go_on(moved.as_deref()), carries(moved.as_deref()))
            .with_lamps(lamps(moved.as_deref()));
        if left.cuts_a_texture_in_two() {
            return (self.sends_back(turn, picture, true), Err(Why::Mixed), None);
        }
        let (mut drawn, mut over) = (Ok(()), None);
        let ends = self.sent_beside(turn, |number, send| {
            let (mut undone, mut behind, mut last) = (None, None, None);
            let mut ready = || -> Result<_, Why> {
                let put_back = picture.counters.put_back(self, number)?;
                undone = picture.counters.as_the_first_left_it(self, number)?;
                if put_back.is_none() && picture.care == Care::Usual {
                    behind = Behind::the_titles(&picture.groups);
                }
                let first = match &behind {
                    Some(behind) => behind.leaves_by(|| send(&[])),
                    None => send(&[put_back]),
                };
                if behind.is_none() {
                    calls::went(first, None, 0, &[]);
                }
                last = behind.as_ref()
                    .filter(|_| next_camera::looks_at_the_last() || next_body::comes_after_the_camera())
                    .map(|behind| behind.last_look(first, moved.as_deref().map_or(Awaits::Nothing, Moved::awaits)));
                let recorded = |moved: Option<&Moved>| moved.map_or(Ok(Default::default()), |moved| moved.lists(self, number));
                let mut lists = Ok(recorded(moved.as_deref())?);
                let mut begins = Ok(self.begins_again(picture, number, left)?);
                let ends = self.ends_again(picture, number)?;
                let (mut placed_again, mut posed_again, mut posed, mut at_the_last_look) = (None, None, None, false);
                let mut waited_for_its_pose = false;
                let look = |when: When, card_is_free: bool| {
                    let since = Instant::now();
                    let before = moved.as_deref().map_or(Awaits::Nothing, Moved::awaits);
                    let both = picture.ahead.as_ref().zip(moved.as_deref_mut());
                    let again = both.map_or(Again::Not, |(ahead, moved)| ahead.goes_to_the_next(moved, by, (when, card_is_free)));
                    if again != Again::Not {
                        let found = since.elapsed();
                        let moved = moved.as_deref();
                        match again {
                            Again::Body => posed = moved.map(|moved| moved.lists_of_its_body(self, number)),
                            _ => (lists, posed) = (recorded(moved), None),
                        }
                        let now = left.once_aimed_again(widest(moved), bodies_go_on(moved), carries(moved)).with_lamps(lamps(moved));
                        if now != left {
                            left = now;
                            begins = if left.cuts_a_texture_in_two() { Err(Why::Mixed) } else { self.begins_again(picture, number, left) };
                        }
                        let took = Some([found, since.elapsed() - found]);
                        if again == Again::Body {
                            posed_again = took;
                        } else {
                            (placed_again, at_the_last_look) = (took, when == When::TheLast);
                        }
                    }
                    let awaits = moved.as_deref().map_or(Awaits::Nothing, Moved::awaits);
                    waited_for_its_pose |= late_pose::waits_on(before, awaits, when);
                    let awaits = match awaits {
                        Awaits::Pose if waited_for_its_pose => Awaits::Pose,
                        Awaits::Hand if waited_for_its_pose => Awaits::Nothing,
                        awaits => awaits.once_looked(before, when),
                    };
                    if behind.is_some() { awaits } else { Awaits::Camera { or_goes_without: false } }
                };
                let reached = {
                    let _part = long_present::inside(long_present::Part::Card);
                    self.card_reached(first, last.as_mut(), look)
                };
                if !reached {
                    return Err(Why::Card);
                }
                if moved.as_deref().is_some_and(Moved::is_left_out) {
                    return Err(Why::Cut);
                }
                let goes = Instant::now();
                if behind.is_none() {
                    counters::look_back();
                    if !picture.counters.are_back() {
                        return Err(Why::Counters);
                    }
                }
                let both = picture.ahead.as_ref().zip(moved.as_deref_mut());
                let dressed = both.map(|(ahead, moved)| ahead.dresses(moved, (self, number))).transpose()?.flatten();
                moved.as_deref_mut().into_iter().for_each(Moved::goes);
                checked::all(self, &picture.reads, behind.is_none())?;
                let ([now, was, grown, back], begins) = (lists?, begins?);
                let as_first_posed = [None, None, grown, back];
                let is_posed_again = posed.is_some();
                let [pose, unposed, grown, back] = posed.unwrap_or(Ok(as_first_posed))?;
                let of_the_pose = |list| is_posed_again.then_some(list);
                let held = moved.as_deref_mut().and_then(|moved| moved.looks_at_what_the_card_holds(self, number));
                if held.is_some() && for_test("refused") {
                    return Err(Why::Card);
                }
                let made = moved.as_deref();
                let asked = picture.asked(made, by);
                let mut answers: Vec<_> = picture.calls.iter_mut().map(|call| call.again(self, number, &asked)).collect::<Result<_, _>>()?;
                answers.extend(picture.own.answers(number)?);
                let went = goes.elapsed();
                let took = placed_again.map(|[found, written]| found + written + went);
                if let Some([found, written]) = placed_again {
                    last_look::placed_again([found, written, went]);
                }
                took.into_iter().for_each(crate::presentation::lead::placed_again);
                if let Some(last) = &mut last {
                    let in_time = last.goes(took.filter(|_| at_the_last_look), self.completed(&self.fences[GRAPHICS]).unwrap_or(0));
                    if let Some([found, written]) = posed_again {
                        last_look::posed_again([found, written, went], in_time);
                    }
                }
                if behind.is_none() {
                    made.into_iter().for_each(|moved| moved.fill(None));
                }
                let first = held.into_iter().map(Some).chain([Some(begins), now]);
                let begins: Vec<_> = first.chain(of_the_pose(pose)).chain(dressed.map(Some)).chain([grown]).collect();
                let ends: Vec<_> = [back, Some(ends)].into_iter().chain(of_the_pose(unposed)).chain([was]).collect();
                Ok((answers, begins, ends))
            };
            let (answers, begins, mut ends) = match ready() {
                Ok(ready) => ready,
                Err(why) => {
                    drawn = Err(why);
                    let [turned, bones] = picture.ahead.as_ref().map(|ahead| ahead.back(self, number, true)).unwrap_or_default();
                    return send(&[undone, turned, bones]);
                }
            };
            let (mut part, parts) = (0, begins.len() + picture.groups.len() + ends.len());
            let mut sent = |of: Option<u64>, lists: &[Option<ID3D12CommandList>], last: bool| {
                let ends = send(lists);
                part += 1;
                calls::went(ends, of, part, lists);
                if picture.care == Care::PartByPart || (picture.care == Care::Whole && last) {
                    self.stops_unless_done(ends, part, parts.max(part));
                }
                ends
            };
            begins.into_iter().for_each(|list| _ = sent(None, &[list], false));
            let (mut before, stay) = (None, picture.above.left_out(left));
            for (part, Part { of, lists }) in picture.groups.iter().enumerate() {
                if before.replace(of) != Some(of) {
                    if let Some(behind) = &behind {
                        let there = self.waits_for_the_title(behind.may_go_once(part));
                        last.iter_mut().zip(there).for_each(|(last, at)| last.sees(behind.may_go_once(part), at));
                        moved.as_deref().into_iter().for_each(|moved| moved.fill(Some(*of)));
                    }
                    timed::keeps_the_titles(*of);
                }
                behind.iter().for_each(|behind| behind.goes(part, self.completed(&self.fences[GRAPHICS])));
                let lists = calls::answered_by(&answers, &stay.out_of(picture.once.left_out_of(lists.clone(), left)));
                let upscaled = &answers[..picture.calls.len().min(answers.len())];
                calls::sends_of(upscaled, lists).into_iter().for_each(|lists| _ = sent(Some(*of), &lists, false));
            }
            if behind.is_some() {
                counters::look_back();
            }
            over = last.take();
            ends.extend(moved.as_deref().and_then(|moved| moved.bones_back(self, number)).map(Some));
            let (last, ends_of_ours) = (ends.len(), ends.into_iter().zip(1..));
            ends_of_ours.fold(0, |_, (list, n)| sent(None, &[list], n == last))
        });
        picture.histories.drawn(drawn.is_ok());
        if drawn.is_ok() {
            picture.counters.looked();
            picture.alike.count();
            left.count(widest(moved.as_deref()));
            picture.ahead.iter().for_each(|ahead| ahead.counts_the_lamps(lamps(moved.as_deref())));
        }
        (ends, drawn, over)
    }

    fn begins_again(&self, picture: &Picture, number: u64, left: still::Left) -> Result<ID3D12CommandList, Why> {
        let barriers = if for_test("layouts") { Vec::new() } else { picture.layouts.back() };
        MOVED.fetch_add(barriers.len() as u64, Ordering::Relaxed);
        self.recorded_beside(number, "layer: what the image began with, for the image in the middle", Vec::new(), |list| {
            record_on(list, &[], &barriers);
            picture.histories.put_back(list, &picture.layouts);
            if !for_test("moves") {
                still::holds(list, Some(left));
            }
            structures::builds_again(list, true);
        })
        .ok_or(Why::Room)
    }

    fn ends_again(&self, picture: &Picture, number: u64) -> Result<ID3D12CommandList, Why> {
        self.recorded_beside(number, "layer: the end of the image in the middle", picture.counters.held(), |list| {
            still::holds(list, None);
            structures::builds_again(list, false);
            picture.histories.keeps(self, list);
            picture.counters.look_at_the_end(list);
        })
        .ok_or(Why::Room)
    }

    fn recorded_beside(
        &self,
        number: u64,
        name: &'static str,
        held: Vec<Arc<Shadow>>,
        record: impl FnOnce(&ID3D12GraphicsCommandList),
    ) -> Option<ID3D12CommandList> {
        if no_room_for_test() {
            return None;
        }
        let (lease, list) = self.open_small_list(false)?;
        crate::diag::card_time::open_engine_list_timing(&list, false, name);
        crate::diag::card_time::is_of_the_middle(&list);
        finish(&list, Before::Copies);
        record(&list);
        finish(&list, Before::Anything);
        crate::diag::card_time::close_engine_list_timing(&list);
        let closed = unsafe { list.Close() }.is_ok();
        let out = if closed { list.cast().ok() } else { None };
        park_prologue(number, (lease, list), held);
        out
    }

    #[cfg(test)]
    pub(crate) fn puts_back_for_test(&self, posed: &[(u64, Vec<u8>)]) -> u64 {
        let mut sent = 0;
        self.sent_beside(&mut turn::take(&self.submitted), |number, send| {
            sent = number;
            send(&[ahead::bones_back_for_test(self, number, posed)])
        });
        sent
    }

    #[cfg(test)]
    pub(crate) fn gives_up_for_test(&self, first: u64, title_waits: bool, owes: [(u64, Vec<u8>); 2]) {
        let mut picture = Picture::at(first, Some(Care::Usual));
        picture.ahead = Some(Ahead::owes_for_test(owes));
        if title_waits {
            lock(&GATES).close(first);
        }
        let drawn = self.sent_again(&mut picture, 0.5);
        assert_eq!(drawn.map(|drawn| drawn.is_err()), title_waits.then_some(true), "there is nothing to draw");
    }

    #[cfg(test)]
    pub(crate) fn recorded_and_never_sent(&self, name: &'static str) {
        let number = STARTED.load(Ordering::Acquire);
        assert!(self.recorded_beside(number, name, Vec::new(), |_| ()).is_some());
    }

    fn sent_beside(
        &self, submitted: &mut Turn<'_>, work: impl FnOnce(u64, &mut dyn FnMut(&[Option<ID3D12CommandList>]) -> u64) -> u64,
    ) -> u64 {
        super::issue::drain(super::issue::Why::Own);
        let number = STARTED.fetch_add(1, Ordering::AcqRel) + 1;
        let ends = work(number, &mut |lists| {
            let lists: Vec<_> = lists.iter().filter(|list| list.is_some()).cloned().collect();
            if !lists.is_empty() {
                middle_image::sends();
                unsafe { self.execute_lists_from(Origin::Again, GRAPHICS, &lists) };
            }
            self.signal(submitted, GRAPHICS)
                .unwrap_or_else(|e| fail_hr(e.code(), format_args!("the image in the middle could not be followed by a signal ({e})")))
        });
        self.card_sent_at(GRAPHICS, ends);
        self.flies(number, ends);
        ends
    }

    fn flies(&self, number: u64, fence: u64) {
        super::submit_check::sent(number, GRAPHICS, fence, 0);
        let mut line = line();
        line.lists += 1;
        line.line.push(Late::Run(Flight {
            bench: None,
            number,
            queue: GRAPHICS,
            fence,
            copies: super::CopiesSent::default(),
            lists: Vec::new(),
            order: Vec::new(),
            card: None,
            back: Vec::new(),
            closed: Vec::new(),
            backs: Vec::new(),
            touch: None,
            layers: Vec::new(),
            sent_at: crate::diag::card_time::take_send_record(),
        }));
        drop(line);
        RELAY_MOVED.notify_one();
    }

    fn waits_for_the_title(&self, value: u64) -> Option<Instant> {
        if self.completed(&self.fences[GRAPHICS]).is_some_and(|done| done >= value) {
            return None;
        }
        let _part = long_present::inside(long_present::Part::Card);
        let there = || {
            middle_image::still_in_it();
            self.reached_within(value, patience_with_the_card(), || false) || super::fence_state::lost()
        };
        if let Some(stood) = holds::stood(LOOKS, holds::longer(), holds::watches, there) {
            stands_in_it(stood);
        }
        Some(Instant::now())
    }

    fn card_reached(&self, value: u64, last: Option<&mut LastLook>, mut look: impl FnMut(When, bool) -> Awaits) -> bool {
        #[cfg(test)]
        MEANWHILE_FOR_TEST.get().into_iter().for_each(|meanwhile| meanwhile());
        if for_test("late") {
            return false;
        }
        match last {
            Some(last) => self.reached_after_a_last_look(value, last, look),
            None => {
                let mut awaits = Awaits::Nothing;
                let there = self.reached_within(value, patience_with_the_card(), || {
                    awaits = look(When::Now, false);
                    awaits == Awaits::Nothing
                });
                let may_gain = next_camera::looks_at_the_last() || awaits == Awaits::Pose && takes_the_next_cloth();
                if there && may_gain {
                    look(When::Now, true);
                }
                there
            }
        }
    }

    fn reached_after_a_last_look(&self, value: u64, last: &mut LastLook, mut look: impl FnMut(When, bool) -> Awaits) -> bool {
        let (fence, until) = (&self.fences[GRAPHICS], Instant::now() + patience_with_the_card());
        loop {
            let (done, now) = (self.completed(fence), Instant::now());
            done.into_iter().for_each(|done| last.sees(done, now));
            let there = done.is_some_and(|done| done >= value);
            #[cfg(test)]
            let there = there && !AT_WORK_FOR_TEST.get().is_some_and(|at_work| at_work());
            let awaits = look(last.looks(now, there), there);
            if awaits == Awaits::Nothing || there {
                return true;
            }
            last.awaits(awaits);
            let wakes = unsafe { fence.SetEventOnCompletion(last.wakes_for(), reached().0) };
            if now >= until || super::fence_state::lost() || wakes.is_err() {
                return false;
            }
            unsafe { WaitForSingleObject(reached().0, last.wakes_within(until)) };
        }
    }

    fn stops_unless_done(&self, value: u64, part: usize, parts: usize) {
        let (began, most) = (Instant::now(), steps::most());
        if self.reached_within(value, most, || false) && !for_test("steps stopped") {
            return;
        }
        let ends = match self.reached_within(value, KNOWN_LOST_AFTER, || false) {
            true => format!("it took {} ms", began.elapsed().as_millis()),
            false => "it has not finished it since".to_owned(),
        };
        fail(format_args!(
            "the image in the middle, a few at a time: the card had not finished part {part} of {parts} after {} ms, {ends}; \
             nothing more is sent ({})",
            most.as_millis(),
            steps::SWITCH
        ))
    }

    fn reached_within(&self, value: u64, patience: Duration, mut look: impl FnMut() -> bool) -> bool {
        let fence = &self.fences[GRAPHICS];
        let there = || self.completed(fence).is_some_and(|done| done >= value);
        let (event, until) = (reached(), Instant::now() + patience);
        loop {
            if look() || there() {
                return true;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || super::fence_state::lost() || unsafe { fence.SetEventOnCompletion(value, event.0) }.is_err() {
                return false;
            }
            if unsafe { WaitForSingleObject(event.0, left.as_millis().max(1) as u32) } != WAIT_OBJECT_0 {
                return there();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_drawn_again_unless_asked() {
        assert!([None, Some(""), Some("0"), Some("off"), Some("2")].into_iter().all(|value| wanted_by(value) == Wanted::Nothing));
        assert!([Some("1"), Some(" on "), Some("auto")].into_iter().all(|value| wanted_by(value) == Wanted::Shown));
        assert_eq!(["price", "moved"].map(|value| wanted_by(Some(value))), [Wanted::Price, Wanted::Moved]);
    }

    #[test]
    fn only_an_upscaler_known_to_follow_is_asked_again_without_a_switch() {
        for value in [None, Some(""), Some(" ")] {
            assert_eq!(upscaled_by(value, unsupported), UPSCALERS, "{value:?}");
            assert_eq!(upscaled_by(value, |upscaler| upscaler != "xess"), ["xess"], "{value:?}");
            assert_eq!(upscaled_by(value, |upscaler| upscaler != RECONSTRUCTION), [RECONSTRUCTION], "{value:?}");
        }
        for served in [true, false] {
            assert_eq!(upscaled_by(Some("1"), |_| served), UPSCALERS, "all of them");
            assert!(upscaled_by(Some("0"), |_| served).is_empty(), "none of them");
        }
    }

    #[test]
    fn the_card_is_left_alone_after_as_many_images_as_told() {
        let after = [None, Some(""), Some("many"), Some(" 60 "), Some("0")].map(rests_after_by);
        assert_eq!(after, [Some(RESTS_AFTER), Some(RESTS_AFTER), Some(RESTS_AFTER), Some(60), None]);
    }

    #[test]
    fn what_goes_back_with_nothing_else_in_flight_lands_before_the_title_sends_more() {
        use crate::host::flights::WHY_SYNC;
        use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
        const NAME: &str = "what_goes_back_with_nothing_else_in_flight_lands_before_the_title_sends_more";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), NAME, true);
        }
        let host = crate::submission::list::compute_tests::host_that_says_what_is_wrong(&[]);
        crate::host::landing::late_threads();
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(50));
            assert!(line().line.is_empty(), "nothing is in flight");
            host.sent_beside(&mut turn::take(&host.submitted), |_, send| send(&[]));
            let (settled, all_landed) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                host.settle(&mut turn::take(&host.submitted), WHY_SYNC);
                settled.send(()).expect("still waited for");
            });
            let landed = all_landed.recv_timeout(Duration::from_secs(5));
            RELAY_MOVED.notify_one();
            assert!(landed.is_ok(), "the thread that lands what was sent still sleeps, and the title waits for it for ever");
        }
    }

    #[test]
    fn the_title_stands_still_only_once_nothing_more_comes() {
        let (start, most) = (Instant::now(), Duration::from_millis(50));
        let at = |ms| start + Duration::from_millis(ms);
        let mut patience = Patience::default();
        assert!(!patience.over((4, 3), true, at(0), most));
        assert!(!patience.over((4, 3), true, at(49), most));
        assert!(!patience.over((4, 5), true, at(60), most), "one more submission came");
        assert!(!patience.over((4, 5), false, at(200), most), "the card still works");
        assert!(!patience.over((4, 5), true, at(210), most));
        assert!(!patience.over((9, 5), true, at(300), most), "another image");
        assert!(patience.over((9, 5), true, at(350), most));
    }
}
