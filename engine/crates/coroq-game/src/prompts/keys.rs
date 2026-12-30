// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt::{self, Write as _};

macro_rules! pad_controls {
    ($($(#[$doc:meta])* $control:ident $short:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Control {
            $($(#[$doc])* $control,)*
        }

        impl Control {
            pub const COUNT: usize = [$($short),*].len();

            pub const ALL: [Control; Control::COUNT] = [$(Control::$control),*];

            pub fn name(self) -> &'static str {
                const SHORT: [&str; Control::COUNT] = [$($short),*];
                SHORT[self as usize]
            }
        }
    };
}

pad_controls! {
    A "A",
    B "B",
    X "X",
    Y "Y",
    LeftShoulder "LB",
    RightShoulder "RB",
    LeftTrigger "LT",
    RightTrigger "RT",
    LeftStickClick "LS",
    RightStickClick "RS",
    View "View",
    Menu "Menu",
    DpadUp "DpadUp",
    DpadDown "DpadDown",
    DpadLeft "DpadLeft",
    DpadRight "DpadRight",
    MoveUp "MoveUp",
    MoveDown "MoveDown",
    MoveLeft "MoveLeft",
    MoveRight "MoveRight",
    LookUp "LookUp",
    LookDown "LookDown",
    LookLeft "LookLeft",
    LookRight "LookRight",
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeySymbol {
    Space,
    Enter,
    Shift,
    Tab,
    Backspace,
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseMark {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    WheelUp,
    WheelDown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cap {
    #[default]
    Unbound,
    Text(String),
    Key(KeySymbol),
    Mouse(MouseMark),
}

impl fmt::Display for Cap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (prefix, shown): (&str, &dyn fmt::Debug) = match self {
            Self::Unbound => return f.write_str("-"),
            Self::Text(text) => return f.write_str(text),
            Self::Key(symbol) => ("", symbol),
            Self::Mouse(mark) => ("Mouse ", mark),
        };
        f.write_str(prefix)?;
        fmt::Debug::fmt(shown, f)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Keycaps {
    caps: [Cap; Control::COUNT],
    pub mouse_look: bool,
    pub stick_pushes_as_keys: bool,
}

impl Keycaps {
    pub fn new(mouse_look: bool) -> Self {
        Self { caps: Default::default(), mouse_look, stick_pushes_as_keys: false }
    }

    pub fn set(&mut self, control: Control, cap: Cap) {
        self.caps[control as usize] = cap;
    }

    pub fn cap(&self, control: Control) -> &Cap {
        &self.caps[control as usize]
    }

    pub fn summary(&self) -> String {
        let mut line = String::new();
        for (control, cap) in Control::ALL.iter().zip(&self.caps) {
            let _ = write!(line, "{} {cap}, ", control.name());
        }
        line.push_str(if self.mouse_look { "mouse look on" } else { "mouse look off" });
        if self.stick_pushes_as_keys {
            line.push_str(", right stick pushes as keys");
        }
        line
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    OnFoot,
    Vehicle,
    Menu,
    Aircraft,
    Boat,
    Passenger,
}

impl Place {
    pub const ALL: [Place; 6] =
        [Place::OnFoot, Place::Vehicle, Place::Menu, Place::Aircraft, Place::Boat, Place::Passenger];

    pub(super) fn branch(self, level: usize) -> usize {
        (self as usize).saturating_sub(2 * level).min(2)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedKeys([Keycaps; Place::ALL.len()]);

impl PlacedKeys {
    pub fn of(caps: impl FnMut(Place) -> Keycaps) -> Self {
        Self(Place::ALL.map(caps))
    }

    pub fn everywhere(caps: Keycaps) -> Self {
        Self::of(|_| caps.clone())
    }

    pub fn at(&self, place: Place) -> &Keycaps {
        &self.0[place as usize]
    }

    pub fn differ(&self) -> usize {
        self.0.iter().enumerate().filter(|&(i, caps)| !self.0[..i].contains(caps)).count()
    }
}

pub type EmPoint = [f64; 2];

#[derive(Clone, Debug, PartialEq)]
pub enum Segment {
    Line(EmPoint),
    Cubic(EmPoint, EmPoint, EmPoint),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub from: EmPoint,
    pub segments: Vec<Segment>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub advance: f64,
    pub contours: Vec<Contour>,
}

pub trait Glyphs {
    fn name(&self) -> &str;

    fn cap_height(&self) -> f64;

    fn glyph(&self, character: char) -> Option<Glyph>;
}
