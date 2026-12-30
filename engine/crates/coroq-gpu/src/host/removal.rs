// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::flights::{FlightReport, line_snapshot, oldest, say_reports};
use super::objects::DROP_COUNTS;
use super::submit::{FINISHED, STARTED};

mod breadcrumbs;
mod pictures;
mod traced;
pub(crate) use traced::ended_well;

static RECENT_ACTIONS: Mutex<std::collections::VecDeque<(u64, u32, String)>> = Mutex::new(std::collections::VecDeque::new());
const RECENT_ACTIONS_CAP: usize = 96;

pub(crate) fn thread_id() -> u32 {
    unsafe { windows::Win32::System::Threading::GetCurrentThreadId() }
}

pub(crate) fn trail(what: impl FnOnce() -> String) {
    let entry = (now_us(), thread_id(), what());
    let mut trail = RECENT_ACTIONS.lock().unwrap_or_else(|e| e.into_inner());
    if trail.len() >= RECENT_ACTIONS_CAP {
        trail.pop_front();
    }
    trail.push_back(entry);
}

static SUBMITTER_STATE: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

pub(super) fn submitting(phase: u64, lists: usize) {
    SUBMITTER_STATE[1].store(lists as u64, Ordering::Relaxed);
    SUBMITTER_STATE[2].store(now_us(), Ordering::Relaxed);
    SUBMITTER_STATE[0].store(phase, Ordering::Release);
}

pub(crate) fn submitting_phase() -> (u64, u64) {
    let phase = SUBMITTER_STATE[0].load(Ordering::Acquire);
    (phase, now_us().saturating_sub(SUBMITTER_STATE[2].load(Ordering::Relaxed)) / 1000)
}

#[cfg(test)]
pub(crate) fn submitting_for_test(phase: u64) {
    submitting(phase, 0);
}

pub(crate) fn submitting_now() -> String {
    let phase = match SUBMITTER_STATE[0].load(Ordering::Relaxed) {
        0 => "between submissions",
        1 => "preparing a submission",
        2 => "waiting for the card to run a submission",
        _ => "copying back what a submission wrote",
    };
    format!(
        "the submitting thread is {phase} (of {} lists) for {:.1} ms",
        SUBMITTER_STATE[1].load(Ordering::Relaxed),
        now_us().saturating_sub(SUBMITTER_STATE[2].load(Ordering::Relaxed)) as f64 / 1000.0
    )
}

fn startup_note(
    ready: bool,
    scene: bool,
    counts: (u64, u64),
    compiled: u64,
    lag: Option<bool>,
) -> String {
    let (made, total) = counts;
    let lag = match lag {
        Some(true) => "on",
        Some(false) => "off",
        None => "unknown",
    };
    format!(
        "startup ready={ready} scene={scene} pipelines={made}/{total} compiled={compiled} anti_lag={lag}"
    )
}

pub(crate) fn try_snapshot<T, U>(lock: &Mutex<T>, copy: impl FnOnce(&T) -> U) -> Option<U> {
    let guard = lock.try_lock().ok()?;
    Some(copy(&guard))
}

pub(crate) fn removal_context() -> String {
    use std::fmt::Write;
    let now = now_us();
    let ms = |at: u64| now.saturating_sub(at) as f64 / 1000.0;
    let phase = SUBMITTER_STATE[0].load(Ordering::Relaxed);
    let open = STARTED.load(Ordering::Relaxed).saturating_sub(FINISHED.load(Ordering::Relaxed));
    let card = match (phase, open) {
        (2, _) => String::new(),
        (_, 0) => " (nothing of ours was running on the card)".to_owned(),
        (_, n) => format!(" ({n} submissions started and not finished)"),
    };
    let phase = match phase {
        0 => "between submissions",
        1 => "preparing a submission",
        2 => "waiting for the card to run a submission",
        _ => "copying back what a submission wrote",
    };
    let mut text = format!(
        "the submitting thread was {phase}{card}, of {} lists, for {:.1} ms; {}; objects let go at once {}, after a running submission {} and after the title lists open when they went {}; submissions started {} finished {}",
        SUBMITTER_STATE[1].load(Ordering::Relaxed),
        ms(SUBMITTER_STATE[2].load(Ordering::Relaxed)),
        crate::pipeline::removal_note(),
        DROP_COUNTS[0].load(Ordering::Relaxed),
        DROP_COUNTS[1].load(Ordering::Relaxed),
        DROP_COUNTS[2].load(Ordering::Relaxed),
        STARTED.load(Ordering::Relaxed),
        FINISHED.load(Ordering::Relaxed),
    );
    super::submit_check::append_to(&mut text);
    super::list_fence::append_to(&mut text);
    let _ = write!(text, "; {}", pictures::told());
    if let Some(note) = crate::presentation::antilag::diagnostic() {
        let _ = write!(text, "; {note}");
    }
    if std::env::var("COROQ_REMOVAL_STATE")
        .ok()
        .is_none_or(|v| v.trim() != "0")
    {
        let note = startup_note(
            crate::pipeline::launch_prepared(),
            crate::diag::capture::world_shown(),
            crate::pipeline::splash_counts(),
            crate::pipeline::compiled_total(),
            crate::presentation::antilag::last_accepted(),
        );
        let _ = write!(text, "; {note}");
    }
    let Some(trail) = try_snapshot(&RECENT_ACTIONS, Clone::clone) else {
        text.push_str("; action trail unavailable");
        return text;
    };
    let _ = write!(text, "; the last {} things done, newest last:", trail.len());
    for (at, thread, what) in trail.iter() {
        let _ = write!(text, "\n  {:.1} ms before, thread {thread}: {what}", ms(*at));
    }
    text
}

pub(crate) fn log_removal_context() {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SAID.swap(true, Ordering::Relaxed) {
        return;
    }
    if !super::fence_state::declared() {
        leave_dred_mark();
    }
    super::batch_lifetime::report(super::batch_lifetime::Event::Loss);
    super::removal_watch::at_removal();
    tracing::error!(target: "coroq_gpu::host", "device removal: {}", removal_context());
    if let Some(text) = super::queue_trail::report() {
        for line in cut_lines("device removal: queue trail: ", &text) {
            tracing::error!(target: "coroq_gpu::host", "{line}");
        }
    }
    match line_snapshot(0) {
        Some(reports) => {
            oldest::keep(oldest::Seen::AtLoss, &reports);
            if !reports.is_empty() {
                say_reports(&reports, "in the line at the removal", true);
            }
        }
        None => oldest::not_read(),
    }
}

pub(super) fn removal_reason(
    status: windows::core::Result<()>,
    code: windows::core::HRESULT,
) -> Option<windows::core::Error> {
    status.err().or_else(|| card_gone(code).then(|| windows::core::Error::from_hresult(code)))
}

pub(super) fn card_gone(code: windows::core::HRESULT) -> bool {
    matches!(
        code,
        DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_HUNG | DXGI_ERROR_DEVICE_RESET | DXGI_ERROR_DRIVER_INTERNAL_ERROR
    )
}

pub(super) fn publish_dred(data: &str) {
    for line in cut_lines("device removal: DRED", data) {
        tracing::error!(target: "coroq_gpu::host", "{line}");
    }
}

pub(super) fn removed_text(code: u32, message: &str, what: &str) -> String {
    match removal_name(code) {
        Some(name) => format!("device removed: {name} ({code:#010X}), {message}; {what}"),
        None => format!("device removed: {code:#010X}, {message}; {what}"),
    }
}

pub(super) fn reason_with_pass(message: &str, pass: Option<&str>) -> String {
    match pass {
        Some(pass) => format!("{message}; {pass}"),
        None => message.to_owned(),
    }
}

fn removal_name(code: u32) -> Option<&'static str> {
    match code {
        0x887A_0001 => Some("DXGI_ERROR_INVALID_CALL"),
        0x887A_0005 => Some("DXGI_ERROR_DEVICE_REMOVED"),
        0x887A_0006 => Some("DXGI_ERROR_DEVICE_HUNG"),
        0x887A_0007 => Some("DXGI_ERROR_DEVICE_RESET"),
        0x887A_0020 => Some("DXGI_ERROR_DRIVER_INTERNAL_ERROR"),
        0x8007_000E => Some("E_OUTOFMEMORY"),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct After {
    just_before: bool,
    traced: bool,
    rests: traced::Ours,
}

static AFTER: OnceLock<After> = OnceLock::new();

static FLOW_GAVE_WAY: AtomicBool = AtomicBool::new(false);

static SHADERS_GAVE_WAY: AtomicBool = AtomicBool::new(false);

fn after(lost: Option<&traced::Lost>, by_itself: bool) -> After {
    let Some(lost) = lost else { return After { just_before: false, traced: false, rests: traced::Ours::NOTHING } };
    let just_before = lost.just_before();
    let rests = match (by_itself, just_before) {
        (true, _) => traced::Ours::ALL,
        (false, true) => lost.ours(),
        (false, false) => traced::Ours::NOTHING,
    };
    After { just_before, traced: by_itself, rests }
}

pub(crate) fn dred_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let lost = traced::begin();
        let now = *AFTER.get_or_init(|| after(lost.as_ref(), traced::by_itself()));
        let trouble = trouble_before(lost, crate::diag::unclean_end::before());
        let after = now.traced;
        let asked = std::env::var_os("COROQ_D3D12_DRED");
        let by_card = dred_by_card(super::vendor_profile::vendor());
        let value = asked.as_deref().map(|v| v.to_str().unwrap_or(""));
        let on = dred_rule(value, after || by_card);
        match (&trouble, &asked) {
            (Some(why), None) if after => tracing::info!(
                target: "coroq_gpu::host",
                "DRED on for this session: {why}; the breadcrumbs and the faulting address go into the report if the \
                 card is lost (COROQ_D3D12_DRED=0 keeps it off; COROQ_DRED_SESSIONS: in how many sessions at most, not \
                 set: in none by itself; COROQ_DRED_LEAST_MINUTES: until one of 20 min or more ends well, 0 for one as \
                 long as the one that lost the card)"
            ),
            (_, None) if by_card => tracing::info!(
                target: "coroq_gpu::host",
                "DRED on for this session: the card's vendor profile asks for it; the breadcrumbs and \
                 the faulting address go into the report if the card is lost \
                 (COROQ_D3D12_DRED=0 keeps it off)"
            ),
            (Some(why), None) => tracing::info!(
                target: "coroq_gpu::host",
                "DRED off: {why}, and only the player turns it on, in the launcher, for one session \
                 (COROQ_D3D12_DRED=1; COROQ_DRED_SESSIONS=3: by itself in three sessions at most after a lost card)"
            ),
            (Some(why), Some(_)) => tracing::info!(
                target: "coroq_gpu::host",
                "DRED {} by COROQ_D3D12_DRED; {why}",
                if on { "on" } else { "off" }
            ),
            (None, Some(_)) => tracing::info!(target: "coroq_gpu::host", "DRED {} by COROQ_D3D12_DRED", if on { "on" } else { "off" }),
            (None, None) => {}
        }
        if now.rests != traced::Ours::NOTHING {
            tracing::info!(
                target: "coroq_gpu::host",
                coroq_flow_on_auto = now.rests.flow,
                our_shaders = now.rests.shaders,
                "after the lost card, what may have done it rests in this session"
            );
        }
        TRACED.store(on, Ordering::Relaxed);
        on
    })
}

fn trouble_before(lost: Option<traced::Lost>, unclean: bool) -> Option<String> {
    match lost {
        Some(lost) => Some(lost.why()),
        None => unclean.then(|| "the session before ended without its clean exit".to_owned()),
    }
}

pub(crate) fn dred_by_card(vendor: u32) -> bool {
    use super::vendor_profile::Lever;
    let asked = std::env::var(Lever::ArcDred.switch()).ok().filter(|v| !v.trim().is_empty());
    let again = || super::arc::traces::again(vendor).then(|| "1".to_owned());
    dred_by_profile(vendor, asked.or_else(again).as_deref())
}

fn dred_by_profile(vendor: u32, arc: Option<&str>) -> bool {
    use super::vendor_profile::{Lever, Setting, default_for, state};
    default_for(Lever::Dred, vendor) == Setting::On
        || state(Lever::ArcDred, arc, vendor) == Some(true)
}

fn dred_rule(asked: Option<&str>, trouble: bool) -> bool {
    match asked {
        Some(v) => v.trim() != "0",
        None => trouble,
    }
}

fn page_faults_rule(asked: Option<&str>, dred: bool) -> bool {
    match asked.map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => dred,
    }
}

static TRACED: AtomicBool = AtomicBool::new(false);

fn after_a_loss() -> After {
    dred_on();
    *AFTER.get().expect("set with DRED")
}

pub(crate) fn lost_before() -> bool {
    after_a_loss().just_before
}

pub(crate) fn traced_after_a_loss() -> bool {
    after_a_loss().traced
}

pub(crate) fn flow_rests() -> bool {
    after_a_loss().rests.flow
}

pub(crate) fn our_shaders_rest() -> bool {
    after_a_loss().rests.shaders
}

pub(crate) fn flow_gave_way() {
    FLOW_GAVE_WAY.store(true, Ordering::Relaxed);
}

pub(crate) fn our_shaders_gave_way() {
    SHADERS_GAVE_WAY.store(true, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slower {
    Traced,
    AfterALoss { flow: bool, shaders: bool },
}

impl Slower {
    pub(crate) fn without_flow(self) -> Self {
        match self {
            Slower::AfterALoss { flow: true, .. } => Slower::AfterALoss { flow: false, shaders: false },
            _ => self,
        }
    }
}

pub fn traced_now() -> bool {
    TRACED.load(Ordering::Relaxed) || crate::diag::gpu_markers::known_on()
}

pub fn gave_way_to_a_loss() -> (bool, bool) {
    (FLOW_GAVE_WAY.load(Ordering::Relaxed), SHADERS_GAVE_WAY.load(Ordering::Relaxed))
}

pub(crate) fn slower() -> Option<Slower> {
    match (traced_now(), gave_way_to_a_loss()) {
        (true, _) => Some(Slower::Traced),
        (false, (false, false)) => None,
        (false, (flow, shaders)) => Some(Slower::AfterALoss { flow, shaders }),
    }
}

pub(crate) fn page_faults_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = std::env::var("COROQ_D3D12_DRED_PAGE_FAULTS").ok();
        let on = page_faults_rule(asked.as_deref(), dred_on());
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "DRED page faults: a lost card's report names the faulting address and the allocations under it, with the \
             breadcrumbs: with COROQ_D3D12_DRED=1, or in the sessions of COROQ_DRED_SESSIONS after a lost card \
             (COROQ_D3D12_DRED_PAGE_FAULTS=1: in every session, =0: never)"
        );
        on
    })
}

pub(super) fn leave_dred_mark() {
    crate::submission::indirect::numbers::the_card_is_lost();
    crate::presentation::upscale::int8::card_lost();
    crate::presentation::middle_image::card_lost();
    crate::presentation::framegen::losses::card_lost();
    crate::presentation::picture_looks::card_lost();
    if let Some(dir) = traced::folder() {
        traced::leave(dir, ours_at_loss);
    }
    if let Some(dir) = coroq_base::logging::log_dir() {
        super::arc::traces::after_a_loss(dir, super::vendor_profile::vendor());
        super::arc::early::after_a_loss(dir);
        crate::memory::alias_pool::tiles::lost::after_a_loss(dir);
    }
}

const NOT_SEEN: u8 = 0;

const OTHERS_ALONE: u8 = 1;

const OURS_TOO: u8 = 2;

static AT_LOSS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(NOT_SEEN);

fn runs_ours(flights: &[FlightReport]) -> bool {
    let ours = crate::pipeline::host::HostPipeline::by_hand_in_use();
    !ours.is_empty() && oldest::may_run_one_of(flights, &ours)
}

pub(super) fn seen_at_loss(flights: &[FlightReport]) {
    if !flights.is_empty() {
        AT_LOSS.fetch_max(if runs_ours(flights) { OURS_TOO } else { OTHERS_ALONE }, Ordering::Relaxed);
    }
}

fn of_ours(shaders: bool) -> traced::Ours {
    if lost_before() {
        return traced::Ours::ALL;
    }
    traced::Ours { flow: crate::presentation::middle_image::ran_lately(), shaders }
}

fn ours_at_loss() -> traced::Ours {
    match line_snapshot(0) {
        Some(flights) => seen_at_loss(&flights),
        None => AT_LOSS.store(OURS_TOO, Ordering::Relaxed),
    }
    let any = !crate::pipeline::host::HostPipeline::by_hand_in_use().is_empty();
    of_ours(any && AT_LOSS.load(Ordering::Relaxed) != OTHERS_ALONE)
}

const STANDING_SAID: usize = 2;

const NOT_SENT_SAID: u32 = 4;

fn not_shown_to_stand(stood_ms: u64, why: &str) {
    static SAID: AtomicU32 = AtomicU32::new(0);
    if SAID.fetch_add(1, Ordering::Relaxed) >= NOT_SENT_SAID {
        return;
    }
    let (made, lined) = super::issue::call_counts();
    tracing::warn!(
        target: "coroq_gpu::host",
        stood_ms,
        calls_left = lined.saturating_sub(made),
        "a wait for the card goes on, and nothing shows that the card has the work: {why}; coroq-card-calls is the thread \
         that gives it"
    );
    coroq_base::logging::flush();
}

pub(crate) fn card_stands(stood_ms: u64) -> bool {
    if super::fence_state::lost() {
        return true;
    }
    let mut flights = line_snapshot(0).unwrap_or_default();
    let why = flights.first().map_or_else(|| Some("no work was seen in flight".to_owned()), |oldest| oldest.not_sent());
    if let Some(why) = why {
        not_shown_to_stand(stood_ms, &why);
        return false;
    }
    oldest::keep(oldest::Seen::Standing, &flights);
    if let Some(dir) = traced::folder() {
        traced::leave_standing(dir, of_ours(runs_ours(&flights)));
    }
    tracing::warn!(
        target: "coroq_gpu::host",
        stood_ms,
        "the card stands: a work sent to it has not ended; the programs of the two oldest follow, and unless it goes on, \
         the next session is told of it (COROQ_CARD_STANDS_S: said after so many seconds, 0 never)"
    );
    flights.truncate(STANDING_SAID);
    say_reports(&flights, "in the line while the card stands", false);
    let told = [
        ("the pictures: ", Some(pictures::told())),
        ("the image in the middle: ", super::middle::stands_at()),
        ("queue trail: ", super::queue_trail::report()),
        ("GPU markers: ", crate::diag::gpu_markers::told()),
    ];
    for (what, text) in told {
        for line in text.iter().flat_map(|text| cut_lines(&format!("the card stands: {what}"), text)) {
            tracing::warn!(target: "coroq_gpu::host", "{line}");
        }
    }
    coroq_base::logging::flush();
    true
}

pub(crate) fn card_goes_on(stood_ms: u64) {
    if super::fence_state::lost() {
        return;
    }
    if let Some(reason) = made().and_then(|host| super::fence_state::removed_reason(&host.device)) {
        tracing::warn!(
            target: "coroq_gpu::host",
            stood_ms,
            "the wait for the card that stands ended because the card is lost ({}): the next session is told of it",
            reason.message().trim()
        );
        return;
    }
    if let Some(dir) = traced::folder() {
        traced::forget_standing(dir);
    }
    tracing::warn!(target: "coroq_gpu::host", stood_ms, "the card goes on: the work that had not ended has");
}

impl Host {
    pub(super) fn removal_data(&self, runs: &[&HostList], scope: mesh_trail::Scope<'_>) -> String {
        let mut sections = Vec::new();
        let mut meshes = mesh_trail::enabled().then(mesh_trail::Report::default);
        let mut text = String::new();
        if let Some(state) = super::dred::device_state(&self.device) {
            let state = format!("Windows says of the card: {state}");
            text.push_str(&format!("; {state}"));
            sections.push(state);
        }
        text.push_str(&self.findings(runs, &mut sections, meshes.as_mut()));
        oldest::placed(|index| scope.location(index));
        if let Some(meshes) = meshes {
            meshes.append(runs, scope, &mut sections);
        }
        if let Some(markers) = crate::diag::gpu_markers::report() {
            text.push_str("; ");
            text.push_str(&markers);
            sections.push(markers);
        }
        for section in &sections {
            say_after_removal(cut_lines("DRED: ", section));
        }
        text
    }

    fn findings(
        &self,
        runs: &[&HostList],
        sections: &mut Vec<String>,
        mut meshes: Option<&mut mesh_trail::Report>,
    ) -> String {
        let Ok(dred) = self.device.cast::<ID3D12DeviceRemovedExtendedData1>() else {
            return if dred_on() || page_faults_on() {
                "; no device-removed data from this D3D12"
            } else {
                "; GPU diagnostics off (COROQ_D3D12_DRED=1 enables DRED)"
            }
            .to_owned();
        };
        let mut text = String::new();
        let mut fault_va = None;
        let mut indirect = indirect::enabled().then(|| indirect::Report::new(runs.len()));
        unsafe {
            let mut fault = dred.GetPageFaultAllocationOutput1();
            let mut crumbs = dred.GetAutoBreadcrumbsOutput();
            let has_fault = fault.as_ref().is_ok_and(|f| f.PageFaultVA != 0);
            let has_lists = crumbs.as_ref().is_ok_and(|c| !c.pHeadAutoBreadcrumbNode.is_null());
            if (dred_on() || page_faults_on()) && !has_fault && !has_lists {
                std::thread::sleep(std::time::Duration::from_millis(25));
                fault = dred.GetPageFaultAllocationOutput1();
                crumbs = dred.GetAutoBreadcrumbsOutput();
                text.push_str("; DRED retried after empty initial results");
            }
            if let Ok(fault) = fault
                && fault.PageFaultVA != 0
            {
                let va = super::arc::commands::canonical_va(fault.PageFaultVA);
                fault_va = Some(va);
                text.push_str(&format!("; page fault at {va:#x}"));
                sections.push(format!("page fault at {va:#x}"));
                for (what, head) in [
                    ("inside", fault.pHeadExistingAllocationNode),
                    ("inside freed", fault.pHeadRecentFreedAllocationNode),
                ] {
                    let mut names = Vec::new();
                    let mut node = head;
                    while let Some(n) = node.as_ref()
                        && names.len() < 8
                    {
                        let name = if n.ObjectNameW.is_null() {
                            "unnamed".to_owned()
                        } else {
                            n.ObjectNameW.to_string().unwrap_or_default()
                        };
                        names.push(format!("{name} (type {})", n.AllocationType.0));
                        node = n.pNext;
                    }
                    if !names.is_empty() {
                        text.push_str(&format!("; {what} {names:?}"));
                        if let Some(s) = sections.last_mut() {
                            s.push_str(&format!("; {what} {names:?}"));
                        }
                    }
                }
                let near = crate::memory::shadow::near(va) + &crate::submission::descriptor::host::near_heaps(va);
                text.push_str(&near);
                if let Some(s) = sections.last_mut() {
                    s.push_str(&near);
                }
            }
            let crumbs = match crumbs {
                Ok(crumbs) => crumbs,
                Err(e) => {
                    let none = if dred_on() {
                        format!("no breadcrumbs ({e})")
                    } else {
                        "no breadcrumbs (on where the player asks for them in the launcher, or with COROQ_D3D12_DRED=1)".to_owned()
                    };
                    text.push_str(&format!("; {none}"));
                    sections.push(none);
                    return text;
                }
            };
            text.push_str(&self.lists_left(crumbs.pHeadAutoBreadcrumbNode, runs, fault_va, sections, meshes.as_deref_mut(), indirect.as_mut()));
        }
        if let Some(report) = indirect {
            report.append(runs, fault_va, sections);
        }
        text
    }

    pub(super) unsafe fn lists_left(
        &self,
        mut node: *const D3D12_AUTO_BREADCRUMB_NODE,
        runs: &[&HostList],
        fault_va: Option<u64>,
        sections: &mut Vec<String>,
        mut meshes: Option<&mut mesh_trail::Report>,
        mut indirect: Option<&mut indirect::Report>,
    ) -> String {
        let mut text = String::new();
        unsafe {
            let mut lists = Vec::new();
            let mut stopped = Vec::new();
            let mut mesh = super::mesh_lifetime::Report::new(self);
            while let Some(p) = node.as_ref() {
                let done = p.pLastBreadcrumbValue.as_ref().copied().unwrap_or(0);
                let ours = p.pCommandList.as_ref().map(|l| l.as_raw() as usize);
                if let Some(report) = &mut mesh {
                    report.observe(ours);
                }
                let index = runs.iter().position(|r| Some(r.list.breadcrumb_id()) == ours);
                if let Some(meshes) = meshes.as_deref_mut() {
                    let history = if done > 0
                        && done < p.BreadcrumbCount
                        && !p.pCommandHistory.is_null()
                    {
                        std::slice::from_raw_parts(p.pCommandHistory, p.BreadcrumbCount as usize)
                    } else {
                        &[]
                    };
                    meshes.record(ours, done as usize, history, fault_va);
                }
                let queue = p.pCommandQueue.as_ref().map_or("no queue", |q| super::queue_trail::queue_of(self, q).name());
                let list = breadcrumbs::Traced { done, of: p.BreadcrumbCount, index, queue };
                lists.push(list);
                if list.stands() != breadcrumbs::Stands::Done && !p.pCommandHistory.is_null() {
                    stopped.push((list, p));
                }
                if let Some(report) = indirect.as_deref_mut() {
                    let history = if done > 0
                        && done < p.BreadcrumbCount
                        && !p.pCommandHistory.is_null()
                    {
                        std::slice::from_raw_parts(p.pCommandHistory, p.BreadcrumbCount as usize)
                    } else {
                        &[]
                    };
                    report.record(index, done as usize, history);
                }
                node = p.pNext;
            }
            let counted = breadcrumbs::counted(&lists);
            text.push_str(&format!("; {counted}"));
            sections.push(counted);
            stopped.sort_by_key(|(list, _)| list.turn());
            let mut first = true;
            for (list, p) in stopped {
                let done = list.done as usize;
                let history = std::slice::from_raw_parts(p.pCommandHistory, p.BreadcrumbCount as usize);
                let named = p.pCommandListDebugNameW;
                let named = (!named.is_null()).then(|| named.to_string().unwrap_or_default()).filter(|name| !name.is_empty());
                let mut told = list.told(history[done].0, runs.len());
                if let Some(name) = named {
                    told.push_str(&format!(", \"{name}\""));
                }
                text.push_str(&format!("; {told}"));
                sections.push(told);
                let run = list.index.map(|index| runs[index]);
                let noted = match run {
                    _ if done == 0 => None,
                    Some(run) => Some(run.notes.clone()),
                    None => p.pCommandList.as_ref().and_then(|l| super::lists::notes_of(l.as_raw() as usize)),
                };
                let markers: Vec<(u32, String)> = noted.map_or_else(Vec::new, |noted| {
                    let Some(notes) = try_snapshot(&noted, |notes| notes.to_vec()) else {
                        if let Some(told) = sections.last_mut() {
                            told.push_str(", list markers unavailable");
                        }
                        return Vec::new();
                    };
                    let marked = || history.iter().enumerate().filter(|(_, op)| **op == D3D12_AUTO_BREADCRUMB_OP_SETMARKER);
                    let markers = marked().count();
                    if run.is_none() && notes.len() != markers {
                        if let Some(told) = sections.last_mut() {
                            told.push_str(&format!(", {} names noted for its {markers} markers: none told", notes.len()));
                        }
                        return Vec::new();
                    }
                    marked()
                        .zip(notes.iter())
                        .map(|((at, _), (note, range))| {
                            let place = fault_va.zip(*range).map(|(va, r)| locate_fault(va, r));
                            (at as u32, format!("{note}{}", place.unwrap_or_default()))
                        })
                        .collect()
                });
                let what = if done > 0 {
                    describe_running_commands(history, &markers, done)
                } else if let Some(r) = run {
                    format!(", its pipelines {}", pipelines(r))
                } else {
                    String::new()
                };
                text.push_str(&what);
                if let Some(s) = sections.last_mut() {
                    s.push_str(&what);
                }
                if std::mem::take(&mut first) {
                    oldest::stopped_at(list.index, format!("{}{what}", list.told(history[done].0, runs.len())));
                }
                if let Some(report) = &mut mesh
                    && let Some(line) = report.describe(p, history, done, runs, fault_va)
                {
                    sections.push(line);
                }
            }
            sections.extend(breadcrumbs::by_queue(&lists));
        }
        text
    }
}

pub(super) fn pipelines(list: &HostList) -> String {
    try_snapshot(&list.pipelines, |names| names.all())
        .map_or_else(|| "unavailable".into(), |names| format!("{names:?}"))
}

pub(super) fn notes(list: &HostList) -> String {
    tail_notes(&list.notes).map_or_else(|| "unavailable".into(), |(_, notes)| notes.join("; "))
}

fn tail_notes(notes: &Mutex<super::lists::MarkerNotes>) -> Option<(usize, Vec<String>)> {
    try_snapshot(notes, |notes| {
        (notes.len(), notes.iter().rev().take(6).rev().map(|n| n.0.clone()).collect())
    })
}

pub(super) fn last_notes(runs: &[&HostList]) -> String {
    let mut text = String::new();
    for (i, r) in runs.iter().enumerate() {
        let Some((total, notes)) = tail_notes(&r.notes) else {
            text.push_str(&format!("; list {i} notes unavailable"));
            continue;
        };
        let mut list = String::new();
        for n in notes {
            text.push_str(&format!("; list {i} of {}, of its {total}: {n}", runs.len()));
            list.push_str(&format!("; {n}"));
        }
        if !list.is_empty() {
            say_after_removal(cut_lines("removal notes: ", &format!("list {i} of {}, of its {total}{list}", runs.len())));
        }
    }
    text
}

pub(super) const LINE_MOST: usize = 3800;

pub(super) fn cut_lines(prefix: &str, text: &str) -> Vec<String> {
    let room = LINE_MOST.saturating_sub(prefix.len() + "[999/999] ".len()).max(64);
    let mut pieces = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut at = rest.len().min(room);
        while !rest.is_char_boundary(at) {
            at -= 1;
        }
        pieces.push(&rest[..at]);
        rest = &rest[at..];
    }
    match pieces.len() {
        0 => Vec::new(),
        1 => vec![format!("{prefix}{}", pieces[0])],
        n => pieces.iter().enumerate().map(|(i, p)| format!("{prefix}[{}/{n}] {p}", i + 1)).collect(),
    }
}

thread_local! {
    static AFTER_REMOVAL: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn say_after_removal(lines: Vec<String>) {
    AFTER_REMOVAL.with_borrow_mut(|pending| pending.extend(lines));
}

pub(super) fn after_removal() -> Vec<String> {
    AFTER_REMOVAL.take()
}

pub(super) fn bounded_line(text: &str, following: usize) -> String {
    let tell = match following {
        0 => String::new(),
        n => format!(" (the DRED details on the {n} lines after this one)"),
    };
    let cut = " [cut at 4 KB]";
    if text.len() + tell.len() <= LINE_MOST {
        return format!("{text}{tell}");
    }
    let mut at = LINE_MOST.saturating_sub(tell.len() + cut.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    format!("{}{cut}{tell}", &text[..at])
}

fn locate_fault(va: u64, (start, bytes): (u64, u64)) -> String {
    let end = start + bytes;
    if va < start {
        format!(" (fault {:#x} below its source)", start - va)
    } else if va < end {
        format!(" (fault at source +{:#x})", va - start)
    } else {
        format!(" (fault {:#x} past its source's end)", va - end)
    }
}

fn describe_running_commands(history: &[D3D12_AUTO_BREADCRUMB_OP], markers: &[(u32, String)], done: usize) -> String {
    let barrier = |op: &D3D12_AUTO_BREADCRUMB_OP| {
        *op == D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER || *op == D3D12_AUTO_BREADCRUMB_OP_BARRIER
    };
    let from = history[..done].iter().rposition(barrier).map_or(0, |b| b + 1);
    let to = history[done..]
        .iter()
        .position(barrier)
        .map_or(history.len(), |b| (done + b).max(done + 1));
    let mut text = format!(", commands {from}..{to} between its barriers:");
    let mut shown = 0;
    for i in from.max(done.saturating_sub(4))..to {
        let op = history[i];
        if op == D3D12_AUTO_BREADCRUMB_OP_SETMARKER || shown == 12 {
            continue;
        }
        shown += 1;
        let last = markers.iter().rev().find(|(at, _)| (*at as usize) < i);
        let marker = match last {
            Some((at, own)) if *at as usize + 1 == i => own.clone(),
            Some((at, last)) if i == done => format!("no marker (the last one before it, for command {}: {last})", at + 1),
            _ => "no marker".to_owned(),
        };
        text.push_str(&format!("; command {i} (op {}): {marker}", op.0));
    }
    text
}

#[test]
fn a_stopped_list_names_the_commands_between_its_barriers() {
    let [mark, work, barrier] = [
        D3D12_AUTO_BREADCRUMB_OP_SETMARKER,
        D3D12_AUTO_BREADCRUMB_OP_DISPATCH,
        D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER,
    ];
    let history = [mark, work, barrier, mark, work, mark, work, work, barrier, mark, work];
    let notes = [(0, "before"), (3, "first"), (5, "second"), (9, "after")];
    let notes = notes.map(|(at, what)| (at, what.to_owned()));
    let op = work.0;
    let named = format!("; command 4 (op {op}): first; command 6 (op {op}): second; command 7 (op {op}): no marker");
    for done in 3..8 {
        let last = if done == 7 { " (the last one before it, for command 6: second)" } else { "" };
        let text = describe_running_commands(&history, &notes, done);
        assert_eq!(text, format!(", commands 3..8 between its barriers:{named}{last}"), "stopped at {done}");
    }
    assert_eq!(
        describe_running_commands(&history, &notes, 9),
        format!(", commands 9..11 between its barriers:; command 10 (op {op}): after"),
    );
}

#[test]
fn no_card_is_traced_before_a_loss_unless_asked() {
    use super::vendor_profile::{AMD, INTEL, NVIDIA};
    for vendor in [AMD, INTEL, NVIDIA] {
        assert!(!dred_by_profile(vendor, None), "{vendor:#06x}");
        assert!(dred_by_profile(vendor, Some("1")), "{vendor:#06x}");
    }
}

#[test]
fn report_skips_busy_or_poisoned_notes_and_keeps_the_last_six() {
    let mut notes = super::lists::MarkerNotes::default();
    for i in 0..9 {
        notes.push((i.to_string(), None), None);
    }
    let notes = Mutex::new(notes);
    let (total, tail) = tail_notes(&notes).unwrap();
    assert_eq!(total, 9);
    assert_eq!(tail, ["3", "4", "5", "6", "7", "8"]);
    let busy = notes.lock().unwrap();
    assert!(tail_notes(&notes).is_none());
    drop(busy);
    let _ = std::panic::catch_unwind(|| {
        let _guard = notes.lock().unwrap();
        panic!("poison local notes");
    });
    assert!(tail_notes(&notes).is_none());
    let _busy_line = super::flights::LINE.lock().unwrap();
    assert!(line_snapshot(3).is_none());
}
