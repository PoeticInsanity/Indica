// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;

use super::{
    API, Api, Calls, GIVEN_LIMIT, LAST_SLEEP_MODE, LOW_LATENCY_ON, Mode, XELL_ROLE, resolve_mode, sl_policy, sleep_guard,
    through_streamline,
};
use crate::presentation::framegen::{dlssfg, xefg};

static XELL: Api = Api { device: 0, calls: Calls::Xell };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Role {
    Unused,
    Told,
    Drives,
}

impl Role {
    pub(super) fn given() -> Role {
        match XELL_ROLE.load(Relaxed) {
            1 => Role::Told,
            2 => Role::Drives,
            _ => Role::Unused,
        }
    }
}

struct Xess {
    live: bool,
    asked: bool,
    makes_frames: bool,
}

fn role_beside_the_card(card_is_intel: bool, xess: &Xess, xell_held_the_ticks: bool) -> Role {
    if card_is_intel || !xess.live {
        Role::Unused
    } else if xess.makes_frames {
        Role::Drives
    } else if xess.asked && !xell_held_the_ticks {
        Role::Told
    } else {
        Role::Unused
    }
}

fn card_beside_xess() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = sleep_guard::on_by(std::env::var("COROQ_XESS_CARD_LATENCY").ok().as_deref());
        tracing::info!(
            on,
            "low latency: while XeSS makes no frame, {} (COROQ_XESS_CARD_LATENCY)",
            if on { "the card's own one works" } else { "Xe Low Latency stays, though it lowers nothing on this card then" }
        );
        on
    })
}

fn xell_alone() -> bool {
    intel() || !card_beside_xess()
}

pub(super) fn xess_wants_low_latency() -> bool {
    xefg::live() && if xell_alone() { xefg::generates() } else { xefg::makes_frames() }
}

pub(super) fn intel() -> bool {
    static INTEL: OnceLock<bool> = OnceLock::new();
    if let Some(intel) = INTEL.get() {
        return *intel;
    }
    let Some(vendor) = crate::host::made_vendor() else { return false };
    *INTEL.get_or_init(|| vendor == crate::host::vendor_profile::INTEL)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub(super) mode: u8,
    pub(super) limit_us: u32,
    pub(super) xell: Role,
}

impl Plan {
    pub(super) fn now() -> Plan {
        #[cfg(test)]
        if xefg::XELL_SLEEPS_MS_FOR_TEST.load(Relaxed) > 0 {
            return Plan { mode: Mode::On as u8, limit_us: 0, xell: Role::Drives };
        }
        let live = xefg::live();
        let makes_frames = xefg::makes_frames() || live && xell_alone();
        let xess = Xess { live, asked: dlssfg::requested_now(), makes_frames };
        let xell = role_beside_the_card(intel(), &xess, sleep_guard::XELL.tripped());
        let mode = resolve_mode(xell);
        let through_streamline = xell != Role::Drives && through_streamline();
        let limit_us = if through_streamline { sl_policy::limit_now(mode != Mode::Off as u8) } else { 0 };
        Plan { mode, limit_us, xell }
    }

    pub(super) fn given() -> Plan {
        Plan { mode: LAST_SLEEP_MODE.load(Relaxed), limit_us: GIVEN_LIMIT.load(Relaxed), xell: Role::given() }
    }

    pub(super) fn same_driver(self, other: Plan) -> bool {
        let driver = |plan: Plan| (plan.mode, plan.limit_us, plan.xell == Role::Drives);
        driver(self) == driver(other)
    }

    pub(super) fn for_the_card(self, given: Plan, card_is_on: bool) -> Option<u8> {
        match (given.xell == Role::Drives, self.xell == Role::Drives) {
            (_, false) => Some(self.mode),
            (false, true) => card_is_on.then_some(Mode::Off as u8),
            (true, true) => None,
        }
    }
}

pub(super) fn driving() -> Option<&'static Api> {
    if Role::given() == Role::Drives { Some(&XELL) } else { API.get()?.as_ref().ok() }
}

#[derive(Clone, Copy)]
pub(super) struct Paths {
    pub(super) driver: Option<&'static Api>,
    pub(super) told: Option<&'static Api>,
}

impl Paths {
    pub(super) fn given() -> Paths {
        Paths {
            driver: driving().filter(|_| LOW_LATENCY_ON.load(Relaxed)),
            told: (Role::given() == Role::Told).then_some(&XELL),
        }
    }

    pub(super) fn any(self) -> bool {
        self.driver.is_some() || self.told.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(card_is_intel: bool, live: bool, asked: bool, makes_frames: bool) -> Role {
        role_beside_the_card(card_is_intel, &Xess { live, asked, makes_frames }, false)
    }

    #[test]
    fn xe_low_latency_drives_only_while_xess_makes_frames() {
        assert_eq!(role(false, true, true, true), Role::Drives);
        assert_eq!(role(false, true, true, false), Role::Told);
        assert_eq!(role(false, true, false, false), Role::Unused);
        assert_eq!(role(false, false, true, false), Role::Unused);
        assert_eq!(role(false, false, false, false), Role::Unused);
    }

    #[test]
    fn on_an_intel_card_it_is_the_card_s_own_and_never_takes_another_place() {
        for (live, asked, makes_frames) in
            [(true, true, true), (true, true, false), (true, false, false), (false, true, false), (false, false, false)]
        {
            assert_eq!(role(true, live, asked, makes_frames), Role::Unused);
        }
    }

    #[test]
    fn once_it_held_the_ticks_it_is_told_nothing_more() {
        let xess = |makes_frames| Xess { live: true, asked: true, makes_frames };
        assert_eq!(role_beside_the_card(false, &xess(false), true), Role::Unused);
        assert_eq!(role_beside_the_card(false, &xess(true), true), Role::Drives);
    }

    #[test]
    fn one_and_only_one_drives_through_every_change() {
        let (off, on, boost) = (Mode::Off as u8, Mode::On as u8, Mode::Boost as u8);
        let mut given = Plan { mode: u8::MAX, limit_us: 0, xell: Role::Unused };
        let (mut active, mut card, mut calls) = (false, off, 0);
        for (mode, xell) in [
            (on, Role::Unused),
            (on, Role::Told),
            (on, Role::Drives),
            (on, Role::Told),
            (boost, Role::Told),
            (on, Role::Drives),
            (on, Role::Drives),
            (off, Role::Told),
            (on, Role::Drives),
            (off, Role::Unused),
            (boost, Role::Unused),
        ] {
            let wanted = Plan { mode, limit_us: 0, xell };
            if !wanted.same_driver(given) {
                if let Some(mode) = wanted.for_the_card(given, active) {
                    (card, active, calls) = (mode, mode != off, calls + 1);
                }
                active = if xell == Role::Drives { mode != off } else { active };
            }
            given = wanted;
            let drivers = u32::from(card != off) + u32::from(active && xell == Role::Drives);
            assert_eq!(drivers, u32::from(mode != off), "{wanted:?}");
            assert!(xell == Role::Drives || card == mode, "{wanted:?}");
        }
        assert_eq!(calls, 8);
    }

    #[test]
    fn being_told_changes_no_driver_and_taking_over_does() {
        let plan = |mode, xell| Plan { mode, limit_us: 0, xell };
        assert!(plan(1, Role::Unused).same_driver(plan(1, Role::Told)));
        assert!(!plan(1, Role::Told).same_driver(plan(1, Role::Drives)));
        assert!(!plan(1, Role::Drives).same_driver(plan(1, Role::Unused)));
        assert!(!plan(1, Role::Told).same_driver(plan(2, Role::Told)));
    }
}
