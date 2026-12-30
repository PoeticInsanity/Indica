// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub use super::addons::DlcSettings;
use super::bindings::{self, Action, Base, Bindings, Context, Layouts};
use super::padmap::{Button, PadLayouts, PadMap};
use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

pub const INSERT: u8 = 0x2d;
pub const F9: u8 = 0x78;

pub fn simple_close_enabled() -> bool {
    static ENABLED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var("COROQ_F9_SIMPLE_CLOSE").as_deref() != Ok("0")
    });
    *ENABLED
}

pub static SIMPLE_BACKGROUND: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
    std::env::var_os("COROQ_SIMPLE_BACKGROUND").is_none_or(|v| v != "0")
});

pub fn opacity_percent(value: i32) -> u8 {
    value.clamp(if *SIMPLE_BACKGROUND { 0 } else { 40 }, 100) as u8
}

#[derive(Clone, Copy, Debug)]
pub struct PresetSignature(pub bool);

impl Default for PresetSignature {
    fn default() -> Self {
        PresetSignature(false)
    }
}

impl PartialEq for PresetSignature {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for PresetSignature {}

/// A raw-text detection flag that, like `PresetSignature`, takes no part in
/// `Profile` equality.
#[derive(Clone, Copy, Debug)]
pub struct PresetFlag(pub bool);

impl Default for PresetFlag {
    fn default() -> Self {
        PresetFlag(false)
    }
}

impl PartialEq for PresetFlag {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for PresetFlag {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub base: Base,
    pub keys: Bindings,
    pub layouts: Layouts,
    pub preset_signature: PresetSignature,
    pub legacy_extras: PresetFlag,
    pub pad: PadMap,
    pub pads: PadLayouts,
    pub advanced: bool,
    pub simple_close: bool,
    pub hidden: u8,
    pub opacity: u8,
    pub simple_background: bool,
    pub hotkey: u8,
    pub cycle_key: u8,
    pub scale: u8,
    pub corner: usize,
    pub simple_top_center: bool,
    pub simple_fps: bool,
    pub large_rendered: bool,
    pub flow_shown: bool,
    pub bench_place: usize,
    pub bench_full: bool,
    pub shader_badge: bool,
    pub alerts: usize,
    pub prep_fullscreen: bool,
    pub mouse: MouseSettings,
    pub dualsense: PadEffectSettings,
    pub prompts: PromptStyle,
    pub dlc: DlcSettings,
    pub menu_open: MenuOpen,
    pub ignore_kbm: bool,
    pub bumper_yaw: bool,
    pub native: NativeKeys,
    pub sticks: StickSettings,
    pub on_foot: OnFootSettings,
    pub steering: SteeringSettings,
}

pub const NATIVE_KBM_DEFAULT: bool = false;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeKeys {
    pub pressure: u8,
    pub enabled: bool,
}

impl NativeKeys {
    pub const SECTION: &'static str = "keys.native";
    pub const PRESSURE: u8 = 0xA4;

    pub fn read_line(&mut self, key: &str, value: &str) {
        match key.trim() {
            "pressure" => {
                let value = value.trim();
                if value.is_empty() {
                    self.pressure = 0;
                } else if let Some(vk) = bindings::parse_key(value) {
                    self.pressure = vk;
                }
            }
            "enabled" => {
                if let Some(on) = switch(value) {
                    self.enabled = on;
                }
            }
            _ => {}
        }
    }

    pub fn text(&self) -> String {
        if *self == NativeKeys::default() {
            return String::new();
        }
        let mut text = format!(
            "[{}]\n\
             # The native keyboard's own keys. A key not listed has its default.\n",
            NativeKeys::SECTION
        );
        if self.pressure != NativeKeys::PRESSURE {
            let name = if self.pressure == 0 { String::new() } else { bindings::key_name(self.pressure) };
            text.push_str(&format!("pressure = \"{name}\"\n"));
        }
        if self.enabled != NATIVE_KBM_DEFAULT {
            text.push_str(&format!("enabled = {}\n", self.enabled));
        }
        text
    }
}

impl Default for NativeKeys {
    fn default() -> Self {
        NativeKeys { pressure: NativeKeys::PRESSURE, enabled: NATIVE_KBM_DEFAULT }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MenuOpen {
    #[default]
    Auto,
    Guide,
    ViewMenu,
    Off,
}

impl MenuOpen {
    pub const ALL: [MenuOpen; 4] = [MenuOpen::Auto, MenuOpen::Guide, MenuOpen::ViewMenu, MenuOpen::Off];

    pub fn word(self) -> &'static str {
        match self {
            MenuOpen::Auto => "auto",
            MenuOpen::Guide => "guide",
            MenuOpen::ViewMenu => "view_menu",
            MenuOpen::Off => "off",
        }
    }

    pub fn of_word(word: &str) -> Option<MenuOpen> {
        MenuOpen::ALL.into_iter().find(|m| m.word().eq_ignore_ascii_case(word.trim().trim_matches('"')))
    }

    pub fn ways(self, guide_sure: bool) -> (bool, bool) {
        match self {
            MenuOpen::Auto => (true, !guide_sure),
            MenuOpen::Guide => (true, false),
            MenuOpen::ViewMenu => (false, true),
            MenuOpen::Off => (false, false),
        }
    }

    pub fn text(self) -> String {
        format!(
            "# The layer's menu from a pad: auto (the PS or Home button held 0.5 s; View and Menu held together 1 s on\n\
             # the pads whose guide button the engine may not get, such as Xbox pads), guide, view_menu or off.\n\
             menu_open = \"{}\"\n",
            self.word()
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadEffectSettings {
    pub adaptive_triggers: bool,
    pub trigger_intensity: u8,
    pub trigger_vibration: bool,
    pub speed_limiter: bool,
    pub light_bar: bool,
    pub light_rest: RestLight,
    pub light_brightness: u8,
    pub haptics: bool,
    pub vibration_intensity: u8,
    pub touchpad: Touchpad,
    pub touch_map: bool,
    pub wanted_stars: bool,
    pub speaker: Speaker,
    pub speaker_volume: u8,
    pub speaker_phone: bool,
    pub speaker_radio: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestLight {
    Off,
    #[default]
    Blue,
    White,
    Red,
    Orange,
    Green,
    Purple,
    Pink,
}

impl RestLight {
    pub const ALL: [RestLight; 8] = [
        RestLight::Off,
        RestLight::Blue,
        RestLight::White,
        RestLight::Red,
        RestLight::Orange,
        RestLight::Green,
        RestLight::Purple,
        RestLight::Pink,
    ];

    pub fn word(self) -> &'static str {
        match self {
            RestLight::Off => "off",
            RestLight::Blue => "blue",
            RestLight::White => "white",
            RestLight::Red => "red",
            RestLight::Orange => "orange",
            RestLight::Green => "green",
            RestLight::Purple => "purple",
            RestLight::Pink => "pink",
        }
    }

    pub fn of_word(word: &str) -> Option<RestLight> {
        RestLight::ALL.into_iter().find(|l| l.word().eq_ignore_ascii_case(word.trim().trim_matches('"')))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Speaker {
    #[default]
    Off,
    Both,
    Controller,
}

impl Speaker {
    pub const ALL: [Speaker; 3] = [Speaker::Off, Speaker::Both, Speaker::Controller];

    pub fn word(self) -> &'static str {
        match self {
            Speaker::Off => "off",
            Speaker::Both => "both",
            Speaker::Controller => "controller",
        }
    }

    pub fn of_word(word: &str) -> Option<Speaker> {
        Speaker::ALL.into_iter().find(|s| s.word().eq_ignore_ascii_case(word.trim().trim_matches('"')))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Touchpad {
    Off,
    #[default]
    Swipes,
    Split,
}

impl Touchpad {
    pub const ALL: [Touchpad; 3] = [Touchpad::Off, Touchpad::Swipes, Touchpad::Split];

    pub fn word(self) -> &'static str {
        match self {
            Touchpad::Off => "off",
            Touchpad::Swipes => "swipes",
            Touchpad::Split => "split",
        }
    }

    pub fn of_word(word: &str) -> Option<Touchpad> {
        Touchpad::ALL.into_iter().find(|t| t.word().eq_ignore_ascii_case(word.trim().trim_matches('"')))
    }
}

impl PadEffectSettings {
    pub const STEPS: [u8; 4] = [25, 50, 75, 100];

    const KEYS: [&str; 16] = [
        "adaptive_triggers",
        "trigger_intensity",
        "trigger_vibration",
        "speed_limiter",
        "light_bar",
        "light_rest",
        "light_brightness",
        "haptics",
        "vibration_intensity",
        "touchpad",
        "touch_map",
        "wanted_stars",
        "speaker",
        "speaker_volume",
        "speaker_phone",
        "speaker_radio",
    ];

    pub fn nearest(percent: u8) -> u8 {
        *Self::STEPS.iter().min_by_key(|&&s| s.abs_diff(percent)).unwrap_or(&100)
    }

    pub fn read_line(&mut self, key: &str, value: &str) {
        match key.trim() {
            "adaptive_triggers" => {
                if let Some(on) = switch(value) {
                    self.adaptive_triggers = on;
                }
            }
            "trigger_intensity" => {
                if let Some(v) = Self::percent(value) {
                    self.trigger_intensity = v;
                }
            }
            "trigger_vibration" => {
                if let Some(on) = switch(value) {
                    self.trigger_vibration = on;
                }
            }
            "speed_limiter" => {
                if let Some(on) = switch(value) {
                    self.speed_limiter = on;
                }
            }
            "haptics" => {
                if let Some(on) = switch(value) {
                    self.haptics = on;
                }
            }
            "vibration_intensity" => {
                if let Some(v) = Self::percent(value) {
                    self.vibration_intensity = v;
                }
            }
            "light_bar" => {
                if let Some(on) = switch(value) {
                    self.light_bar = on;
                }
            }
            "light_rest" => {
                if let Some(light) = RestLight::of_word(value) {
                    self.light_rest = light;
                }
            }
            "light_brightness" => {
                if let Some(v) = Self::percent(value) {
                    self.light_brightness = v;
                }
            }
            "touchpad" => {
                if let Some(t) = Touchpad::of_word(value) {
                    self.touchpad = t;
                }
            }
            "touch_map" => {
                if let Some(on) = switch(value) {
                    self.touch_map = on;
                }
            }
            "wanted_stars" => {
                if let Some(on) = switch(value) {
                    self.wanted_stars = on;
                }
            }
            "speaker" => {
                if let Some(speaker) = Speaker::of_word(value) {
                    self.speaker = speaker;
                }
            }
            "speaker_volume" => {
                if let Some(v) = Self::percent(value) {
                    self.speaker_volume = v;
                }
            }
            "speaker_phone" => {
                if let Some(on) = switch(value) {
                    self.speaker_phone = on;
                }
            }
            "speaker_radio" => {
                if let Some(on) = switch(value) {
                    self.speaker_radio = on;
                }
            }
            _ => {}
        }
    }

    fn percent(value: &str) -> Option<u8> {
        let v = value.trim().trim_end_matches('%').trim().parse::<f32>().ok().filter(|v| v.is_finite())?;
        Some(Self::nearest(v.round().clamp(0.0, 100.0) as u8))
    }

    pub fn text(&self) -> String {
        format!(
            "[dualsense]\n\
             # A DualSense's effects: its triggers play the title's resistances and vibrations (adaptive_triggers), at\n\
             # trigger_intensity percent of their force (25, 50, 75 or 100), and its light bar the title's colours (light_bar).\n\
             # trigger_vibration: false leaves out their vibrations and keeps their resistances.\n\
             # speed_limiter: while R2 stays before its notch, the car keeps to the road's speed.\n\
             # light_rest: its colour while the title asks for none: off, blue (the controller's own), white, red, orange,\n\
             # green, purple or pink. light_brightness: the light bar and the player lights, 25, 50, 75 or 100 percent.\n\
             # Its actuators play the title's vibration natively (haptics), at vibration_intensity percent of its strength.\n\
             # touchpad: off (its click is View), swipes (a swipe presses the D-pad) or split (swipes, and a click on\n\
             # its right half is Menu). touch_map: on the title's map, one finger moves it and two zoom.\n\
             # wanted_stars: its five player lights show the title's wanted level, and blink at six.\n\
             # speaker: the title's phone and police radio on its speaker, over USB or Bluetooth: off, both (there and on\n\
             # the PC) or controller (there alone), at speaker_volume percent (25, 50, 75 or 100). speaker_phone: the calls\n\
             # and the phone's own sounds; speaker_radio: the police radio.\n\
             adaptive_triggers = {}\n\
             trigger_intensity = {}\n\
             trigger_vibration = {}\n\
             speed_limiter = {}\n\
             light_bar = {}\n\
             light_rest = \"{}\"\n\
             light_brightness = {}\n\
             haptics = {}\n\
             vibration_intensity = {}\n\
             touchpad = \"{}\"\n\
             touch_map = {}\n\
             wanted_stars = {}\n\
             speaker = \"{}\"\n\
             speaker_volume = {}\n\
             speaker_phone = {}\n\
             speaker_radio = {}\n",
            self.adaptive_triggers,
            self.trigger_intensity,
            self.trigger_vibration,
            self.speed_limiter,
            self.light_bar,
            self.light_rest.word(),
            self.light_brightness,
            self.haptics,
            self.vibration_intensity,
            self.touchpad.word(),
            self.touch_map,
            self.wanted_stars,
            self.speaker.word(),
            self.speaker_volume,
            self.speaker_phone,
            self.speaker_radio
        )
    }
}

impl Default for PadEffectSettings {
    fn default() -> Self {
        PadEffectSettings {
            adaptive_triggers: true,
            trigger_intensity: 100,
            trigger_vibration: true,
            speed_limiter: false,
            light_bar: true,
            light_rest: RestLight::Blue,
            light_brightness: 100,
            haptics: true,
            vibration_intensity: 100,
            touchpad: Touchpad::Swipes,
            touch_map: false,
            wanted_stars: false,
            speaker: Speaker::Off,
            speaker_volume: 100,
            speaker_phone: true,
            speaker_radio: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PromptStyle {
    #[default]
    Auto,
    Xbox,
    PlayStation,
    Keyboard,
}

impl PromptStyle {
    pub const ALL: [PromptStyle; 4] = [PromptStyle::Auto, PromptStyle::Xbox, PromptStyle::PlayStation, PromptStyle::Keyboard];

    pub fn word(self) -> &'static str {
        match self {
            PromptStyle::Auto => "auto",
            PromptStyle::Xbox => "xbox",
            PromptStyle::PlayStation => "playstation",
            PromptStyle::Keyboard => "keyboard",
        }
    }

    pub fn of_word(word: &str) -> Option<PromptStyle> {
        PromptStyle::ALL.into_iter().find(|s| s.word().eq_ignore_ascii_case(word.trim()))
    }

    pub fn text(self) -> String {
        format!(
            "[prompts]\n\
             # The title's button symbols: auto (the pad or the keyboard used last), xbox, playstation or keyboard.\n\
             style = \"{}\"\n",
            self.word()
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseSettings {
    pub enabled: bool,
    pub sensitivity: u16,
    pub invert_y: bool,
    pub wheel_invert: bool,
    pub wheel_zoom: bool,
    pub vehicle_camera: VehicleCamera,
    pub cameras: [Option<VehicleCamera>; VehicleKind::ALL.len()],
    pub scope: u16,
    pub steady: u8,
    pub vehicle: u16,
    pub vertical: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VehicleKind {
    Car,
    Boat,
    Bike,
    Plane,
    Helicopter,
}

impl VehicleKind {
    pub const ALL: [VehicleKind; 5] =
        [VehicleKind::Car, VehicleKind::Boat, VehicleKind::Bike, VehicleKind::Plane, VehicleKind::Helicopter];

    pub fn word(self) -> &'static str {
        match self {
            VehicleKind::Car => "car",
            VehicleKind::Boat => "boat",
            VehicleKind::Bike => "bike",
            VehicleKind::Plane => "plane",
            VehicleKind::Helicopter => "helicopter",
        }
    }

    pub fn camera_key(self) -> &'static str {
        match self {
            VehicleKind::Car => "car_camera",
            VehicleKind::Boat => "boat_camera",
            VehicleKind::Bike => "bike_camera",
            VehicleKind::Plane => "plane_camera",
            VehicleKind::Helicopter => "helicopter_camera",
        }
    }

    pub fn of_camera_key(key: &str) -> Option<VehicleKind> {
        VehicleKind::ALL.into_iter().find(|k| k.camera_key() == key)
    }

    pub const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VehicleCamera {
    #[default]
    Auto,
    Free,
    Console,
}

impl VehicleCamera {
    pub const ALL: [VehicleCamera; 3] = [VehicleCamera::Auto, VehicleCamera::Free, VehicleCamera::Console];

    pub fn word(self) -> &'static str {
        match self {
            VehicleCamera::Auto => "auto",
            VehicleCamera::Free => "free",
            VehicleCamera::Console => "console",
        }
    }

    pub fn of_word(word: &str) -> Option<VehicleCamera> {
        VehicleCamera::ALL.into_iter().find(|m| m.word().eq_ignore_ascii_case(word.trim().trim_matches('"')))
    }
}

impl MouseSettings {
    pub const SENSITIVITY: std::ops::RangeInclusive<u16> = 10..=1000;
    pub const STEPS: [u16; 16] = [10, 15, 20, 25, 40, 50, 65, 80, 100, 125, 150, 200, 250, 300, 400, 600];
    pub const SCOPE_STEPS: [u16; 17] = [0, 10, 15, 20, 25, 40, 50, 65, 80, 100, 125, 150, 200, 250, 300, 400, 600];
    pub const STEADY_STEPS: [u16; 10] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
    pub const STEADY: u8 = 30;
    pub const MULTIPLIER_STEPS: [u16; 9] = [25, 50, 65, 80, 100, 125, 150, 200, 300];

    pub fn factor(&self) -> f32 {
        f32::from(self.sensitivity) / 100.0
    }

    pub fn scope_factor(&self) -> Option<f32> {
        (self.scope != 0).then(|| f32::from(self.scope) / 100.0)
    }

    pub fn steady_share(&self) -> f32 {
        f32::from(self.steady.clamp(5, 100)) / 100.0
    }

    pub fn vehicle_factor(&self) -> f32 {
        f32::from(self.vehicle) / 100.0
    }

    pub fn vertical_factor(&self) -> f32 {
        f32::from(self.vertical) / 100.0
    }

    pub fn camera_of(&self, kind: VehicleKind) -> VehicleCamera {
        self.cameras[kind.index()].unwrap_or(self.vehicle_camera)
    }

    pub fn step(sensitivity: u16, d: i32) -> u16 {
        Self::step_in(&Self::STEPS, sensitivity, d)
    }

    pub fn step_in(steps: &[u16], value: u16, d: i32) -> u16 {
        let at = if d > 0 {
            steps.iter().position(|&s| s > value).unwrap_or(steps.len() - 1)
        } else {
            steps.iter().rposition(|&s| s < value).unwrap_or(0)
        };
        steps[at]
    }

    fn hundredths(value: &str, range: std::ops::RangeInclusive<u16>) -> Option<u16> {
        let v = value.trim().parse::<f32>().ok().filter(|v| v.is_finite())?;
        Some((v * 100.0).round().clamp(f32::from(*range.start()), f32::from(*range.end())) as u16)
    }

    pub fn read_line(&mut self, key: &str, value: &str) {
        match key.trim() {
            "enabled" => {
                if let Some(on) = switch(value) {
                    self.enabled = on;
                }
            }
            "sensitivity" => {
                if let Ok(v) = value.trim().parse::<f32>()
                    && v.is_finite()
                {
                    let (lo, hi) = (*Self::SENSITIVITY.start(), *Self::SENSITIVITY.end());
                    self.sensitivity = (v * 100.0).round().clamp(f32::from(lo), f32::from(hi)) as u16;
                }
            }
            "invert_y" => {
                if let Some(on) = switch(value) {
                    self.invert_y = on;
                }
            }
            "wheel_invert" => {
                if let Some(on) = switch(value) {
                    self.wheel_invert = on;
                }
            }
            "wheel_zoom" => {
                if let Some(on) = switch(value) {
                    self.wheel_zoom = on;
                }
            }
            "vehicle_camera" => {
                if let Some(mode) = VehicleCamera::of_word(value) {
                    self.vehicle_camera = mode;
                }
            }
            "scope_sensitivity" => {
                let word = value.trim().trim_matches('"');
                if word.eq_ignore_ascii_case("same") {
                    self.scope = 0;
                } else if let Some(v) = Self::hundredths(word, Self::SENSITIVITY) {
                    self.scope = v;
                }
            }
            "steady_aim" => {
                if let Ok(v) = value.trim().trim_end_matches('%').trim().parse::<f32>()
                    && v.is_finite()
                {
                    self.steady = v.round().clamp(5.0, 100.0) as u8;
                }
            }
            "vehicle_sensitivity" => {
                if let Some(v) = Self::hundredths(value, 10..=1000) {
                    self.vehicle = v;
                }
            }
            "vertical_sensitivity" => {
                if let Some(v) = Self::hundredths(value, 10..=1000) {
                    self.vertical = v;
                }
            }
            key => {
                if let Some(kind) = VehicleKind::of_camera_key(key)
                    && let Some(mode) = VehicleCamera::of_word(value)
                {
                    self.cameras[kind.index()] = Some(mode);
                }
            }
        }
    }

    pub fn text(&self) -> String {
        let mut text = format!(
            "[mouse]\n\
             # The mouse (on unless disabled): in the world the cursor is hidden and the mouse turns the camera; on the\n\
             # title's menus and map it points. sensitivity: 0.1 to 10 (1 by default); invert_y = true: up looks down;\n\
             # wheel_invert = true: the wheel's notches the other way round. wheel_zoom = false: the wheel presses its\n\
             # keys through a scope or binoculars too. vehicle_camera: auto (the camera stays where the mouse put it\n\
             # until the mouse rests 3 s, then goes back behind the vehicle), free (it stays), console (it goes back);\n\
             # car_camera, boat_camera, bike_camera, plane_camera and helicopter_camera: the same for one kind of\n\
             # vehicle (not listed: vehicle_camera's). A controller always brings the camera back.\n\
             # scope_sensitivity: the sensitivity while zoomed in (same: the mouse's); steady_aim: the percent of it\n\
             # left while the steady aim's key is held; vehicle_sensitivity and vertical_sensitivity multiply the turn\n\
             # in a vehicle and up and down (1 by default).\n\
             enabled = {}\n\
             sensitivity = {}\n\
             invert_y = {}\n\
             wheel_invert = {}\n\
             wheel_zoom = {}\n\
             vehicle_camera = \"{}\"\n\
             scope_sensitivity = {}\n\
             steady_aim = {}\n\
             vehicle_sensitivity = {}\n\
             vertical_sensitivity = {}\n",
            self.enabled,
            f32::from(self.sensitivity) / 100.0,
            self.invert_y,
            self.wheel_invert,
            self.wheel_zoom,
            self.vehicle_camera.word(),
            self.scope_factor().map_or_else(|| "\"same\"".to_owned(), |f| f.to_string()),
            self.steady,
            f32::from(self.vehicle) / 100.0,
            f32::from(self.vertical) / 100.0
        );
        for kind in VehicleKind::ALL {
            if let Some(mode) = self.cameras[kind.index()] {
                text.push_str(&format!("{} = \"{}\"\n", kind.camera_key(), mode.word()));
            }
        }
        text
    }
}

impl Default for MouseSettings {
    fn default() -> Self {
        MouseSettings {
            enabled: true,
            sensitivity: 100,
            invert_y: false,
            wheel_invert: false,
            wheel_zoom: true,
            vehicle_camera: VehicleCamera::Auto,
            cameras: [None; VehicleKind::ALL.len()],
            scope: 0,
            steady: MouseSettings::STEADY,
            vehicle: 100,
            vertical: 100,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickSettings {
    pub left: u16,
    pub left_quadratic: bool,
    pub right: u16,
    pub right_quadratic: bool,
}

impl StickSettings {
    pub const SECTION: &'static str = "sticks";
    pub const STEPS: [u16; 14] = [25, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 175, 200];

    pub fn read_line(&mut self, key: &str, value: &str) {
        let percent = |value: &str| {
            let v = value.trim().trim_end_matches('%').trim().parse::<f32>().ok().filter(|v| v.is_finite())?;
            let v = v.round().clamp(1.0, 400.0) as u16;
            Some(*Self::STEPS.iter().min_by_key(|&&s| s.abs_diff(v)).unwrap_or(&100))
        };
        let curve = |value: &str| match value.trim().trim_matches('"').to_ascii_lowercase().as_str() {
            "linear" => Some(false),
            "quadratic" => Some(true),
            _ => None,
        };
        match key.trim() {
            "left_sensitivity" => {
                if let Some(v) = percent(value) {
                    self.left = v;
                }
            }
            "right_sensitivity" => {
                if let Some(v) = percent(value) {
                    self.right = v;
                }
            }
            "left_curve" => {
                if let Some(q) = curve(value) {
                    self.left_quadratic = q;
                }
            }
            "right_curve" => {
                if let Some(q) = curve(value) {
                    self.right_quadratic = q;
                }
            }
            _ => {}
        }
    }

    pub fn text(&self) -> String {
        let curve = |q: bool| if q { "quadratic" } else { "linear" };
        format!(
            "[{}]\n\
             # A controller's sticks in play (menus and wheels keep the full push): the percent of a push each\n\
             # gives, and its curve (linear, or quadratic: small moves softer, the full push kept).\n\
             left_sensitivity = {}\n\
             left_curve = \"{}\"\n\
             right_sensitivity = {}\n\
             right_curve = \"{}\"\n",
            StickSettings::SECTION,
            self.left,
            curve(self.left_quadratic),
            self.right,
            curve(self.right_quadratic)
        )
    }
}

impl Default for StickSettings {
    fn default() -> Self {
        StickSettings { left: 100, left_quadratic: false, right: 100, right_quadratic: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Steer {
    Vehicle,
    Boat,
    Aircraft,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SteerSettings {
    pub always: bool,
    pub speed: u8,
    pub yaw: bool,
    pub invert: bool,
    pub lean: bool,
}

impl SteerSettings {
    pub const SPEED: u8 = 50;
    pub const STEPS: [u16; 10] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];

    pub fn speed(&self) -> f32 {
        f32::from(self.speed.clamp(10, 100)) / 100.0
    }
}

impl Default for SteerSettings {
    fn default() -> Self {
        SteerSettings { always: false, speed: SteerSettings::SPEED, yaw: false, invert: false, lean: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SteeringSettings {
    pub vehicle: SteerSettings,
    pub boat: SteerSettings,
    pub aircraft: SteerSettings,
    pub key_ramp: u16,
    pub gas_ramp: u16,
}

impl Default for SteeringSettings {
    fn default() -> Self {
        SteeringSettings {
            vehicle: SteerSettings::default(),
            boat: SteerSettings::default(),
            aircraft: SteerSettings::default(),
            key_ramp: SteeringSettings::KEY_RAMP,
            gas_ramp: 0,
        }
    }
}

impl SteeringSettings {
    pub const SECTION: &'static str = "steering";
    pub const KEY_RAMP: u16 = 120;
    pub const KEY_RAMP_RANGE: std::ops::RangeInclusive<u16> = 30..=500;
    pub const GAS_RAMP: u16 = 700;
    const GAS_RAMP_RANGE: std::ops::RangeInclusive<u16> = 100..=3000;
    const KEYS: [&'static str; 11] = [
        "vehicle",
        "vehicle_speed",
        "bike_lean",
        "boat",
        "boat_speed",
        "aircraft",
        "aircraft_speed",
        "aircraft_yaw",
        "aircraft_invert",
        "key_ramp",
        "gas_ramp",
    ];

    fn ramp_of(value: &str, usual: u16, range: std::ops::RangeInclusive<u16>) -> Option<u16> {
        let word = value.trim().trim_matches('"');
        if let Some(on) = switch(word) {
            return Some(if on { usual } else { 0 });
        }
        let ms = word.parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0)?;
        Some(ms.round().clamp(f32::from(*range.start()), f32::from(*range.end())) as u16)
    }

    pub fn of(&self, steer: Steer) -> &SteerSettings {
        match steer {
            Steer::Vehicle => &self.vehicle,
            Steer::Boat => &self.boat,
            Steer::Aircraft => &self.aircraft,
        }
    }

    pub fn of_mut(&mut self, steer: Steer) -> &mut SteerSettings {
        match steer {
            Steer::Vehicle => &mut self.vehicle,
            Steer::Boat => &mut self.boat,
            Steer::Aircraft => &mut self.aircraft,
        }
    }

    pub fn read_line(&mut self, key: &str, value: &str) {
        let mode = |value: &str| match value.trim().trim_matches('"').to_ascii_lowercase().as_str() {
            "always" => Some(true),
            "key" => Some(false),
            _ => None,
        };
        let speed = |value: &str| {
            let v = value.trim().parse::<f32>().ok().filter(|v| v.is_finite())?;
            Some((v.clamp(0.1, 1.0) * 100.0).round() as u8)
        };
        match key.trim() {
            "vehicle" => self.vehicle.always = mode(value).unwrap_or(self.vehicle.always),
            "boat" => self.boat.always = mode(value).unwrap_or(self.boat.always),
            "aircraft" => self.aircraft.always = mode(value).unwrap_or(self.aircraft.always),
            "vehicle_speed" => self.vehicle.speed = speed(value).unwrap_or(self.vehicle.speed),
            "boat_speed" => self.boat.speed = speed(value).unwrap_or(self.boat.speed),
            "aircraft_speed" => self.aircraft.speed = speed(value).unwrap_or(self.aircraft.speed),
            "bike_lean" => self.vehicle.lean = switch(value).unwrap_or(self.vehicle.lean),
            "aircraft_yaw" => self.aircraft.yaw = switch(value).unwrap_or(self.aircraft.yaw),
            "aircraft_invert" => self.aircraft.invert = switch(value).unwrap_or(self.aircraft.invert),
            "key_ramp" => {
                let read = SteeringSettings::ramp_of(value, SteeringSettings::KEY_RAMP, SteeringSettings::KEY_RAMP_RANGE);
                self.key_ramp = read.unwrap_or(self.key_ramp);
            }
            "gas_ramp" => {
                let read = SteeringSettings::ramp_of(value, SteeringSettings::GAS_RAMP, SteeringSettings::GAS_RAMP_RANGE);
                self.gas_ramp = read.unwrap_or(self.gas_ramp);
            }
            _ => {}
        }
    }

    pub fn text(&self) -> String {
        let mode = |s: &SteerSettings| if s.always { "always" } else { "key" };
        format!(
            "[{}]\n\
             # The mouse steering a vehicle, a boat or an aircraft: key (while the mouse steering key is held) or\n\
             # always (it steers; with the key held it looks around). *_speed: 0.1 to 1. bike_lean: on a bike the mouse\n\
             # leans it forward and back. aircraft_yaw: left and right yaw instead of rolling; aircraft_invert: pushing\n\
             # the mouse forward raises the nose. key_ramp: at the wheel of a car, a bike or a boat the steering keys\n\
             # turn it progressively over that many ms (30 to 500, 120 by default; 0: full lock at once). gas_ramp: there\n\
             # too, the accelerate key opens the throttle over that many ms (100 to 3000, 700 is a good start; 0, the\n\
             # default: full throttle at once).\n\
             vehicle = \"{}\"\n\
             vehicle_speed = {}\n\
             bike_lean = {}\n\
             boat = \"{}\"\n\
             boat_speed = {}\n\
             aircraft = \"{}\"\n\
             aircraft_speed = {}\n\
             aircraft_yaw = {}\n\
             aircraft_invert = {}\n\
             key_ramp = {}\n\
             gas_ramp = {}\n",
            SteeringSettings::SECTION,
            mode(&self.vehicle),
            self.vehicle.speed(),
            self.vehicle.lean,
            mode(&self.boat),
            self.boat.speed(),
            mode(&self.aircraft),
            self.aircraft.speed(),
            self.aircraft.yaw,
            self.aircraft.invert,
            self.key_ramp,
            self.gas_ramp
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SprintMode {
    #[default]
    TapA,
    HoldA,
    Click,
    HoldLs,
}

impl SprintMode {
    pub const ALL: [SprintMode; 4] = [SprintMode::TapA, SprintMode::HoldA, SprintMode::Click, SprintMode::HoldLs];

    pub fn word(self) -> &'static str {
        match self {
            SprintMode::TapA => "tap",
            SprintMode::HoldA => "holda",
            SprintMode::Click => "click",
            SprintMode::HoldLs => "hold",
        }
    }

    pub fn of_word(word: &str) -> Option<SprintMode> {
        Some(match word.trim().trim_matches('"').to_ascii_lowercase().as_str() {
            "tap" | "tapa" => SprintMode::TapA,
            "holda" => SprintMode::HoldA,
            "click" => SprintMode::Click,
            "hold" | "holdls" => SprintMode::HoldLs,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnFootSettings {
    pub sprint: SprintMode,
    pub walk: u8,
    pub aim_toggle: bool,
}

impl OnFootSettings {
    pub const SECTION: &'static str = "on_foot";
    pub const WALK: u8 = 40;
    pub const WALK_STEPS: [u16; 7] = [20, 30, 40, 50, 60, 70, 80];

    pub fn walk_forced() -> bool {
        std::env::var("COROQ_WALK_SCALE").is_ok_and(|v| !v.trim().is_empty())
    }

    pub fn read_line(&mut self, key: &str, value: &str) {
        match key.trim() {
            "sprint_mode" => {
                if let Some(mode) = SprintMode::of_word(value) {
                    self.sprint = mode;
                }
            }
            "aim" => match value.trim().trim_matches('"').to_ascii_lowercase().as_str() {
                "toggle" => self.aim_toggle = true,
                "hold" => self.aim_toggle = false,
                _ => {}
            },
            "walk_scale" => {
                if let Ok(v) = value.trim().parse::<f32>()
                    && v.is_finite()
                {
                    self.walk = (v.clamp(0.1, 0.95) * 100.0).round() as u8;
                }
            }
            _ => {}
        }
    }

    pub fn walk_scale(&self) -> f32 {
        static FORCED: std::sync::LazyLock<Option<f32>> = std::sync::LazyLock::new(|| {
            let v = std::env::var("COROQ_WALK_SCALE").ok()?.trim().parse::<f32>().ok().filter(|v| v.is_finite())?;
            Some(v.clamp(0.1, 0.95))
        });
        FORCED.unwrap_or(f32::from(self.walk) / 100.0)
    }

    pub fn text(&self) -> String {
        format!(
            "[{}]\n\
             # What the sprint key presses while moving: tap (A tapped over and over), holda (A held), click (the\n\
             # left stick clicked once as the move starts) or hold (the left stick held in). walk_scale: the left\n\
             # stick's length while the walk key is held (0.1 to 0.95). aim: hold (the aim keys aim while held) or\n\
             # toggle (a press starts aiming, the next one stops).\n\
             sprint_mode = \"{}\"\n\
             walk_scale = {}\n\
             aim = \"{}\"\n",
            OnFootSettings::SECTION,
            self.sprint.word(),
            f32::from(self.walk) / 100.0,
            if self.aim_toggle { "toggle" } else { "hold" }
        )
    }
}

impl Default for OnFootSettings {
    fn default() -> Self {
        OnFootSettings { sprint: SprintMode::TapA, walk: OnFootSettings::WALK, aim_toggle: false }
    }
}

impl Profile {
    fn prep_overlay(&self) -> &'static str {
        if self.prep_fullscreen { "\"fullscreen\"" } else { "\"badge\"" }
    }
}

impl Profile {
    /// The stock Coroq 1.5.1 baseline for non-empty legacy/sparse overlays.
    pub(crate) fn legacy() -> Self {
        Profile { keys: Bindings::action(), layouts: Layouts::stock(), ..Profile::default() }
    }
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            base: Base::default(),
            keys: Bindings::indica(),
            layouts: Layouts::indica(),
            preset_signature: PresetSignature(false),
            legacy_extras: PresetFlag(false),
            pad: PadMap::default(),
            pads: PadLayouts::default(),
            hotkey: INSERT,
            cycle_key: F9,
            scale: 100,
            advanced: false,
            simple_close: false,
            hidden: 0,
            opacity: 88,
            simple_background: true,
            corner: 0,
            simple_top_center: false,
            simple_fps: false,
            large_rendered: false,
            flow_shown: false,
            bench_place: 0,
            bench_full: false,
            shader_badge: true,
            alerts: 0,
            prep_fullscreen: false,
            mouse: MouseSettings::default(),
            dualsense: PadEffectSettings::default(),
            prompts: PromptStyle::Auto,
            dlc: DlcSettings::default(),
            menu_open: MenuOpen::Auto,
            ignore_kbm: false,
            bumper_yaw: false,
            native: NativeKeys::default(),
            sticks: StickSettings::default(),
            on_foot: OnFootSettings::default(),
            steering: SteeringSettings::default(),
        }
    }
}

pub const SECTIONS: [&str; 7] = ["pacing", "graph", "cpu", "gpu", "memory", "config", "pools"];
impl Profile {
    pub fn layout(&self, context: Context) -> &Bindings {
        self.layouts.get(context).unwrap_or(&self.keys)
    }

    pub fn pad_layout(&self, context: Context) -> &PadMap {
        self.pads.get(context).unwrap_or(&self.pad)
    }

    pub fn set_pad_layout(&mut self, context: Context, map: PadMap) {
        if PadLayouts::CONTEXTS.contains(&context) {
            self.pads.set(context, (map != self.pad).then_some(map));
        } else {
            self.pad = map;
        }
    }

    fn first_pad_layout(&self, context: Context) -> PadMap {
        if PadLayouts::CONTEXTS.contains(&context) { self.pad } else { PadMap::OWN }
    }

    pub fn reset_pad(&mut self, context: Context) {
        self.set_pad_layout(context, self.first_pad_layout(context));
    }

    pub fn reset_pad_button(&mut self, context: Context, console: Button) {
        let mut map = *self.pad_layout(context);
        map.reset_one(console, &self.first_pad_layout(context));
        self.set_pad_layout(context, map);
    }

    pub fn layout_mut(&mut self, context: Context) -> &mut Bindings {
        match self.layouts.get_mut(context) {
            Some(keys) => keys,
            None => &mut self.keys,
        }
    }

    pub fn take_layout(&mut self, base: Base, on_foot: Bindings) {
        if base != self.base {
            self.layouts = self.layouts.rebased(self.base, base);
            self.base = base;
        }
        self.keys = on_foot.with_extras_of(&self.keys);
    }

    pub fn opens_wide(&self, bench: bool) -> bool {
        if bench { self.bench_full } else { self.advanced }
    }
}

pub fn scale_step(percent: u16) -> u8 {
    ((percent.clamp(50, 200) + 12) / 25 * 25) as u8
}

pub const CORNERS: [&str; 4] = ["top-left", "top-right", "bottom-left", "bottom-right"];

pub const LARGE_FIGURES: [&str; 2] = ["displayed", "rendered"];

pub fn alert_mode(index: usize) -> coroq_gpu::overlay::advisor::Mode {
    use coroq_gpu::overlay::advisor::Mode;
    Mode::ALL.get(index).copied().unwrap_or(Mode::Auto)
}

pub const BENCH_PLACES: [&str; 6] = ["top-left", "top-right", "bottom-left", "bottom-right", "top-center", "bottom-center"];
pub const BENCH_SIZES: [&str; 2] = ["compact", "full"];

pub fn hotkey_allowed(vk: u8) -> bool {
    matches!(vk, 0x2d | 0x70..=0x75 | F9 | 0x7b..=0x87 | 0xba..=0xc0 | 0xdb..=0xde)
}

pub fn hotkey_refused(vk: u8, keys: &Bindings) -> bool {
    !hotkey_allowed(vk) || keys.holder(vk, None).is_some()
}

pub fn panel_key_refused(vk: u8, other: u8, keys: &Bindings) -> bool {
    hotkey_refused(vk, keys) || vk == other
}

pub(crate) fn switch(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "on" | "1" | "yes" => Some(true),
        "false" | "off" | "0" | "no" => Some(false),
        _ => None,
    }
}

pub fn parse(text: &str) -> Profile {
    parse_with(text, |_, _, _| {})
}

pub fn parse_with(text: &str, skipped: impl FnMut(&str, &str, String)) -> Profile {
    parse_for(text, simple_close_enabled(), skipped)
}

fn text_has_assignment(text: &str) -> bool {
    text.lines().any(|line| {
        let clean = line.split('#').next().unwrap_or("").trim();
        clean.find('=').is_some_and(|i| i > 0)
    })
}

fn has_preset_key_fields(text: &str) -> bool {
    let (mut down, mut ls, mut rs, mut walk, mut vehicle, mut boat) = (false, false, false, false, false, false);
    let mut section = "";
    for line in text.lines() {
        let clean = line.split('#').next().unwrap_or("").trim();
        if let Some(name) = clean.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim();
            continue;
        }
        let Some((key, _)) = clean.split_once('=') else { continue };
        let key = key.trim();
        if section == "keys" {
            if key.eq_ignore_ascii_case("DpadDown") {
                down = true;
            } else if key.eq_ignore_ascii_case("LS") {
                ls = true;
            } else if key.eq_ignore_ascii_case("RS") {
                rs = true;
            } else if key.eq_ignore_ascii_case("Walk") {
                walk = true;
            }
        } else if key.eq_ignore_ascii_case("RB") {
            if section == "keys.vehicle" {
                vehicle = true;
            } else if section == "keys.boat" {
                boat = true;
            }
        }
    }
    down && ls && rs && walk && vehicle && boat
}

fn base_of(text: &str) -> Base {
    let mut section = "";
    let mut base = Base::default();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim();
        } else if section == "keys"
            && let Some((_, word)) = line.split_once('=').filter(|(key, _)| Base::is_field(key))
        {
            base = Base::of_word(word.trim().trim_matches('"'));
        }
    }
    base
}

pub(crate) fn parse_for(
    text: &str,
    enabled: bool,
    mut skipped: impl FnMut(&str, &str, String),
) -> Profile {
    // A file with a PC-standard or unknown layout marker starts from that
    // base. Absent/empty/comment-only overlays use the Indica default profile;
    // any other overlay is parsed over the stock Action baseline so legacy
    // sparse overlays keep their old defaults for omitted fields. Explicit
    // Indica/Modern overlays carry all differing fields explicitly.
    let base = base_of(text);
    let mut profile = if base == Base::Pc {
        Profile {
            base,
            keys: Bindings::of_base(Base::Pc, Context::OnFoot),
            layouts: Layouts::of(Base::Pc),
            ..Profile::default()
        }
    } else if base == Base::Unknown {
        Profile {
            base,
            keys: Bindings::of_base(Base::Unknown, Context::OnFoot),
            layouts: Layouts::of(Base::Unknown),
            ..Profile::default()
        }
    } else if text_has_assignment(text) {
        Profile::legacy()
    } else {
        Profile::default()
    };
    let mut section = "";
    let mut flight = Vec::new();
    let mut menus = Vec::new();
    let mut focus_given = false;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim();
            if let Some(context) = PadLayouts::of_section(section) {
                profile.pads.own(context);
            }
        } else if let Some((key, value)) = line.split_once('=') {
            let raw = value.trim();
            let value = raw.trim_matches('"');
            match (section, key.trim()) {
                ("overlay", "simple_close") if enabled => profile.simple_close = raw == "true",
                ("keys", action) => {
                    focus_given |= Action::of_name(action) == Some(Action::Focus);
                    profile.keys.read_line(action, value);
                }
                (NativeKeys::SECTION, key) => profile.native.read_line(key, value),
                (name, action) if name.starts_with("keys.") => {
                    if let Some(context) = Context::of_section(name) {
                        profile.layout_mut(context).read_line(action, value);
                        if context == Context::Aircraft {
                            flight.extend(Action::of_name(action));
                        }
                        if context == Context::Menu {
                            menus.extend(Action::of_name(action));
                        }
                    }
                }
                ("mouse", key) => profile.mouse.read_line(key, value),
                (StickSettings::SECTION, key) => profile.sticks.read_line(key, value),
                (OnFootSettings::SECTION, key) => profile.on_foot.read_line(key, value),
                (SteeringSettings::SECTION, key) => profile.steering.read_line(key, value),
                ("dualsense", key) => profile.dualsense.read_line(key, value),
                ("dlc", key) => profile.dlc.read_line(key, value),
                ("prompts", "style") => {
                    if let Some(style) = PromptStyle::of_word(value) {
                        profile.prompts = style;
                    }
                }
                ("pad", "menu_open") => {
                    if let Some(way) = MenuOpen::of_word(value) {
                        profile.menu_open = way;
                    }
                }
                ("pad", key) if key.eq_ignore_ascii_case("ignore_kbm") => {
                    profile.ignore_kbm = switch(value).unwrap_or(false);
                }
                ("pad", key) if key.eq_ignore_ascii_case("bumper_yaw") => {
                    profile.bumper_yaw = switch(value).unwrap_or(false);
                }
                ("pad", button) => {
                    if let Err(why) = profile.pad.read_line(button, value) {
                        skipped(button, value, why);
                    }
                }
                (name, button) if name.starts_with("pad.") => {
                    if let Some(map) = PadLayouts::of_section(name).and_then(|context| profile.pads.own(context))
                        && let Err(why) = map.read_line(button, value)
                    {
                        skipped(button, value, why);
                    }
                }
                ("overlay", "view") => profile.advanced = value.eq_ignore_ascii_case("advanced"),
                ("overlay", "hidden") => {
                    for section in value.split(',') {
                        if let Some(i) = SECTIONS.iter().position(|k| k.eq_ignore_ascii_case(section.trim())) {
                            profile.hidden |= 1 << i;
                        }
                    }
                }
                ("overlay", "opacity") => {
                    if let Ok(v) = value.trim_end_matches('%').trim().parse::<i32>() {
                        profile.opacity = opacity_percent(v);
                    }
                }
                ("overlay", "simple_background") if *SIMPLE_BACKGROUND => {
                    if let Some(on) = switch(value) {
                        profile.simple_background = on;
                    }
                }
                ("overlay", "key") => {
                    if let Some(vk) = bindings::parse_key(value).filter(|vk| hotkey_allowed(*vk)) {
                        profile.hotkey = vk;
                    }
                }
                ("overlay", "scale") => {
                    if let Ok(v) = value.trim_end_matches('%').trim().parse::<u16>() {
                        profile.scale = scale_step(v);
                    }
                }
                ("overlay", "cycle_key") => {
                    if let Some(vk) = bindings::parse_key(value).filter(|vk| hotkey_allowed(*vk)) {
                        profile.cycle_key = vk;
                    }
                }
                ("overlay", "corner") => profile.corner = CORNERS.iter().position(|s| s.eq_ignore_ascii_case(value)).unwrap_or(0),
                ("overlay", "simple_top_center") => profile.simple_top_center = raw == "true",
                ("overlay", "simple_fps") => profile.simple_fps = raw == "true",
                ("overlay", "flow_shown") => profile.flow_shown = raw == "true",
                ("overlay", "large_figure") => profile.large_rendered = value.eq_ignore_ascii_case(LARGE_FIGURES[1]),
                ("overlay", "bench_position") => {
                    profile.bench_place = BENCH_PLACES.iter().position(|s| s.eq_ignore_ascii_case(value)).unwrap_or(0);
                }
                ("overlay", "bench_size") => profile.bench_full = value.eq_ignore_ascii_case(BENCH_SIZES[1]),
                ("overlay", "prep_overlay") => profile.prep_fullscreen = raw == "\"fullscreen\"",
                ("overlay", "shader_badge") => {
                    if let Some(on) = switch(value) {
                        profile.shader_badge = on;
                    }
                }
                ("overlay", "alerts") => {
                    if let Some(mode) = coroq_gpu::overlay::advisor::Mode::of_word(value) {
                        profile.alerts = mode.index();
                    }
                }
                _ => {}
            }
        }
    }
    profile.preset_signature =
        PresetSignature(profile.base == Base::Action && has_preset_key_fields(text));
    let legacy_aircraft = profile.layouts.get(Context::Aircraft).is_some_and(|a| {
        a.keys(Action::RollLeft) != [0, 0] || a.keys(Action::RollRight) != [0, 0] || a.keys(Action::AircraftFire) != [0, 0]
    });
    profile.legacy_extras = PresetFlag(profile.keys.keys(Action::Sprint) != [0, 0] || legacy_aircraft);
    profile.keys.settle();
    if !focus_given {
        profile.keys.leave(Action::Focus, profile.native.pressure);
    }
    profile.layout_mut(Context::Aircraft).settle_flight(|action| flight.contains(&action));
    if bindings::menu_trigger_keys() {
        profile.layout_mut(Context::Menu).settle_menus(|action| menus.contains(&action));
    }
    for context in Context::ALL.into_iter().skip(1) {
        if let Some(keys) = profile.layouts.get_mut(context) {
            keys.settle();
        }
    }
    profile
}

pub fn write(old: &str, p: &Profile) -> String {
    write_for(old, p, simple_close_enabled())
}

pub(crate) fn write_for(old: &str, p: &Profile, enabled: bool) -> String {
    let old = with_field(old, "prep_overlay", p.prep_overlay());
    let mut lines = Vec::new();
    let mut section = "";
    let mut has_overlay = false;
    let key = format!("key = \"{}\"", bindings::key_name(p.hotkey));
    let cycle_key = format!("cycle_key = \"{}\"", bindings::key_name(p.cycle_key));
    let scale = format!("scale = {}", p.scale);
    let corner = format!("corner = \"{}\"", CORNERS[p.corner.min(CORNERS.len() - 1)]);
    let view = format!("view = \"{}\"", if p.advanced { "advanced" } else { "simple" });
    let opacity = format!("opacity = {}", p.opacity);
    let hidden = format!(
        "hidden = \"{}\"",
        SECTIONS
            .iter()
            .enumerate()
            .filter(|(i, _)| p.hidden & (1 << i) != 0)
            .map(|(_, s)| *s)
            .collect::<Vec<_>>()
            .join(",")
    );
    let large_figure = format!("large_figure = \"{}\"", LARGE_FIGURES[usize::from(p.large_rendered)]);
    let shader_badge = format!("shader_badge = {}", p.shader_badge);
    let alerts = format!("alerts = \"{}\"", alert_mode(p.alerts).word());
    let bench_position = format!(
        "bench_position = \"{}\"",
        BENCH_PLACES[p.bench_place.min(BENCH_PLACES.len() - 1)]
    );
    let bench_size = format!(
        "bench_size = \"{}\"",
        BENCH_SIZES[usize::from(p.bench_full)]
    );
    let band = band_enabled();
    let mut overlay = vec![
        key,
        cycle_key,
        scale,
        corner,
        view,
        opacity,
        hidden,
        large_figure,
        shader_badge,
        alerts,
        bench_position,
        bench_size,
        format!("simple_fps = {}", p.simple_fps),
        format!("flow_shown = {}", p.flow_shown),
    ];
    if enabled {
        overlay.push(format!("simple_close = {}", p.simple_close));
    }
    if *SIMPLE_BACKGROUND {
        overlay.push(format!("simple_background = {}", p.simple_background));
    }
    if band {
        overlay.push(format!("simple_top_center = {}", p.simple_top_center));
    }
    let explicit_signature = p.preset_signature.0;
    let written: [(&str, String); 9] = [
        ("keys", p.keys.text_in(p.base, explicit_signature)),
        (
            "pad",
            p.pad.text()
                + &p.menu_open.text()
                + &format!(
                    "ignore_kbm = {}\n\
                     # bumper_yaw: in a plane or a helicopter LB and RB turn it left and right, X held opens the weapon wheel\n\
                     # and A fires.\n\
                     bumper_yaw = {}\n",
                    p.ignore_kbm, p.bumper_yaw
                ),
        ),
        ("mouse", p.mouse.text()),
        (StickSettings::SECTION, p.sticks.text()),
        (OnFootSettings::SECTION, p.on_foot.text()),
        (SteeringSettings::SECTION, p.steering.text()),
        ("dualsense", p.dualsense.text()),
        ("prompts", p.prompts.text()),
        ("dlc", p.dlc.text()),
    ];
    let mut kept: Vec<(&str, &str, Vec<&str>)> = Vec::new();
    let mut comments: Vec<&str> = Vec::new();
    for line in old.trim_start_matches('\u{feff}').lines() {
        let clean = line.split('#').next().unwrap_or("").trim();
        if let Some(name) = clean.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim();
            comments.clear();
            if section == "overlay" {
                has_overlay = true;
                lines.push(line.to_owned());
                lines.extend(overlay.clone());
                continue;
            }
        }
        if section == NativeKeys::SECTION
            || PadLayouts::of_section(section).is_some()
            || (section != "keys" && Context::of_section(section).is_some())
        {
            continue;
        }
        if let Some((_, text)) = written.iter().find(|(name, _)| *name == section) {
            match clean.split_once('=') {
                Some((key, value)) if !read_by_engine(p.base, section, key.trim(), value) => {
                    let key = key.trim();
                    kept.retain(|&(s, k, _)| (s, k) != (section, key));
                    let mut block: Vec<&str> = comments.drain(..).filter(|c| !text.lines().any(|t| t == c.trim())).collect();
                    block.push(line);
                    kept.push((section, key, block));
                }
                None if clean.is_empty() && line.trim_start().starts_with('#') => comments.push(line),
                _ => comments.clear(),
            }
            continue;
        }
        if section == "overlay"
            && clean.split_once('=').is_some_and(|(k, _)| {
                if (enabled && k.trim() == "simple_close") || (band && k.trim() == "simple_top_center") {
                    return true;
                }
                matches!(
                    k.trim(),
                    "key"
                        | "cycle_key"
                        | "scale"
                        | "corner"
                        | "view"
                        | "opacity"
                        | "hidden"
                        | "large_figure"
                        | "simple_fps"
                        | "flow_shown"
                        | "shader_badge"
                        | "alerts"
                        | "bench_position"
                        | "bench_size"
                ) || (*SIMPLE_BACKGROUND && k.trim() == "simple_background")
            })
        {
            continue;
        }
        lines.push(line.to_owned());
    }
    if !has_overlay {
        lines.push("[overlay]".into());
        lines.extend(overlay);
    }
    for (name, mut text) in written {
        for (_, _, block) in kept.iter().filter(|(section, ..)| *section == name) {
            for line in block {
                text.push_str(line);
                text.push('\n');
            }
        }
        lines.push(text);
        let more = match name {
            "keys" => vec![p.layouts.text_in(p.base, explicit_signature), p.native.text()],
            "pad" => vec![p.pads.text()],
            _ => Vec::new(),
        };
        lines.extend(more.into_iter().filter(|more| !more.is_empty()));
    }
    lines.join("\n")
}

fn read_by_engine(base: Base, section: &str, key: &str, value: &str) -> bool {
    match section {
        "keys" => Action::of_name(key).is_some() || (Base::is_field(key) && base != Base::Unknown),
        "pad" => {
            let button = |word: &str| super::padmap::Button::of_name(word.trim().trim_matches('"')).is_some();
            key == "menu_open"
                || key.eq_ignore_ascii_case("ignore_kbm")
                || key.eq_ignore_ascii_case("bumper_yaw")
                || button(key)
                || button(value.split('#').next().unwrap_or(""))
        }
        "mouse" => {
            matches!(
                key,
                "enabled"
                    | "sensitivity"
                    | "invert_y"
                    | "wheel_invert"
                    | "wheel_zoom"
                    | "vehicle_camera"
                    | "scope_sensitivity"
                    | "steady_aim"
                    | "vehicle_sensitivity"
                    | "vertical_sensitivity"
            ) || VehicleKind::of_camera_key(key).is_some()
        }
        StickSettings::SECTION => matches!(key, "left_sensitivity" | "left_curve" | "right_sensitivity" | "right_curve"),
        OnFootSettings::SECTION => matches!(key, "sprint_mode" | "walk_scale" | "aim"),
        SteeringSettings::SECTION => SteeringSettings::KEYS.contains(&key),
        "dualsense" => {
            PadEffectSettings::KEYS.contains(&key)
        }
        "prompts" => key == "style",
        "dlc" => matches!(key, "enabled" | "disabled"),
        _ => true,
    }
}

pub fn edit(
    old: Option<&str>,
    active: &Profile,
    change: impl FnOnce(&mut Profile),
) -> (Profile, String) {
    let before = old.map_or(*active, parse);
    let mut p = before;
    change(&mut p);
    let text = match old {
        Some(text)
            if p.preset_signature.0 == before.preset_signature.0
                && p.prep_fullscreen != before.prep_fullscreen
                && p == (Profile { prep_fullscreen: p.prep_fullscreen, ..before }) =>
        {
            with_field(text, "prep_overlay", p.prep_overlay())
        }
        Some(text)
            if simple_close_enabled()
                && p.preset_signature.0 == before.preset_signature.0
                && p.simple_close != before.simple_close
                && p == (Profile {
                    simple_close: p.simple_close,
                    ..before
                }) =>
        {
            write_simple_close(text, p.simple_close)
        }
        Some(text) if band_enabled() && p.preset_signature.0 == before.preset_signature.0 && p == before => text.to_owned(),
        Some(text)
            if band_enabled()
                && p.preset_signature.0 == before.preset_signature.0
                && p == (Profile {
                    simple_top_center: p.simple_top_center,
                    ..before
                }) =>
        {
            with_field(text, "simple_top_center", &p.simple_top_center.to_string())
        }
        Some(text)
            if band_enabled()
                && p.preset_signature.0 == before.preset_signature.0
                && p == (Profile {
                    corner: p.corner,
                    ..before
                }) =>
        {
            let corner = CORNERS[p.corner.min(CORNERS.len() - 1)];
            with_field(text, "corner", &format!("\"{corner}\""))
        }
        _ => write(old.unwrap_or(""), &p),
    };
    (p, text)
}

pub type Lines = BTreeMap<(String, String), Option<String>>;

fn lines_of(p: &Profile) -> Vec<((String, String), String)> {
    let base = match p.base {
        Base::Action => "action",
        Base::Pc => "pc",
        Base::Unknown => "another",
    };
    let mut lines = vec![(("keys".to_owned(), "layout".to_owned()), format!("layout = \"{base}\""))];
    let mut section = String::new();
    for line in write("", p).lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = name.trim().to_owned();
            lines.push(((section.clone(), String::new()), String::new()));
        } else if let Some((key, _)) = line.split_once('=')
            && !(section == "keys" && Base::is_field(key))
        {
            lines.push(((section.clone(), key.trim().to_owned()), line.to_owned()));
        }
    }
    lines
}

pub fn lines_between(before: &Profile, after: &Profile) -> Lines {
    let (before, after): (BTreeMap<_, _>, BTreeMap<_, _>) = (lines_of(before).into_iter().collect(), lines_of(after).into_iter().collect());
    let gone = before.keys().filter(|place| !after.contains_key(*place)).map(|place| (place.clone(), None));
    let given = after.iter().filter(|&(place, line)| before.get(place) != Some(line)).map(|(place, line)| (place.clone(), Some(line.clone())));
    gone.chain(given).collect()
}

pub fn with_lines(text: &str, changed: &Lines) -> String {
    let theirs = parse(text);
    let mut lines = lines_of(&theirs);
    lines.retain(|(place, _)| !changed.contains_key(place));
    lines.extend(changed.iter().filter_map(|(place, line)| Some((place.clone(), line.clone()?))));
    let mut sections: BTreeMap<String, String> = BTreeMap::new();
    for ((section, _), line) in lines {
        let block = sections.entry(section).or_default();
        block.push_str(&line);
        block.push('\n');
    }
    let merged: String = sections.iter().map(|(section, block)| format!("[{section}]\n{block}")).collect();
    let merged = parse(&merged);
    edit(Some(text), &theirs, |p| *p = merged).1
}

pub(crate) fn write_simple_close(text: &str, close: bool) -> String {
    with_field(text, "simple_close", if close { "true" } else { "false" })
}

pub fn band_enabled() -> bool {
    static ENABLED: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var("COROQ_F9_BAND").as_deref() != Ok("0"));
    *ENABLED
}

fn with_field(old: &str, key: &str, value: &str) -> String {
    let newline = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::new();
    let mut overlay = false;
    let mut inserted = false;
    let entry = format!("{key} = {value}{newline}");
    for line in old.split_inclusive('\n') {
        let clean = line
            .trim_start_matches('\u{feff}')
            .split('#')
            .next()
            .unwrap_or("")
            .trim();
        if let Some(name) = clean.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            overlay = name.trim() == "overlay";
            if overlay && !inserted {
                out.push_str(line);
                if !line.ends_with('\n') {
                    out.push_str(newline);
                }
                out.push_str(&entry);
                inserted = true;
                continue;
            }
        } else if overlay && clean.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
            continue;
        }
        out.push_str(line);
    }
    if !inserted {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.push_str("[overlay]");
        out.push_str(newline);
        out.push_str(&entry);
    }
    out
}

pub fn panel_key_held(held: &[u8], hotkey: u8) -> bool {
    hotkey != 0 && held.contains(&hotkey)
}

pub fn action_held(keys: &Bindings, action: Action, down: impl Fn(u8) -> bool) -> bool {
    keys.keys(action).iter().any(|&vk| vk != 0 && down(vk))
}

#[derive(Debug, Default)]
pub struct Watch {
    seen: Option<(Instant, Option<SystemTime>)>,
}

impl Watch {
    pub const EVERY: Duration = Duration::from_secs(1);

    pub const fn new() -> Watch {
        Watch { seen: None }
    }

    pub fn look(&mut self, now: Instant, stamp: impl FnOnce() -> Option<SystemTime>) -> Option<Option<SystemTime>> {
        if self.seen.is_some_and(|(at, _)| now.saturating_duration_since(at) < Self::EVERY) {
            return None;
        }
        let time = stamp();
        match self.seen.replace((now, time)) {
            Some((_, before)) if before != time => Some(before),
            _ => None,
        }
    }

    pub fn noted(&mut self, now: Instant, stamp: Option<SystemTime>) {
        self.seen = Some((now, stamp));
    }

    pub fn unread(&mut self, before: Option<SystemTime>) {
        if let Some((at, _)) = self.seen {
            self.seen = Some((at, before));
        }
    }

    pub fn rewritten(&mut self, from: Option<SystemTime>, to: Option<SystemTime>) {
        if let Some((_, seen)) = self.seen.as_mut().filter(|(_, seen)| *seen == from) {
            *seen = to;
        }
    }

    #[cfg(test)]
    pub(super) fn due(&mut self) {
        if let Some((at, _)) = &mut self.seen {
            *at = at.checked_sub(Self::EVERY).unwrap_or(*at);
        }
    }
}

#[cfg(test)]
mod pad_layout_tests {
    use super::Button::{A, B, X, Y};
    use super::*;

    const FILE: &str = "[pad]\nA = \"B\"\nB = \"A\"\nmine = 1\n\n[pad.vehicle]\nX = \"Y\"\nY = \"X\"\n\n[pad.aircraft]\n\n\
                        [pad.submarine]\nA = \"Y\"\n\n[mouse]\ninvert_y = true\n";

    fn plays(p: &Profile, context: Context) -> [Button; 4] {
        [A, B, X, Y].map(|button| p.pad_layout(context).target(button))
    }

    fn swapped(mut map: PadMap, console: Button, physical: Button) -> PadMap {
        map.assign(console, physical);
        map
    }

    #[test]
    fn a_context_without_a_section_has_the_buttons_used_on_foot() {
        let p = parse(FILE);
        assert_eq!(plays(&p, Context::OnFoot), [B, A, X, Y]);
        assert_eq!(plays(&p, Context::Vehicle), [A, B, Y, X], "its section alone");
        assert_eq!(plays(&p, Context::Aircraft), [A, B, X, Y], "an empty section: each plays its own");
        for context in [Context::Boat, Context::Passenger, Context::Menu] {
            assert_eq!(plays(&p, context), [B, A, X, Y], "{context:?}");
        }
        assert!(!parse("[pad]\nA = \"B\"\n").pads.any());
    }

    #[test]
    fn the_sections_are_written_once_and_read_back_the_same() {
        let p = parse(FILE);
        let text = write(&write(FILE, &p), &p);
        assert_eq!(parse(&text), p, "{text}");
        let once = ["\n[pad]\n", "\n[pad.vehicle]\n", "\n[pad.aircraft]\n", "[pad.submarine]\nA = \"Y\"\n", "\nmine = 1\n", "\ninvert_y = true\n"];
        for words in once {
            assert_eq!(text.matches(words).count(), 1, "{words}: {text}");
        }
        assert!(!text.contains("[pad.boat]"), "{text}");
        assert!(!write("", &Profile::default()).contains("[pad."));
    }

    #[test]
    fn a_change_is_made_in_its_context_alone_and_a_reset_goes_back_to_on_foot() {
        let mut p = parse("[pad]\nA = \"B\"\nB = \"A\"\n");
        let foot = p.pad;
        p.set_pad_layout(Context::Boat, swapped(foot, X, Y));
        assert_eq!(plays(&p, Context::Boat), [B, A, Y, X]);
        assert_eq!((p.pad, p.pads.get(Context::Vehicle)), (foot, None));
        assert_eq!(parse(&write("", &p)), p);

        p.reset_pad_button(Context::Boat, X);
        assert_eq!((p.pads.get(Context::Boat), p.pad), (None, foot), "the same as on foot again: no section left");
        p.set_pad_layout(Context::Boat, PadMap::OWN);
        assert_eq!(plays(&p, Context::Boat), [A, B, X, Y], "each its own, although two are swapped on foot");
        assert_eq!(plays(&parse(&write("", &p)), Context::Boat), [A, B, X, Y]);
        p.reset_pad_button(Context::Boat, A);
        assert_eq!(p.pads.get(Context::Boat), None, "A is played by B, as on foot");
        p.set_pad_layout(Context::Boat, PadMap::OWN);
        p.reset_pad(Context::Boat);
        assert_eq!((p.pads.any(), p.pad), (false, foot));

        p.set_pad_layout(Context::Vehicle, swapped(foot, X, Y));
        p.reset_pad(Context::OnFoot);
        assert!(p.pad.is_identity());
        assert_eq!(plays(&p, Context::Vehicle), [B, A, Y, X], "the vehicle keeps its own");
    }
}

#[cfg(test)]
mod flight_text_tests {
    use super::*;

    const R: u8 = b'R';
    const BACKSPACE: u8 = 0x08;

    fn flight(text: &str) -> Bindings {
        *parse(text).layout(Context::Aircraft)
    }

    fn yaw(keys: &Bindings) -> [[u8; 2]; 4] {
        [Action::YawLeft, Action::YawRight, Action::X, Action::B].map(|a| keys.keys(a))
    }

    #[test]
    fn a_file_that_does_not_move_x_or_b_in_flight_has_the_direct_yaw_on_the_same_keys() {
        for text in ["", "[keys]\nX = \"Q\"\n", "[keys.aircraft]\nRB = \"T\"\n", "[keys.vehicle]\nX = \"Q\"\nB = \"E\"\n"] {
            assert_eq!(yaw(&flight(text)), [[b'A', 0], [b'D', 0], [R, 0], [BACKSPACE, 0]], "{text}");
        }
        let shared = flight("[keys.aircraft]\nMoveLeft = \"A\"\n");
        assert_eq!((shared.keys(Action::MoveLeft), shared.keys(Action::YawLeft)), ([b'A', 0], [b'A', 0]));
    }

    #[test]
    fn a_file_that_moved_x_or_b_in_flight_keeps_the_yaw_on_them() {
        let both = flight("[keys.aircraft]\nX = \"Q\"\nB = \"E\"\nMoveLeft = \"A, Numpad4\"\nMoveRight = \"D, Numpad6\"\n");
        assert_eq!(yaw(&both), [[0, 0], [0, 0], [b'Q', 0], [b'E', 0]]);
        assert_eq!([both.keys(Action::MoveLeft), both.keys(Action::MoveRight)], [[b'A', 0x64], [b'D', 0x66]]);
        let one = flight("[keys.aircraft]\nX = \"T, A\"\n");
        assert_eq!(yaw(&one), [[0, 0], [b'D', 0], [b'T', b'A'], [BACKSPACE, 0]]);
        let none = flight("[keys.aircraft]\nB = \"\"\n");
        assert_eq!(yaw(&none), [[b'A', 0], [0, 0], [R, 0], [0, 0]]);
    }

    #[test]
    fn the_new_places_of_x_and_b_leave_the_keys_in_use() {
        let keys = flight("[keys.aircraft]\nY = \"R\"\nMouseSteer = \"Backspace\"\n");
        assert_eq!(yaw(&keys), [[b'A', 0], [b'D', 0], [0, 0], [0, 0]]);
        assert_eq!([keys.keys(Action::Y), keys.keys(Action::MouseSteer)], [[R, 0], [BACKSPACE, 0]]);
    }

    #[test]
    fn a_flight_layout_written_is_read_back_the_same() {
        for text in [
            "[keys.aircraft]\nX = \"Q\"\nMoveLeft = \"A\"\n",
            "[keys.aircraft]\nY = \"R\"\n",
            "[keys.aircraft]\nX = \"T\"\nYawLeft = \"A\"\n",
            "[keys.aircraft]\nYawLeft = \"\"\nRollLeft = \"Z\"\nAircraftFire = \"T\"\n",
        ] {
            let before = parse(text);
            let written = write(text, &before);
            assert_eq!(parse(&written), before, "{written}");
            let section = written.split("[keys.aircraft]").nth(1).and_then(|s| s.split("\n[").next()).unwrap();
            assert!(section.contains("\nYawLeft = ") && section.contains("\nYawRight = "), "{section}");
        }
        assert!(!write("", &Profile::default()).contains("[keys.aircraft]"));
    }

    #[test]
    fn the_bumpers_turn_an_aircraft_only_when_asked() {
        for text in ["", "[pad]\nmenu_open = \"off\"\n", "[pad]\nbumper_yaw = maybe\n", "[pad]\nbumper_yaw = false\n"] {
            assert!(!parse(text).bumper_yaw, "{text}");
        }
        let on = parse("[pad]\nLB = \"X\"\nBumper_Yaw = on\n");
        assert!(on.bumper_yaw);
        let written = write("[pad]\nbumper_yaw = on\n", &on);
        assert_eq!(written.matches("bumper_yaw = ").count(), 1, "{written}");
        assert_eq!(parse(&written), on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_place_are_read_in_any_case() {
        for (i, word) in CORNERS.iter().enumerate() {
            for said in [word.to_string(), word.to_uppercase()] {
                assert_eq!(parse(&format!("[overlay]\ncorner = \"{said}\"\n")).corner, i, "{said}");
            }
        }
        for (i, word) in BENCH_PLACES.iter().enumerate() {
            assert_eq!(parse(&format!("[overlay]\nbench_position = \"{}\"\n", word.to_uppercase())).bench_place, i, "{word}");
        }
    }

    #[test]
    fn the_rate_alone_is_off_until_it_is_wanted() {
        for (text, on) in [("true", true), ("false", false), ("1", false), ("\"true\"", false)] {
            assert_eq!(parse(&format!("[overlay]\nsimple_fps = {text}\n")).simple_fps, on, "{text}");
        }
        assert!(!Profile::default().simple_fps && !parse("[overlay]\n").simple_fps);
        for simple_fps in [true, false] {
            let p = Profile { simple_fps, ..Profile::default() };
            let text = write(&format!("[overlay]\nsimple_fps = {}\nmine = 1\n", !simple_fps), &p);
            assert_eq!(text.matches("simple_fps").count(), 1);
            assert!(text.contains("mine = 1") && parse(&text) == p);
        }
    }

    #[test]
    fn the_extra_frames_have_no_word_in_the_panel_until_it_is_wanted() {
        for (text, on) in [("true", true), ("false", false), ("1", false), ("\"true\"", false)] {
            assert_eq!(parse(&format!("[overlay]\nflow_shown = {text}\n")).flow_shown, on, "{text}");
        }
        assert!(!Profile::default().flow_shown && !parse("[overlay]\n").flow_shown);
        for flow_shown in [true, false] {
            let p = Profile { flow_shown, ..Profile::default() };
            let text = write(&format!("[overlay]\nflow_shown = {}\nmine = 1\n", !flow_shown), &p);
            assert_eq!(text.matches("flow_shown").count(), 1);
            assert!(text.contains("mine = 1") && parse(&text) == p);
        }
    }

    #[test]
    fn the_large_figure_is_read_and_written_by_its_word() {
        for (word, rendered) in [("rendered", true), ("Rendered", true), ("displayed", false), ("both", false)] {
            assert_eq!(parse(&format!("[overlay]\nlarge_figure = \"{word}\"\n")).large_rendered, rendered, "{word}");
        }
        assert!(!parse("[overlay]\n").large_rendered);
        let p = Profile { large_rendered: true, ..Profile::default() };
        let text = write("[overlay]\nlarge_figure = \"displayed\"\nmine = 1\n", &p);
        assert_eq!(text.matches("large_figure").count(), 1);
        assert!(text.contains("mine = 1") && parse(&text) == p);
    }

    #[test]
    fn walk_left_alt_and_forty_percent_walk_speed_round_trip() {
        let p = parse("");
        assert_eq!(p.keys.keys(Action::Walk), [0xA4, 0], "fresh absent/empty overlay is the Indica default");
        assert_eq!(p.on_foot.walk, 40);
        assert!((p.on_foot.walk_scale() - 0.4).abs() < 1e-6);
        let written = write("", &p);
        assert!(written.contains("Walk = \"LAlt, \""), "explicit Indica signature: {written}");
        assert!(written.contains("walk_scale = 0.4"), "{written}");
        assert_eq!(parse(&written), p);
        assert_eq!(parse("[keys]\nWalk = \"\"\n").keys.keys(Action::Walk), [0, 0], "cleared under the legacy baseline");
        let cleared = parse("[keys]\nWalk = \"\"\n");
        let cleared_text = write("", &cleared);
        assert!(!cleared_text.contains("Walk = ") && !cleared_text.contains("DpadDown = "), "no forced legacy signature: {cleared_text}");
        assert_eq!(parse(&cleared_text).keys.keys(Action::Walk), [0, 0]);
        assert_eq!(Bindings::default().keys(Action::Walk), [0, 0], "stock 1.5.1 Action leaves Walk unbound");
        assert_eq!(Bindings::indica().keys(Action::Walk), [0xA4, 0], "Indica default Walk is Left Alt");
    }

    #[test]
    fn indica_is_the_fresh_default_legacy_is_stock_and_explicit_presets_round_trip() {
        let d = Profile::default();
        assert_eq!(d.keys.keys(Action::DpadDown), [0x28, b'Z']);
        assert_eq!(d.keys.keys(Action::LeftStickClick), [0xA0, 0x14]);
        assert_eq!(d.keys.keys(Action::RightStickClick), [b'C', 0x14]);
        assert_eq!(d.keys.keys(Action::Walk), [0xA4, 0]);
        assert_eq!(d.keys.keys(Action::Sprint), [0, 0]);
        assert_eq!(d.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x51]);
        assert_eq!(d.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x51]);
        assert!(d.mouse.enabled && d.on_foot.walk == 40);
        assert_eq!(parse(""), d, "a missing or empty overlay is the Indica default");
        assert_eq!(parse("[keys]\n# only a comment\n"), d, "a comment-only overlay is fresh Indica");

        let legacy = parse("[overlay]\nopacity = 70\n");
        assert_eq!(legacy.keys, Bindings::action(), "a non-empty legacy/sparse overlay keeps the stock Action key baseline");
        assert_eq!(legacy.keys.keys(Action::Walk), [0, 0]);
        assert_eq!(legacy.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x06]);
        assert_eq!(legacy.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x06]);
        assert_eq!(legacy.keys.keys(Action::DpadDown), [0x28, 0]);
        let sparse = parse("[keys]\nX = \"X\"\n\n[mouse]\nsensitivity = 2\n");
        assert_eq!(sparse.keys.keys(Action::X), [b'X', 0]);
        assert_eq!(sparse.keys.keys(Action::LeftStickClick), [0xA0, 0], "omitted LS is stock under the legacy baseline");
        assert_eq!(sparse.keys.keys(Action::RightStickClick), [b'C', 0x04], "omitted RS is stock under the legacy baseline");
        assert_eq!(sparse.keys.keys(Action::DpadDown), [0x28, 0]);
        assert_eq!(sparse.keys.keys(Action::Walk), [0, 0]);
        assert_eq!(sparse.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x06]);

        let stock = Bindings::action();
        assert_eq!(stock.keys(Action::Walk), [0, 0]);
        assert_eq!(stock.keys(Action::DpadDown), [0x28, 0]);
        assert_eq!(stock.keys(Action::LeftStickClick), [0xA0, 0]);
        assert_eq!(stock.keys(Action::RightStickClick), [b'C', 0x04]);
        for action in [Action::A, Action::B, Action::X, Action::Y] {
            assert_eq!(d.keys.keys(action), stock.keys(action), "no A/X/B/Y changes");
        }

        let indica_written = write("", &d);
        for line in [
            "DpadDown = \"Down, Z\"",
            "LS = \"LShift, CapsLock\"",
            "RS = \"C, CapsLock\"",
            "Walk = \"LAlt, \"",
            "RB = \"Mouse1, Q\"",
        ] {
            assert!(indica_written.contains(line), "{line}: {indica_written}");
        }
        let indica_back = parse(&indica_written);
        assert_eq!(indica_back.keys, d.keys);
        assert_eq!(indica_back.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x51]);
        assert_eq!(indica_back.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x51]);

        let text = "[keys]\nDpadDown = \"Down\"\nLS = \"LShift\"\nRS = \"C, Mouse3\"\nWalk = \"\"\n\n\
                    [keys.vehicle]\nRB = \"Mouse1, Mouse5\"\n\n[keys.boat]\nRB = \"Mouse1, Mouse5\"\n";
        let modern = parse(text);
        assert_eq!(modern.keys.keys(Action::DpadDown), [0x28, 0]);
        assert_eq!(modern.keys.keys(Action::LeftStickClick), [0xA0, 0]);
        assert_eq!(modern.keys.keys(Action::RightStickClick), [b'C', 0x04]);
        assert_eq!(modern.keys.keys(Action::Walk), [0, 0]);
        assert_eq!(modern.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x06]);
        assert_eq!(modern.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x06]);
        let modern_written = write("", &modern);
        assert_eq!(parse(&modern_written), modern, "Modern overrides round-trip");
        assert!(modern_written.contains("DpadDown = \"Down, \"") && modern_written.contains("Walk = \", \""));
        assert!(modern_written.contains("RB = \"Mouse1, Mouse5\""));
        assert_eq!(parse(&write(text, &parse(text))).keys, modern.keys);
    }

    #[test]
    fn legacy_0_3_3_indica_overlay_stays_indica() {
        let old = "# Indica Classic overlay written by 0.3.3\n[keys]\nDpadDown = \"Down, Z\"\nLS = \"LShift, CapsLock\"\nRS = \"C, CapsLock\"\nWalk = \"LAlt\"\n\n\
                   [keys.vehicle]\nRB = \"Mouse1, Q\"\n\n[keys.boat]\nRB = \"Mouse1, Q\"\n\n[on_foot]\nwalk_scale = 0.4\n\n[mouse]\nenabled = true\n";
        let p = parse(old);
        assert_eq!(p.keys, Bindings::indica(), "existing 0.3.3 Indica keys stay Indica");
        assert_eq!(p.keys.keys(Action::Walk), [0xA4, 0]);
        assert_eq!(p.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x51]);
        assert_eq!(p.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x51]);
        assert!(p.preset_signature.0, "the explicit preset signature is recognized");
        assert!(p.mouse.enabled && p.on_foot.walk == 40);
        assert_eq!(parse(&write("", &p)), p, "round-trip keeps the Indica effective profile");
    }

    #[test]
    fn a_signature_only_change_is_written_with_the_explicit_stock_fields() {
        let legacy = "[mouse]\nsensitivity = 2\n";
        let before = parse(legacy);
        assert!(!before.preset_signature.0 && before.keys == Bindings::action());
        let (p, text) = edit(Some(legacy), &before, |p| p.preset_signature = PresetSignature(true));
        assert!(p.preset_signature.0 && text != legacy, "a signature-only change still writes the file");
        let back = parse(&text);
        assert!(back.preset_signature.0 && back.keys == Bindings::action());
        assert_eq!(back.keys.keys(Action::Walk), [0, 0]);
        assert_eq!(back.layout(Context::Vehicle).keys(Action::RightShoulder), [0x01, 0x06]);
        assert_eq!(back.layout(Context::Boat).keys(Action::RightShoulder), [0x01, 0x06]);
        assert_eq!(back.mouse, before.mouse, "unrelated settings stay");
        assert!(text.contains("DpadDown = \"Down, \"") && text.contains("Walk = \", \"") && text.contains("RB = \"Mouse1, Mouse5\""));
    }

    #[test]
    fn editing_a_legacy_sparse_overlay_keeps_it_legacy_without_preset_signature() {
        let legacy = "[mouse]\nsensitivity = 2\n";
        let before = parse(legacy);
        assert!(!before.preset_signature.0 && before.keys == Bindings::action() && before.layouts == Layouts::stock());
        let (p, text) = edit(Some(legacy), &before, |p| p.mouse.read_line("sensitivity", "3"));
        assert!(!p.preset_signature.0 && p.mouse.sensitivity == 300 && text != legacy);
        for marker in ["DpadDown = ", "LS = ", "RS = ", "Walk = ", "[keys.vehicle]", "[keys.boat]", "RB = "] {
            assert!(!text.contains(marker), "{marker} in legacy write: {text}");
        }
        assert!(!has_preset_key_fields(&text), "{text}");
        let back = parse(&text);
        assert!(!back.preset_signature.0 && back.keys == Bindings::action() && back.layouts == Layouts::stock());
        assert_eq!(back.mouse, p.mouse);
        assert_eq!(back, p);
    }

    #[test]
    fn a_file_without_the_marker_has_the_keys_of_the_last_versions() {
        const OLD: &str = "[overlay]\nkey = \"Insert\"\n[keys]\nX = \"T\"\n[keys.vehicle]\nRB = \"Mouse4\"\n";
        for text in ["", "\n", "[overlay]\n", "[mouse]\nenabled = true\n", "[keys]\n", "[keys.vehicle]\nlayout = \"pc\"\n", OLD] {
            let p = parse(text);
            assert_eq!(p.base, Base::Action, "{text}");
            assert_eq!((p.keys.keys(Action::A), p.keys.keys(Action::View)), ([0x0D, 0x20], [b'V', 0]), "{text}");
            assert_eq!(p.layout(Context::Vehicle).keys(Action::LeftStickClick), [b'G', 0xA0], "{text}");
            let written = write(text, &p);
            assert!(!written.contains("PC standard") && parse(&written) == p, "{written}");
        }
        assert_eq!(parse(""), Profile::default());
        let old = parse(OLD);
        assert_eq!((old.keys.keys(Action::X), old.layout(Context::Vehicle).keys(Action::RightShoulder)), ([b'T', 0], [0x05, 0]));
        assert!(write(OLD, &old).contains(
            "[keys]\n\
             # The keyboard's stand-in pad (the title sees it while no pad is connected):\n\
             # action = \"key, key\" (two keys at most). An action not listed has its default keys.\n\
             X = \"T, \"\n"
        ));
    }

    #[test]
    fn the_marker_of_a_file_says_whose_keys_the_others_are() {
        let marked = parse("[keys]\nlayout = \"pc\"\n");
        assert_eq!(marked, Profile { base: Base::Pc, keys: Bindings::pc(), layouts: Layouts::of(Base::Pc), ..Profile::default() });
        for text in [
            "[keys]\nX = \"T\"\nlayout = \"pc\"\n[keys.boat]\nLS = \"Z\"\n",
            "[keys.boat]\nLS = \"Z\"\n[keys]\nLayout = PC # mine\nX = \"T\"\n",
            "[keys]\nlayout = \"action\"\nlayout = \"pc\"\nx = \"T\"\n[keys.boat]\nls = \"Z\"\n",
        ] {
            let p = parse(text);
            let mut asked = marked;
            assert!(asked.keys.read_line("X", "T") && asked.layout_mut(Context::Boat).read_line("LS", "Z"));
            assert_eq!(p, asked, "{text}");
            let written = write(text, &p);
            assert_eq!(parse(&written), p, "{written}");
            assert_eq!(written.to_ascii_lowercase().matches("layout =").count(), 1, "{written}");
            assert!(!written.contains("[keys.vehicle]"), "{written}");
            assert_eq!(parse(&write(&written, &p)), p, "{written}");
        }
        assert_eq!(parse("[keys]\nlayout = \"action\"\n"), Profile::legacy());
    }

    #[test]
    fn a_marker_of_another_version_is_named_and_kept_until_a_layout_is_picked() {
        for word in ["\"mmo\"", "\"\"", "2"] {
            let text = format!("[keys]\n# from later\nlayout = {word}\nX = \"T\"\n");
            let mut p = parse(&text);
            assert_eq!(p.base, Base::Unknown, "{word}");
            assert_eq!((p.keys.keys(Action::A), p.keys.keys(Action::X)), ([0x0D, 0x20], [b'T', 0]));
            let written = write(&text, &p);
            assert!(written.contains(&format!("# from later\nlayout = {word}\n")), "{written}");
            assert_eq!(parse(&written), p);
            p.take_layout(Base::Pc, Bindings::pc());
            let picked = write(&written, &p);
            assert!(!picked.contains(&format!("layout = {word}")) && picked.contains("layout = \"pc\"\n"), "{picked}");
            assert_eq!(parse(&picked), p);
            p.take_layout(Base::Action, Bindings::action());
            assert!(!write(&picked, &p).contains("layout ="));
        }
    }

    #[test]
    fn the_lines_of_a_choice_go_over_what_another_program_wrote() {
        const THEIRS: &str = "# mine\n[overlay]\nopacity = 70 # theirs\nlater = 1\nview = \"advanced\"\n[keys]\nX = \"T\"\n\
                              [keys.vehicle]\nRB = \"Mouse4\"\n[pad.boat]\nA = \"B\"\nB = \"A\"\n[mouse]\nsensitivity = 130\n[newer]\nword = 2\n";
        const TEXTS: [&str; 5] = [
            "",
            THEIRS,
            "[keys]\nlayout = \"pc\"\nSprint = \"E\"\n[keys.aircraft]\nView = \"\"\n",
            "[keys]\nlayout = \"another\"\nX = \"Z\"\n",
            "[pad]\nA = \"X\"\nX = \"A\"\nbumper_yaw = true\n[pad.aircraft]\n[dualsense]\nhaptics = false\n[dlc]\nenabled = false\n\
             [overlay]\nhidden = \"cpu\"\nkey = \"F8\"\nprep_overlay = \"fullscreen\"\n",
        ];
        for ours in TEXTS {
            let p = parse(ours);
            assert!(lines_between(&p, &p).is_empty());
            assert_eq!(parse(&with_lines(ours, &Lines::new())), p, "{ours}");
            for from in TEXTS.into_iter().filter(|from| p.base != Base::Unknown || *from == ours) {
                let whole = lines_between(&parse(from), &p);
                assert_eq!(parse(&with_lines(from, &whole)), p, "{from}\nto\n{ours}");
            }
        }
        let changes: [fn(&mut Profile); 7] = [
            |p| p.corner = 3,
            |p| p.prep_fullscreen = true,
            |p| p.scale = 125,
            |p| p.mouse.invert_y = true,
            |p| p.menu_open = MenuOpen::ALL[2],
            |p| assert!(p.keys.read_line("Y", "Q")),
            |p| assert!(p.layout_mut(Context::Vehicle).read_line("RB", "Q")),
        ];
        for (n, change) in changes.into_iter().enumerate() {
            for theirs in TEXTS {
                let (before, mut after, mut asked) = (parse(""), parse(""), parse(theirs));
                change(&mut after);
                change(&mut asked);
                assert_eq!(parse(&with_lines(theirs, &lines_between(&before, &after))), asked, "{n} over {theirs}");
            }
        }
        let text = with_lines(THEIRS, &lines_between(&parse(""), &Profile { corner: 3, ..parse("") }));
        for line in ["# mine\n", "later = 1\n", "[newer]\nword = 2\n", "opacity = 70"] {
            assert!(text.contains(line), "{line} in {text}");
        }
        let boat = parse(THEIRS);
        let mut without = boat;
        without.set_pad_layout(Context::Boat, boat.pad);
        assert_eq!(parse(&with_lines(THEIRS, &lines_between(&boat, &without))), without);
    }

    #[test]
    fn a_layout_picked_keeps_the_keys_the_player_gave_elsewhere() {
        let mut p = parse("[keys]\nSprint = \"E\"\nWalk = \"T\"\n[keys.vehicle]\nX = \"E\"\n[keys.aircraft]\nView = \"\"\n");
        let before = p;
        p.take_layout(Base::Pc, Bindings::pc());
        assert_eq!((p.keys.keys(Action::Y), p.keys.keys(Action::Sprint), p.keys.keys(Action::Walk)), (*b"FE", [0, 0], [b'T', 0]));
        let car = p.layout(Context::Vehicle);
        assert_eq!((car.keys(Action::X), car.keys(Action::LeftStickClick), car.keys(Action::View)), ([b'E', 0], [b'G', 0], *b"MV"));
        assert_eq!(p.layout(Context::Aircraft).keys(Action::View), [0, 0]);
        assert_eq!(parse(&write("", &p)), p);
        p.take_layout(Base::Action, Bindings::action());
        assert_eq!(p.layouts, before.layouts);
        p.take_layout(Base::Action, Bindings::classic());
        assert_eq!(p.layouts, before.layouts);
    }

    #[test]
    fn without_their_keys_the_triggers_of_the_menus_keep_the_mouse_whatever_a_file_says() {
        let profile = parse("[keys.menu]\nY = \"Mouse2\"\n");
        let menus = profile.layout(Context::Menu);
        assert_eq!([Action::Y, Action::LeftTrigger, Action::RightTrigger].map(|a| menus.keys(a)), [[0x02, 0], [0x02, 0], [0x01, 0]]);
    }

    #[test]
    fn focus_leaves_caps_lock_to_the_key_a_file_gives_it_and_stays_cleared() {
        for (text, keys) in [
            // Fresh Indica default: LS/RS use CapsLock on foot, so settle clears the stock Focus extra.
            ("", [0, 0]),
            ("[keys]\nY = \"CapsLock\"\n", [0, 0]),
            ("[keys]\nWalk = \"CapsLock\"\n", [0, 0]),
            ("[keys.native]\npressure = \"CapsLock\"\n", [0, 0]),
            ("[keys.vehicle]\nMouseSteer = \"CapsLock\"\n", [0x14, 0]),
            ("[keys]\nFocus = \"\"\n", [0, 0]),
            ("[keys]\nfocus = \"T, Mouse4\"\n", [b'T', 0]),
            ("[keys]\nFocus = \"LAlt\"\n", [0xA4, 0]),
        ] {
            let before = parse(text);
            assert_eq!(before.keys.keys(Action::Focus), keys, "{text}");
            let written = write(text, &before);
            assert_eq!(parse(&written), before, "{written}");
        }
        assert!(!write("", &Profile::default()).contains("Focus"));
    }
}
