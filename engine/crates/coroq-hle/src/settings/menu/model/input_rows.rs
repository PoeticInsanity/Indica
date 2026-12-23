// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::choices::{Choices, Look, factors, list_or, listed, percents, switch, times};
use super::{tr, vehicle_camera_key};
use crate::settings::profile::Profile;
use crate::settings::profile_text::{
    MouseSettings, OnFootSettings, SprintMode, Steer, SteerSettings, SteeringSettings, StickSettings, Touchpad, VehicleCamera,
    VehicleKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::settings) enum InputRow {
    ScopeSensitivity,
    SteadyAim,
    VehicleSensitivity,
    VerticalSensitivity,
    SprintMode,
    WalkScale,
    AimMode,
    LeftStick,
    LeftCurve,
    RightStick,
    RightCurve,
    Touchpad,
    SteerMode(Steer),
    SteerSpeed(Steer),
    BikeLean,
    FlyAxis,
    FlyInvert,
    KeySteer,
    KeyGas,
    BumperYaw,
    Camera(VehicleKind),
}

fn touchpad_key(t: Touchpad) -> &'static str {
    match t {
        Touchpad::Off => "menu.dualsense.touchpad.off",
        Touchpad::Swipes => "menu.dualsense.touchpad.swipes",
        Touchpad::Split => "menu.dualsense.touchpad.split",
    }
}

fn sprint_key(mode: SprintMode) -> &'static str {
    match mode {
        SprintMode::TapA => "menu.sprint.tap",
        SprintMode::HoldA => "menu.sprint.holda",
        SprintMode::Click => "menu.sprint.click",
        SprintMode::HoldLs => "menu.sprint.hold",
    }
}

pub(super) fn lock(row: InputRow) -> Option<&'static str> {
    match row {
        InputRow::Touchpad => crate::modules::input::gameinput::touchpad_forced().then_some("COROQ_DS_TOUCHPAD"),
        InputRow::WalkScale => OnFootSettings::walk_forced().then_some("COROQ_WALK_SCALE"),
        InputRow::BumperYaw => crate::modules::input::gameinput::native::flight::switched_off(),
        _ => None,
    }
}

fn keys(row: InputRow) -> (String, &'static str) {
    let (label, help) = match row {
        InputRow::ScopeSensitivity => ("menu.mouse.scope", "menu.mouse.scope.help"),
        InputRow::SteadyAim => ("menu.mouse.steady", "menu.mouse.steady.help"),
        InputRow::VehicleSensitivity => ("menu.mouse.vehicle", "menu.mouse.vehicle.help"),
        InputRow::VerticalSensitivity => ("menu.mouse.vertical", "menu.mouse.vertical.help"),
        InputRow::SprintMode => ("menu.sprint", "menu.sprint.help"),
        InputRow::WalkScale => ("menu.walk_speed", "menu.walk_speed.help"),
        InputRow::AimMode => ("menu.aim", "menu.aim.help"),
        InputRow::LeftStick => ("menu.sticks.left", "menu.sticks.left.help"),
        InputRow::LeftCurve => ("menu.sticks.left_curve", "menu.sticks.curve.help"),
        InputRow::RightStick => ("menu.sticks.right", "menu.sticks.right.help"),
        InputRow::RightCurve => ("menu.sticks.right_curve", "menu.sticks.curve.help"),
        InputRow::Touchpad => ("menu.dualsense.touchpad", "menu.dualsense.touchpad.help"),
        InputRow::SteerMode(Steer::Aircraft) => ("menu.steer.fly", "menu.steer.help"),
        InputRow::SteerMode(_) => ("menu.steer", "menu.steer.help"),
        InputRow::SteerSpeed(_) => ("menu.steer.speed", "menu.steer.speed.help"),
        InputRow::BikeLean => ("menu.steer.lean", "menu.steer.lean.help"),
        InputRow::FlyAxis => ("menu.steer.axis", "menu.steer.axis.help"),
        InputRow::FlyInvert => ("menu.steer.invert", "menu.steer.invert.help"),
        InputRow::KeySteer => ("menu.steer.keys", "menu.steer.keys.help"),
        InputRow::KeyGas => ("menu.steer.gas", "menu.steer.gas.help"),
        InputRow::BumperYaw => ("menu.pad.bumper_yaw", "menu.pad.bumper_yaw.help"),
        InputRow::Camera(kind) => return (format!("menu.steer.camera.{}", kind.word()), "menu.steer.camera.help"),
    };
    (label.to_owned(), help)
}

pub(super) fn label(row: InputRow) -> String {
    tr(&keys(row).0)
}

pub(super) fn help(row: InputRow) -> String {
    tr(keys(row).1)
}

fn two(off: &str, on: &str, picked: bool) -> Choices {
    listed(vec![tr(off), tr(on)], Some(usize::from(picked)), Look::Segments)
}

fn named<T: Copy + PartialEq>(all: &[T], now: T, key: impl Fn(T) -> &'static str) -> Choices {
    listed(all.iter().map(|&one| tr(key(one))).collect(), all.iter().position(|&one| one == now), list_or(Look::Steps))
}

pub(super) fn choices(p: &Profile, row: InputRow) -> Choices {
    let (m, st, steer) = (&p.mouse, &p.sticks, &p.steering);
    match row {
        InputRow::ScopeSensitivity => {
            let steps = MouseSettings::SCOPE_STEPS;
            let name = |v: u16| if v == 0 { tr("menu.mouse.scope.same") } else { times(v) };
            listed(steps.iter().map(|&v| name(v)).collect(), steps.iter().position(|&v| v == m.scope), Look::Slider).or(|| name(m.scope))
        }
        InputRow::SteadyAim => percents(&MouseSettings::STEADY_STEPS, u16::from(m.steady), Look::Levels),
        InputRow::VehicleSensitivity => factors(&MouseSettings::MULTIPLIER_STEPS, m.vehicle, Look::Slider),
        InputRow::VerticalSensitivity => factors(&MouseSettings::MULTIPLIER_STEPS, m.vertical, Look::Slider),
        InputRow::SprintMode => named(&SprintMode::ALL, p.on_foot.sprint, sprint_key),
        InputRow::WalkScale => percents(&OnFootSettings::WALK_STEPS, u16::from(p.on_foot.walk), Look::Levels),
        InputRow::AimMode => two("menu.aim.hold", "menu.aim.toggle", p.on_foot.aim_toggle),
        InputRow::LeftStick => percents(&StickSettings::STEPS, st.left, Look::Slider),
        InputRow::RightStick => percents(&StickSettings::STEPS, st.right, Look::Slider),
        InputRow::LeftCurve => two("menu.sticks.linear", "menu.sticks.quadratic", st.left_quadratic),
        InputRow::RightCurve => two("menu.sticks.linear", "menu.sticks.quadratic", st.right_quadratic),
        InputRow::Touchpad => named(&Touchpad::ALL, p.dualsense.touchpad, touchpad_key),
        InputRow::SteerMode(kind) => two("menu.steer.key", "menu.steer.always", steer.of(kind).always),
        InputRow::SteerSpeed(kind) => percents(&SteerSettings::STEPS, u16::from(steer.of(kind).speed), Look::Levels),
        InputRow::BikeLean => switch(steer.vehicle.lean),
        InputRow::FlyAxis => two("menu.steer.roll", "menu.steer.yaw", steer.aircraft.yaw),
        InputRow::FlyInvert => switch(steer.aircraft.invert),
        InputRow::KeySteer => two("menu.steer.keys.instant", "menu.steer.keys.gradual", steer.key_ramp != 0),
        InputRow::KeyGas => two("menu.steer.keys.instant", "menu.steer.keys.gradual", steer.gas_ramp != 0),
        InputRow::BumperYaw => switch(p.bumper_yaw && lock(row).is_none()),
        InputRow::Camera(kind) => named(&VehicleCamera::ALL, m.camera_of(kind), vehicle_camera_key),
    }
}

pub(in crate::settings) fn pick(p: &mut Profile, row: InputRow, k: usize) {
    fn at<T: Copy>(all: &[T], k: usize) -> T {
        all[k.min(all.len() - 1)]
    }
    let on = k == 1;
    match row {
        InputRow::ScopeSensitivity => p.mouse.scope = at(&MouseSettings::SCOPE_STEPS, k),
        InputRow::SteadyAim => p.mouse.steady = at(&MouseSettings::STEADY_STEPS, k) as u8,
        InputRow::VehicleSensitivity => p.mouse.vehicle = at(&MouseSettings::MULTIPLIER_STEPS, k),
        InputRow::VerticalSensitivity => p.mouse.vertical = at(&MouseSettings::MULTIPLIER_STEPS, k),
        InputRow::SprintMode => p.on_foot.sprint = at(&SprintMode::ALL, k),
        InputRow::WalkScale => p.on_foot.walk = at(&OnFootSettings::WALK_STEPS, k) as u8,
        InputRow::AimMode => p.on_foot.aim_toggle = on,
        InputRow::LeftStick => p.sticks.left = at(&StickSettings::STEPS, k),
        InputRow::RightStick => p.sticks.right = at(&StickSettings::STEPS, k),
        InputRow::LeftCurve => p.sticks.left_quadratic = on,
        InputRow::RightCurve => p.sticks.right_quadratic = on,
        InputRow::Touchpad => p.dualsense.touchpad = at(&Touchpad::ALL, k),
        InputRow::SteerMode(steer) => p.steering.of_mut(steer).always = on,
        InputRow::SteerSpeed(steer) => p.steering.of_mut(steer).speed = at(&SteerSettings::STEPS, k) as u8,
        InputRow::BikeLean => p.steering.vehicle.lean = on,
        InputRow::FlyAxis => p.steering.aircraft.yaw = on,
        InputRow::FlyInvert => p.steering.aircraft.invert = on,
        InputRow::KeySteer => p.steering.key_ramp = if on { SteeringSettings::KEY_RAMP } else { 0 },
        InputRow::KeyGas => p.steering.gas_ramp = if on { SteeringSettings::GAS_RAMP } else { 0 },
        InputRow::BumperYaw => p.bumper_yaw = on,
        InputRow::Camera(kind) => p.mouse.cameras[kind.index()] = Some(at(&VehicleCamera::ALL, k)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_is_what_the_row_then_shows() {
        let rows = [
            InputRow::ScopeSensitivity,
            InputRow::SteadyAim,
            InputRow::VehicleSensitivity,
            InputRow::VerticalSensitivity,
            InputRow::SprintMode,
            InputRow::WalkScale,
            InputRow::AimMode,
            InputRow::LeftStick,
            InputRow::LeftCurve,
            InputRow::RightStick,
            InputRow::RightCurve,
            InputRow::Touchpad,
            InputRow::SteerMode(Steer::Boat),
            InputRow::SteerSpeed(Steer::Aircraft),
            InputRow::BikeLean,
            InputRow::FlyAxis,
            InputRow::FlyInvert,
            InputRow::KeySteer,
            InputRow::KeyGas,
            InputRow::BumperYaw,
            InputRow::Camera(VehicleKind::Boat),
        ];
        for row in rows {
            let mut p = Profile::default();
            for k in 0..choices(&p, row).names.len() {
                pick(&mut p, row, k);
                assert_eq!(choices(&p, row).now, Some(k), "{row:?}");
            }
        }
    }
}
