// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{ID3D12CommandList, ID3D12GraphicsCommandList};
use windows::core::Interface;

use super::still::Left;
use super::{Why, lock, patience};
use crate::diag::turns::Turns;
use crate::host::{Host, HostList};
use crate::presentation::between::CameraStep;
use crate::presentation::middle_image;

const IN_TURN: &str = "COROQ_MIDDLE_IMAGE_CALL_IN_TURN";
const SOONER: &str = "COROQ_MIDDLE_IMAGE_CALL_SOONER";
const ANSWER: &str = "COROQ_MIDDLE_IMAGE_ANSWER";
const SENDS_KEPT: usize = 1024;
const LISTS_NAMED: usize = 24;
const IN_VAIN: u32 = 3;
const RESTS: Duration = Duration::from_secs(10);
const UNTIL_SENT: Duration = Duration::from_millis(15);

static LINE: Mutex<Line> = Mutex::new(Line::NONE);
static MADE: Condvar = Condvar::new();
static WENT: Mutex<VecDeque<Went>> = Mutex::new(VecDeque::new());
static CUT: AtomicU64 = AtomicU64::new(0);
static CUT_TOLD: AtomicU64 = AtomicU64::new(0);
static TURNS: Turns = Turns::of(ANSWER);
static NOT_MADE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

struct Line {
    to_come: u32,
    not_sent: u32,
    came_early: Option<Instant>,
    rests: [Rest; 2],
    told: Told,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Awaited {
    Made,
    Sent,
}

#[derive(Clone, Copy)]
struct Rest {
    in_vain: u32,
    until: Option<Instant>,
}

impl Rest {
    const NONE: Rest = Rest { in_vain: 0, until: None };

    fn after(self, in_vain: bool, now: Instant) -> Rest {
        match self.in_vain + 1 {
            _ if !in_vain => Rest::NONE,
            IN_VAIN => Rest { in_vain: 0, until: Some(now + RESTS) },
            many => Rest { in_vain: many, until: None },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Told {
    waited: u32,
    in_vain: u32,
    sum: Duration,
    most: Duration,
    early: u32,
    early_sum: Duration,
    early_most: Duration,
}

impl Line {
    const NONE: Line = Line { to_come: 0, not_sent: 0, came_early: None, rests: [Rest::NONE; 2], told: Told::NONE };

    fn waits_for(&self, now: Instant, sooner: bool) -> Option<Awaited> {
        let owed = if self.to_come > 0 { Some(Awaited::Made) } else { (sooner && self.not_sent > 0).then_some(Awaited::Sent) };
        owed.filter(|&of| self.rests[of as usize].until.is_none_or(|until| now >= until))
    }

    fn is_called(&mut self, now: Instant) {
        if self.to_come == 0 && self.not_sent > 0 {
            self.came_early = Some(now);
        }
    }

    fn is_sent(&mut self, now: Instant) {
        self.not_sent -= 1;
        if let Some(came) = self.came_early.take() {
            self.told.came_early_by(now.saturating_duration_since(came));
        }
    }

    fn waited(&mut self, spent: Duration, now: Instant, of: Awaited, in_vain: bool) {
        self.told.by(spent, in_vain);
        self.ended(of, in_vain, now);
    }

    fn ended(&mut self, of: Awaited, in_vain: bool, now: Instant) {
        let rest = &mut self.rests[of as usize];
        *rest = rest.after(in_vain, now);
    }
}

impl Told {
    const NONE: Told = Told {
        waited: 0,
        in_vain: 0,
        sum: Duration::ZERO,
        most: Duration::ZERO,
        early: 0,
        early_sum: Duration::ZERO,
        early_most: Duration::ZERO,
    };

    fn by(&mut self, spent: Duration, in_vain: bool) {
        *self = Told {
            waited: self.waited + 1,
            in_vain: self.in_vain + u32::from(in_vain),
            sum: self.sum + spent,
            most: self.most.max(spent),
            ..*self
        };
    }

    fn came_early_by(&mut self, before: Duration) {
        self.early += 1;
        self.early_sum += before;
        self.early_most = self.early_most.max(before);
    }

    fn said(&self) -> String {
        let ms = |of: Duration| of.as_secs_f64() * 1e3;
        format!(
            "the title's next call to its upscaler waited for theirs {} times, {:.2} ms on average and {:.1} at the most, {} times in \
             vain, and came {} times before the image it follows was sent, {:.2} ms on average and {:.1} at the most ({SOONER})",
            self.waited,
            ms(self.sum) / f64::from(self.waited.max(1)),
            ms(self.most),
            self.in_vain,
            self.early,
            ms(self.early_sum) / f64::from(self.early.max(1)),
            ms(self.early_most),
        )
    }
}

fn in_turn_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn in_turn() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = in_turn_by(std::env::var(IN_TURN).ok().as_deref());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "the image in the middle: the title's next call to its upscaler {} ({IN_TURN}: on unless 0)",
            if on { "waits until the one for that image is recorded" } else { "goes first, and that image is not drawn" }
        );
        on
    })
}

fn sooner() -> bool {
    static TURNS: Turns = Turns::of(SOONER);
    static ON: OnceLock<bool> = OnceLock::new();
    let asked = || {
        let on = middle_image::brings(SOONER);
        if on {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: the title's next call to its upscaler waits for the one of that image even before the image \
                 it follows is sent, {} ms at the most ({SOONER})",
                UNTIL_SENT.as_millis()
            );
        }
        on
    };
    *ON.get_or_init(asked) && TURNS.on()
}

fn patience_until_sent() -> Duration {
    if super::on_the_software_card() { patience() } else { UNTIL_SENT }
}

pub(crate) fn upscaler_called_in_turn() {
    if !super::with_an_upscaler() || !in_turn() {
        return;
    }
    let drawn_again = super::DRAWN_AGAIN.load(Relaxed);
    let (began, sooner) = (Instant::now(), sooner() && drawn_again);
    let mut line = lock(&LINE);
    if drawn_again {
        line.is_called(began);
    }
    let Some(mut awaited) = line.waits_for(began, sooner) else { return };
    let in_vain = loop {
        let most = if awaited == Awaited::Made { patience() } else { patience_until_sent() };
        let left = most.saturating_sub(began.elapsed());
        if left.is_zero() {
            break true;
        }
        line = MADE.wait_timeout(line, left).unwrap_or_else(|e| e.into_inner()).0;
        let Some(next) = line.waits_for(began, sooner) else { break false };
        if next != awaited {
            line.ended(awaited, false, began);
            awaited = next;
        }
    };
    line.waited(began.elapsed(), Instant::now(), awaited, in_vain);
}

#[cfg(test)]
pub(crate) fn a_call_came_early_for_test() -> bool {
    lock(&LINE).came_early.is_some()
}

#[derive(Clone, Copy)]
pub(crate) enum Because {
    Held,
    Answered,
}

pub(crate) fn not_made(because: Because) -> bool {
    NOT_MADE[because as usize].fetch_add(1, Relaxed);
    false
}

pub(super) fn taken() -> String {
    let (said, cut) = (std::mem::replace(&mut lock(&LINE).told, Told::NONE).said(), CUT.load(Relaxed));
    let since = cut - CUT_TOLD.swap(cut, Relaxed);
    let [held, answered] = NOT_MADE.each_ref().map(|count| count.swap(0, Relaxed));
    format!(
        "{said}; of theirs {held} not made as another held the upscaler, {answered} as it had answered the next image; {since} of their \
         parts ended a call to the card right after an answer ({ANSWER})"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goes {
    WithTheOthers,
    LastOfItsCall,
    Alone,
    AloneAndEachAfterIt,
    Nowhere,
}

fn goes_by(value: Option<&str>) -> Goes {
    match value.map(str::trim) {
        Some("alone") => Goes::Alone,
        Some("each") => Goes::AloneAndEachAfterIt,
        Some("none") => Goes::Nowhere,
        Some("0") => Goes::WithTheOthers,
        _ => Goes::LastOfItsCall,
    }
}

fn goes() -> Goes {
    static GOES: OnceLock<Goes> = OnceLock::new();
    *GOES.get_or_init(|| {
        let goes = goes_by(std::env::var(ANSWER).ok().as_deref());
        if super::with_an_upscaler() {
            tracing::info!(
                target: "coroq_gpu::host",
                "the image in the middle: its upscaler's answer {} ({ANSWER}: on unless 0; alone, each or none, for trials)",
                match goes {
                    Goes::WithTheOthers => "goes to the card in one call with the title's lists after it",
                    Goes::LastOfItsCall => "ends its call to the card, and the title's lists after it go in the next one",
                    Goes::Alone => "goes to the card in a call of its own",
                    Goes::AloneAndEachAfterIt => "and each list of the title after it go to the card in a call of their own",
                    _ => "is not asked for: it shows the title's picture, worked on a second time",
                }
            );
        }
        goes
    })
}

type Lists = Vec<Option<ID3D12CommandList>>;

pub(super) fn sends_of(upscaled: &[Answer], lists: Lists) -> Vec<Lists> {
    let answers = |list: &Option<_>| list.as_ref().is_some_and(|list| upscaled.iter().any(|answer| answer.list == *list));
    let goes = if goes() == Goes::LastOfItsCall && !TURNS.on() { Goes::WithTheOthers } else { goes() };
    let sends = cut_at(goes, lists, answers);
    CUT.fetch_add(u64::from(sends.len() > 1), Relaxed);
    sends
}

fn cut_at<T>(goes: Goes, lists: Vec<T>, answer: impl Fn(&T) -> bool) -> Vec<Vec<T>> {
    if matches!(goes, Goes::WithTheOthers | Goes::Nowhere) {
        return vec![lists];
    }
    let (mut sends, mut cuts) = (vec![Vec::new()], false);
    for list in lists {
        let is_the_answer = answer(&list);
        if cuts || (is_the_answer && goes != Goes::LastOfItsCall) {
            sends.push(Vec::new());
        }
        cuts = is_the_answer || (cuts && goes == Goes::AloneAndEachAfterIt);
        sends.last_mut().expect("one at least").push(list);
    }
    sends.retain(|send| !send.is_empty());
    sends
}

#[cfg(test)]
pub(super) fn ended_after_an_answer_for_test() -> u64 {
    CUT.load(Relaxed)
}

struct Went {
    fence: u64,
    of: Option<u64>,
    part: usize,
    places: Vec<usize>,
}

pub(super) fn went(fence: u64, of: Option<u64>, part: usize, lists: &[Option<ID3D12CommandList>]) {
    let places = lists.iter().flatten().map(|list| list.as_raw() as usize).collect();
    let mut went = lock(&WENT);
    if went.len() == SENDS_KEPT {
        went.pop_front();
    }
    went.push_back(Went { fence, of, part, places });
}

pub(crate) fn before_this_one() -> Option<String> {
    let went = WENT.try_lock().ok()?;
    let Went { of, part, places, .. } = went.back()?;
    let of = of.map_or_else(|| "ours".to_owned(), |of| format!("of submission {of}"));
    Some(format!("the send of the image in the middle before it was part {part} of one, {} list(s) {of}", places.len()))
}

pub(crate) fn stands_at(done: u64) -> Option<String> {
    let (fence, of, part, places) = {
        let went = lock(&WENT);
        let next = went.iter().find(|went| went.fence > done)?;
        (next.fence, next.of, next.part, next.places.clone())
    };
    let of = of.map_or_else(|| "a list of ours".to_owned(), |of| format!("lists of submission {of}"));
    let mut text = format!(
        "the graphics queue has reached {done}; of the images in the middle, the next to end is part {part} of one, {of}, {} of \
         them, followed by {fence}",
        places.len()
    );
    match crate::host::flights::named_at(&places[..places.len().min(LISTS_NAMED)]) {
        Some(named) => named.into_iter().zip(1..).for_each(|(named, n)| {
            _ = write!(text, "; {n}: {}", named.as_deref().unwrap_or("ours"));
        }),
        None => text.push_str("; their names are not known, another thread holds the line"),
    }
    Some(text)
}

pub(crate) fn left_after(done: u64) -> Option<String> {
    let went = WENT.try_lock().ok()?;
    let mut left = went.iter().filter(|went| went.fence > done);
    let first = left.next();
    Some(first.map_or_else(
        || "all that was sent for them seen to end".to_owned(),
        |first| format!("{} sends for them not seen to end, the first is part {} of one", 1 + left.count(), first.part),
    ))
}

struct ToCome(bool);

impl ToCome {
    fn begun() -> ToCome {
        lock(&LINE).to_come += 1;
        ToCome(true)
    }

    fn over(&mut self) {
        if std::mem::replace(&mut self.0, false) {
            lock(&LINE).to_come -= 1;
            MADE.notify_all();
        }
    }
}

impl Drop for ToCome {
    fn drop(&mut self) {
        self.over();
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked {
    pub(crate) share: f32,
    pub(crate) by: f32,
    pub(crate) camera: CameraStep,
}

pub(crate) fn time_since(asked_again: bool) -> f32 {
    if asked_again { 0.5 } else { 1.0 }
}

pub(crate) type Call = Box<dyn Fn(&ID3D12GraphicsCommandList, &Asked) -> bool + Send>;

struct NotSent;

impl NotSent {
    fn begun() -> NotSent {
        lock(&LINE).not_sent += 1;
        NotSent
    }
}

impl Drop for NotSent {
    fn drop(&mut self) {
        lock(&LINE).is_sent(Instant::now());
        MADE.notify_all();
    }
}

pub(in crate::host) struct Noted {
    call: Call,
    not_sent: NotSent,
}

impl Noted {
    pub(in crate::host) fn of(call: Call) -> Noted {
        Noted { call, not_sent: NotSent::begun() }
    }
}

pub(super) struct Called {
    place: usize,
    call: Call,
    to_come: ToCome,
}

pub(super) fn is_at(list: &ID3D12CommandList, place: usize) -> bool {
    list.as_raw() as usize == place
}

impl Called {
    pub(super) fn of(run: &HostList, Noted { call, not_sent }: Noted, lists: &[Option<ID3D12CommandList>]) -> Result<Called, Why> {
        let place = run.list.direct_list().as_raw() as usize;
        let there = lists.iter().flatten().filter(|list| is_at(list, place)).count();
        let to_come = ToCome::begun();
        drop(not_sent);
        if there == 1 { Ok(Called { place, call, to_come }) } else { Err(Why::Upscaled) }
    }

    pub(super) fn given_up(&mut self) {
        self.to_come.over();
    }

    pub(super) fn again(&mut self, host: &Host, number: u64, asked: &Asked) -> Result<Answer, Why> {
        let mut answered = false;
        let list = host.recorded_beside(number, "layer: the upscaler's call for the image in the middle", Vec::new(), |list| {
            answered = goes() == Goes::Nowhere || (self.call)(list, asked);
        });
        self.to_come.over();
        let list = list.ok_or(Why::Room)?;
        if answered { Ok(Answer { place: self.place, list }) } else { Err(Why::Answered) }
    }
}

pub(super) struct Answer {
    pub(super) place: usize,
    pub(super) list: ID3D12CommandList,
}

pub(super) fn answered_by(answers: &[Answer], group: &[Option<ID3D12CommandList>]) -> Vec<Option<ID3D12CommandList>> {
    let own = |list: &ID3D12CommandList| answers.iter().find(|answer| is_at(list, answer.place)).map_or(list, |answer| &answer.list).clone();
    group.iter().map(|list| list.as_ref().map(own)).collect()
}

#[derive(Default)]
pub(super) struct Once(Vec<usize>);

impl Once {
    pub(super) fn note(&mut self, run: &HostList) {
        self.0.push(run.list.direct_list().as_raw() as usize);
    }

    pub(super) fn left_out_of(&self, mut group: Vec<Option<ID3D12CommandList>>, left: Left) -> Vec<Option<ID3D12CommandList>> {
        if left.posed && !self.0.is_empty() {
            let all = group.len();
            group.retain(|list| !list.as_ref().is_some_and(|list| self.0.iter().any(|&place| is_at(list, place))));
            super::still::shapes_left_out(all - group.len());
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};

    const LONGEST: Duration = Duration::from_millis(30);
    const SHORT: Duration = Duration::from_millis(6);

    #[test]
    fn a_wait_in_vain_three_times_is_given_up_for_ten_seconds() {
        let (start, mut line) = (Instant::now(), Line { to_come: 1, ..Line::NONE });
        let at = |ms| start + Duration::from_millis(ms);
        let waits = |line: &Line, ms| line.waits_for(at(ms), false) == Some(Awaited::Made);
        let waited = |line: &mut Line, ms, in_vain| line.waited(if in_vain { LONGEST } else { SHORT }, at(ms), Awaited::Made, in_vain);
        for n in 1..=3 {
            assert!(waits(&line, 40 * n));
            waited(&mut line, 40 * n, true);
        }
        assert!(!waits(&line, 121) && !waits(&line, 10_119) && waits(&line, 10_120));
        line.to_come = 0;
        assert!(!waits(&line, 10_200), "nothing to wait for");
        waited(&mut line, 10_200, false);
        line.to_come = 1;
        waited(&mut line, 10_300, true);
        waited(&mut line, 10_400, true);
        assert!(waits(&line, 10_401), "one that came in between begins the count again");
        assert_eq!(line.told, Told { waited: 6, in_vain: 5, sum: Duration::from_millis(156), most: LONGEST, ..Told::NONE });
        assert!(line.told.said().contains("waited for theirs 6 times, 26.00 ms on average and 30.0 at the most, 5 times in vain"));
    }

    #[test]
    fn a_call_that_comes_before_the_image_it_follows_is_sent_is_counted_and_waits_only_when_told_to() {
        let (start, mut line) = (Instant::now(), Line { not_sent: 1, ..Line::NONE });
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!([false, true].map(|sooner| line.waits_for(at(0), sooner)), [None, Some(Awaited::Sent)]);
        line.is_called(at(10));
        line.is_sent(at(14));
        assert!(line.waits_for(at(14), true).is_none() && line.came_early.is_none());
        (line.not_sent, line.to_come) = (1, 1);
        line.is_called(at(20));
        line.is_sent(at(29));
        assert_eq!((line.told.early, line.told.early_most), (1, Duration::from_millis(4)), "one is to come: it waits for that one");
        (line.not_sent, line.to_come) = (1, 0);
        line.is_sent(at(40));
        assert_eq!(line.told.early, 1, "no call came");
        line.not_sent = 1;
        (0..IN_VAIN).for_each(|_| line.waited(UNTIL_SENT, at(50), Awaited::Sent, true));
        assert_eq!(line.waits_for(at(60), true), None, "an image that is never sent is not waited for each time");
        line.to_come = 1;
        assert_eq!(line.waits_for(at(60), true), Some(Awaited::Made), "one that is sent still is");
        line.waited(SHORT, at(66), Awaited::Made, false);
        line.to_come = 0;
        assert_eq!(line.waits_for(at(70), true), None, "nor does that end the rest of the other");
        assert_eq!(line.waits_for(at(10_050), true), Some(Awaited::Sent));
        assert!(line.told.said().contains("came 1 times before the image it follows was sent, 4.00 ms on average and 4.0 at the most"));
    }

    #[test]
    fn a_list_that_goes_at_once_leaves_no_call_to_wait_for() {
        if !is_the_child() {
            in_a_process_of_its_own(module_path!(), "a_list_that_goes_at_once_leaves_no_call_to_wait_for", true);
            return;
        }
        unsafe { std::env::set_var("COROQ_MIDDLE_IMAGE", "1") };
        crate::host::install_warp();
        let host = crate::host::host().expect("the software card");
        let list = host.new_list().expect("a list");
        list.note_called_again(Box::new(|_, _| true));
        assert_eq!(lock(&LINE).waits_for(Instant::now(), true), Some(Awaited::Sent));
        list.close();
        host.execute(&[&list]);
        assert_eq!(lock(&LINE).waits_for(Instant::now(), true), None, "nobody takes the call of a list that goes at once");
        assert!(crate::host::idle());
    }

    #[test]
    fn an_answer_ends_its_call_to_the_card_unless_told_otherwise() {
        let asked = [None, Some("1"), Some("0 "), Some(" alone "), Some("each"), Some("none")];
        assert_eq!(asked.map(goes_by), [
            Goes::LastOfItsCall,
            Goes::LastOfItsCall,
            Goes::WithTheOthers,
            Goes::Alone,
            Goes::AloneAndEachAfterIt,
            Goes::Nowhere
        ]);
        let sends = |goes, lists: &[u32]| cut_at(goes, lists.to_vec(), |&list| list == 0);
        for whole in [Goes::WithTheOthers, Goes::Nowhere] {
            assert_eq!(sends(whole, &[1, 0, 2, 3]), [vec![1, 0, 2, 3]]);
        }
        assert_eq!(sends(Goes::LastOfItsCall, &[1, 2, 0, 3, 4]), [vec![1, 2, 0], vec![3, 4]]);
        assert_eq!(sends(Goes::LastOfItsCall, &[1, 0]), [[1, 0]], "nothing after the answer");
        assert_eq!(sends(Goes::LastOfItsCall, &[3, 4]), [[3, 4]], "a part without the answer");
        assert_eq!(sends(Goes::Alone, &[1, 2, 0, 3, 4]), [vec![1, 2], vec![0], vec![3, 4]]);
        assert_eq!(sends(Goes::Alone, &[0, 3]), [[0], [3]]);
        assert_eq!(sends(Goes::Alone, &[3, 4]), [[3, 4]], "a part without the answer");
        assert_eq!(sends(Goes::AloneAndEachAfterIt, &[1, 2, 0, 3, 4]), [vec![1, 2], vec![0], vec![3], vec![4]]);
        assert_eq!(sends(Goes::AloneAndEachAfterIt, &[3, 4]), [[3, 4]]);
        assert!(sends(Goes::Alone, &[]).is_empty());
    }

    #[test]
    fn the_send_the_card_stands_at_is_the_first_it_has_not_ended() {
        lock(&WENT).clear();
        assert_eq!(stands_at(0), None);
        [(70, None, 1), (71, Some(9), 2), (74, None, 3)].into_iter().for_each(|(fence, of, part)| went(fence, of, part, &[]));
        let told = stands_at(70).expect("one that stands");
        assert!(told.contains("reached 70"), "{told}");
        assert!(told.contains("part 2 of one, lists of submission 9, 0 of them, followed by 71"), "{told}");
        assert!(stands_at(71).expect("one that stands").contains("part 3 of one, a list of ours"));
        assert_eq!(stands_at(74), None);
        (0..2 * SENDS_KEPT as u64).for_each(|fence| went(fence, None, 1, &[]));
        assert_eq!(lock(&WENT).len(), SENDS_KEPT);
        lock(&WENT).clear();
    }

    #[test]
    fn it_waits_unless_told_not_to() {
        assert!(in_turn_by(None) && in_turn_by(Some("1")) && in_turn_by(Some("on")));
        assert!(["0", " OFF ", "false", "No"].into_iter().all(|off| !in_turn_by(Some(off))));
    }
}
