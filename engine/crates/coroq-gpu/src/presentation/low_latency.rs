// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use super::reflex::{self, Mode};
use crate::diag::turns::Turns;
use crate::host::vendor_profile::{self, AMD, INTEL, Lever, NVIDIA};

pub const ONE_ROW: &str = "COROQ_LATENCY_ONE_ROW";
pub const ANTI_LAG: &str = "COROQ_ANTILAG2";
pub const XELL: &str = "COROQ_XELL";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Reflex,
    AntiLag,
    Xell,
}

impl Row {
    pub fn of_vendor(vendor: u32) -> Option<Self> {
        match vendor {
            NVIDIA => Some(Self::Reflex),
            AMD => Some(Self::AntiLag),
            INTEL => Some(Self::Xell),
            _ => None,
        }
    }

    fn vendor(self) -> u32 {
        match self {
            Self::Reflex => NVIDIA,
            Self::AntiLag => AMD,
            Self::Xell => INTEL,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Reflex => "panel.reflex",
            Self::AntiLag => "menu.antilag",
            Self::Xell => "menu.xell",
        }
    }

    pub fn help_key(self) -> &'static str {
        match self {
            Self::Reflex => "panel.help.reflex",
            Self::AntiLag => "menu.antilag.help",
            Self::Xell => "menu.xell.help",
        }
    }

    pub fn boost(self) -> bool {
        self == Self::Reflex
    }

    pub fn own_switch(self) -> Option<&'static str> {
        match self {
            Self::Reflex => None,
            Self::AntiLag => Some(ANTI_LAG),
            Self::Xell => Some(XELL),
        }
    }
}

pub fn one_row() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| one_row_by(std::env::var(ONE_ROW).ok().as_deref()))
}

pub fn one_row_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub fn row() -> Option<Row> {
    Row::of_vendor(crate::host::made_vendor()?)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unarmed {
    Switched(&'static str),
    OnRequest(&'static str),
}

static REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn set_requested(on: bool) {
    REQUESTED.store(on, Relaxed);
}

pub fn armed_by(
    row: Row,
    own: Option<&str>,
    requested: bool,
    profile: Option<&str>,
    vendor: u32,
) -> Result<(), Unarmed> {
    let Some(switch) = row.own_switch() else {
        return Ok(());
    };
    if Row::of_vendor(vendor) != Some(row) {
        return Err(Unarmed::OnRequest(switch));
    }
    match vendor_profile::asked(own) {
        Some(true) => Ok(()),
        Some(false) => Err(Unarmed::Switched(switch)),
        None if requested => Ok(()),
        None => match vendor_profile::state(Lever::VendorLatency, profile, vendor) {
            Some(true) => Ok(()),
            _ => Err(Unarmed::OnRequest(switch)),
        },
    }
}

fn armed_now(row: Row, vendor: u32, requested: bool) -> Result<(), Unarmed> {
    let own = row.own_switch().and_then(|s| std::env::var(s).ok());
    let profile = std::env::var(Lever::VendorLatency.switch()).ok();
    armed_by(row, own.as_deref(), requested, profile.as_deref(), vendor)
}

fn requested() -> bool {
    REQUESTED.load(Relaxed)
}

fn xess_generates() -> bool {
    use super::framegen::xefg;
    xefg::chosen() || xefg::asked()
}

pub fn anti_lag_armed() -> Result<(), Unarmed> {
    static ARMED: OnceLock<Result<(), Unarmed>> = OnceLock::new();
    *ARMED.get_or_init(|| armed_now(Row::AntiLag, crate::host::vendor(), requested()))
}

pub fn xell_armed() -> Result<(), Unarmed> {
    static ARMED: OnceLock<Result<(), Unarmed>> = OnceLock::new();
    *ARMED.get_or_init(|| {
        if one_row() {
            armed_now(Row::Xell, crate::host::vendor(), requested() || xess_generates())
        } else {
            Err(Unarmed::Switched(ONE_ROW))
        }
    })
}

pub fn xell_unavailable() -> Option<&'static str> {
    super::framegen::xefg::low_latency::unavailable()
}

static LEVEL: AtomicU8 = AtomicU8::new(Mode::On as u8);

pub fn set_level(level: Mode) {
    LEVEL.store(level as u8, Relaxed);
    reflex::set(if own_stands_in() { Mode::Off } else { level });
}

fn asked() -> bool {
    LEVEL.load(Relaxed) != Mode::Off as u8
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum OwnWait {
    Never,
    Generating,
    Always,
}

const WITH_FRAMES: &str = "frames";

fn own_wait_by(value: Option<&str>, vendor: u32) -> OwnWait {
    if value.is_some_and(|v| v.trim().eq_ignore_ascii_case(WITH_FRAMES)) {
        return OwnWait::Generating;
    }
    match vendor_profile::state(Lever::TickPace, value, vendor) {
        Some(false) => OwnWait::Never,
        Some(true) => OwnWait::Always,
        None => OwnWait::Generating,
    }
}

fn own_wait_on(vendor: u32) -> OwnWait {
    own_wait_by(std::env::var(Lever::TickPace.switch()).ok().as_deref(), vendor)
}

fn own_wait_of(row: Row) -> OwnWait {
    static OF: OnceLock<[OwnWait; 3]> = OnceLock::new();
    OF.get_or_init(|| [Row::Reflex, Row::AntiLag, Row::Xell].map(|row| own_wait_on(row.vendor())))[row as usize]
}

pub fn own_wait_beside(row: Row) -> bool {
    own_wait_of(row) == OwnWait::Always
}

pub fn own_wait_with_frames(row: Row) -> bool {
    own_wait_of(row) != OwnWait::Never
}

pub(super) fn own_wait() -> OwnWait {
    static OWN: OnceLock<OwnWait> = OnceLock::new();
    *OWN.get_or_init(|| own_wait_on(vendor_profile::vendor()))
}

fn own_waits(own: OwnWait, asked: bool, generating: bool, maker: bool) -> bool {
    !maker
        && match own {
            OwnWait::Never => false,
            OwnWait::Generating => generating,
            OwnWait::Always => asked || generating,
        }
}

pub(super) fn own_takes_over() -> bool {
    own_wait() == OwnWait::Always && super::lead::own_turn() && !crate::host::held_by_the_screen()
}

const ALONE: &str = "COROQ_FG_WAIT_ALONE";

fn alone_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) fn own_alone_with_frames() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(ALONE);
    let asked = *ASKED.get_or_init(|| {
        let on = alone_by(std::env::var(ALONE).ok().as_deref());
        tracing::info!(
            on,
            "low latency: while the layer generates frames, the engine's own wait takes the place of the driver's sleep \
             too (COROQ_FG_WAIT_ALONE=0: both, as before)"
        );
        on
    });
    asked && TURNS.on() && own_takes_over()
}

pub(super) fn own_at_work() -> bool {
    let left_to_it = asked() && reflex::leaves_the_wait();
    let added = if asked() && !left_to_it {
        super::lead::layer_generates() || beside_xell()
    } else {
        super::lead::images_added()
    };
    super::lead::own_turn() && own_waits(own_wait(), left_to_it, added, maker_at_work())
}

pub(super) fn may_hold_a_tick() -> bool {
    super::lead::own_turn() && own_waits(OwnWait::Always, asked(), super::lead::layer_generates(), maker_at_work())
}

pub fn own_held_on() -> bool {
    own_waits(own_wait(), false, super::lead::layer_generates(), maker_at_work())
}

pub fn maker_switched(row: Row) -> Option<(&'static str, bool)> {
    let read = |switch: &'static str| {
        let value = std::env::var(switch).ok();
        vendor_profile::asked(value.as_deref()).map(|on| (switch, on))
    };
    read(row.own_switch()?).or_else(|| read(Lever::VendorLatency.switch()).filter(|&(_, on)| on))
}

fn maker_chosen() -> bool {
    static CHOSEN: OnceLock<bool> = OnceLock::new();
    *CHOSEN.get_or_init(|| {
        let vendor = vendor_profile::vendor();
        Row::of_vendor(vendor).is_some_and(|row| armed_now(row, vendor, requested()).is_ok())
    })
}

fn own_stands_in() -> bool {
    own_wait() == OwnWait::Always && one_row() && !maker_chosen()
}

fn maker_at_work() -> bool {
    reflex::sleeps_through_xell() && !beside_xell() || super::antilag::last_accepted() == Some(true)
}

const BESIDE_XELL: &str = "COROQ_XEFG_MIDDLE_WAIT";
const AFTER_XELL: &str = "COROQ_XEFG_MIDDLE_ONE_WAIT";

#[cfg(test)]
pub(super) static XESS_SERVES_THE_MIDDLE_FOR_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn xess_serves_the_middle() -> bool {
    #[cfg(test)]
    if XESS_SERVES_THE_MIDDLE_FOR_TEST.load(Relaxed) {
        return true;
    }
    super::framegen::xefg::serves_the_middle()
}

fn beside_xell() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(BESIDE_XELL);
    let asked = *ASKED.get_or_init(|| {
        let on = alone_by(std::env::var(BESIDE_XELL).ok().as_deref());
        tracing::info!(
            on,
            "low latency: with an image between two of the title's and XeSS that makes frames, the engine's own wait works beside \
             Xe Low Latency, which does not count that image ({BESIDE_XELL}=0: Xe Low Latency alone)"
        );
        on
    });
    asked && TURNS.on() && reflex::sleeps_through_xell() && super::middle_image::running().is_some() && xess_serves_the_middle()
}

pub(super) fn waits_after_xell() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    static TURNS: Turns = Turns::of(AFTER_XELL);
    let asked = *ASKED.get_or_init(|| alone_by(std::env::var(AFTER_XELL).ok().as_deref()));
    let after = asked && TURNS.on() && beside_xell();
    if after {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                "low latency: beside Xe Low Latency, its sleep before a game tick comes first and the engine's own wait takes what \
                 is left of the time; after that wait, its sleep would make the tick late ({AFTER_XELL}=0: as it was)"
            );
        });
    }
    after
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    Maker(Row),
    Coroq,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InUse {
    pub by: By,
    pub boost: bool,
}

impl InUse {
    pub fn name(self) -> &'static str {
        match self.by {
            By::Maker(Row::Reflex) if self.boost => "Reflex Boost",
            By::Maker(Row::Reflex) => "Reflex",
            By::Maker(Row::AntiLag) => "Anti-Lag 2",
            By::Maker(Row::Xell) => "XeLL",
            By::Coroq => "Indica",
        }
    }
}

pub fn in_use() -> Option<InUse> {
    in_use_of(
        reflex::xell_in_effect(),
        super::antilag::last_accepted() == Some(true),
        reflex::in_effect(),
        own_at_work(),
        super::lead::layer_generates(),
    )
}

fn in_use_of(xell: Option<Mode>, anti_lag: bool, reflex: Option<Mode>, own: bool, generating: bool) -> Option<InUse> {
    let on = |row: Row, mode: Option<Mode>| {
        mode.filter(|&mode| mode != Mode::Off).map(|mode| InUse { by: By::Maker(row), boost: mode == Mode::Boost && row.boost() })
    };
    let ours = |waits: bool| waits.then_some(InUse { by: By::Coroq, boost: false });
    on(Row::Xell, xell)
        .or_else(|| anti_lag.then_some(InUse { by: By::Maker(Row::AntiLag), boost: false }))
        .or_else(|| ours(own && generating))
        .or_else(|| on(Row::Reflex, reflex))
        .or_else(|| ours(own))
}

pub fn assignment(why: Unarmed) -> String {
    match why {
        Unarmed::Switched(switch) => format!("{switch}=0"),
        Unarmed::OnRequest(switch) => format!("{switch}=1"),
    }
}

pub fn level(row: Row, mode: u8) -> u8 {
    if mode >= 2 && !row.boost() {
        1
    } else {
        mode.min(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_in_use_is_named_and_xe_low_latency_comes_first() {
        let name = |xell, anti_lag, reflex| in_use_of(xell, anti_lag, reflex, false, true).map(InUse::name);
        assert_eq!(name(None, false, Some(Mode::On)), Some("Reflex"));
        assert_eq!(name(None, false, Some(Mode::Boost)), Some("Reflex Boost"));
        assert_eq!(name(None, true, None), Some("Anti-Lag 2"));
        assert_eq!(name(Some(Mode::On), false, None), Some("XeLL"));
        assert_eq!(name(Some(Mode::Boost), true, Some(Mode::On)), Some("XeLL"));
        assert_eq!(name(Some(Mode::Off), true, None), Some("Anti-Lag 2"));
        for off in [None, Some(Mode::Off)] {
            assert_eq!(name(off, false, off), None);
        }
        for generating in [false, true] {
            let ours = |xell, anti_lag, reflex| in_use_of(xell, anti_lag, reflex, true, generating).map(InUse::name);
            assert_eq!(ours(None, false, None), Some("Indica"));
            assert_eq!(ours(Some(Mode::Off), false, Some(Mode::Off)), Some("Indica"));
            assert_eq!(ours(None, true, None), Some("Anti-Lag 2"));
            assert_eq!(ours(Some(Mode::On), false, None), Some("XeLL"));
            assert_eq!(ours(None, false, Some(Mode::On)), Some(if generating { "Indica" } else { "Reflex" }));
        }
    }

    #[test]
    fn the_engines_own_wait_comes_with_generated_frames_and_on_nvidia_cards_without_them_unless_it_is_said_otherwise() {
        use OwnWait::{Always, Generating, Never};
        for (vendor, unsaid) in [(NVIDIA, Always), (AMD, Generating), (INTEL, Generating), (0, Generating)] {
            assert_eq!(
                [None, Some("auto"), Some("0"), Some(" 1 "), Some(" Frames ")].map(|value| own_wait_by(value, vendor)),
                [unsaid, unsaid, Never, Always, Generating],
                "{vendor:#06x}"
            );
        }
    }

    #[test]
    fn the_engines_own_wait_follows_the_generated_frames_then_the_level() {
        let waits = |own| [(false, false), (false, true), (true, false), (true, true)].map(|(asked, generating)| own_waits(own, asked, generating, false));
        assert_eq!(waits(OwnWait::Never), [false; 4]);
        assert_eq!(waits(OwnWait::Generating), [false, true, false, true]);
        assert_eq!(waits(OwnWait::Always), [false, true, true, true]);
        for own in [OwnWait::Never, OwnWait::Generating, OwnWait::Always] {
            for (asked, generating) in [(false, false), (false, true), (true, false), (true, true)] {
                assert!(!own_waits(own, asked, generating, true), "{own:?} beside the maker's, asked {asked}, generating {generating}");
            }
        }
    }

    const CHOSEN: &str = "COROQ_TEST_LATENCY_CHOSEN";

    #[test]
    fn the_engines_own_wait_stands_in_unless_the_makers_low_latency_was_chosen() {
        if let Ok(chosen) = std::env::var(CHOSEN) {
            set_requested(chosen == "maker");
            let given = [Mode::Off, Mode::On, Mode::Boost].map(|level| {
                set_level(level);
                assert_eq!(asked(), level != Mode::Off);
                reflex::requested()
            });
            let beside = [Row::AntiLag, Row::Xell].into_iter().filter(|&row| own_wait_beside(row)).count();
            println!("low latency: own {:?}, in {beside} menus, given to the maker {given:?}", own_wait());
            return;
        }
        let after = |card: &str, chosen: &str, set: &[(&str, &str)]| {
            let test = format!("{}::the_engines_own_wait_stands_in_unless_the_makers_low_latency_was_chosen", module_path!());
            let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
                .args(["--exact", test.split_once("::").expect("a module").1, "--nocapture", "--test-threads=1"])
                .envs([(CHOSEN, chosen), ("COROQ_HOST_DEVICE", "0"), ("COROQ_VENDOR_AS", card)])
                .envs(set.iter().copied())
                .output()
                .expect("the test in a process of its own");
            let said = String::from_utf8_lossy(&output.stdout).into_owned();
            assert!(output.status.success(), "{said}\n{}", String::from_utf8_lossy(&output.stderr));
            said.lines().find_map(|line| Some(line.split_once("low latency: ")?.1.to_owned())).expect("what was given")
        };
        let own = ("COROQ_TICK_PACE", "1");
        let alone = "own Always, in 2 menus, given to the maker [Off, Off, Off]";
        let follows = "own Always, in 2 menus, given to the maker [Off, On, Boost]";
        let stands_in = "own Always, in 0 menus, given to the maker [Off, On, Boost]";
        let generating = "own Generating, in 0 menus, given to the maker [Off, On, Boost]";
        let never = "own Never, in 0 menus, given to the maker [Off, On, Boost]";
        for (card, switch) in [("amd", ANTI_LAG), ("intel", XELL)] {
            assert_eq!(after(card, "maker", &[]), generating, "{card}");
            assert_eq!(after(card, "", &[]), generating, "{card}");
            assert_eq!(after(card, "", &[("COROQ_TICK_PACE", "0")]), never, "{card}");
            assert_eq!(after(card, "", &[own]), alone, "{card}");
            assert_eq!(after(card, "maker", &[own]), follows, "{card}");
            assert_eq!(after(card, "", &[own, (switch, "1")]), follows, "{card}");
            assert_eq!(after(card, "maker", &[own, (switch, "0")]), alone, "{card}");
            assert_eq!(after(card, "", &[own, (ONE_ROW, "0")]), follows, "{card}");
        }
        assert_eq!(after("nvidia", "", &[own]), follows);
        assert_eq!(after("nvidia", "", &[]), stands_in);
        assert_eq!(after("nvidia", "", &[("COROQ_TICK_PACE", "frames")]), generating);
        assert_eq!(after("nvidia", "", &[("COROQ_TICK_PACE", "0")]), never);
    }

    #[test]
    fn only_reflex_has_a_boost() {
        assert_eq!([Row::Reflex, Row::AntiLag, Row::Xell].map(|row| level(row, 2)), [2, 1, 1]);
        assert_eq!([Row::Reflex, Row::AntiLag, Row::Xell].map(|row| level(row, 1)), [1; 3]);
        assert_eq!(level(Row::Xell, 0), 0);
    }
}
