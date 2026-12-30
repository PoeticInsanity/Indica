// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{lang, locale};

pub const SLOTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    A,
    B,
    X,
    Y,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    LeftStickClick,
    RightStickClick,
    View,
    Menu,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    MoveUp,
    MoveDown,
    MoveLeft,
    MoveRight,
    LookUp,
    LookDown,
    LookLeft,
    LookRight,
    Sprint,
    Walk,
    SteadyAim,
    MouseSteer,
    SensitivityDown,
    SensitivityUp,
    FreeCursor,
    FirstPerson,
    Dlss5,
    YawLeft,
    YawRight,
    RollLeft,
    RollRight,
    AircraftFire,
    Focus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Face,
    Shoulders,
    Buttons,
    Dpad,
    Move,
    Look,
    Keyboard,
}

impl Action {
    pub const PAD_COUNT: usize = 24;
    pub const COUNT: usize = 39;
    pub const EXTRA: [Action; Action::COUNT - Action::PAD_COUNT] = [
        Action::Sprint,
        Action::Walk,
        Action::SteadyAim,
        Action::MouseSteer,
        Action::SensitivityDown,
        Action::SensitivityUp,
        Action::FreeCursor,
        Action::FirstPerson,
        Action::Dlss5,
        Action::YawLeft,
        Action::YawRight,
        Action::RollLeft,
        Action::RollRight,
        Action::AircraftFire,
        Action::Focus,
    ];
    pub const ALL: [Action; Action::COUNT] = {
        let mut all = [Action::A; Action::COUNT];
        let mut i = 0;
        while i < Action::PAD_COUNT {
            all[i] = Action::PAD[i];
            i += 1;
        }
        while i < Action::COUNT {
            all[i] = Action::EXTRA[i - Action::PAD_COUNT];
            i += 1;
        }
        all
    };
    pub const PAD: [Action; Action::PAD_COUNT] = [
        Action::A,
        Action::B,
        Action::X,
        Action::Y,
        Action::LeftShoulder,
        Action::RightShoulder,
        Action::LeftTrigger,
        Action::RightTrigger,
        Action::LeftStickClick,
        Action::RightStickClick,
        Action::View,
        Action::Menu,
        Action::DpadUp,
        Action::DpadDown,
        Action::DpadLeft,
        Action::DpadRight,
        Action::MoveUp,
        Action::MoveDown,
        Action::MoveLeft,
        Action::MoveRight,
        Action::LookUp,
        Action::LookDown,
        Action::LookLeft,
        Action::LookRight,
    ];

    fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Action::A => "A",
            Action::B => "B",
            Action::X => "X",
            Action::Y => "Y",
            Action::LeftShoulder => "LB",
            Action::RightShoulder => "RB",
            Action::LeftTrigger => "LT",
            Action::RightTrigger => "RT",
            Action::LeftStickClick => "LS",
            Action::RightStickClick => "RS",
            Action::View => "View",
            Action::Menu => "Menu",
            Action::DpadUp => "DpadUp",
            Action::DpadDown => "DpadDown",
            Action::DpadLeft => "DpadLeft",
            Action::DpadRight => "DpadRight",
            Action::MoveUp => "MoveUp",
            Action::MoveDown => "MoveDown",
            Action::MoveLeft => "MoveLeft",
            Action::MoveRight => "MoveRight",
            Action::LookUp => "LookUp",
            Action::LookDown => "LookDown",
            Action::LookLeft => "LookLeft",
            Action::LookRight => "LookRight",
            Action::Sprint => "Sprint",
            Action::Walk => "Walk",
            Action::SteadyAim => "SteadyAim",
            Action::MouseSteer => "MouseSteer",
            Action::SensitivityDown => "SensitivityDown",
            Action::SensitivityUp => "SensitivityUp",
            Action::FreeCursor => "FreeCursor",
            Action::FirstPerson => "FirstPerson",
            Action::Dlss5 => "Dlss5",
            Action::YawLeft => "YawLeft",
            Action::YawRight => "YawRight",
            Action::RollLeft => "RollLeft",
            Action::RollRight => "RollRight",
            Action::AircraftFire => "AircraftFire",
            Action::Focus => "Focus",
        }
    }

    pub fn pad(self) -> bool {
        self.index() < Action::PAD_COUNT
    }

    fn yaws(self) -> bool {
        matches!(self, Action::YawLeft | Action::YawRight)
    }

    pub fn extras(context: Context) -> &'static [Action] {
        const ONE_LAYOUT: [Action; 10] = [
            Action::Focus,
            Action::Sprint,
            Action::Walk,
            Action::SteadyAim,
            Action::MouseSteer,
            Action::SensitivityDown,
            Action::SensitivityUp,
            Action::FreeCursor,
            Action::FirstPerson,
            Action::Dlss5,
        ];
        const FOOT: [Action; 9] = [
            Action::Focus,
            Action::Sprint,
            Action::Walk,
            Action::SteadyAim,
            Action::SensitivityDown,
            Action::SensitivityUp,
            Action::FreeCursor,
            Action::FirstPerson,
            Action::Dlss5,
        ];
        const STEERING: [Action; 1] = [Action::MouseSteer];
        const FLIGHT: [Action; 6] = [
            Action::YawLeft,
            Action::YawRight,
            Action::RollLeft,
            Action::RollRight,
            Action::AircraftFire,
            Action::MouseSteer,
        ];
        if !contexts_on() {
            return &ONE_LAYOUT;
        }
        match context {
            Context::OnFoot => &FOOT,
            Context::Vehicle | Context::Boat => &STEERING,
            Context::Aircraft => &FLIGHT,
            Context::Passenger | Context::Menu => &[],
        }
    }

    pub fn of_name(word: &str) -> Option<Action> {
        let word = word.trim();
        Action::ALL.into_iter().find(|a| a.name().eq_ignore_ascii_case(word))
    }

    pub fn group(self) -> Group {
        use Action::*;
        match self {
            A | B | X | Y => Group::Face,
            LeftShoulder | RightShoulder | LeftTrigger | RightTrigger => Group::Shoulders,
            LeftStickClick | RightStickClick | View | Menu => Group::Buttons,
            DpadUp | DpadDown | DpadLeft | DpadRight => Group::Dpad,
            MoveUp | MoveDown | MoveLeft | MoveRight => Group::Move,
            LookUp | LookDown | LookLeft | LookRight => Group::Look,
            Sprint | Walk | SteadyAim | MouseSteer | SensitivityDown | SensitivityUp | FreeCursor | FirstPerson | Dlss5
            | YawLeft | YawRight | RollLeft | RollRight | AircraftFire | Focus => Group::Keyboard,
        }
    }
}

#[derive(Clone, Copy)]
enum Def {
    Vk(u8),
    At(u16),
}

const CLASSIC: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = {
    use Def::{At, Vk};
    const fn one(d: Def) -> [Option<Def>; SLOTS] {
        [Some(d), None]
    }
    [
        one(Vk(0x0D)),
        one(Vk(0x08)),
        one(At(0x2D)),
        one(At(0x15)),
        one(At(0x10)),
        one(At(0x12)),
        one(At(0x2C)),
        one(At(0x2E)),
        one(At(0x21)),
        one(At(0x23)),
        one(Vk(0x09)),
        one(Vk(0x1B)),
        one(Vk(0x26)),
        one(Vk(0x28)),
        one(Vk(0x25)),
        one(Vk(0x27)),
        one(At(0x11)),
        one(At(0x1F)),
        one(At(0x1E)),
        one(At(0x20)),
        one(At(0x17)),
        one(At(0x25)),
        one(At(0x24)),
        one(At(0x26)),
    ]
};

const ACTION: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = {
    use Def::{At, Vk};
    const fn one(d: Def) -> [Option<Def>; SLOTS] {
        [Some(d), None]
    }
    const fn two(d: Def, e: Def) -> [Option<Def>; SLOTS] {
        [Some(d), Some(e)]
    }
    [
        two(Vk(0x0D), Vk(0x20)),
        two(Vk(0x08), Vk(0xA2)),
        one(At(0x13)),
        one(At(0x21)),
        two(Vk(0x09), Vk(0x05)),
        two(At(0x10), Vk(0x06)),
        one(Vk(0x02)),
        one(Vk(0x01)),
        one(Vk(0xA0)),
        two(At(0x2E), Vk(0x04)),
        one(At(0x2F)),
        two(Vk(0x1B), At(0x19)),
        one(Vk(0x26)),
        one(Vk(0x28)),
        two(Vk(0x25), Vk(WHEEL_UP)),
        two(Vk(0x27), Vk(WHEEL_DOWN)),
        one(At(0x11)),
        one(At(0x1F)),
        one(At(0x1E)),
        one(At(0x20)),
        one(At(0x17)),
        one(At(0x25)),
        one(At(0x24)),
        one(At(0x26)),
    ]
};

const PC: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = {
    use Def::{At, Vk};
    let mut t = with_the_map_on_m(ACTION);
    t[Action::A as usize] = [Some(Vk(0x20)), Some(Vk(0x0D))];
    t[Action::B as usize] = [Some(Vk(0xA2)), Some(Vk(0x08))];
    t[Action::Y as usize] = [Some(At(0x21)), Some(At(0x12))];
    t
};

const fn with_the_map_on_m(mut t: [[Option<Def>; SLOTS]; Action::PAD_COUNT]) -> [[Option<Def>; SLOTS]; Action::PAD_COUNT] {
    t[Action::View as usize] = [Some(Def::Vk(b'M')), Some(Def::At(0x2F))];
    t
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Base {
    #[default]
    Action,
    Pc,
    Unknown,
}

impl Base {
    pub fn is_field(key: &str) -> bool {
        key.trim().eq_ignore_ascii_case("layout")
    }

    pub fn of_word(word: &str) -> Base {
        match word.trim() {
            word if word.eq_ignore_ascii_case("pc") => Base::Pc,
            word if word.eq_ignore_ascii_case("action") => Base::Action,
            _ => Base::Unknown,
        }
    }

    fn text(self) -> &'static str {
        match self {
            Base::Pc => {
                "# layout: whose default keys those are, \"pc\" (PC standard) or \"action\" (Action game, also without this line).\n\
                 layout = \"pc\"\n"
            }
            Base::Action | Base::Unknown => "",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Context {
    #[default]
    OnFoot = 0,
    Vehicle = 1,
    Boat = 2,
    Aircraft = 3,
    Passenger = 4,
    Menu = 5,
}

impl Context {
    pub const ALL: [Context; 6] =
        [Context::OnFoot, Context::Vehicle, Context::Boat, Context::Aircraft, Context::Passenger, Context::Menu];

    pub fn word(self) -> &'static str {
        match self {
            Context::OnFoot => "on_foot",
            Context::Vehicle => "vehicle",
            Context::Boat => "boat",
            Context::Aircraft => "aircraft",
            Context::Passenger => "passenger",
            Context::Menu => "menu",
        }
    }

    pub fn of_section(name: &str) -> Option<Context> {
        let name = name.trim();
        if name == "keys" {
            return Some(Context::OnFoot);
        }
        let word = name.strip_prefix("keys.")?;
        Context::ALL.into_iter().skip(1).find(|c| c.word() == word.trim())
    }

    pub fn section(self) -> String {
        if self == Context::OnFoot { "keys".to_owned() } else { format!("keys.{}", self.word()) }
    }

    fn table(self, base: Base) -> &'static [[Option<Def>; SLOTS]; Action::PAD_COUNT] {
        let [on_foot, driving, flying, menus] = match base {
            Base::Pc => [&PC, &PC_DRIVING, &PC_FLYING, &PC_MENUS],
            Base::Action | Base::Unknown => [&ACTION, &DRIVING, &FLYING, &MENUS],
        };
        match self {
            Context::OnFoot | Context::Passenger => on_foot,
            Context::Vehicle | Context::Boat => driving,
            Context::Aircraft => flying,
            Context::Menu => menus,
        }
    }
}

pub fn contexts_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| contexts_switch(std::env::var("COROQ_KEY_CONTEXTS").ok().as_deref()))
}

pub(crate) fn contexts_switch(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"))
}

pub(crate) fn right_click_free_at_wheel() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = contexts_switch(std::env::var("COROQ_VEHICLE_RIGHT_CLICK_FREE").ok().as_deref());
        tracing::info!(
            "keys: in a vehicle or a boat the right mouse button {} (COROQ_VEHICLE_RIGHT_CLICK_FREE=0 makes it LB, the \
             weapon wheel)",
            if on { "presses nothing; the weapon wheel keeps Tab" } else { "presses LB" }
        );
        on
    })
}

const DRIVING_RIGHT_CLICK: [u8; SLOTS] = [0x02, 0x09];

pub(super) fn menu_trigger_keys() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_MENU_TRIGGER_KEYS").is_ok_and(|v| v.trim() == "1");
        tracing::info!(on, "keys: LT and RT have keys of their own in the menus (COROQ_MENU_TRIGGER_KEYS)");
        on
    })
}

const DRIVING: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = {
    use Def::{At, Vk};
    const fn one(d: Def) -> [Option<Def>; SLOTS] {
        [Some(d), None]
    }
    const fn two(d: Def, e: Def) -> [Option<Def>; SLOTS] {
        [Some(d), Some(e)]
    }
    [
        two(Vk(0x20), Vk(0x0D)),
        two(At(0x23), Vk(0x08)),
        one(At(0x13)),
        one(At(0x21)),
        one(Vk(0x09)),
        two(Vk(0x01), Vk(0x06)),
        one(At(0x1F)),
        one(At(0x11)),
        two(At(0x22), Vk(0xA0)),
        two(At(0x2E), Vk(0x04)),
        one(At(0x2F)),
        two(Vk(0x1B), At(0x19)),
        one(Vk(0x26)),
        one(Vk(0x28)),
        two(Vk(0x25), Vk(WHEEL_UP)),
        two(Vk(0x27), Vk(WHEEL_DOWN)),
        two(Vk(0xA0), Vk(0xA1)),
        two(Vk(0xA2), Vk(0xA3)),
        one(At(0x1E)),
        one(At(0x20)),
        one(At(0x17)),
        one(At(0x25)),
        one(At(0x24)),
        one(At(0x26)),
    ]
};

const FLYING: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = {
    use Def::{At, Vk};
    const fn one(d: Def) -> [Option<Def>; SLOTS] {
        [Some(d), None]
    }
    const fn two(d: Def, e: Def) -> [Option<Def>; SLOTS] {
        [Some(d), Some(e)]
    }
    [
        one(Vk(0x0D)),
        one(Vk(0x08)),
        one(At(0x13)),
        one(At(0x21)),
        two(Vk(0x02), Vk(0x09)),
        two(Vk(0x01), Vk(0x20)),
        one(At(0x1F)),
        one(At(0x11)),
        one(At(0x22)),
        two(At(0x2E), Vk(0x04)),
        one(At(0x2F)),
        two(Vk(0x1B), At(0x19)),
        one(Vk(0x26)),
        one(Vk(0x28)),
        two(Vk(0x25), Vk(WHEEL_UP)),
        two(Vk(0x27), Vk(WHEEL_DOWN)),
        two(Vk(0xA0), Vk(0x68)),
        two(Vk(0xA2), Vk(0x65)),
        two(At(0x10), Vk(0x64)),
        two(At(0x12), Vk(0x66)),
        one(At(0x17)),
        one(At(0x25)),
        one(At(0x24)),
        one(At(0x26)),
    ]
};

const PC_DRIVING: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = {
    let mut t = with_the_map_on_m(DRIVING);
    t[Action::LeftStickClick as usize] = [Some(Def::At(0x12)), Some(Def::At(0x22))];
    t
};

const PC_FLYING: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = with_the_map_on_m(FLYING);

const YAW: [(Action, Action, u16); 2] = [(Action::YawLeft, Action::X, 0x1E), (Action::YawRight, Action::B, 0x20)];

const FOCUS: [u8; SLOTS] = [0x14, 0];

const MENUS: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = {
    use Def::{At, Vk};
    let mut t = ACTION;
    t[Action::LeftShoulder as usize] = [Some(At(0x10)), Some(Vk(0x09))];
    t[Action::RightShoulder as usize] = [Some(At(0x12)), Some(Vk(0x06))];
    t[Action::LeftTrigger as usize] = [Some(At(0x2C)), Some(Vk(0x02))];
    t[Action::RightTrigger as usize] = [Some(At(0x2D)), Some(Vk(0x01))];
    t
};

const PC_MENUS: [[Option<Def>; SLOTS]; Action::PAD_COUNT] = with_the_map_on_m(MENUS);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Layouts {
    others: [Bindings; 5],
}

impl Default for Layouts {
    fn default() -> Self {
        Layouts::of(Base::default())
    }
}

impl Layouts {
    /// Unmodified stock Action context layouts (legacy baseline and Modern).
    pub fn stock() -> Self {
        Layouts::of(Base::Action)
    }

    /// The default Indica context layouts (Indica on foot, Indica RB in
    /// vehicles and boats, stock Action elsewhere).
    pub fn indica() -> Self {
        Layouts { others: std::array::from_fn(|i| Bindings::indica_context(Context::ALL[i + 1])) }
    }

    pub fn of(base: Base) -> Self {
        Layouts { others: std::array::from_fn(|i| Bindings::of_base(base, Context::ALL[i + 1])) }
    }

    pub fn rebased(&self, from: Base, to: Base) -> Self {
        Layouts {
            others: std::array::from_fn(|i| {
                let defaults = |base| Bindings::of_base(base, Context::ALL[i + 1]);
                self.others[i].rebased(&defaults(from), &defaults(to))
            }),
        }
    }

    pub fn get(&self, context: Context) -> Option<&Bindings> {
        (context as usize).checked_sub(1).map(|i| &self.others[i])
    }

    pub fn get_mut(&mut self, context: Context) -> Option<&mut Bindings> {
        (context as usize).checked_sub(1).map(|i| &mut self.others[i])
    }

    pub fn text(&self) -> String {
        self.text_in(Base::Action, true)
    }

    pub fn text_for(&self, explicit_signature: bool) -> String {
        self.text_in(Base::Action, explicit_signature)
    }

    /// Context layouts relative to the chosen base. With an explicit preset
    /// signature on the stock Action base, vehicle/boat RB is always written;
    /// legacy profiles write only what differs from stock.
    pub fn text_in(&self, base: Base, explicit_signature: bool) -> String {
        Context::ALL
            .into_iter()
            .filter_map(|c| self.get(c).and_then(|keys| keys.changed_text_in(base, c, explicit_signature)))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

const QWERTY: [(u16, u8); 20] = [
    (0x10, b'Q'),
    (0x11, b'W'),
    (0x12, b'E'),
    (0x13, b'R'),
    (0x15, b'Y'),
    (0x19, b'P'),
    (0x17, b'I'),
    (0x1E, b'A'),
    (0x1F, b'S'),
    (0x20, b'D'),
    (0x21, b'F'),
    (0x22, b'G'),
    (0x23, b'H'),
    (0x24, b'J'),
    (0x25, b'K'),
    (0x26, b'L'),
    (0x2C, b'Z'),
    (0x2D, b'X'),
    (0x2E, b'C'),
    (0x2F, b'V'),
];

const _: () = {
    const TABLES: [&[[Option<Def>; SLOTS]; Action::PAD_COUNT]; 9] =
        [&CLASSIC, &ACTION, &DRIVING, &FLYING, &MENUS, &PC, &PC_DRIVING, &PC_FLYING, &PC_MENUS];
    let mut t = 0;
    while t < TABLES.len() {
        let mut i = 0;
        while i < Action::PAD_COUNT {
            let mut slot = 0;
            while slot < SLOTS {
                if let Some(Def::At(scan)) = TABLES[t][i][slot] {
                    let mut found = false;
                    let mut j = 0;
                    while j < QWERTY.len() {
                        found |= QWERTY[j].0 == scan;
                        j += 1;
                    }
                    assert!(found);
                }
                slot += 1;
            }
            i += 1;
        }
        t += 1;
    }
};

pub(crate) fn qwerty(scan: u16) -> u8 {
    QWERTY.iter().find(|&&(s, _)| s == scan).map_or(0, |&(_, vk)| vk)
}

pub(crate) fn at(scan: u16) -> u8 {
    #[cfg(all(windows, not(test)))]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK, MapVirtualKeyW};
        let vk = unsafe { MapVirtualKeyW(u32::from(scan), MAPVK_VSC_TO_VK) };
        if let Ok(vk) = u8::try_from(vk)
            && vk != 0
            && name(vk).is_some()
        {
            return vk;
        }
    }
    qwerty(scan)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bindings {
    keys: [[u8; SLOTS]; Action::COUNT],
}

impl Default for Bindings {
    fn default() -> Self {
        Bindings::of(&ACTION)
    }
}

impl Bindings {
    /// The Indica default on-foot layout: stock Action game keys with only
    /// DpadDown = Down, Z, LS = LShift, CapsLock, RS = C, CapsLock and the
    /// extra Walk = Left Alt. All other actions and extras stay stock.
    pub fn indica() -> Self {
        let mut bindings = Bindings::of(&ACTION);
        bindings.keys[Action::DpadDown.index()] = [0x28, b'Z'];
        bindings.keys[Action::LeftStickClick.index()] = [0xA0, 0x14];
        bindings.keys[Action::RightStickClick.index()][1] = 0x14;
        bindings.keys[Action::Walk.index()] = [0xA4, 0];
        // Indica's LS/RS use CapsLock; settle clears the stock Focus extra wherever it collides.
        bindings.settle();
        bindings
    }

    /// The unmodified stock Coroq 1.5.1 Action game on-foot keys (legacy/Modern).
    pub fn action() -> Self {
        Bindings::of(&ACTION)
    }

    #[allow(dead_code)]
    pub fn classic() -> Self {
        Bindings::of(&CLASSIC)
    }

    pub fn pc() -> Self {
        Bindings::of(&PC)
    }

    /// The stock Coroq 1.5.1 Action game keys of a context (legacy baseline and Modern).
    pub fn of_context(context: Context) -> Self {
        Bindings::of_base(Base::default(), context)
    }

    pub fn of_base(base: Base, context: Context) -> Self {
        let mut bindings = Bindings::of_context_given(base, context, right_click_free_at_wheel(), at);
        if context == Context::Menu && !menu_trigger_keys() {
            bindings.keys[Action::LeftTrigger.index()] = [0x02, 0];
            bindings.keys[Action::RightTrigger.index()] = [0x01, 0];
        }
        bindings
    }

    /// The Indica default keys of a context: Indica on foot; vehicle and boat
    /// stock tables with RB = Mouse1, Q; every other context stock.
    pub fn indica_context(context: Context) -> Self {
        if context == Context::OnFoot {
            return Bindings::indica();
        }
        let mut bindings = Bindings::of_context(context);
        if matches!(context, Context::Vehicle | Context::Boat) {
            bindings.keys[Action::RightShoulder.index()] = [0x01, 0x51];
        }
        bindings
    }

    fn of_context_given(base: Base, context: Context, right_click_free: bool, at: impl Fn(u16) -> u8) -> Self {
        let mut bindings = Bindings::of_layout(context.table(base), &at);
        if !right_click_free && matches!(context, Context::Vehicle | Context::Boat) {
            bindings.keys[Action::LeftShoulder.index()] = DRIVING_RIGHT_CLICK;
        }
        if context == Context::Aircraft {
            for (yaw, _, place) in YAW {
                bindings.keys[yaw.index()] = [at(place), 0];
            }
        }
        if context == Context::OnFoot { bindings.with_focus() } else { bindings }
    }

    fn of(table: &[[Option<Def>; SLOTS]; Action::PAD_COUNT]) -> Self {
        Bindings::of_layout(table, at).with_focus()
    }

    fn with_focus(mut self) -> Self {
        self.keys[Action::Focus.index()] = FOCUS;
        self
    }

    #[cfg(test)]
    pub(crate) fn of_context_with(context: Context, at: impl Fn(u16) -> u8) -> Self {
        Bindings::of_context_given(Base::default(), context, true, at)
    }

    fn of_layout(table: &[[Option<Def>; SLOTS]; Action::PAD_COUNT], at: impl Fn(u16) -> u8) -> Self {
        let mut keys = [[0; SLOTS]; Action::COUNT];
        for (out, default) in keys.iter_mut().zip(table) {
            for (key, d) in out.iter_mut().zip(default) {
                *key = match *d {
                    None => 0,
                    Some(Def::Vk(vk)) => vk,
                    Some(Def::At(scan)) => at(scan),
                };
            }
        }
        Bindings { keys }
    }
}

fn packed(keys: impl IntoIterator<Item = u8>) -> [u8; SLOTS] {
    let mut held = keys.into_iter().filter(|&vk| vk != 0);
    std::array::from_fn(|_| held.next().unwrap_or(0))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolve {
    Ask,
    Replace,
    Swap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Reserved(Reserved),
    Taken { by: Action, slot: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reserved {
    Panel,
    Window,
    System,
}

impl Bindings {
    pub fn keys(&self, action: Action) -> [u8; SLOTS] {
        self.keys[action.index()]
    }

    pub fn holder(&self, vk: u8, but: Option<(Action, usize)>) -> Option<(Action, usize)> {
        if vk == 0 {
            return None;
        }
        Action::ALL.into_iter().find_map(|a| {
            self.keys(a)
                .iter()
                .enumerate()
                .find(|&(slot, &k)| k == vk && Some((a, slot)) != but)
                .map(|(slot, _)| (a, slot))
        })
    }

    pub fn bind(&mut self, action: Action, slot: usize, vk: u8, how: Resolve, panel: u8) -> Result<Option<(Action, usize)>, Refusal> {
        let slot = slot.min(SLOTS - 1);
        if let Some(why) = reserved(vk, panel) {
            return Err(Refusal::Reserved(why));
        }
        let old = self.keys[action.index()][slot];
        let from = self.holder(vk, Some((action, slot)));
        match from {
            Some((by, other)) if by == action => self.keys[by.index()][other] = 0,
            Some((by, other)) => match how {
                Resolve::Ask => return Err(Refusal::Taken { by, slot: other }),
                Resolve::Replace => self.keys[by.index()][other] = 0,
                Resolve::Swap => self.keys[by.index()][other] = old,
            },
            None => {}
        }
        self.keys[action.index()][slot] = vk;
        Ok(from)
    }

    pub fn clear(&mut self, action: Action, slot: usize) {
        self.keys[action.index()][slot.min(SLOTS - 1)] = 0;
    }

    pub fn reset_action_in(&mut self, action: Action, base: Base, context: Context) {
        let layout = match base {
            Base::Pc => Bindings::of_base(Base::Pc, context),
            Base::Action | Base::Unknown => {
                let indica_owned = matches!(action, Action::DpadDown | Action::LeftStickClick | Action::RightStickClick | Action::Walk)
                    || (action == Action::RightShoulder && matches!(context, Context::Vehicle | Context::Boat));
                if indica_owned {
                    Bindings::indica_context(context)
                } else {
                    Bindings::of_context(context)
                }
            }
        };
        let defaults = layout.keys(action);
        self.keys[action.index()] = [0; SLOTS];
        for (slot, vk) in defaults.into_iter().enumerate().filter(|&(_, vk)| vk != 0) {
            // Focus leaves CapsLock to a key that already holds it (e.g. Indica's LS/RS).
            if action == Action::Focus && vk == 0x14 && self.holder(vk, Some((action, slot))).is_some() {
                continue;
            }
            if let Some((by, other)) = self.holder(vk, Some((action, slot))) {
                // Keep shared defaults such as LS and RS both using CapsLock:
                // resetting one action must not strip the other's default key.
                if layout.keys(by)[other] != vk {
                    self.keys[by.index()][other] = 0;
                }
            }
            self.keys[action.index()][slot] = vk;
        }
    }

    pub fn reset_in(&mut self, base: Base, context: Context) {
        *self = match base {
            Base::Pc => Bindings::of_base(Base::Pc, context),
            Base::Action | Base::Unknown => Bindings::indica_context(context),
        };
    }

    fn rebased(&self, from: &Bindings, to: &Bindings) -> Bindings {
        let changed = |action: Action| self.keys(action) != from.keys(action);
        let left_of = |defaults: &Bindings, action: Action| {
            let taken = |vk: u8| Action::ALL.into_iter().any(|by| by != action && changed(by) && self.keys(by).contains(&vk));
            packed(defaults.keys(action).into_iter().filter(|&vk| !taken(vk)))
        };
        let mut keys = *self;
        for action in Action::ALL.into_iter().filter(|&action| from.keys(action) != to.keys(action)) {
            if !changed(action) || packed(self.keys(action)) == left_of(from, action) {
                keys.keys[action.index()] = left_of(to, action);
            }
        }
        keys
    }

    pub fn same_pad_keys(&self, other: &Bindings) -> bool {
        self.keys[..Action::PAD_COUNT] == other.keys[..Action::PAD_COUNT]
    }

    #[allow(dead_code)]
    pub fn with_extras_of(mut self, from: &Bindings) -> Bindings {
        self.keys[Action::PAD_COUNT..].fill([0; SLOTS]);
        for action in Action::EXTRA {
            for (slot, vk) in from.keys(action).into_iter().enumerate() {
                if vk != 0 && self.holder(vk, None).is_none() {
                    self.keys[action.index()][slot] = vk;
                }
            }
        }
        self
    }

    /// Copies the player's extra keys from `from` where they do not collide
    /// with `self`, leaving the preset-owned and legacy actions alone: Walk is
    /// owned by the preset, Sprint and the aircraft Yaw/Roll/Fire extras are
    /// cleaned up by both presets.
    pub fn with_preset_extras_of(mut self, from: &Bindings) -> Bindings {
        for action in Action::EXTRA {
            if matches!(
                action,
                Action::Walk
                    | Action::Sprint
                    | Action::YawLeft
                    | Action::YawRight
                    | Action::RollLeft
                    | Action::RollRight
                    | Action::AircraftFire
            ) {
                continue;
            }
            for (slot, vk) in from.keys(action).into_iter().enumerate() {
                if vk != 0 && self.holder(vk, None).is_none() {
                    self.keys[action.index()][slot] = vk;
                }
            }
        }
        self
    }

    pub fn settle(&mut self) {
        for action in Action::EXTRA.into_iter().filter(|a| !a.yaws()) {
            for slot in 0..SLOTS {
                let vk = self.keys[action.index()][slot];
                let first = |by: Action| by != action && (by.pad() || by.yaws() || by < action);
                if vk != 0 && Action::ALL.into_iter().any(|by| first(by) && self.keys(by).contains(&vk)) {
                    self.keys[action.index()][slot] = 0;
                }
            }
        }
    }

    pub(crate) fn leave(&mut self, action: Action, vk: u8) {
        for key in self.keys[action.index()].iter_mut().filter(|key| **key == vk) {
            *key = 0;
        }
    }

    pub(crate) fn settle_flight(&mut self, given: impl Fn(Action) -> bool) {
        for (yaw, button, _) in YAW {
            if given(button) {
                if !given(yaw) {
                    self.keys[yaw.index()] = [0; SLOTS];
                }
                continue;
            }
            self.leave_keys_in_use(button);
        }
    }

    pub(crate) fn settle_menus(&mut self, given: impl Fn(Action) -> bool) {
        for trigger in [Action::LeftTrigger, Action::RightTrigger] {
            if !given(trigger) {
                self.leave_keys_in_use(trigger);
            }
        }
    }

    fn leave_keys_in_use(&mut self, action: Action) {
        for slot in 0..SLOTS {
            if self.holder(self.keys(action)[slot], Some((action, slot))).is_some() {
                self.keys[action.index()][slot] = 0;
            }
        }
    }

    pub fn read_line(&mut self, action: &str, value: &str) -> bool {
        let Some(action) = Action::of_name(action) else {
            return false;
        };
        let mut keys = [0; SLOTS];
        for (n, word) in value.split(',').take(SLOTS).map(str::trim).enumerate() {
            if word.is_empty() {
                continue;
            }
            match parse_key(word) {
                Some(vk) if !keys.contains(&vk) => {
                    keys[n] = vk;
                }
                Some(_) => {}
                None => tracing::warn!(
                    action = action.name(),
                    key = word,
                    "settings: not a key the stand-in pad takes, skipped"
                ),
            }
        }
        self.keys[action.index()] = keys;
        true
    }

    pub fn text(&self) -> String {
        self.text_in(Base::Action, true)
    }

    /// Text relative to the stock Action baseline. Only an explicit preset
    /// signature forces the four on-foot signature fields even when they equal
    /// the stock baseline; a legacy profile writes its actual differences only.
    pub fn text_for(&self, explicit_signature: bool) -> String {
        self.text_in(Base::Action, explicit_signature)
    }

    /// Text relative to the chosen base. The PC standard base writes its
    /// `layout = "pc"` marker; the stock Action base keeps the Indica/Modern
    /// explicit signature behaviour.
    pub fn text_in(&self, base: Base, explicit_signature: bool) -> String {
        let mut t = String::from(
            "[keys]\n\
             # The keyboard's stand-in pad (the title sees it while no pad is connected):\n\
             # action = \"key, key\" (two keys at most). An action not listed has its default keys.\n",
        );
        t += base.text();
        if base == Base::Pc {
            t += &self.changed_lines(&Bindings::of_base(Base::Pc, Context::OnFoot), |_| false);
        } else {
            t += &self.changed_lines(&Bindings::default(), |a| {
                explicit_signature
                    && matches!(a, Action::DpadDown | Action::LeftStickClick | Action::RightStickClick | Action::Walk)
            });
        }
        t
    }

    pub fn changed_text(&self, context: Context) -> Option<String> {
        self.changed_text_in(Base::Action, context, true)
    }

    /// Context text relative to stock Action defaults. Only an explicit preset
    /// signature always writes vehicle/boat RB; legacy profiles write actual
    /// differences only.
    pub fn changed_text_for(&self, context: Context, explicit_signature: bool) -> Option<String> {
        self.changed_text_in(Base::Action, context, explicit_signature)
    }

    pub fn changed_text_in(&self, base: Base, context: Context, explicit_signature: bool) -> Option<String> {
        let defaults = if base == Base::Pc {
            Bindings::of_base(Base::Pc, context)
        } else {
            Bindings::of_context(context)
        };
        let always_rb = base != Base::Pc && explicit_signature && matches!(context, Context::Vehicle | Context::Boat);
        if *self == defaults && !always_rb {
            return None;
        }
        let mut t = format!(
            "[{}]\n# The keys in this context. An action not listed has the context's default keys.\n",
            context.section()
        );
        if context == Context::Aircraft {
            t += "# YawLeft and YawRight turn the aircraft without pressing X or B. Where X or B is listed and its yaw\n\
                  # is not, the aircraft turns with that button's keys.\n";
        }
        let always = |a: Action| (always_rb && a == Action::RightShoulder) || (context == Context::Aircraft && a.yaws());
        Some(t + &self.changed_lines(&defaults, always))
    }

    fn changed_lines(&self, defaults: &Bindings, always: impl Fn(Action) -> bool) -> String {
        let mut t = String::new();
        for a in Action::ALL {
            let keys = self.keys(a);
            if keys == defaults.keys(a) && !always(a) {
                continue;
            }
            // A cleared Focus that collides with a held CapsLock is settled back to cleared on load;
            // writing it out would only add noise to an otherwise explicit Indica profile.
            if a == Action::Focus && keys == [0, 0] && self.holder(0x14, Some((Action::Focus, 0))).is_some() {
                continue;
            }
            let names: Vec<String> = keys.iter().map(|&k| if k == 0 { String::new() } else { key_name(k) }).collect();
            t += &format!("{} = \"{}\"\n", a.name(), names.join(", "));
        }
        t
    }
}

pub const MOUSE_BUTTONS: [u8; 5] = [0x01, 0x02, 0x04, 0x05, 0x06];

pub const WHEEL_UP: u8 = 0x0E;
pub const WHEEL_DOWN: u8 = 0x0F;

pub fn is_mouse(vk: u8) -> bool {
    MOUSE_BUTTONS.contains(&vk) || vk == WHEEL_UP || vk == WHEEL_DOWN
}

pub fn reserved(vk: u8, panel: u8) -> Option<Reserved> {
    if (vk == panel && vk != 0) || matches!(vk, 0x78 | 0x79) || (cfg!(feature = "diagnostics") && matches!(vk, 0x76 | 0x77)) {
        return Some(Reserved::Panel);
    }
    if vk == 0x7A {
        return Some(Reserved::Window);
    }
    name(vk).is_none().then_some(Reserved::System)
}

pub fn sided(vk: u8) -> u8 {
    let (left, right) = match vk {
        0x10 => (0xA0, 0xA1),
        0x11 => (0xA2, 0xA3),
        0x12 => (0xA4, 0xA5),
        _ => return vk,
    };
    #[cfg(all(windows, not(test)))]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
        if unsafe { GetKeyState(i32::from(right)) } < 0 && unsafe { GetKeyState(i32::from(left)) } >= 0 {
            return right;
        }
    }
    let _ = right;
    left
}

const NAMES: [(u8, &str); 71] = [
    (0x08, "Backspace"),
    (0x09, "Tab"),
    (0x0C, "Clear"),
    (0x0D, "Enter"),
    (0x13, "Pause"),
    (0x14, "CapsLock"),
    (0x1B, "Esc"),
    (0x20, "Space"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x60, "Numpad0"),
    (0x61, "Numpad1"),
    (0x62, "Numpad2"),
    (0x63, "Numpad3"),
    (0x64, "Numpad4"),
    (0x65, "Numpad5"),
    (0x66, "Numpad6"),
    (0x67, "Numpad7"),
    (0x68, "Numpad8"),
    (0x69, "Numpad9"),
    (0x6A, "NumpadMultiply"),
    (0x6B, "NumpadAdd"),
    (0x6D, "NumpadSubtract"),
    (0x6E, "NumpadDecimal"),
    (0x6F, "NumpadDivide"),
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7B, "F12"),
    (0x7C, "F13"),
    (0x7D, "F14"),
    (0x7E, "F15"),
    (0x7F, "F16"),
    (0x80, "F17"),
    (0x81, "F18"),
    (0x82, "F19"),
    (0x83, "F20"),
    (0x84, "F21"),
    (0x85, "F22"),
    (0x86, "F23"),
    (0x87, "F24"),
    (0x90, "NumLock"),
    (0x91, "ScrollLock"),
    (0xA0, "LShift"),
    (0xA1, "RShift"),
    (0xA2, "LCtrl"),
    (0xA3, "RCtrl"),
    (0xA4, "LAlt"),
    (0xA5, "RAlt"),
    (0xBA, "Semicolon"),
    (0xBB, "Equals"),
    (0xBC, "Comma"),
    (0xBD, "Minus"),
    (0xBE, "Period"),
    (0xBF, "Slash"),
    (0xC0, "Backquote"),
];

const MORE_NAMES: [(u8, &str); 13] = [
    (0x01, "Mouse1"),
    (0x02, "Mouse2"),
    (0x04, "Mouse3"),
    (0x05, "Mouse4"),
    (0x06, "Mouse5"),
    (WHEEL_UP, "WheelUp"),
    (WHEEL_DOWN, "WheelDown"),
    (0xDB, "LeftBracket"),
    (0xDC, "Backslash"),
    (0xDD, "RightBracket"),
    (0xDE, "Quote"),
    (0xDF, "Oem8"),
    (0xE2, "Oem102"),
];

const ALIASES: [(&str, u8); 15] = [
    ("Escape", 0x1B),
    ("Return", 0x0D),
    ("Back", 0x08),
    ("Bksp", 0x08),
    ("MB4", 0x05),
    ("MB5", 0x06),
    ("Shift", 0xA0),
    ("Ctrl", 0xA2),
    ("Control", 0xA2),
    ("Alt", 0xA4),
    ("RightShift", 0xA1),
    ("RightCtrl", 0xA3),
    ("RightAlt", 0xA5),
    ("AltGr", 0xA5),
    ("Grave", 0xC0),
];

fn name(vk: u8) -> Option<String> {
    match vk {
        b'0'..=b'9' | b'A'..=b'Z' => Some(char::from(vk).to_string()),
        _ => NAMES.iter().chain(&MORE_NAMES).find(|&&(k, _)| k == vk).map(|&(_, n)| n.to_owned()),
    }
}

pub fn key_name(vk: u8) -> String {
    name(vk).unwrap_or_else(|| format!("0x{vk:02X}"))
}

pub fn parse_key(word: &str) -> Option<u8> {
    let word = word.trim();
    let vk = if word.len() == 1 && word.as_bytes()[0].is_ascii_alphanumeric() {
        word.as_bytes()[0].to_ascii_uppercase()
    } else if let Some(hex) = word.strip_prefix("0x").or_else(|| word.strip_prefix("0X")) {
        coroq_base::hex::number(hex)?
    } else {
        NAMES
            .iter()
            .chain(&MORE_NAMES)
            .find(|(_, n)| n.eq_ignore_ascii_case(word))
            .map(|&(k, _)| k)
            .or_else(|| ALIASES.iter().find(|(n, _)| n.eq_ignore_ascii_case(word)).map(|&(_, k)| k))?
    };
    (vk != 0x7A && name(vk).is_some()).then_some(vk)
}

pub fn key_label(vk: u8) -> String {
    let numpad = |key: &str| locale::format(locale::text(lang::current(), "key.numpad"), &[key]);
    let word = match vk {
        0x01 => "key.mouse1",
        0x02 => "key.mouse2",
        0x04 => "key.mouse3",
        0x05 => "key.mouse4",
        0x06 => "key.mouse5",
        WHEEL_UP => "key.wheelup",
        WHEEL_DOWN => "key.wheeldown",
        0x08 => "key.backspace",
        0x09 => "key.tab",
        0x0D => "key.enter",
        0x13 => "key.pause",
        0x14 => "key.capslock",
        0x1B => "key.esc",
        0x20 => "key.space",
        0x21 => "key.pageup",
        0x22 => "key.pagedown",
        0x23 => "key.end",
        0x24 => "key.home",
        0x25 => return "\u{2190}".to_owned(),
        0x26 => return "\u{2191}".to_owned(),
        0x27 => return "\u{2192}".to_owned(),
        0x28 => return "\u{2193}".to_owned(),
        0x2D => "key.insert",
        0x2E => "key.delete",
        0x90 => "key.numlock",
        0x91 => "key.scrolllock",
        0xA0 => "key.lshift",
        0xA1 => "key.rshift",
        0xA2 => "key.lctrl",
        0xA3 => "key.rctrl",
        0xA4 => "key.lalt",
        0xA5 => "key.ralt",
        0x6A => return numpad("*"),
        0x6B => return numpad("+"),
        0x6D => return numpad("-"),
        0x6E => return numpad("."),
        0x6F => return numpad("/"),
        0x60..=0x69 => return numpad(&(vk - 0x60).to_string()),
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        b'0'..=b'9' | b'A'..=b'Z' => return char::from(vk).to_string(),
        0 => return String::new(),
        _ => return printed(vk).unwrap_or_else(|| key_name(vk)),
    };
    locale::text(lang::current(), word).to_owned()
}

fn capital(c: char) -> char {
    let mut capital = c.to_uppercase();
    capital.next().filter(|_| capital.next().is_none()).unwrap_or(c)
}

pub(crate) fn printed(vk: u8) -> Option<String> {
    #[cfg(all(windows, not(test)))]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};
        let c = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_CHAR) } & 0xFFFF;
        if let Some(c) = char::from_u32(c).filter(|c| !c.is_control() && !c.is_whitespace()) {
            return Some(capital(c).to_string());
        }
    }
    let c = match vk {
        0xBA => ';',
        0xBB => '=',
        0xBC => ',',
        0xBD => '-',
        0xBE => '.',
        0xBF => '/',
        0xC0 => '`',
        0xDB => '[',
        0xDC => '\\',
        0xDD => ']',
        0xDE => '\'',
        _ => return None,
    };
    Some(c.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capture {
    pub action: Action,
    pub slot: usize,
    asked: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Bound {
        key: u8,
        from: Option<(Action, usize)>,
    },
    Taken {
        key: u8,
        by: Action,
        slot: usize,
    },
    Refused {
        key: u8,
        why: Reserved,
    },
    Cancelled,
}

impl Capture {
    pub fn awaiting_swap(&self) -> bool {
        self.asked.is_some()
    }

    pub fn new(action: Action, slot: usize) -> Capture {
        Capture {
            action,
            slot: slot.min(SLOTS - 1),
            asked: None,
        }
    }

    pub fn press(&mut self, vk: u8, bindings: &mut Bindings, panel: u8) -> Outcome {
        if vk == 0x1B {
            return Outcome::Cancelled;
        }
        let key = sided(vk);
        let how = if self.asked == Some(key) { Resolve::Replace } else { Resolve::Ask };
        match bindings.bind(self.action, self.slot, key, how, panel) {
            Ok(from) => Outcome::Bound { key, from },
            Err(Refusal::Reserved(why)) => {
                self.asked = None;
                Outcome::Refused { key, why }
            }
            Err(Refusal::Taken { by, slot }) => {
                self.asked = Some(key);
                Outcome::Taken { key, by, slot }
            }
        }
    }

    pub fn swap(&mut self, bindings: &mut Bindings, panel: u8) -> Outcome {
        let Some(key) = self.asked else {
            return Outcome::Cancelled;
        };
        match bindings.bind(self.action, self.slot, key, Resolve::Swap, panel) {
            Ok(from) => Outcome::Bound { key, from },
            Err(_) => Outcome::Cancelled,
        }
    }
}

#[cfg(test)]
mod wheel_right_click_tests {
    use super::*;

    #[test]
    fn the_right_button_opens_no_weapon_wheel_at_the_wheel() {
        for context in [Context::Vehicle, Context::Boat] {
            let free = Bindings::of_context_given(Base::Action, context, true, qwerty);
            assert_eq!(free.keys(Action::LeftShoulder), [0x09, 0], "{context:?}");
            assert!(!free.keys(Action::RightShoulder).contains(&0x02));
            let kept = Bindings::of_context_given(Base::Action, context, false, qwerty);
            assert_eq!(kept.keys(Action::LeftShoulder), [0x02, 0x09], "{context:?}");
        }
        let flying = Bindings::of_context_given(Base::Action, Context::Aircraft, true, qwerty);
        assert_eq!(flying.keys(Action::LeftShoulder), [0x02, 0x09]);
        let on_foot = Bindings::of_context_given(Base::Action, Context::OnFoot, false, qwerty);
        assert_eq!(on_foot.keys(Action::LeftShoulder), Bindings::of_layout(&ACTION, qwerty).keys(Action::LeftShoulder));
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    const SHARED: &str = "Menu=Esc,P DpadUp=Up DpadDown=Down DpadLeft=Left,WheelUp DpadRight=Right,WheelDown";
    const LOOK: &str = "LookUp=I LookDown=K LookLeft=J LookRight=L";
    const WALKS: &str = "MoveUp=W MoveDown=S MoveLeft=A MoveRight=D";
    const DRIVES: &str = "MoveUp=LShift,RShift MoveDown=LCtrl,RCtrl MoveLeft=A MoveRight=D";
    const FLIES: &str = "MoveUp=LShift,Numpad8 MoveDown=LCtrl,Numpad5 MoveLeft=Q,Numpad4 MoveRight=E,Numpad6";

    fn listed(keys: &Bindings) -> String {
        let names = |action: Action| keys.keys(action).into_iter().filter(|&vk| vk != 0).map(key_name).collect::<Vec<_>>().join(",");
        Action::PAD.into_iter().map(|action| format!("{}={}", action.name(), names(action))).collect::<Vec<_>>().join(" ")
    }

    fn azerty(scan: u16) -> u8 {
        match scan {
            0x10 => b'A',
            0x11 => b'Z',
            0x1E => b'Q',
            0x2C => b'W',
            _ => qwerty(scan),
        }
    }

    fn qwertz(scan: u16) -> u8 {
        match scan {
            0x15 => b'Z',
            0x2C => b'Y',
            _ => qwerty(scan),
        }
    }

    #[test]
    fn the_keys_of_the_layouts_already_out_do_not_move() {
        let foot = format!(
            "A=Enter,Space B=Backspace,LCtrl X=R Y=F LB=Tab,Mouse4 RB=Q,Mouse5 LT=Mouse2 RT=Mouse1 LS=LShift RS=C,Mouse3 View=V {SHARED} {WALKS} {LOOK}"
        );
        let wheel = format!("A=Space,Enter B=H,Backspace X=R Y=F LB=Tab RB=Mouse1,Mouse5 LT=S RT=W LS=G,LShift RS=C,Mouse3 View=V {SHARED} {DRIVES} {LOOK}");
        let air = format!("A=Enter B=Backspace X=R Y=F LB=Mouse2,Tab RB=Mouse1,Space LT=S RT=W LS=G RS=C,Mouse3 View=V {SHARED} {FLIES} {LOOK}");
        let menus = foot.replace("LB=Tab,Mouse4 RB=Q,Mouse5", "LB=Q,Tab RB=E,Mouse5");
        for base in [Base::default(), Base::Action, Base::Unknown] {
            let now = Context::ALL.map(|context| listed(&Bindings::of_base(base, context)));
            assert_eq!(now, [&foot, &wheel, &wheel, &air, &foot, &menus].map(String::clone), "{base:?}");
        }
        assert_eq!(
            listed(&Bindings::classic()),
            format!(
                "A=Enter B=Backspace X=X Y=Y LB=Q RB=E LT=Z RT=C LS=F RS=H View=Tab Menu=Esc DpadUp=Up DpadDown=Down DpadLeft=Left \
                 DpadRight=Right {WALKS} {LOOK}"
            )
        );
        assert_eq!((Bindings::default(), Layouts::default()), (Bindings::action(), Layouts::of(Base::Action)));
    }

    #[test]
    fn pc_standard_jumps_with_space_crouches_with_ctrl_enters_with_e_and_opens_the_map_with_m() {
        let foot = format!(
            "A=Space,Enter B=LCtrl,Backspace X=R Y=F,E LB=Tab,Mouse4 RB=Q,Mouse5 LT=Mouse2 RT=Mouse1 LS=LShift RS=C,Mouse3 View=M,V {SHARED} {WALKS} {LOOK}"
        );
        let wheel = format!("A=Space,Enter B=H,Backspace X=R Y=F LB=Tab RB=Mouse1,Mouse5 LT=S RT=W LS=E,G RS=C,Mouse3 View=M,V {SHARED} {DRIVES} {LOOK}");
        let air = format!("A=Enter B=Backspace X=R Y=F LB=Mouse2,Tab RB=Mouse1,Space LT=S RT=W LS=G RS=C,Mouse3 View=M,V {SHARED} {FLIES} {LOOK}");
        let menus = format!(
            "A=Enter,Space B=Backspace,LCtrl X=R Y=F LB=Q,Tab RB=E,Mouse5 LT=Mouse2 RT=Mouse1 LS=LShift RS=C,Mouse3 View=M,V {SHARED} {WALKS} {LOOK}"
        );
        let now = Context::ALL.map(|context| listed(&Bindings::of_base(Base::Pc, context)));
        assert_eq!(now, [&foot, &wheel, &wheel, &air, &foot, &menus].map(String::clone));
        assert_eq!(Bindings::pc(), Bindings::of_base(Base::Pc, Context::OnFoot));
    }

    #[test]
    fn no_key_presses_two_buttons_on_the_keyboards_of_our_languages() {
        let keyboards: [(&str, fn(u16) -> u8); 3] = [("qwerty", qwerty), ("azerty", azerty), ("qwertz", qwertz)];
        for (keyboard, at) in keyboards {
            for base in [Base::Action, Base::Pc] {
                for context in Context::ALL {
                    let keys = Bindings::of_context_given(base, context, true, at);
                    let presses = |vk: u8| Action::PAD.into_iter().filter(|&action| keys.keys(action).contains(&vk)).count();
                    let twice: Vec<u8> = (1..=u8::MAX).filter(|&vk| presses(vk) > 1).collect();
                    let shift_honks = base == Base::Action && matches!(context, Context::Vehicle | Context::Boat);
                    let known: &[u8] = if shift_honks { &[0xA0] } else { &[] };
                    assert_eq!(twice, known, "{keyboard}, {base:?}, {context:?}: {}", listed(&keys));
                }
            }
        }
    }

    #[test]
    fn a_layout_taken_and_left_gives_every_situation_its_keys_back() {
        let (action, pc) = (Layouts::of(Base::Action), Layouts::of(Base::Pc));
        assert_eq!(action.rebased(Base::Action, Base::Pc), pc);
        assert_eq!(pc.rebased(Base::Pc, Base::Action), action);
        let mut mine = action;
        assert!(mine.get_mut(Context::Vehicle).unwrap().read_line("X", "E"));
        assert!(mine.get_mut(Context::Boat).unwrap().read_line("LS", "T"));
        assert!(mine.get_mut(Context::Aircraft).unwrap().read_line("RollLeft", "M"));
        let there = mine.rebased(Base::Action, Base::Pc);
        for (context, action, keys) in [
            (Context::Vehicle, Action::X, [b'E', 0]),
            (Context::Vehicle, Action::LeftStickClick, [b'G', 0]),
            (Context::Boat, Action::LeftStickClick, [b'T', 0]),
            (Context::Aircraft, Action::RollLeft, [b'M', 0]),
            (Context::Aircraft, Action::View, [b'V', 0]),
        ] {
            assert_eq!(there.get(context).unwrap().keys(action), keys, "{context:?}, {}", action.name());
        }
        assert_eq!(there.get(Context::Passenger), pc.get(Context::Passenger));
        assert_eq!(there.rebased(Base::Pc, Base::Action), mine);
        let mut cleared = there;
        cleared.get_mut(Context::Boat).unwrap().clear(Action::View, 0);
        assert_eq!(cleared.rebased(Base::Pc, Base::Action).get(Context::Boat).unwrap().keys(Action::View), [0, b'V']);
    }
}

#[cfg(test)]
mod menu_trigger_tests {
    use super::*;

    const TRIGGERS: [Action; 2] = [Action::LeftTrigger, Action::RightTrigger];

    #[test]
    fn the_triggers_have_a_key_of_the_keyboard_in_the_menus() {
        for base in [Base::Action, Base::Pc] {
            let menus = Bindings::of_context_given(base, Context::Menu, true, qwerty);
            assert_eq!(TRIGGERS.map(|a| menus.keys(a)), [[b'Z', 0x02], [b'X', 0x01]], "{base:?}");
            for trigger in TRIGGERS {
                assert_eq!(menus.holder(menus.keys(trigger)[0], Some((trigger, 0))), None, "{base:?}");
            }
            let on_foot = Bindings::of_context_given(base, Context::OnFoot, true, qwerty);
            assert_eq!(TRIGGERS.map(|a| on_foot.keys(a)), [[0x02, 0], [0x01, 0]], "{base:?}");
        }
    }

    #[test]
    fn a_key_the_player_gave_to_another_button_stays_with_it() {
        let menus = || Bindings::of_context_given(Base::Action, Context::Menu, true, qwerty);
        let mut moved = menus();
        assert!(moved.read_line("Y", "Z"));
        moved.settle_menus(|action| action == Action::Y);
        assert_eq!(TRIGGERS.map(|a| moved.keys(a)), [[0, 0x02], [b'X', 0x01]]);
        let mut both = menus();
        assert!(both.read_line("Y", "Z") && both.read_line("LT", "Z"));
        both.settle_menus(|action| matches!(action, Action::Y | Action::LeftTrigger));
        assert_eq!(both.keys(Action::LeftTrigger), [b'Z', 0]);
    }
}

#[cfg(test)]
mod flight_tests {
    use super::*;

    #[test]
    fn only_an_aircraft_has_yaw_keys_and_its_roll_and_fire_keys_start_unassigned() {
        let flight = [Action::YawLeft, Action::YawRight, Action::RollLeft, Action::RollRight, Action::AircraftFire];
        for context in Context::ALL {
            let keys = Bindings::of_context_with(context, qwerty);
            let flies = context == Context::Aircraft;
            let yaw = if flies { [[b'A', 0], [b'D', 0]] } else { [[0; SLOTS]; 2] };
            assert_eq!([keys.keys(Action::YawLeft), keys.keys(Action::YawRight)], yaw, "{context:?}");
            assert!(flight[2..].iter().all(|&a| keys.keys(a) == [0; SLOTS]), "{context:?}");
            assert!(flight.iter().all(|a| Action::extras(context).contains(a) == flies), "{context:?}");
        }
        let keys = Bindings::of_context_with(Context::Aircraft, qwerty);
        assert_eq!([keys.keys(Action::X), keys.keys(Action::B)], [[b'R', 0], [0x08, 0]]);
    }

    #[test]
    fn no_layout_gives_a_key_to_dlss_5() {
        for layout in [Bindings::classic(), Bindings::action(), Bindings::pc()] {
            assert_eq!(layout.keys(Action::Dlss5), [0, 0]);
        }
        for context in Context::ALL {
            assert_eq!(Bindings::of_context(context).keys(Action::Dlss5), [0, 0], "{context:?}");
            assert_eq!(Action::extras(context).contains(&Action::Dlss5), context == Context::OnFoot, "{context:?}");
        }
    }

    #[test]
    fn focus_has_caps_lock_on_foot_and_leaves_it_to_a_key_already_given() {
        let first = Bindings::default();
        assert_eq!(first.keys(Action::Focus), [0x14, 0]);
        assert_eq!(first.holder(0x14, None), Some((Action::Focus, 0)));
        for context in Context::ALL {
            let on_foot = context == Context::OnFoot;
            let keys = if on_foot { [0x14, 0] } else { [0, 0] };
            assert_eq!(Bindings::of_context(context).keys(Action::Focus), keys, "{context:?}");
            assert_eq!(Action::extras(context).contains(&Action::Focus), on_foot, "{context:?}");
        }
        for taker in ["Y", "Sprint", "FirstPerson", "Dlss5"] {
            let mut keys = first;
            assert!(keys.read_line(taker, "CapsLock"));
            keys.settle();
            assert_eq!(keys.keys(Action::Focus), [0, 0], "{taker}");
            assert_eq!(keys.keys(Action::of_name(taker).unwrap()), [0x14, 0], "{taker}");
        }
        let mut moved = first;
        assert!(moved.read_line("Focus", "T, Mouse5"));
        let classic = Bindings::classic().with_extras_of(&moved);
        assert_eq!(classic.keys(Action::Focus), [b'T', 0x06]);
        moved.clear(Action::Focus, 0);
        moved.clear(Action::Focus, 1);
        assert_eq!(Bindings::classic().with_extras_of(&moved).keys(Action::Focus), [0, 0]);
        moved.reset_action_in(Action::Focus, Base::Action, Context::OnFoot);
        assert_eq!(moved, first);
    }

    #[test]
    fn a_yaw_key_can_share_a_buttons_key_and_the_other_extras_cannot() {
        let mut keys = Bindings::of_context_with(Context::Aircraft, qwerty);
        for (action, value) in [("YawLeft", "Q"), ("RollLeft", "Q, Z"), ("AircraftFire", "F, D"), ("MouseSteer", "Z, D")] {
            assert!(keys.read_line(action, value));
        }
        keys.settle();
        assert_eq!(keys.keys(Action::YawLeft), [b'Q', 0]);
        assert_eq!(keys.keys(Action::MoveLeft), [b'Q', 0x64]);
        assert_eq!(keys.keys(Action::MouseSteer), [b'Z', 0]);
        assert_eq!(keys.keys(Action::RollLeft), [0, 0]);
        assert_eq!(keys.keys(Action::AircraftFire), [0, 0]);
    }
}

#[cfg(test)]
mod key_text_tests {
    use super::*;

    #[test]
    fn every_key_has_a_name_of_its_own_in_every_language() {
        for spoken in lang::Lang::ALL {
            lang::speaking(spoken, || {
                let mut names: Vec<String> = (1..=u8::MAX).filter(|&vk| name(vk).is_some()).map(key_label).collect();
                assert!(names.iter().all(|name| !name.is_empty() && !name.contains(['{', '\u{fffd}'])), "{}: {names:?}", spoken.code());
                let all = names.len();
                names.sort();
                names.dedup();
                assert_eq!(names.len(), all, "{}", spoken.code());
            });
        }
    }

    #[test]
    fn a_key_is_named_by_the_letter_printed_on_it() {
        assert_eq!(['\u{e9}', '\u{df}', '\u{11f}', '\u{457}'].map(capital), ['\u{c9}', '\u{df}', '\u{11e}', '\u{407}']);
    }

    #[test]
    fn a_key_in_hexadecimal_is_its_digits_alone() {
        for (word, vk) in [("0x41", 0x41), (" 0Xa2 ", 0xA2), ("0x0041", 0x41), ("0x0e", WHEEL_UP)] {
            assert_eq!(parse_key(word), Some(vk), "{word}");
        }
        for word in ["0x", "0x+41", "0x+1", "0x-1", "0x 41", "0x4 1", "0x0x41", "0x141", "0x4G", "0x7A", "0xFF"] {
            assert_eq!(parse_key(word), None, "{word}");
        }
        let mut keys = Bindings::default();
        assert!(keys.read_line("X", "0x+47, 0x47"));
        assert_eq!(keys.keys(Action::X), [0, 0x47]);
    }

    #[test]
    fn a_key_is_read_under_its_short_names_too_and_written_under_its_own() {
        for (word, vk, own) in [("MB4", 0x05, "Mouse4"), ("mb5", 0x06, "Mouse5"), ("Bksp", 0x08, "Backspace")] {
            assert_eq!(parse_key(word), Some(vk), "{word}");
            assert_eq!(key_name(vk), own);
        }
        assert_eq!(parse_key("MB6"), None);
    }
}

#[cfg(test)]
mod preset_tests {
    use super::*;

    #[test]
    fn stock_action_is_baseline_and_indica_is_the_explicit_default_layout() {
        let stock = Bindings::default();
        assert_eq!(stock, Bindings::action());
        let indica = Bindings::indica();
        assert_eq!(indica.keys(Action::DpadDown), [0x28, b'Z']);
        assert_eq!(indica.keys(Action::LeftStickClick), [0xA0, 0x14]);
        assert_eq!(indica.keys(Action::RightStickClick), [b'C', 0x14]);
        assert_eq!(indica.keys(Action::Walk), [0xA4, 0]);
        assert_eq!(indica.keys(Action::Sprint), [0, 0]);
        for action in [Action::A, Action::B, Action::X, Action::Y] {
            assert_eq!(indica.keys(action), stock.keys(action), "no A/X/B/Y changes");
        }
        assert_eq!(stock.keys(Action::DpadDown), [0x28, 0]);
        assert_eq!(stock.keys(Action::LeftStickClick), [0xA0, 0]);
        assert_eq!(stock.keys(Action::RightStickClick), [b'C', 0x04]);
        assert_eq!(stock.keys(Action::Walk), [0, 0]);
        for context in [Context::Vehicle, Context::Boat] {
            assert_eq!(Bindings::indica_context(context).keys(Action::RightShoulder), [0x01, 0x51]);
            assert_eq!(Bindings::of_context(context).keys(Action::RightShoulder), [0x01, 0x06]);
        }
        for context in [Context::Aircraft, Context::Passenger, Context::Menu] {
            assert!(Bindings::indica_context(context).same_pad_keys(&Bindings::of_context(context)));
        }
        let default_text = indica.text();
        for line in ["DpadDown = \"Down, Z\"", "LS = \"LShift, CapsLock\"", "RS = \"C, CapsLock\"", "Walk = \"LAlt, \""] {
            assert!(default_text.contains(line), "{line}: {default_text}");
        }
        let modern_text = stock.text();
        for line in ["DpadDown = \"Down, \"", "LS = \"LShift, \"", "RS = \"C, Mouse3\"", "Walk = \", \""] {
            assert!(modern_text.contains(line), "{line}: {modern_text}");
        }
        assert!(!stock.text_for(false).contains("DpadDown = "), "legacy writer does not force signature fields");
        assert!(stock.text_for(true).contains("DpadDown = \"Down, \""));
        assert!(Bindings::of_context(Context::Boat).changed_text_for(Context::Boat, false).is_none());
        assert!(
            Bindings::of_context(Context::Boat)
                .changed_text_for(Context::Boat, true)
                .unwrap()
                .contains("RB = \"Mouse1, Mouse5\"")
        );
        for line in ["DpadDown = \"Down, Z\"", "LS = \"LShift, CapsLock\"", "RS = \"C, CapsLock\"", "Walk = \"LAlt, \""] {
            assert!(indica.text_for(false).contains(line), "fresh Indica default still writes {line}: {}", indica.text_for(false));
        }
        assert!(Bindings::indica_context(Context::Boat).changed_text(Context::Boat).unwrap().contains("RB = \"Mouse1, Q\""));
        assert!(Bindings::of_context(Context::Boat).changed_text(Context::Boat).unwrap().contains("RB = \"Mouse1, Mouse5\""));
    }

    #[test]
    fn reset_restores_indica_defaults() {
        let mut keys = Bindings::indica();
        keys.read_line("DpadDown", "Down");
        keys.read_line("Walk", "");
        keys.reset_action_in(Action::DpadDown, Base::Action, Context::OnFoot);
        assert_eq!(keys.keys(Action::DpadDown), [0x28, b'Z']);
        keys.reset_action_in(Action::LeftStickClick, Base::Action, Context::OnFoot);
        assert_eq!(keys.keys(Action::LeftStickClick), [0xA0, 0x14]);
        keys.reset_action_in(Action::Walk, Base::Action, Context::OnFoot);
        assert_eq!(keys.keys(Action::Walk), [0xA4, 0]);
        keys.reset_in(Base::Action, Context::Vehicle);
        assert_eq!(keys.keys(Action::RightShoulder), [0x01, 0x51]);
        keys.reset_in(Base::Action, Context::OnFoot);
        assert_eq!(keys, Bindings::indica());
    }

    #[test]
    fn reset_keeps_shared_default_keys_and_still_clears_other_holders() {
        let mut keys = Bindings::indica();
        assert!(keys.read_line("X", "G"));
        for action in Action::PAD {
            keys.reset_action_in(action, Base::Action, Context::OnFoot);
        }
        assert_eq!(keys, Bindings::indica());
        assert_eq!(keys.keys(Action::LeftStickClick), [0xA0, 0x14]);
        assert_eq!(keys.keys(Action::RightStickClick), [b'C', 0x14]);

        let mut moved = Bindings::indica();
        assert!(moved.read_line("X", "Down"));
        moved.reset_action_in(Action::DpadDown, Base::Action, Context::OnFoot);
        assert_eq!(moved.keys(Action::DpadDown), [0x28, b'Z']);
        assert_eq!(moved.keys(Action::X), [0, 0], "a holder outside its own default is cleared");
    }

    #[test]
    fn preset_extras_keep_user_extras_and_clean_preset_owned_ones() {
        let mut from = Bindings::indica();
        from.read_line("Walk", "RAlt");
        from.read_line("Sprint", "G");
        from.read_line("SteadyAim", "O");
        from.read_line("RollLeft", "N");
        let indica = Bindings::indica().with_preset_extras_of(&from);
        assert_eq!(indica.keys(Action::Walk), [0xA4, 0], "Walk is owned by the preset");
        assert_eq!(indica.keys(Action::Sprint), [0, 0], "legacy Sprint is cleaned");
        assert_eq!(indica.keys(Action::RollLeft), [0, 0], "legacy flight extras are cleaned");
        assert_eq!(indica.keys(Action::SteadyAim), [b'O', 0], "user extras stay");
        let modern = Bindings::action().with_preset_extras_of(&from);
        assert_eq!(modern.keys(Action::Walk), [0, 0], "Modern clears Walk");
        assert_eq!(modern.keys(Action::Sprint), [0, 0]);
        assert_eq!(modern.keys(Action::SteadyAim), [b'O', 0]);
    }
}
