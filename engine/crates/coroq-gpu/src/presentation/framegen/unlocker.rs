// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

use crate::presentation::framewarp;

pub const VERSION: &str = "1.7.3";

pub const MOST_GENERATED: u32 = 5;

static SETTING: AtomicU8 = AtomicU8::new(0);

pub fn set_setting(on: Option<bool>) {
    SETTING.store(
        match on {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        },
        Relaxed,
    );
}

pub fn setting() -> bool {
    SETTING.load(Relaxed) != 2
}

pub fn setting_given() -> Option<bool> {
    match SETTING.load(Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub loaded: bool,
    pub reason_id: &'static str,
    pub reason: String,
    pub tier: &'static str,
}

static OUTCOME: OnceLock<Outcome> = OnceLock::new();

pub fn set_outcome(outcome: Outcome) {
    let _ = OUTCOME.set(outcome);
}

pub fn outcome() -> Option<&'static Outcome> {
    OUTCOME.get()
}

pub fn loaded() -> bool {
    OUTCOME.get().is_some_and(|o| o.loaded)
}

pub fn ceiling() -> u32 {
    match OUTCOME.get() {
        Some(o) if o.loaded && o.tier == "rtx40" => MOST_GENERATED,
        _ => 0,
    }
}

pub fn lifted(ngx: u32) -> u32 {
    ngx.max(ceiling())
}

pub fn lifts(ngx: u32) -> bool {
    ceiling() > ngx
}

pub fn family() -> &'static str {
    super::offer::tier().word()
}

pub fn report_line() -> String {
    let unlocker = match OUTCOME.get() {
        Some(o) if o.loaded => format!("loaded: MFG Unlocker {VERSION} (unofficial) on this {} ({})", o.tier, o.reason_id),
        Some(o) => format!("not loaded ({}): {}", o.reason_id, o.reason),
        None => "not decided (the run stopped before NGX was made ready)".to_owned(),
    };
    match route() {
        Some(r) if r.state != RouteState::Off => format!("{unlocker}; {}", r.line()),
        _ => unlocker,
    }
}

static ROUTE_SETTING: AtomicU8 = AtomicU8::new(0);

pub fn set_route_setting(on: Option<bool>) {
    ROUTE_SETTING.store(
        match on {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        },
        Relaxed,
    );
}

pub fn route_setting() -> bool {
    route_setting_of(ROUTE_SETTING.load(Relaxed), route_default())
}

fn route_setting_of(setting: u8, default: bool) -> bool {
    match setting {
        1 => true,
        2 => false,
        _ => default,
    }
}

pub fn route_default() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| route_mfg_by(std::env::var("COROQ_DLSS_ROUTE_DEFAULT").ok().as_deref()))
}

pub fn route_fallback() -> Option<&'static str> {
    static CAUSE: OnceLock<Option<&'static str>> = OnceLock::new();
    *CAUSE.get_or_init(|| fallback_of(std::env::var("COROQ_DLSS_ROUTE_FALLBACK").ok().as_deref()))
}

fn fallback_of(value: Option<&str>) -> Option<&'static str> {
    match value.map(str::trim) {
        Some("before_world") => Some("before_world"),
        Some("entering_world") => Some("entering_world"),
        _ => None,
    }
}

pub const ROUTE_MOST: u32 = 3;

pub const ROUTE_MOST_BEFORE: u32 = 1;

pub fn route_mfg() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| route_mfg_by(std::env::var("COROQ_DLSS_ROUTE_MFG").ok().as_deref()))
}

fn route_mfg_by(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

static NATIVE_MOST: AtomicU32 = AtomicU32::new(0);

pub fn route_native() -> bool {
    NATIVE_MOST.load(Relaxed) != 0
}

pub fn route_ceiling() -> u32 {
    ceiling_of(NATIVE_MOST.load(Relaxed), route_mfg())
}

fn ceiling_of(native_most: u32, mfg: bool) -> u32 {
    match native_most {
        0 if mfg => ROUTE_MOST,
        0 => ROUTE_MOST_BEFORE,
        most => most,
    }
}

static ROUTE_SAID: AtomicU32 = AtomicU32::new(0);

pub(crate) fn set_route_said(most: u32) -> bool {
    most != 0 && ROUTE_SAID.swap(most, Relaxed) != most
}

pub fn route_said() -> Option<u32> {
    Some(ROUTE_SAID.load(Relaxed)).filter(|&n| n != 0)
}

pub fn route_most() -> u32 {
    route_most_of(route_ceiling(), route_said())
}

fn route_most_of(ceiling: u32, said: Option<u32>) -> u32 {
    said.unwrap_or(ceiling).min(ceiling).max(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteState {
    Off,
    Taken,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub state: RouteState,
    pub reason_id: &'static str,
    pub reason: String,
    pub tier: &'static str,
    pub native: bool,
    pub sl_result: Option<i32>,
    pub step: Option<Step>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    NoInterposer,
    Signature,
    Load,
    SlInit,
    Adapter,
    SupportedDlssg,
    SupportedReflex,
    SupportedPcl,
    SetDevice,
    DeviceProxy,
    NativeQueue,
    SwapChain,
}

impl Step {
    pub const ALL: [Step; 12] = [
        Step::NoInterposer,
        Step::Signature,
        Step::Load,
        Step::SlInit,
        Step::Adapter,
        Step::SupportedDlssg,
        Step::SupportedReflex,
        Step::SupportedPcl,
        Step::SetDevice,
        Step::DeviceProxy,
        Step::NativeQueue,
        Step::SwapChain,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Step::NoInterposer => "no_interposer",
            Step::Signature => "signature",
            Step::Load => "load",
            Step::SlInit => "slinit",
            Step::Adapter => "adapter",
            Step::SupportedDlssg => "supported_dlssg",
            Step::SupportedReflex => "supported_reflex",
            Step::SupportedPcl => "supported_pcl",
            Step::SetDevice => "set_device",
            Step::DeviceProxy => "device_proxy",
            Step::NativeQueue => "native_queue",
            Step::SwapChain => "swap_chain",
        }
    }

    pub fn files(self) -> bool {
        matches!(self, Step::NoInterposer | Step::Signature | Step::Load)
    }
}

pub fn drives_no_display(adapters: &[([u8; 8], u32)], device: [u8; 8]) -> bool {
    let own = adapters.iter().find(|(luid, _)| *luid == device).map(|&(_, outputs)| outputs);
    own == Some(0) && adapters.iter().any(|&(luid, outputs)| luid != device && outputs > 0)
}

pub(crate) fn count_wired(adapters: &mut [([u8; 8], u32)], wired: &[[u8; 8]]) {
    if !adapters.iter().any(|(luid, _)| wired.contains(luid)) {
        return;
    }
    for (luid, outputs) in adapters {
        *outputs = wired.iter().filter(|card| *card == luid).count() as u32;
    }
}

static DISPLAY_ELSEWHERE: AtomicU8 = AtomicU8::new(0);

pub(crate) fn set_display_elsewhere(elsewhere: bool) {
    DISPLAY_ELSEWHERE.store(if elsewhere { 2 } else { 1 }, Relaxed);
}

pub fn display_elsewhere() -> Option<bool> {
    match DISPLAY_ELSEWHERE.load(Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

pub const SL_RESULTS: std::ops::RangeInclusive<i32> = 1..=39;

fn streamline_code(reason_id: &str, code: Option<i32>) -> Option<i32> {
    code.filter(|c| {
        SL_RESULTS.contains(c) && matches!(reason_id, "streamline_refused" | "streamline_gave_up")
    })
}

impl Route {
    fn native_most(&self) -> u32 {
        match self.tier {
            _ if !self.native => 0,
            "rtx50" => MOST_GENERATED,
            _ => 1,
        }
    }

    fn fail(&mut self, reason_id: &'static str, reason: String, sl_result: Option<i32>, step: Option<Step>) {
        self.state = if self.native && step.is_some() { RouteState::Off } else { RouteState::Failed };
        self.reason_id = reason_id;
        self.reason = reason;
        self.sl_result = streamline_code(reason_id, sl_result);
        self.step = step;
    }

    pub fn on_demand(&self) -> bool {
        self.state == RouteState::Off
            && !self.native
            && matches!(self.reason_id, "fg_off_at_start" | "fsr_chosen" | "frame_warp")
    }

    pub fn streamline_code(&self) -> Option<i32> {
        if self.state != RouteState::Failed {
            return None;
        }
        streamline_code(self.reason_id, self.sl_result)
    }

    pub fn step_word(&self) -> Option<&'static str> {
        self.refused_at().map(Step::word)
    }

    pub fn refused_at(&self) -> Option<Step> {
        self.step.filter(|_| self.state == RouteState::Failed && self.reason_id == "streamline_refused")
    }

    fn native_line(&self) -> String {
        let (tier, reason_id, reason) = (self.tier, self.reason_id, &self.reason);
        match self.state {
            RouteState::Taken => format!(
                "DLSS frame generation through Streamline on this {tier}: taken, up to {}x as Streamline says of the card: \
                 {reason}",
                self.native_most() + 1
            ),
            RouteState::Off => format!(
                "DLSS frame generation through Streamline on this {tier}: not taken ({reason_id}), the engine presents the \
                 generated pictures itself: {reason}"
            ),
            RouteState::Failed => format!(
                "DLSS frame generation through Streamline on this {tier}: given up for this run ({reason_id}): {reason}"
            ),
        }
    }

    pub fn line(&self) -> String {
        if self.native {
            return self.native_line();
        }
        match self.state {
            RouteState::Off => format!("DLSS frame generation on an RTX 20 or 30: off ({}): {}", self.reason_id, self.reason),
            RouteState::Taken => format!(
                "DLSS frame generation on an RTX 20 or 30 (unofficial, experimental): taken on this {} ({}), through \
                 Streamline, up to {}x within what Streamline says of the card (COROQ_DLSS_ROUTE_MFG)",
                self.tier,
                self.reason_id,
                route_ceiling() + 1
            ),
            RouteState::Failed => match self.step_word() {
                Some(step) => format!(
                    "DLSS frame generation on an RTX 20 or 30: let go for this run ({}, at {step}): {}",
                    self.reason_id, self.reason
                ),
                None => {
                    format!("DLSS frame generation on an RTX 20 or 30: let go for this run ({}): {}", self.reason_id, self.reason)
                }
            },
        }
    }
}

static ROUTE: Mutex<Option<Route>> = Mutex::new(None);

static ROUTE_STATE: AtomicU8 = AtomicU8::new(0);

fn state_number(state: RouteState) -> u8 {
    match state {
        RouteState::Off => 0,
        RouteState::Taken => 1,
        RouteState::Failed => 2,
    }
}

fn route_held() -> std::sync::MutexGuard<'static, Option<Route>> {
    ROUTE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_route(route: Route) {
    tracing::info!("{}", route.line());
    NATIVE_MOST.store(route.native_most(), Relaxed);
    ROUTE_STATE.store(state_number(route.state), Relaxed);
    *route_held() = Some(route);
}

pub fn route_state() -> RouteState {
    match ROUTE_STATE.load(Relaxed) {
        1 => RouteState::Taken,
        2 => RouteState::Failed,
        _ => RouteState::Off,
    }
}

pub fn route() -> Option<Route> {
    route_held().clone()
}

pub fn route_taken() -> bool {
    route_state() == RouteState::Taken
}

pub fn route_on_demand() -> bool {
    !framewarp::setting() && route_held().as_ref().is_some_and(Route::on_demand)
}

pub fn route_waits_for_warp() -> bool {
    framewarp::setting() && route_held().as_ref().is_some_and(Route::on_demand)
}

pub fn route_failed(reason_id: &'static str, reason: String, sl_result: Option<i32>) {
    fail(reason_id, reason, sl_result, None);
}

pub fn route_refused(step: Step, reason: String, sl_result: Option<i32>) {
    fail("streamline_refused", reason, sl_result, Some(step));
}

fn fail(reason_id: &'static str, reason: String, sl_result: Option<i32>, step: Option<Step>) {
    let mut held = route_held();
    let Some(route) = held.as_mut().filter(|r| r.state == RouteState::Taken) else { return };
    route.fail(reason_id, reason, sl_result, step);
    ROUTE_STATE.store(state_number(route.state), Relaxed);
    if route.state == RouteState::Off {
        tracing::warn!("{}", route.line());
    } else {
        tracing::warn!("{}; FSR frame generation stays offered", route.line());
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    pub driver: Option<(String, String)>,
    pub windows: Option<(String, String)>,
}

static NEEDS: OnceLock<Needs> = OnceLock::new();

pub(crate) fn set_streamline_needs(needs: Needs) {
    let _ = NEEDS.set(needs);
}

pub fn streamline_needs() -> Option<&'static Needs> {
    NEEDS.get()
}

pub fn route_let_go(reason_id: &'static str, why: String) {
    super::streamline::let_go(reason_id, why);
}

pub fn host_device_made() -> bool {
    crate::host::made().is_some()
}

pub fn family_before_device() -> &'static str {
    super::offer::tier_before_device().word()
}

pub fn opened_card_let_go() {
    crate::host::adapter::let_go();
}

#[cfg(test)]
mod tests {
    use super::{
        MOST_GENERATED, ROUTE_MOST, ROUTE_MOST_BEFORE, Route, RouteState, Step, ceiling_of, count_wired, drives_no_display,
    };

    #[test]
    fn a_hybrid_pcs_display_counts_on_the_card_it_is_wired_to() {
        const FAST: [u8; 8] = [1, 0, 0, 0, 0, 0, 0, 0];
        const SMALL: [u8; 8] = [2, 0, 0, 0, 0, 0, 0, 0];
        const VIRTUAL: [u8; 8] = [3, 0, 0, 0, 0, 0, 0, 0];
        let elsewhere = |outputs: [u32; 2], wired: &[[u8; 8]]| {
            let mut adapters = [(FAST, outputs[0]), (SMALL, outputs[1])];
            count_wired(&mut adapters, wired);
            drives_no_display(&adapters, FAST)
        };
        assert!(elsewhere([1, 0], &[SMALL]));
        assert!(elsewhere([0, 1], &[SMALL]));
        assert!(!elsewhere([0, 2], &[SMALL, FAST]));
        assert!(!elsewhere([1, 0], &[FAST]));
        assert!(!elsewhere([1, 0], &[]));
        assert!(!elsewhere([1, 0], &[VIRTUAL]));
        assert!(elsewhere([0, 1], &[]));
    }

    fn route(state: RouteState, reason_id: &'static str) -> Route {
        Route { state, reason_id, reason: String::new(), tier: "rtx30", native: false, sl_result: None, step: None }
    }

    fn native(tier: &'static str) -> Route {
        Route { tier, native: true, ..route(RouteState::Taken, "on") }
    }

    #[test]
    fn only_a_start_that_did_not_ask_for_it_leaves_the_route_to_the_next_one() {
        for reason_id in ["fg_off_at_start", "fsr_chosen", "frame_warp"] {
            assert!(route(RouteState::Off, reason_id).on_demand(), "{reason_id}");
            assert!(!route(RouteState::Taken, reason_id).on_demand());
            assert!(!route(RouteState::Failed, reason_id).on_demand());
        }
        for reason_id in [
            "off_by_player",
            "off_by_env",
            "off_after_failed_start",
            "too_late",
            "no_target",
            "xess_chosen",
            "third_party_ngx",
        ] {
            assert!(!route(RouteState::Off, reason_id).on_demand(), "{reason_id}");
        }
    }

    #[test]
    fn a_native_route_goes_as_far_as_its_card() {
        assert_eq!(native("rtx50").native_most(), MOST_GENERATED);
        assert_eq!(native("rtx40").native_most(), 1);
        assert_eq!(route(RouteState::Taken, "on").native_most(), 0);
        assert_eq!(ceiling_of(MOST_GENERATED, false), MOST_GENERATED);
        assert_eq!(ceiling_of(1, true), 1);
        assert_eq!(ceiling_of(0, true), ROUTE_MOST);
        assert_eq!(ceiling_of(0, false), ROUTE_MOST_BEFORE);
    }

    #[test]
    fn a_native_route_refused_at_the_start_leaves_dlss_to_the_engine() {
        let mut refused = native("rtx50");
        refused.fail("streamline_refused", "no swap chain".into(), Some(2), Some(Step::SwapChain));
        assert_eq!((refused.state, refused.on_demand()), (RouteState::Off, false));
        assert!(refused.line().contains("the engine presents") && refused.line().contains("no swap chain"));

        let mut given_up = native("rtx50");
        given_up.fail("streamline_gave_up", "three strikes".into(), None, None);
        assert_eq!(given_up.state, RouteState::Failed);
        assert!(given_up.line().contains("given up for this run"));

        let mut unlocked = route(RouteState::Taken, "on");
        unlocked.fail("streamline_refused", String::new(), Some(2), Some(Step::SwapChain));
        assert_eq!((unlocked.state, unlocked.streamline_code()), (RouteState::Failed, Some(2)));
        assert_eq!(unlocked.refused_at(), Some(Step::SwapChain));
    }

    #[test]
    fn a_native_route_is_never_left_to_the_next_start() {
        for reason_id in ["fg_off_at_start", "fsr_chosen", "frame_warp"] {
            assert!(!Route { state: RouteState::Off, reason_id, ..native("rtx50") }.on_demand(), "{reason_id}");
        }
    }
}
