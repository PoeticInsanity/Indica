// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use super::super::State;
use super::changes::{self, Act};
use super::model::Item;
use super::nav;
use coroq_gpu::overlay::menu::Hit;

const REACH: (f32, f32) = (0.005, 0.008);

static WITHIN: LazyLock<Duration> = LazyLock::new(|| {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    let on = super::switched("COROQ_F10_SECOND_PRESS") != Some(false);
    let within = if on { unsafe { GetDoubleClickTime() } } else { 0 };
    tracing::info!(on, within, "settings menu: a double click stays on what it fell on first (COROQ_F10_SECOND_PRESS, =0 off)");
    Duration::from_millis(u64::from(within))
});

#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    hit: Hit,
    of: Option<Item>,
    act: Option<Act>,
    takes_a_key: bool,
}

pub(super) struct Press {
    at: Instant,
    place: (f32, f32),
    part: Part,
}

fn part(s: &State, hit: Hit) -> Part {
    let hit = match hit {
        Hit::Track(row, _) => Hit::Track(row, 0.),
        Hit::Scroll(_) => Hit::Scroll(0.),
        _ => hit,
    };
    let row = || nav::row_at(hit).and_then(|at| nav::laid(s).slots.get(at).map(|slot| slot.item));
    let act = if let Hit::BarButton(at) = hit { changes::acts(s).get(at).copied() } else { None };
    let m = &s.menu;
    let takes_a_key = m.capture.is_some() || m.pad_capture.is_some() || m.hotkey.is_some();
    Part { hit, of: m.list.as_ref().map(|open| open.item).or_else(row), act, takes_a_key }
}

pub(super) fn follows(s: &State, now: Instant) -> bool {
    s.menu.last_press.as_ref().is_some_and(|last| now.duration_since(last.at) < *WITHIN)
}

pub(super) fn stray(s: &mut State, hit: Hit, place: (f32, f32), now: Instant) -> bool {
    let part = part(s, hit);
    let near = |last: &Press| (last.place.0 - place.0).abs() <= REACH.0 && (last.place.1 - place.1).abs() <= REACH.1;
    let elsewhere = follows(s, now) && s.menu.last_press.as_ref().is_some_and(|last| near(last) && last.part != part);
    if elsewhere {
        tracing::info!(?hit, "settings menu: the second press of a double click is lost: the first one fell on something else");
    } else {
        let only_closes = s.menu.list.is_some() && !matches!(hit, Hit::Entry(_) | Hit::Outside);
        s.menu.last_press = (!only_closes).then_some(Press { at: now, place, part });
    }
    elsewhere
}

#[cfg(test)]
mod tests {
    use super::super::tests::{menu, that_waits};
    use super::super::{Question, bindings::Action, editor, model, pick};
    use super::*;

    const SPOT: (f32, f32) = (0.5, 0.5);

    fn press(s: &mut State, hit: Hit, at: Instant) -> bool {
        let taken = !stray(s, hit, SPOT, at);
        if taken {
            nav::click(s, hit);
        }
        taken
    }

    fn times() -> [Instant; 3] {
        let first = Instant::now();
        [first, first + *WITHIN / 4, first + *WITHIN * 2]
    }

    #[test]
    fn a_double_click_answers_no_question_it_has_just_opened() {
        let [first, second, later] = times();
        let mut s = menu();
        assert!(press(&mut s, Hit::Quit, first));
        assert_eq!(s.menu.question, Some(Question::Quit));
        assert!(stray(&mut s, Hit::Answer(true), SPOT, second));
        assert!(!press(&mut s, Hit::Answer(false), second));
        assert_eq!(s.menu.question, Some(Question::Quit));
        assert!(press(&mut s, Hit::Answer(false), later));
        assert_eq!(s.menu.question, None);

        let mut s = menu();
        let started = model::launch(&s);
        s.menu.launch = Some(editor::Launch { rt_off: !started.rt_off, ..started });
        assert_eq!(changes::acts(&s), [Act::Discard, Act::Restart]);
        assert!(press(&mut s, Hit::BarButton(1), first));
        assert_eq!(changes::acts(&s), [Act::Cancel, Act::RestartNow]);
        assert!(stray(&mut s, Hit::BarButton(1), SPOT, second));
        assert!(!stray(&mut s, Hit::BarButton(1), SPOT, later));
    }

    #[test]
    fn a_double_click_in_a_list_leaves_the_row_under_it_alone() {
        let [first, second, later] = times();
        let mut s = menu();
        let item = that_waits(&s);
        nav::go_to(&mut s, item);
        let at = nav::laid(&s).position(item).unwrap();
        let now = |s: &State| model::choices(s, item).unwrap().now;
        let was = now(&s).unwrap();
        nav::click(&mut s, Hit::Value(at));
        let to = s.menu.list.as_ref().map(|open| usize::from(open.focus == 0)).unwrap();
        assert!(press(&mut s, Hit::Entry(to), first));
        assert!(s.menu.list.is_none());
        let chosen = now(&s).unwrap();
        assert_ne!(chosen, was);
        assert!(!press(&mut s, Hit::Less(at), second) && !press(&mut s, Hit::More(at), second));
        assert_eq!(now(&s), Some(chosen));
        assert!(press(&mut s, if chosen == 0 { Hit::More(at) } else { Hit::Less(at) }, later));
        assert_ne!(now(&s), Some(chosen));
        pick::discard(&mut s);
    }

    #[test]
    fn the_press_after_one_that_only_closes_a_list_counts() {
        let [first, second, _] = times();
        let mut s = menu();
        let item = that_waits(&s);
        nav::go_to(&mut s, item);
        let (page, at) = (s.menu.page, nav::laid(&s).position(item).unwrap());
        let other = usize::from(page == 0);
        nav::click(&mut s, Hit::Value(at));
        assert!(s.menu.list.is_some());
        assert!(press(&mut s, Hit::Tab(other), first));
        assert!(s.menu.list.is_none() && s.menu.page == page);
        assert!(press(&mut s, Hit::Tab(other), second));
        assert_eq!(s.menu.page, other);
    }

    #[test]
    fn a_key_is_not_given_by_the_press_that_asked_for_one() {
        let [first, second, later] = times();
        let mut s = menu();
        let key = Item::Bind(Action::X);
        nav::go_to(&mut s, key);
        let at = nav::laid(&s).position(key).unwrap();
        assert!(press(&mut s, Hit::Choice(at, 0), first));
        assert!(s.menu.capture.is_some());
        assert!(stray(&mut s, Hit::Choice(at, 0), SPOT, second));
        assert!(!stray(&mut s, Hit::Choice(at, 0), SPOT, later));
    }

    #[test]
    fn fast_presses_on_the_same_part_or_beside_it_all_count() {
        let [first, second, _] = times();
        let mut s = menu();
        for hit in [Hit::More(3), Hit::Less(3), Hit::Tab(1), Hit::Key(4), Hit::Choice(3, 1)] {
            assert!(!stray(&mut s, hit, SPOT, first));
            assert!(!stray(&mut s, hit, SPOT, second) && !stray(&mut s, hit, SPOT, second), "{hit:?}");
            s.menu.last_press = None;
        }
        assert!(!stray(&mut s, Hit::Track(3, 0.4), SPOT, first) && !stray(&mut s, Hit::Track(3, 0.41), SPOT, second));
        assert!(!stray(&mut s, Hit::Scroll(0.4), SPOT, second + *WITHIN) && !stray(&mut s, Hit::Scroll(0.5), SPOT, second + *WITHIN));
        s.menu.last_press = None;
        assert!(!stray(&mut s, Hit::More(3), SPOT, first));
        for place in [(SPOT.0 + 2. * REACH.0, SPOT.1), (SPOT.0, SPOT.1 - 2. * REACH.1)] {
            assert!(!stray(&mut s, Hit::More(4), place, second));
        }
    }

    #[test]
    fn the_press_after_the_one_that_closes_the_menu_is_known() {
        let [first, second, later] = times();
        let mut s = menu();
        assert!(!follows(&s, first));
        assert!(press(&mut s, Hit::Close, first));
        assert!(!s.menu.open && follows(&s, second) && !follows(&s, later));
    }
}
