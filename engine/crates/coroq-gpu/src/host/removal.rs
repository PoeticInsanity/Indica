// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use super::flights::{line_snapshot, say_reports};
use super::objects::DROP_COUNTS;
use super::submit::{FINISHED, STARTED};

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
        Some(reports) if !reports.is_empty() => say_reports(&reports, "in the line at the removal", true),
        Some(_) => {}
        None => tracing::error!(target: "coroq_gpu::host", "device removal: flights unavailable"),
    }
}

pub(super) fn removal_reason(
    status: windows::core::Result<()>,
    code: windows::core::HRESULT,
) -> Option<windows::core::Error> {
    status.err().or_else(|| match code {
        DXGI_ERROR_DEVICE_REMOVED | DXGI_ERROR_DEVICE_HUNG | DXGI_ERROR_DEVICE_RESET | DXGI_ERROR_DRIVER_INTERNAL_ERROR => {
            Some(windows::core::Error::from_hresult(code))
        }
        _ => None,
    })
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

pub(crate) fn dred_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let mark = coroq_base::logging::log_dir().and_then(take_dred_mark);
        LOST_BEFORE.store(mark.is_some(), std::sync::atomic::Ordering::Relaxed);
        let (after, trouble) = trouble_before(mark.as_deref(), crate::diag::unclean_end::before());
        AFTER_TROUBLE.store(after, std::sync::atomic::Ordering::Relaxed);
        let asked = std::env::var_os("COROQ_D3D12_DRED");
        let by_card = dred_by_card(super::vendor_profile::vendor());
        let value = asked.as_deref().map(|v| v.to_str().unwrap_or(""));
        let on = dred_rule(value, after || by_card);
        match (&trouble, &asked) {
            (Some(why), None) if after => tracing::info!(
                target: "coroq_gpu::host",
                "DRED on for this session: {why}; the breadcrumbs and the faulting address go into the report if the \
                 card is lost (COROQ_D3D12_DRED=0 keeps it off)"
            ),
            (_, None) if by_card => tracing::info!(
                target: "coroq_gpu::host",
                "DRED on for this session: the card's vendor profile asks for it; the breadcrumbs and \
                 the faulting address go into the report if the card is lost \
                 (COROQ_D3D12_DRED=0 keeps it off)"
            ),
            (Some(why), None) => tracing::info!(
                target: "coroq_gpu::host",
                "DRED off: {why}, and only a lost card turns it on for the next session \
                 (COROQ_D3D12_DRED=1 turns it on)"
            ),
            (Some(why), Some(_)) => tracing::info!(
                target: "coroq_gpu::host",
                "DRED {} by COROQ_D3D12_DRED; {why}",
                if on { "on" } else { "off" }
            ),
            (None, Some(_)) => tracing::info!(target: "coroq_gpu::host", "DRED {} by COROQ_D3D12_DRED", if on { "on" } else { "off" }),
            (None, None) => {}
        }
        on
    })
}

fn trouble_before(lost: Option<&str>, unclean: bool) -> (bool, Option<String>) {
    match (lost, unclean) {
        (Some(was), _) => (
            true,
            Some(format!(
                "the session before ended with the card lost ({})",
                was.trim()
            )),
        ),
        (None, true) => (
            false,
            Some("the session before ended without its clean exit".to_owned()),
        ),
        (None, false) => (false, None),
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

static LOST_BEFORE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static AFTER_TROUBLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn lost_before() -> bool {
    dred_on();
    LOST_BEFORE.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn diagnostics_after_trouble() -> bool {
    dred_on();
    AFTER_TROUBLE.load(std::sync::atomic::Ordering::Relaxed)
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
             breadcrumbs: in the session after a lost card, or with COROQ_D3D12_DRED=1 \
             (COROQ_D3D12_DRED_PAGE_FAULTS=1: in every session, =0: never)"
        );
        on
    })
}

pub(crate) const DRED_NEXT: &str = "dred-next-session.txt";

fn take_dred_mark(dir: &std::path::Path) -> Option<String> {
    let path = dir.join(DRED_NEXT);
    let line = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    Some(line)
}

pub(super) fn leave_dred_mark() {
    if let Some(dir) = coroq_base::logging::log_dir() {
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        write_dred_mark(dir, &format!("unix time {when}, coroq {}", env!("CARGO_PKG_VERSION")));
        super::arc::traces::after_a_loss(dir, super::vendor_profile::vendor());
    }
}

fn write_dred_mark(dir: &std::path::Path, line: &str) {
    if let Err(e) = std::fs::write(dir.join(DRED_NEXT), format!("{line}\n")) {
        tracing::warn!(target: "coroq_gpu::host", error = %e, "device removal: the mark that turns DRED on for the next session was not written");
    }
}

impl Host {
    pub(super) fn removal_data(&self, runs: &[&HostList], scope: mesh_trail::Scope<'_>) -> String {
        let mut sections = Vec::new();
        let mut meshes = mesh_trail::enabled().then(mesh_trail::Report::default);
        let mut text = self.findings(runs, &mut sections, meshes.as_mut());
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
                        "no breadcrumbs (on in the session after a lost card, or with COROQ_D3D12_DRED=1)".to_owned()
                    };
                    text.push_str(&format!("; {none}"));
                    sections.push(none);
                    return text;
                }
            };
            let mut progress = Vec::new();
            let mut mesh = super::mesh_lifetime::Report::new(self);
            let mut node = crumbs.pHeadAutoBreadcrumbNode;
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
                progress.push(format!("{done}/{} {index:?}", p.BreadcrumbCount));
                sections.push(format!("breadcrumbs: list {index:?}, {done} of {} commands done", p.BreadcrumbCount));
                if let Some(report) = &mut indirect {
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
            text.push_str(&format!("; breadcrumbs (done/count, list) {progress:?}"));
            let mut plain = crumbs.pHeadAutoBreadcrumbNode;
            while let Some(p) = plain.as_ref() {
                let done = p.pLastBreadcrumbValue.as_ref().copied().unwrap_or(0);
                if done < p.BreadcrumbCount && !p.pCommandHistory.is_null() {
                    let history =
                        std::slice::from_raw_parts(p.pCommandHistory, p.BreadcrumbCount as usize);
                    let stopped = format!("a list stopped at command {done} of {} (op {})", p.BreadcrumbCount, history[done as usize].0);
                    text.push_str(&format!("; {stopped}"));
                    sections.push(stopped);
                    let list = p.pCommandList.as_ref().map(|l| l.as_raw() as usize);
                    let run = runs.iter().find(|r| Some(r.list.breadcrumb_id()) == list);
                    let markers: Vec<(u32, String)> = run.map_or_else(Vec::new, |r| {
                        let Some(notes) = try_snapshot(&r.notes, |notes| notes.to_vec()) else {
                            if let Some(stopped) = sections.last_mut() {
                                stopped.push_str(", list markers unavailable");
                            }
                            return Vec::new();
                        };
                        history
                            .iter()
                            .enumerate()
                            .filter(|(_, op)| **op == D3D12_AUTO_BREADCRUMB_OP_SETMARKER)
                            .zip(notes.iter())
                            .map(|((at, _), (note, range))| {
                                let place = fault_va.zip(*range).map(|(va, r)| locate_fault(va, r));
                                (at as u32, format!("{note}{}", place.unwrap_or_default()))
                            })
                            .collect()
                    });
                    let what = if done > 0 {
                        describe_running_commands(history, &markers, done as usize)
                    } else if let Some(r) = run {
                        format!(", its pipelines {}", pipelines(r))
                    } else {
                        String::new()
                    };
                    text.push_str(&what);
                    if let Some(s) = sections.last_mut() {
                        s.push_str(&what);
                    }
                    if let Some(report) = &mut mesh
                        && let Some(line) =
                            report.describe(p, history, done as usize, runs, fault_va)
                    {
                        sections.push(line);
                    }
                }
                plain = p.pNext;
            }
        }
        if let Some(report) = indirect {
            report.append(runs, fault_va, sections);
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
        let marker = i
            .checked_sub(1)
            .filter(|&m| history[m] == D3D12_AUTO_BREADCRUMB_OP_SETMARKER)
            .and_then(|m| markers.iter().find(|(at, _)| *at as usize == m))
            .map_or("no marker", |(_, s)| s.as_str());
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
        let text = describe_running_commands(&history, &notes, done);
        assert_eq!(text, format!(", commands 3..8 between its barriers:{named}"), "stopped at {done}");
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
