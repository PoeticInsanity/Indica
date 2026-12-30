// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::cpu_bound::{CpuSleep, Stamp, cpu_bound_in, should_sleep};
use super::{Kind, SELF_NUMBERED, SKIPPED_BY_RENDER, SKIPPED_BY_SUBMIT, TICK_NUMBERED};

pub(super) type FrameTag = (u64, bool);

pub(super) const QUEUE_CAP: usize = 4;

#[derive(Default)]
pub(super) struct Frames {
    pub(super) active: bool,
    activation: u64,
    pub(super) stamp: Stamp,
    pub(super) paused: bool,
    tick: Option<u64>,
    built: u64,
    posted: VecDeque<FrameTag>,
    current: Option<FrameTag>,
    submit_thread: Option<std::thread::ThreadId>,
    paced: Option<FrameTag>,
    pub(super) presenting: Option<u64>,
    present_marked: Option<u64>,
    present_done: Option<u64>,
}

pub(super) fn frames() -> std::sync::MutexGuard<'static, Frames> {
    static FRAMES: OnceLock<Mutex<Frames>> = OnceLock::new();
    FRAMES.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner)
}

impl Frames {
    pub(super) fn change(&mut self, active: bool) {
        if self.active != active {
            let activation = self.activation.wrapping_add(1);
            *self = Frames { active, activation, stamp: self.stamp, ..Frames::default() };
        }
    }

    pub(super) fn given(&mut self, last: u64) {
        self.stamp.generation += 1;
        self.stamp.since = last;
        self.paused = false;
    }

    pub(super) fn pace(&mut self, give: impl FnOnce(bool) -> bool, policy: CpuSleep, verdict: u64, held: bool) -> bool {
        let sleeps = should_sleep(policy, cpu_bound_in(verdict, self.stamp.generation), held);
        if self.active && sleeps == self.paused && give(sleeps) {
            self.paused = !sleeps;
        }
        !self.paused
    }

    pub(super) fn tick_activation(&self, measuring: bool) -> Option<u64> {
        (self.active || measuring).then_some(self.activation)
    }

    pub(super) fn tick_begun(&mut self, activation: u64, frame: u64, mark: &mut impl FnMut(u64, Kind)) -> bool {
        if self.activation != activation {
            return false;
        }
        self.tick = Some(frame);
        if self.active {
            mark(frame, Kind::SimulationStart);
        }
        true
    }

    fn finish_simulation(&mut self, mark: &mut impl FnMut(u64, Kind)) -> Option<u64> {
        let frame = self.tick.take()?;
        if self.active {
            mark(frame, Kind::SimulationEnd);
        }
        Some(frame)
    }

    pub(super) fn tick_ended(&mut self, mark: &mut impl FnMut(u64, Kind)) {
        let _ = self.finish_simulation(mark);
    }

    pub(super) fn built(&mut self, mark: &mut impl FnMut(u64, Kind)) -> Option<u64> {
        let frame = self.finish_simulation(mark)?;
        if std::mem::replace(&mut self.built, frame) != 0 {
            SKIPPED_BY_RENDER.fetch_add(1, Relaxed);
        }
        Some(frame)
    }

    pub(super) fn posted(&mut self, token: u64, measuring: bool, number: impl FnOnce() -> u64) {
        let built = std::mem::take(&mut self.built);
        if token != 0 {
            SKIPPED_BY_RENDER.fetch_add(u64::from(built != 0), Relaxed);
            return;
        }
        if !self.active && !measuring {
            return;
        }
        let frame = if built != 0 { (built, true) } else { (number(), false) };
        self.posted.push_back(frame);
        while self.posted.len() > QUEUE_CAP {
            self.posted.pop_front();
            SKIPPED_BY_SUBMIT.fetch_add(1, Relaxed);
        }
    }

    pub(super) fn submit_begun(&mut self, measuring: bool, number: impl FnOnce() -> u64, mark: &mut impl FnMut(u64, Kind)) {
        if !self.active && !measuring {
            return;
        }
        let frame = self.posted.pop_front().unwrap_or_else(|| (number(), false));
        self.paced = None;
        self.submit_thread = Some(std::thread::current().id());
        self.current = Some(frame);
        if self.active {
            mark(frame.0, Kind::SubmitStart);
        }
    }

    pub(super) fn submit_end_before_pace(&mut self, mark: &mut impl FnMut(u64, Kind)) {
        if self.submit_thread == Some(std::thread::current().id())
            && let Some(current) = self.current.take()
        {
            if self.active {
                mark(current.0, Kind::SubmitEnd);
            }
            self.paced = Some(current);
        }
    }

    pub(super) fn present_prepare(
        &mut self,
        measuring: bool,
        number: impl FnOnce() -> u64,
        order: impl FnOnce(u64) -> u64,
        mark: &mut impl FnMut(u64, Kind),
    ) -> u64 {
        if !self.active && !measuring {
            return 0;
        }
        let (frame, ticked) = if let Some(paced) = self.paced.take() {
            paced
        } else if let Some(current) = self.current.take() {
            if self.active {
                mark(current.0, Kind::SubmitEnd);
            }
            current
        } else {
            (number(), false)
        };
        if ticked { &TICK_NUMBERED } else { &SELF_NUMBERED }.fetch_add(1, Relaxed);
        let frame = order(frame);
        self.presenting = Some(frame);
        self.present_marked = None;
        self.present_done = None;
        frame
    }

    pub(super) fn present_call_begin(&mut self, frame: u64, mark: &mut impl FnMut(u64, Kind)) {
        if self.active
            && self.presenting == Some(frame)
            && self.present_marked != Some(frame)
            && self.present_done != Some(frame)
        {
            mark(frame, Kind::PresentStart);
            self.present_marked = Some(frame);
            self.stamp.presented = self.stamp.presented.max(frame);
        }
    }

    pub(super) fn present_call_end(&mut self, frame: u64, mark: &mut impl FnMut(u64, Kind)) {
        if self.active && self.present_marked == Some(frame) {
            self.present_marked = None;
            self.present_done = Some(frame);
            mark(frame, Kind::PresentEnd);
        }
    }

    pub(super) fn present_handed_on(&mut self, frame: u64, marked: bool, mark: &mut impl FnMut(u64, Kind)) {
        if marked {
            self.present_call_begin(frame, mark);
            self.present_call_end(frame, mark);
        } else if self.active && frame != 0 && self.presenting == Some(frame) {
            self.stamp.presented = self.stamp.presented.max(frame);
        }
    }

    pub(super) fn present_finish(&mut self, frame: u64, mark: &mut impl FnMut(u64, Kind)) {
        if frame != 0 && self.presenting == Some(frame) {
            self.present_call_end(frame, mark);
            self.presenting = None;
            self.present_marked = None;
            self.present_done = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Script {
        f: Frames,
        marks: Vec<(u64, u64, Kind)>,
        last: u64,
        presenting: u64,
    }

    impl Script {
        fn on() -> Self {
            let mut f = Frames::default();
            f.change(true);
            f.given(0);
            Script { f, marks: Vec::new(), last: 0, presenting: 0 }
        }

        fn step(&mut self, step: &str) {
            let activation = self.f.activation;
            let mut marks = std::mem::take(&mut self.marks);
            let mut mark = |frame, kind| marks.push((activation, frame, kind));
            let mut last = self.last;
            let mut number = || {
                last += 1;
                last
            };
            match step {
                "tick" => {
                    let frame = number();
                    let at = self.f.tick_activation(false).unwrap_or(u64::MAX);
                    self.f.tick_begun(at, frame, &mut mark);
                }
                "end" => self.f.tick_ended(&mut mark),
                "flip" => _ = self.f.built(&mut mark),
                "post" => self.f.posted(0, false, &mut number),
                "submit" => self.f.submit_begun(false, &mut number, &mut mark),
                "pace" => self.f.submit_end_before_pace(&mut mark),
                "present_prepare" => self.presenting = self.f.present_prepare(false, &mut number, |frame| frame, &mut mark),
                "present_call_begin" => self.f.present_call_begin(self.presenting, &mut mark),
                "present_call_end" => self.f.present_call_end(self.presenting, &mut mark),
                "present_handed_on" => self.f.present_handed_on(self.presenting, false, &mut mark),
                "present_handed_on_marked" => self.f.present_handed_on(self.presenting, true, &mut mark),
                "present_finish" => self.f.present_finish(self.presenting, &mut mark),
                "off" => self.f.change(false),
                "on" => self.f.change(true),
                other => panic!("{other}"),
            }
            self.last = last;
            self.marks = marks;
        }

        fn run(steps: &[&str]) -> Self {
            let mut s = Script::on();
            for step in steps {
                s.step(step);
            }
            s
        }

        fn has(&self, frame: u64, kind: Kind) -> bool {
            self.marks.iter().any(|&(_, f, k)| f == frame && k == kind)
        }
    }

    fn consistent(marks: &[(u64, u64, Kind)]) {
        let pairs = [
            (Kind::SimulationStart, Kind::SimulationEnd),
            (Kind::SubmitStart, Kind::SubmitEnd),
            (Kind::PresentStart, Kind::PresentEnd),
        ];
        for (i, &(activation, frame, kind)) in marks.iter().enumerate() {
            for (start, end) in pairs {
                if kind == end {
                    assert!(
                        marks[..i].iter().any(|&(a, f, k)| a == activation && f == frame && k == start),
                        "{kind:?} of {frame} without its start in {marks:?}"
                    );
                }
            }
            assert_eq!(marks.iter().filter(|&&(a, f, k)| a == activation && f == frame && k == kind).count(), 1, "{marks:?}");
        }
    }

    #[test]
    fn frames_are_marked_from_tick_to_present() {
        let s = Script::run(&[
            "tick", "flip", "end", "post", "submit", "present_prepare", "present_call_begin", "present_call_end", "present_finish",
        ]);
        let kinds: Vec<Kind> = s.marks.iter().map(|m| m.2).collect();
        assert_eq!(
            kinds,
            [Kind::SimulationStart, Kind::SimulationEnd, Kind::SubmitStart, Kind::SubmitEnd, Kind::PresentStart, Kind::PresentEnd]
        );
        assert!(s.marks.iter().all(|m| m.1 == 1));
        consistent(&s.marks);
    }

    #[test]
    fn pacing_ends_submission_once_and_only_the_call_marks_the_present() {
        let s = Script::run(&["submit", "pace", "pace", "present_prepare", "present_finish"]);
        let kinds: Vec<Kind> = s.marks.iter().map(|m| m.2).collect();
        assert_eq!(kinds, [Kind::SubmitStart, Kind::SubmitEnd]);
        consistent(&s.marks);
        let s = Script::run(&["submit", "present_prepare", "present_call_begin", "present_call_begin", "present_finish"]);
        let kinds: Vec<Kind> = s.marks.iter().map(|m| m.2).collect();
        assert_eq!(kinds, [Kind::SubmitStart, Kind::SubmitEnd, Kind::PresentStart, Kind::PresentEnd]);
        consistent(&s.marks);
    }

    #[test]
    fn only_a_begun_present_counts_as_presented() {
        let mut s = Script::run(&["submit", "present_prepare"]);
        assert_eq!(s.f.stamp.presented, 0);
        s.step("present_call_begin");
        assert_eq!(s.f.stamp.presented, 1);
        for step in ["present_call_end", "present_finish", "submit", "present_prepare", "present_finish"] {
            s.step(step);
        }
        assert_eq!((s.last, s.f.stamp.presented), (2, 1));
    }

    #[test]
    fn a_present_handed_to_another_thread_counts_as_presented() {
        let mut s = Script::run(&["submit", "present_prepare", "present_finish", "present_handed_on"]);
        assert_eq!(s.f.stamp.presented, 0);
        for step in ["submit", "present_prepare", "present_handed_on", "present_finish"] {
            s.step(step);
        }
        assert_eq!((s.last, s.f.stamp.presented), (2, 2));
        let kinds: Vec<Kind> = s.marks.iter().map(|m| m.2).collect();
        assert_eq!(kinds, [Kind::SubmitStart, Kind::SubmitEnd, Kind::SubmitStart, Kind::SubmitEnd]);
        s.step("off");
        s.step("present_handed_on");
        assert_eq!(s.f.stamp.presented, 2);
    }

    #[test]
    fn a_marked_hand_over_is_one_present_of_its_frame() {
        let handed = ["present_prepare", "present_handed_on_marked", "present_handed_on_marked", "present_finish"];
        let mut s = Script::run(&["tick", "flip", "end", "post", "submit"]);
        for step in handed.into_iter().chain(["present_handed_on_marked"]) {
            s.step(step);
        }
        let kinds: Vec<Kind> = s.marks.iter().map(|m| m.2).collect();
        assert_eq!(
            kinds,
            [Kind::SimulationStart, Kind::SimulationEnd, Kind::SubmitStart, Kind::SubmitEnd, Kind::PresentStart, Kind::PresentEnd]
        );
        assert_eq!(s.f.stamp.presented, 1);
        consistent(&s.marks);
        for step in ["submit", "off"].into_iter().chain(handed) {
            s.step(step);
        }
        assert_eq!((s.marks.len(), s.f.stamp.presented), (7, 1));
    }

    #[test]
    fn the_first_heap_flip_ends_the_simulation_before_the_tick_returns() {
        let mut s = Script::run(&["tick", "flip"]);
        assert!(s.has(1, Kind::SimulationEnd));
        assert_eq!(s.f.built, 1);
        for step in ["post", "flip", "end", "end"] {
            s.step(step);
        }
        assert_eq!(s.f.built, 0);
        assert_eq!(s.f.posted.front(), Some(&(1, true)));
        consistent(&s.marks);
    }

    #[test]
    fn a_tick_without_a_heap_flip_ends_its_simulation_when_it_returns() {
        let mut s = Script::run(&["tick", "flip", "end", "post", "tick"]);
        assert!(!s.has(2, Kind::SimulationEnd));
        for step in ["end", "flip", "end"] {
            s.step(step);
        }
        assert!(s.has(1, Kind::SimulationEnd) && s.has(2, Kind::SimulationEnd));
        assert_eq!(s.f.built, 0);
        consistent(&s.marks);
    }

    #[test]
    fn any_off_and_on_anywhere_leaves_consistent_markers() {
        let steps = [
            "tick", "flip", "end", "post", "submit", "pace", "present_prepare", "present_call_begin", "present_call_end",
            "present_finish",
        ];
        for at in 0..=steps.len() {
            for gap in 0..=steps.len() - at {
                let mut s = Script::on();
                for (i, step) in steps.iter().chain(steps.iter()).enumerate() {
                    if i == at {
                        s.step("off");
                    }
                    if i == at + gap {
                        s.step("on");
                    }
                    s.step(step);
                }
                consistent(&s.marks);
            }
        }
    }

    #[test]
    fn a_pause_keeps_the_activation_and_the_frames_on_their_way() {
        let mut f = Frames::default();
        f.change(true);
        f.given(0);
        let verdict = f.stamp.generation;
        f.posted(0, false, || 7);
        let mut given = Vec::new();
        assert!(!f.pace(|on| { given.push(on); true }, CpuSleep::Auto, verdict, false));
        assert!(!f.pace(|on| { given.push(on); true }, CpuSleep::Auto, verdict, false));
        assert!(f.pace(|on| { given.push(on); true }, CpuSleep::Auto, verdict, true));
        assert_eq!(given, [false, true]);
        assert_eq!(f.posted.len(), 1);
        assert!(f.pace(|_| false, CpuSleep::Auto, verdict, true));
        f.given(9);
        assert!(!cpu_bound_in(verdict, f.stamp.generation));
        assert_eq!((f.posted.len(), f.stamp.since), (1, 9));
    }
}
