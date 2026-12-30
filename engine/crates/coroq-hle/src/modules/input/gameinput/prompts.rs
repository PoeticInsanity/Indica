// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use coroq_game::prompts::Pictures;
use coroq_game::prompts::keys::{
    Cap, Contour, Control, Glyph, Glyphs, KeySymbol, Keycaps, MouseMark, Place, PlacedKeys, Segment,
};

use super::{Family, PADS, PadState, YAW_LEFT, YAW_RIGHT};
use crate::settings::bindings::{self, Action, Bindings, Context, WHEEL_DOWN, WHEEL_UP};
use crate::settings::profile_text::PromptStyle;

mod automatic;
pub(super) use automatic::pads_changed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hands {
    NotYet = 0,
    Pad = 1,
    Keyboard = 2,
}

static HANDS: AtomicU8 = AtomicU8::new(Hands::NotYet as u8);

pub(crate) fn hands() -> Hands {
    prompt_device(HANDS.load(Ordering::Relaxed), super::kbm_ignore::blocked())
}

fn prompt_device(last: u8, blocked: bool) -> Hands {
    if blocked {
        return Hands::Pad;
    }
    match last {
        1 => Hands::Pad,
        2 => Hands::Keyboard,
        _ => Hands::NotYet,
    }
}

pub(super) fn pad_pressed() {
    super::mouse::turn::active(false);
    HANDS.store(Hands::Pad as u8, Ordering::Relaxed);
    automatic::pressed(Hands::Pad);
}

pub(super) fn keyboard_pressed() {
    HANDS.store(Hands::Keyboard as u8, Ordering::Relaxed);
    automatic::pressed(Hands::Keyboard);
}

pub(crate) fn pictures_for(style: PromptStyle, hands: Hands, family: Family, any_pad: bool) -> Pictures {
    match style {
        PromptStyle::Xbox => Pictures::Title,
        PromptStyle::PlayStation => Pictures::PlayStation,
        PromptStyle::Keyboard => Pictures::Keyboard,
        PromptStyle::Auto => match hands {
            Hands::Keyboard => Pictures::Keyboard,
            Hands::NotYet if !any_pad => Pictures::Keyboard,
            _ if family == Family::PlayStation => Pictures::PlayStation,
            _ => Pictures::Title,
        },
    }
}

pub fn pictures() -> Pictures {
    displayed(crate::settings::profile::current().prompts, automatic::enabled())
}

fn displayed(style: PromptStyle, follow: bool) -> Pictures {
    if style == PromptStyle::Auto && follow {
        return automatic::visible();
    }
    pictures_for(style, hands(), super::last_family(), super::remap::any_pad())
}

fn held_past(pad: &PadState, rest: f32) -> u32 {
    let ways = [
        (pad.left_trigger > rest, 16),
        (pad.right_trigger > rest, 17),
        (pad.left_x > rest, 18),
        (pad.left_x < -rest, 19),
        (pad.left_y > rest, 20),
        (pad.left_y < -rest, 21),
        (pad.right_x > rest, 22),
        (pad.right_x < -rest, 23),
        (pad.right_y > rest, 24),
        (pad.right_y < -rest, 25),
        (pad.buttons & YAW_LEFT != 0, 26),
        (pad.buttons & YAW_RIGHT != 0, 27),
    ];
    ways.into_iter().filter(|&(on, _)| on).fold(pad.buttons & 0xFFFF, |all, (_, bit)| all | 1 << bit)
}

fn held(pad: &PadState) -> u32 {
    held_past(pad, 0.0)
}

const PAD_REST: f32 = 0.25;

pub(super) fn button_or_trigger(pad: &PadState) -> bool {
    pad.buttons & !super::GUIDE != 0 || pad.left_trigger > PAD_REST || pad.right_trigger > PAD_REST
}

pub(super) fn pad_held(pad: &PadState) -> u32 {
    held_past(pad, PAD_REST)
}

#[derive(Debug, Default)]
pub(super) struct PadPresses([u32; PADS]);

impl PadPresses {
    pub(super) fn read(&mut self, slot: usize, pad: Option<&PadState>) -> bool {
        let now = pad.map_or(0, pad_held);
        now & !std::mem::replace(&mut self.0[slot], now) != 0
    }
}

static TYPED: AtomicU32 = AtomicU32::new(0);

fn fresh_device(keys: u32, mouse: u32, before: u32) -> Option<bool> {
    if mouse & !before != 0 {
        Some(true)
    } else if keys & !before != 0 {
        Some(false)
    } else {
        None
    }
}

pub(super) fn typed(keys: &PadState, mouse: &PadState) {
    let keys = held(keys);
    let mouse = mouse.buttons & 0xFFFF;
    let before = TYPED.swap(keys | mouse, Ordering::Relaxed);
    if let Some(mouse) = fresh_device(keys, mouse, before) {
        super::mouse::turn::active(mouse);
        keyboard_pressed();
    }
    automatic::poll();
}

const MOTION_COUNTS: u32 = 40;
const MOTION_WINDOW: Duration = Duration::from_millis(250);

#[derive(Debug, Default)]
pub(crate) struct Motion {
    since: Option<Instant>,
    counts: u32,
}

impl Motion {
    pub(crate) fn moved(&mut self, dx: i32, dy: i32, now: Instant) -> bool {
        if self.since.is_none_or(|since| now.saturating_duration_since(since) > MOTION_WINDOW) {
            *self = Motion { since: Some(now), counts: 0 };
        }
        self.counts = self.counts.saturating_add(dx.unsigned_abs().saturating_add(dy.unsigned_abs()));
        self.counts >= MOTION_COUNTS
    }
}

#[derive(Default)]
struct Pointer {
    motion: Motion,
    pad_held: bool,
}

impl Pointer {
    fn controls(&mut self, pads: &[Option<PadState>; PADS]) {
        self.pad_held = pads.iter().flatten().any(button_or_trigger);
        if self.pad_held {
            self.motion = Motion::default();
        }
    }

    fn moved(&mut self, dx: i32, dy: i32, now: Instant) -> Option<bool> {
        if self.pad_held || (dx == 0 && dy == 0) {
            return None;
        }
        Some(self.motion.moved(dx, dy, now))
    }
}

static POINTER: Mutex<Pointer> = Mutex::new(Pointer {
    motion: Motion {
        since: None,
        counts: 0,
    },
    pad_held: false,
});

pub(super) fn pad_controls(pads: &[Option<PadState>; PADS]) {
    if *super::focus::ENABLED {
        super::lock(&POINTER).controls(pads);
    }
}

pub(super) fn reset_motion() {
    super::lock(&POINTER).motion = Motion::default();
}

pub(super) fn mouse_moved(dx: i32, dy: i32) {
    let mut pointer = super::lock(&POINTER);
    if let Some(switch) = pointer.moved(dx, dy, Instant::now()) {
        super::mouse::turn::active(true);
        if switch {
            keyboard_pressed();
        }
    }
}

pub(crate) fn cap_of(vk: u8, printed: impl Fn(u8) -> Option<String>) -> Cap {
    let text = |text: &str| Cap::Text(text.to_owned());
    match vk {
        0 => Cap::Unbound,
        0x01 => Cap::Mouse(MouseMark::Left),
        0x02 => Cap::Mouse(MouseMark::Right),
        0x04 => Cap::Mouse(MouseMark::Middle),
        0x05 => Cap::Mouse(MouseMark::Back),
        0x06 => Cap::Mouse(MouseMark::Forward),
        WHEEL_UP => Cap::Mouse(MouseMark::WheelUp),
        WHEEL_DOWN => Cap::Mouse(MouseMark::WheelDown),
        0x08 => Cap::Key(KeySymbol::Backspace),
        0x09 => Cap::Key(KeySymbol::Tab),
        0x0D => Cap::Key(KeySymbol::Enter),
        0x20 => Cap::Key(KeySymbol::Space),
        0x10 | 0xA0 | 0xA1 => Cap::Key(KeySymbol::Shift),
        0x25 => Cap::Key(KeySymbol::Left),
        0x26 => Cap::Key(KeySymbol::Up),
        0x27 => Cap::Key(KeySymbol::Right),
        0x28 => Cap::Key(KeySymbol::Down),
        0x11 | 0xA2 | 0xA3 => text("Ctrl"),
        0x12 | 0xA4 | 0xA5 => text("Alt"),
        0x1B => text("Esc"),
        0x0C => text("Clr"),
        0x13 => text("Pause"),
        0x14 => text("Caps"),
        0x21 => text("PgUp"),
        0x22 => text("PgDn"),
        0x23 => text("End"),
        0x24 => text("Home"),
        0x2D => text("Ins"),
        0x2E => text("Del"),
        0x90 => text("Num"),
        0x91 => text("Scroll"),
        0x60..=0x69 => Cap::Text(char::from(b'0' + (vk - 0x60)).to_string()),
        0x6A => text("*"),
        0x6B => text("+"),
        0x6D => text("-"),
        0x6E => text("."),
        0x6F => text("/"),
        0x70..=0x87 => Cap::Text(format!("F{}", vk - 0x6F)),
        b'0'..=b'9' | b'A'..=b'Z' => Cap::Text(char::from(vk).to_string()),
        _ => printed(vk).filter(|text| !text.is_empty()).map_or_else(|| Cap::Text(bindings::key_name(vk)), Cap::Text),
    }
}

fn control_of(action: Action) -> Option<Control> {
    Some(match action {
        Action::A => Control::A,
        Action::B => Control::B,
        Action::X => Control::X,
        Action::Y => Control::Y,
        Action::LeftShoulder => Control::LeftShoulder,
        Action::RightShoulder => Control::RightShoulder,
        Action::LeftTrigger => Control::LeftTrigger,
        Action::RightTrigger => Control::RightTrigger,
        Action::LeftStickClick => Control::LeftStickClick,
        Action::RightStickClick => Control::RightStickClick,
        Action::View => Control::View,
        Action::Menu => Control::Menu,
        Action::DpadUp => Control::DpadUp,
        Action::DpadDown => Control::DpadDown,
        Action::DpadLeft => Control::DpadLeft,
        Action::DpadRight => Control::DpadRight,
        Action::MoveUp => Control::MoveUp,
        Action::MoveDown => Control::MoveDown,
        Action::MoveLeft => Control::MoveLeft,
        Action::MoveRight => Control::MoveRight,
        Action::LookUp => Control::LookUp,
        Action::LookDown => Control::LookDown,
        Action::LookLeft => Control::LookLeft,
        Action::LookRight => Control::LookRight,
        Action::Sprint
        | Action::Walk
        | Action::SteadyAim
        | Action::MouseSteer
        | Action::SensitivityDown
        | Action::SensitivityUp
        | Action::FreeCursor
        | Action::FirstPerson
        | Action::Dlss5
        | Action::YawLeft
        | Action::YawRight
        | Action::RollLeft
        | Action::RollRight
        | Action::AircraftFire
        | Action::Focus => return None,
    })
}

pub(crate) fn keycaps_of(bindings: &Bindings, mouse_look: bool, printed: impl Fn(u8) -> Option<String>) -> Keycaps {
    let mut caps = Keycaps::new(mouse_look);
    for action in Action::PAD {
        let Some(control) = control_of(action) else { continue };
        let keys = bindings.keys(action);
        let key = keys.iter().copied().find(|&vk| vk != 0).unwrap_or(0);
        caps.set(control, cap_of(key, &printed));
    }
    caps
}

pub fn keycaps() -> Keycaps {
    let context = if super::native::serving() && bindings::contexts_on() {
        super::driving::context_now()
    } else {
        Context::OnFoot
    };
    keycaps_in(&super::key_context::layout_now(context), super::mouse::enabled())
}

fn keycaps_in(layout: &Bindings, mouse_look: bool) -> Keycaps {
    let mut caps = keycaps_of(layout, mouse_look, bindings::printed);
    caps.stick_pushes_as_keys = stick_pushes_as_keys();
    caps
}

fn context_of(place: Place) -> Context {
    match place {
        Place::OnFoot => Context::OnFoot,
        Place::Vehicle => Context::Vehicle,
        Place::Boat => Context::Boat,
        Place::Aircraft => Context::Aircraft,
        Place::Passenger => Context::Passenger,
        Place::Menu => Context::Menu,
    }
}

fn place_of(context: Context) -> Place {
    Place::ALL.into_iter().find(|&place| context_of(place) == context).unwrap_or(Place::OnFoot)
}

fn looks_by_mouse(context: Context, enabled: bool) -> bool {
    enabled && context != Context::Menu
}

pub fn placed_keys() -> PlacedKeys {
    if !by_place() || !bindings::contexts_on() {
        return PlacedKeys::everywhere(keycaps());
    }
    placed_by(super::key_context::layout_now, super::mouse::enabled())
}

fn placed_by(layout: impl Fn(Context) -> Bindings, mouse: bool) -> PlacedKeys {
    PlacedKeys::of(|place| {
        let context = context_of(place);
        keycaps_in(&layout(context), looks_by_mouse(context, mouse))
    })
}

pub fn place() -> Place {
    place_of(super::driving::last_context())
}

fn by_place() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let on = std::env::var("COROQ_PROMPT_PLACES").is_ok_and(|v| v.trim() == "1");
        tracing::info!(on, "prompts: the icons show the keys of the moment, on foot, at the wheel, in a menu (COROQ_PROMPT_PLACES)");
        on
    });
    *ON
}

fn stick_pushes_as_keys() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let off = std::env::var_os("COROQ_PROMPT_STICK_KEYS")
            .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"));
        tracing::info!(on = !off, "prompts: a push of the right stick shows its look keys (COROQ_PROMPT_STICK_KEYS)");
        !off
    });
    *ON
}

struct SystemGlyphs(&'static coroq_gpu::outlines::Face);

impl Glyphs for SystemGlyphs {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn cap_height(&self) -> f64 {
        f64::from(self.0.cap_height())
    }

    fn glyph(&self, character: char) -> Option<Glyph> {
        use coroq_gpu::outlines::Segment as Read;
        let em = |[x, y]: [f32; 2]| [f64::from(x), f64::from(y)];
        let outline = self.0.outline(character)?;
        let contours = outline
            .contours
            .into_iter()
            .map(|contour| Contour {
                from: em(contour.from),
                segments: contour
                    .segments
                    .into_iter()
                    .map(|segment| match segment {
                        Read::Line(to) => Segment::Line(em(to)),
                        Read::Cubic(a, b, to) => Segment::Cubic(em(a), em(b), em(to)),
                    })
                    .collect(),
            })
            .collect();
        Some(Glyph { advance: f64::from(outline.advance), contours })
    }
}

pub fn glyphs() -> Option<Box<dyn Glyphs>> {
    coroq_gpu::outlines::Face::system().map(|face| Box::new(SystemGlyphs(face)) as Box<dyn Glyphs>)
}

#[cfg(test)]
mod place_tests {
    use super::*;
    use crate::settings::bindings::Base;

    fn caps(context: Context, mouse: bool) -> Keycaps {
        placed_by(|context| Bindings::of_base(Base::Action, context), mouse).at(place_of(context)).clone()
    }

    #[test]
    fn each_place_shows_the_key_that_works_there() {
        let shown = |context, control| caps(context, true).cap(control).to_string();
        assert_eq!(shown(Context::OnFoot, Control::RightShoulder), "Q");
        assert_eq!(shown(Context::Vehicle, Control::RightShoulder), "Mouse Left");
        assert_eq!([Control::LeftShoulder, Control::RightShoulder].map(|c| shown(Context::Menu, c)), ["Q", "E"]);
        assert_eq!([Control::LeftTrigger, Control::RightTrigger].map(|c| shown(Context::Menu, c)), ["Mouse Right", "Mouse Left"]);
        assert_eq!([Control::LeftTrigger, Control::RightTrigger].map(|c| shown(Context::Vehicle, c)), ["S", "W"]);
    }

    #[test]
    fn the_mouse_turns_nothing_in_a_menu() {
        assert!(caps(Context::OnFoot, true).mouse_look && !caps(Context::OnFoot, false).mouse_look);
        assert!(!caps(Context::Menu, true).mouse_look);
    }

    #[test]
    fn every_context_has_its_place() {
        for context in Context::ALL {
            assert_eq!(context_of(place_of(context)), context);
        }
    }
}
