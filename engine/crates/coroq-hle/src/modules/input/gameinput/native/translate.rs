// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::names::{self, Axis, Way};
use super::table::Table;
use crate::settings::bindings::Action;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Console {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left: [f32; 2],
    pub right: [f32; 2],
}

pub(crate) const BUTTON_BITS: [(Action, u32); 14] = [
    (Action::Menu, 0x1),
    (Action::View, 0x2),
    (Action::A, 0x4),
    (Action::B, 0x8),
    (Action::X, 0x10),
    (Action::Y, 0x20),
    (Action::DpadUp, 0x40),
    (Action::DpadDown, 0x80),
    (Action::DpadLeft, 0x100),
    (Action::DpadRight, 0x200),
    (Action::LeftShoulder, 0x400),
    (Action::RightShoulder, 0x800),
    (Action::LeftStickClick, 0x1000),
    (Action::RightStickClick, 0x2000),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Named {
    pub left: Vec<(u16, Way, Axis)>,
    pub right: Vec<(u16, Way, Axis)>,
    pub pressure: Vec<u16>,
    pub yaw: [Vec<u16>; 2],
    pub fire: Vec<u16>,
    pub cue: Vec<u16>,
    pub both_clicks: Vec<u16>,
    pub missing: Vec<&'static str>,
}

impl Named {
    pub(crate) fn axes(&self) -> Vec<u16> {
        self.left
            .iter()
            .chain(&self.right)
            .filter(|(_, _, axis)| *axis != Axis::Press)
            .map(|&(index, ..)| index)
            .collect()
    }

    pub(crate) fn of(table: &Table) -> Named {
        let mut missing = Vec::new();
        let mut find = |name: &'static str| {
            let found = table.actions.of(name);
            if found.is_none() && !missing.contains(&name) {
                missing.push(name);
            }
            found
        };
        let mut stick = |list: &'static [(&'static str, Way, Axis)]| {
            list.iter()
                .filter_map(|&(n, w, a)| find(n).map(|i| (i, w, a)))
                .collect::<Vec<_>>()
        };
        let left = stick(names::LEFT_STICK);
        let right = stick(names::RIGHT_STICK);
        let mut each = |list: &'static [&'static str]| list.iter().filter_map(|n| find(n)).collect::<Vec<_>>();
        let pressure = each(names::PRESSURE);
        let yaw = names::YAW.map(&mut each);
        let fire = each(names::AIRCRAFT_FIRE);
        let cue = each(names::CUE);
        let both_clicks = each(names::BOTH_CLICKS);
        Named {
            left,
            right,
            pressure,
            yaw,
            fire,
            cue,
            both_clicks,
            missing,
        }
    }
}

pub(crate) fn stick_value(stick: [f32; 2], way: Way, axis: Axis) -> f32 {
    let [x, y] = stick.map(|v| v.clamp(-1.0, 1.0));
    let (along, toward) = match way {
        Way::Up => (y, y),
        Way::Down => (y, -y),
        Way::Right => (x, x),
        Way::Left => (x, -x),
    };
    match axis {
        Axis::Full(sign) => f32::from(sign) * along,
        Axis::Half => toward.max(0.0),
        Axis::Press => f32::from(u8::from(toward >= 0.5)),
    }
}

pub(crate) fn values(
    table: &Table,
    named: &Named,
    console: &Console,
    level: f32,
) -> Vec<(u16, f32)> {
    let mut out: Vec<(u16, f32)> = Vec::new();
    let held = |b: Action| match b {
        Action::LeftTrigger => console.left_trigger > 0.0,
        Action::RightTrigger => console.right_trigger > 0.0,
        _ => BUTTON_BITS
            .iter()
            .any(|&(a, bit)| a == b && console.buttons & bit != 0),
    };
    let level = level.clamp(0.0, 1.0);
    let one_click = held(Action::LeftStickClick) != held(Action::RightStickClick);
    for (button, list) in &table.buttons {
        if !held(*button) {
            continue;
        }
        let pull = match button {
            Action::LeftTrigger => console.left_trigger,
            Action::RightTrigger => console.right_trigger,
            _ => 1.0,
        };
        for &index in list {
            if one_click && named.both_clicks.contains(&index) {
                continue;
            }
            let reads_pressure = matches!(button, Action::LeftTrigger | Action::RightTrigger)
                && named.pressure.contains(&index);
            out.push((index, if reads_pressure { pull * level } else { pull }));
        }
    }
    for chord in &table.chords {
        if held(chord.first) && held(chord.second) {
            out.push((chord.index, 1.0));
        }
    }
    for (list, stick) in [(&named.left, console.left), (&named.right, console.right)] {
        if stick == [0.0, 0.0] {
            continue;
        }
        for &(index, way, axis) in list {
            out.push((index, stick_value(stick, way, axis)));
        }
    }
    let mut merged: Vec<(u16, f32)> = Vec::with_capacity(out.len());
    for (i, v) in out {
        match merged.iter_mut().find(|(j, _)| *j == i) {
            Some((_, w)) => *w = super::values::further(*w, v),
            None => merged.push((i, v)),
        }
    }
    merged.retain(|(_, v)| *v != 0.0);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stick_pushed_as_a_button_is_no_axis() {
        let named = Named {
            left: vec![
                (1, Way::Up, Axis::Full(-1)),
                (2, Way::Left, Axis::Half),
                (3, Way::Up, Axis::Press),
            ],
            right: vec![(4, Way::Right, Axis::Full(1))],
            ..Named::default()
        };
        assert_eq!(named.axes(), [1, 2, 4]);
    }

    #[test]
    fn the_special_ability_answers_both_stick_clicks_and_not_one() {
        let table = Table {
            buttons: vec![(Action::LeftStickClick, vec![1, 7]), (Action::RightStickClick, vec![2, 7])],
            ..Table::default()
        };
        let named = Named { both_clicks: vec![7], ..Named::default() };
        let pressed = |buttons| values(&table, &named, &Console { buttons, ..Console::default() }, 1.0);
        assert_eq!(pressed(0x1000), [(1, 1.0)]);
        assert_eq!(pressed(0x2000), [(2, 1.0)]);
        assert_eq!(pressed(0x3000), [(1, 1.0), (7, 1.0), (2, 1.0)]);
        assert_eq!(pressed(0), []);
    }
}
