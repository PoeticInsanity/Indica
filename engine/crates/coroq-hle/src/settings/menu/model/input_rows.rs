// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{choice_label, tr};
use crate::settings::lang;
use crate::settings::profile::Profile;
use crate::settings::profile_text::{
    MouseSettings, OnFootSettings, SprintMode, Steer, SteerSettings, SteeringSettings, StickSettings, Touchpad, VehicleCamera,
    VehicleKind,
};
use coroq_gpu::overlay::menu::Control;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    Camera(VehicleKind),
}

pub(super) fn steering_rows(context: crate::settings::bindings::Context) -> &'static [InputRow] {
    use crate::settings::bindings::Context;
    const VEHICLE: [InputRow; 6] = [
        InputRow::SteerMode(Steer::Vehicle),
        InputRow::SteerSpeed(Steer::Vehicle),
        InputRow::BikeLean,
        InputRow::KeySteer,
        InputRow::Camera(VehicleKind::Car),
        InputRow::Camera(VehicleKind::Bike),
    ];
    const BOAT: [InputRow; 4] = [
        InputRow::SteerMode(Steer::Boat),
        InputRow::SteerSpeed(Steer::Boat),
        InputRow::KeySteer,
        InputRow::Camera(VehicleKind::Boat),
    ];
    const AIRCRAFT: [InputRow; 6] = [
        InputRow::SteerMode(Steer::Aircraft),
        InputRow::SteerSpeed(Steer::Aircraft),
        InputRow::FlyAxis,
        InputRow::FlyInvert,
        InputRow::Camera(VehicleKind::Plane),
        InputRow::Camera(VehicleKind::Helicopter),
    ];
    match context {
        Context::Vehicle => &VEHICLE,
        Context::Boat => &BOAT,
        Context::Aircraft => &AIRCRAFT,
        _ => &[],
    }
}

pub(super) const MOUSE: [InputRow; 4] =
    [InputRow::ScopeSensitivity, InputRow::SteadyAim, InputRow::VehicleSensitivity, InputRow::VerticalSensitivity];
pub(super) const STICKS: [InputRow; 4] = [InputRow::LeftStick, InputRow::LeftCurve, InputRow::RightStick, InputRow::RightCurve];

fn number(v: f32) -> String {
    let text = format!("{v}");
    if lang::current().comma() { text.replace('.', ",") } else { text }
}

fn times(percent: u16) -> String {
    format!("{}\u{d7}", number(f32::from(percent) / 100.0))
}

fn curve(quadratic: bool) -> String {
    tr(if quadratic { "menu.sticks.quadratic" } else { "menu.sticks.linear" })
}

fn two(off: String, on: String, picked: bool) -> Control {
    Control::Choices { names: vec![(off, true), (on, true)], picked: usize::from(picked) }
}

fn on_off(on: bool) -> String {
    tr(if on { "on" } else { "off" })
}

fn steer_mode(always: bool) -> String {
    tr(if always { "menu.steer.always" } else { "menu.steer.key" })
}

fn fly_axis(yaw: bool) -> String {
    tr(if yaw { "menu.steer.yaw" } else { "menu.steer.roll" })
}

fn key_steer(gradual: bool) -> String {
    tr(if gradual { "menu.steer.keys.gradual" } else { "menu.steer.keys.instant" })
}

fn camera_label(kind: VehicleKind) -> String {
    tr(&format!("menu.steer.camera.{}", kind.word()))
}

fn camera_choice(mode: VehicleCamera) -> String {
    tr(super::vehicle_camera_key(mode))
}

fn touchpad_key(t: Touchpad) -> &'static str {
    match t {
        Touchpad::Off => "menu.dualsense.touchpad.off",
        Touchpad::Swipes => "menu.dualsense.touchpad.swipes",
        Touchpad::Split => "menu.dualsense.touchpad.split",
    }
}

pub(super) fn lock(row: InputRow) -> Option<String> {
    match row {
        InputRow::Touchpad if crate::modules::input::gameinput::touchpad_forced() => {
            Some(crate::settings::locale::format(&tr("menu.status.forced"), &["COROQ_DS_TOUCHPAD"]))
        }
        InputRow::WalkScale if OnFootSettings::walk_forced() => {
            Some(crate::settings::locale::format(&tr("menu.status.forced"), &["COROQ_WALK_SCALE"]))
        }
        _ => None,
    }
}

fn aim_word(toggle: bool) -> String {
    tr(if toggle { "menu.aim.toggle" } else { "menu.aim.hold" })
}

fn sprint_key(mode: SprintMode) -> &'static str {
    match mode {
        SprintMode::TapA => "menu.sprint.tap",
        SprintMode::HoldA => "menu.sprint.holda",
        SprintMode::Click => "menu.sprint.click",
        SprintMode::HoldLs => "menu.sprint.hold",
    }
}

fn scope_value(m: &MouseSettings) -> String {
    m.scope_factor().map_or_else(|| tr("menu.mouse.scope.same"), |f| choice_label(&format!("{f}")))
}

fn key_ramp(gradual: bool) -> u16 {
    if gradual { SteeringSettings::KEY_RAMP } else { 0 }
}

pub(super) fn words(p: &Profile, row: InputRow) -> (String, String, String) {
    let m = &p.mouse;
    let st = &p.sticks;
    match row {
        InputRow::ScopeSensitivity => (tr("menu.mouse.scope"), scope_value(m), tr("menu.mouse.scope.help")),
        InputRow::SteadyAim => (tr("menu.mouse.steady"), format!("{}%", m.steady), tr("menu.mouse.steady.help")),
        InputRow::VehicleSensitivity => (tr("menu.mouse.vehicle"), times(m.vehicle), tr("menu.mouse.vehicle.help")),
        InputRow::VerticalSensitivity => (tr("menu.mouse.vertical"), times(m.vertical), tr("menu.mouse.vertical.help")),
        InputRow::SprintMode => (tr("menu.sprint"), tr(sprint_key(p.on_foot.sprint)), tr("menu.sprint.help")),
        InputRow::WalkScale => (tr("menu.walk_speed"), format!("{}%", p.on_foot.walk), tr("menu.walk_speed.help")),
        InputRow::AimMode => (tr("menu.aim"), aim_word(p.on_foot.aim_toggle), tr("menu.aim.help")),
        InputRow::LeftStick => (tr("menu.sticks.left"), format!("{}%", st.left), tr("menu.sticks.left.help")),
        InputRow::LeftCurve => (tr("menu.sticks.left_curve"), curve(st.left_quadratic), tr("menu.sticks.curve.help")),
        InputRow::RightStick => (tr("menu.sticks.right"), format!("{}%", st.right), tr("menu.sticks.right.help")),
        InputRow::RightCurve => (tr("menu.sticks.right_curve"), curve(st.right_quadratic), tr("menu.sticks.curve.help")),
        InputRow::Touchpad => (tr("menu.dualsense.touchpad"), tr(touchpad_key(p.dualsense.touchpad)), tr("menu.dualsense.touchpad.help")),
        InputRow::SteerMode(steer) => (
            tr(if steer == Steer::Aircraft { "menu.steer.fly" } else { "menu.steer" }),
            steer_mode(p.steering.of(steer).always),
            tr("menu.steer.help"),
        ),
        InputRow::SteerSpeed(steer) => (tr("menu.steer.speed"), format!("{}%", p.steering.of(steer).speed), tr("menu.steer.speed.help")),
        InputRow::BikeLean => (tr("menu.steer.lean"), on_off(p.steering.vehicle.lean), tr("menu.steer.lean.help")),
        InputRow::FlyAxis => (tr("menu.steer.axis"), fly_axis(p.steering.aircraft.yaw), tr("menu.steer.axis.help")),
        InputRow::FlyInvert => (tr("menu.steer.invert"), on_off(p.steering.aircraft.invert), tr("menu.steer.invert.help")),
        InputRow::KeySteer => (tr("menu.steer.keys"), key_steer(p.steering.key_ramp != 0), tr("menu.steer.keys.help")),
        InputRow::Camera(kind) => (camera_label(kind), camera_choice(m.camera_of(kind)), tr("menu.steer.camera.help")),
    }
}

pub(super) fn control(p: &Profile, row: InputRow) -> Control {
    let curves = |quadratic: bool| Control::Choices {
        names: vec![(curve(false), true), (curve(true), true)],
        picked: usize::from(quadratic),
    };
    match row {
        InputRow::SprintMode => Control::Choices {
            names: SprintMode::ALL.iter().map(|&m| (tr(sprint_key(m)), true)).collect(),
            picked: SprintMode::ALL.iter().position(|&m| m == p.on_foot.sprint).unwrap_or(0),
        },
        InputRow::AimMode => Control::Choices {
            names: vec![(aim_word(false), true), (aim_word(true), true)],
            picked: usize::from(p.on_foot.aim_toggle),
        },
        InputRow::Touchpad => Control::Choices {
            names: Touchpad::ALL.iter().map(|&t| (tr(touchpad_key(t)), true)).collect(),
            picked: Touchpad::ALL.iter().position(|&t| t == p.dualsense.touchpad).unwrap_or(1),
        },
        InputRow::SteerMode(steer) => two(steer_mode(false), steer_mode(true), p.steering.of(steer).always),
        InputRow::BikeLean => two(on_off(false), on_off(true), p.steering.vehicle.lean),
        InputRow::FlyAxis => two(fly_axis(false), fly_axis(true), p.steering.aircraft.yaw),
        InputRow::FlyInvert => two(on_off(false), on_off(true), p.steering.aircraft.invert),
        InputRow::KeySteer => two(key_steer(false), key_steer(true), p.steering.key_ramp != 0),
        InputRow::Camera(kind) => Control::Choices {
            names: VehicleCamera::ALL.iter().map(|&mode| (camera_choice(mode), true)).collect(),
            picked: VehicleCamera::ALL.iter().position(|&mode| mode == p.mouse.camera_of(kind)).unwrap_or(0),
        },
        InputRow::LeftCurve => curves(p.sticks.left_quadratic),
        InputRow::RightCurve => curves(p.sticks.right_quadratic),
        _ => Control::Step,
    }
}

pub(in crate::settings) fn step(p: &mut Profile, row: InputRow, d: i32) {
    let m = &mut p.mouse;
    match row {
        InputRow::ScopeSensitivity => m.scope = MouseSettings::step_in(&MouseSettings::SCOPE_STEPS, m.scope, d),
        InputRow::SteadyAim => {
            m.steady = MouseSettings::step_in(&MouseSettings::STEADY_STEPS, u16::from(m.steady), d) as u8;
        }
        InputRow::VehicleSensitivity => m.vehicle = MouseSettings::step_in(&MouseSettings::MULTIPLIER_STEPS, m.vehicle, d),
        InputRow::VerticalSensitivity => {
            m.vertical = MouseSettings::step_in(&MouseSettings::MULTIPLIER_STEPS, m.vertical, d);
        }
        InputRow::SprintMode => {
            let all = SprintMode::ALL;
            let at = all.iter().position(|&s| s == p.on_foot.sprint).unwrap_or(0) as i32;
            p.on_foot.sprint = all[(at + d).rem_euclid(all.len() as i32) as usize];
        }
        InputRow::WalkScale => {
            p.on_foot.walk = MouseSettings::step_in(&OnFootSettings::WALK_STEPS, u16::from(p.on_foot.walk), d) as u8;
        }
        InputRow::LeftStick => p.sticks.left = MouseSettings::step_in(&StickSettings::STEPS, p.sticks.left, d),
        InputRow::RightStick => p.sticks.right = MouseSettings::step_in(&StickSettings::STEPS, p.sticks.right, d),
        InputRow::AimMode => p.on_foot.aim_toggle = !p.on_foot.aim_toggle,
        InputRow::SteerMode(steer) => p.steering.of_mut(steer).always ^= true,
        InputRow::SteerSpeed(steer) => {
            let s = p.steering.of_mut(steer);
            s.speed = MouseSettings::step_in(&SteerSettings::STEPS, u16::from(s.speed), d) as u8;
        }
        InputRow::BikeLean => p.steering.vehicle.lean ^= true,
        InputRow::FlyAxis => p.steering.aircraft.yaw ^= true,
        InputRow::FlyInvert => p.steering.aircraft.invert ^= true,
        InputRow::KeySteer => p.steering.key_ramp = key_ramp(p.steering.key_ramp == 0),
        InputRow::Camera(kind) => {
            let all = VehicleCamera::ALL;
            let at = all.iter().position(|&mode| mode == m.camera_of(kind)).unwrap_or(0) as i32;
            m.cameras[kind.index()] = Some(all[(at + d).rem_euclid(all.len() as i32) as usize]);
        }
        InputRow::Touchpad => {
            let all = Touchpad::ALL;
            let at = all.iter().position(|&t| t == p.dualsense.touchpad).unwrap_or(1) as i32;
            p.dualsense.touchpad = all[(at + d).rem_euclid(all.len() as i32) as usize];
        }
        InputRow::LeftCurve => p.sticks.left_quadratic = !p.sticks.left_quadratic,
        InputRow::RightCurve => p.sticks.right_quadratic = !p.sticks.right_quadratic,
    }
}

pub(in crate::settings) fn pick(p: &mut Profile, row: InputRow, k: usize) {
    match row {
        InputRow::SprintMode => p.on_foot.sprint = SprintMode::ALL[k.min(SprintMode::ALL.len() - 1)],
        InputRow::AimMode => p.on_foot.aim_toggle = k == 1,
        InputRow::SteerMode(steer) => p.steering.of_mut(steer).always = k == 1,
        InputRow::BikeLean => p.steering.vehicle.lean = k == 1,
        InputRow::FlyAxis => p.steering.aircraft.yaw = k == 1,
        InputRow::FlyInvert => p.steering.aircraft.invert = k == 1,
        InputRow::KeySteer => p.steering.key_ramp = key_ramp(k == 1),
        InputRow::Camera(kind) => {
            p.mouse.cameras[kind.index()] = Some(VehicleCamera::ALL[k.min(VehicleCamera::ALL.len() - 1)]);
        }
        InputRow::Touchpad => p.dualsense.touchpad = Touchpad::ALL[k.min(Touchpad::ALL.len() - 1)],
        InputRow::LeftCurve => p.sticks.left_quadratic = k == 1,
        InputRow::RightCurve => p.sticks.right_quadratic = k == 1,
        _ => {}
    }
}
