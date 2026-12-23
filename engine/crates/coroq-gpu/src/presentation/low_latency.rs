// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use super::reflex::{self, Mode};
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

pub(super) fn asked() -> bool {
    LEVEL.load(Relaxed) != Mode::Off as u8
}

fn own_wait_by(value: Option<&str>, vendor: u32) -> bool {
    vendor_profile::state(Lever::TickPace, value, vendor) == Some(true)
}

fn own_wait_on(vendor: u32) -> bool {
    own_wait_by(std::env::var(Lever::TickPace.switch()).ok().as_deref(), vendor)
}

pub fn own_wait_beside(row: Row) -> bool {
    static BESIDE: OnceLock<[bool; 3]> = OnceLock::new();
    BESIDE.get_or_init(|| [Row::Reflex, Row::AntiLag, Row::Xell].map(|row| own_wait_on(row.vendor())))[row as usize]
}

pub(super) fn own_wait() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| own_wait_on(vendor_profile::vendor()))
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
    own_wait() && one_row() && !maker_chosen()
}

pub(super) fn maker_at_work() -> bool {
    reflex::sleeps_through_xell() || super::antilag::last_accepted() == Some(true)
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
            By::Coroq => "Coroq",
        }
    }
}

pub fn in_use() -> Option<InUse> {
    let own = own_wait() && asked();
    in_use_of(reflex::xell_in_effect(), super::antilag::last_accepted() == Some(true), reflex::in_effect(), own)
}

fn in_use_of(xell: Option<Mode>, anti_lag: bool, reflex: Option<Mode>, own: bool) -> Option<InUse> {
    let on = |row: Row, mode: Option<Mode>| {
        mode.filter(|&mode| mode != Mode::Off).map(|mode| InUse { by: By::Maker(row), boost: mode == Mode::Boost && row.boost() })
    };
    on(Row::Xell, xell)
        .or_else(|| anti_lag.then_some(InUse { by: By::Maker(Row::AntiLag), boost: false }))
        .or_else(|| on(Row::Reflex, reflex))
        .or_else(|| own.then_some(InUse { by: By::Coroq, boost: false }))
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
        let name = |xell, anti_lag, reflex| in_use_of(xell, anti_lag, reflex, false).map(InUse::name);
        assert_eq!(name(None, false, Some(Mode::On)), Some("Reflex"));
        assert_eq!(name(None, false, Some(Mode::Boost)), Some("Reflex Boost"));
        assert_eq!(name(None, true, None), Some("Anti-Lag 2"));
        assert_eq!(name(Some(Mode::On), false, None), Some("XeLL"));
        assert_eq!(name(Some(Mode::Boost), true, Some(Mode::On)), Some("XeLL"));
        assert_eq!(name(Some(Mode::Off), true, None), Some("Anti-Lag 2"));
        for off in [None, Some(Mode::Off)] {
            assert_eq!(name(off, false, off), None);
        }
        let ours = |xell, anti_lag, reflex| in_use_of(xell, anti_lag, reflex, true).map(InUse::name);
        assert_eq!(ours(None, false, None), Some("Coroq"));
        assert_eq!(ours(Some(Mode::Off), false, Some(Mode::Off)), Some("Coroq"));
        assert_eq!(ours(None, true, None), Some("Anti-Lag 2"));
        assert_eq!(ours(Some(Mode::On), false, None), Some("XeLL"));
        assert_eq!(ours(None, false, Some(Mode::On)), Some("Reflex"));
    }

    #[test]
    fn the_engines_own_wait_is_off_on_every_card_until_it_is_asked() {
        for vendor in [NVIDIA, AMD, INTEL, 0] {
            assert_eq!([None, Some("0"), Some(" 1 ")].map(|value| own_wait_by(value, vendor)), [false, false, true], "{vendor:#06x}");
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
            println!("low latency: own {}, given to the maker {given:?}", own_wait());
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
        let (alone, follows) = ("own true, given to the maker [Off, Off, Off]", "own true, given to the maker [Off, On, Boost]");
        for (card, switch) in [("amd", ANTI_LAG), ("intel", XELL)] {
            assert_eq!(after(card, "maker", &[]), "own false, given to the maker [Off, On, Boost]", "{card}");
            assert_eq!(after(card, "", &[own]), alone, "{card}");
            assert_eq!(after(card, "maker", &[own]), follows, "{card}");
            assert_eq!(after(card, "", &[own, (switch, "1")]), follows, "{card}");
            assert_eq!(after(card, "maker", &[own, (switch, "0")]), alone, "{card}");
            assert_eq!(after(card, "", &[own, (ONE_ROW, "0")]), follows, "{card}");
        }
        assert_eq!(after("nvidia", "", &[own]), follows);
    }

    #[test]
    fn only_reflex_has_a_boost() {
        assert_eq!([Row::Reflex, Row::AntiLag, Row::Xell].map(|row| level(row, 2)), [2, 1, 1]);
        assert_eq!([Row::Reflex, Row::AntiLag, Row::Xell].map(|row| level(row, 1)), [1; 3]);
        assert_eq!(level(Row::Xell, 0), 0);
    }
}
