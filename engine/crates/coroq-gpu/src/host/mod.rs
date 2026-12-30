// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) mod adapter;
pub(crate) mod alone;
pub(crate) mod arc;
mod asked_device;
pub(crate) mod batch_lifetime;
mod behind_flights;
mod bind_trim;
mod budget;
mod buffers;
mod capabilities;
pub(crate) mod card_as;
mod card_constants;
mod card_copies;
mod card_held;
mod clock;
pub(crate) mod compute_queue;
mod copy_plan;
mod copy_queue;
pub(crate) mod create_times;
pub(crate) mod debug_layer;
mod deferred;
mod depth_twins;
mod dred;
mod dred_fallback;
mod fence_state;
pub(crate) mod indirect;
mod issue;
pub(crate) use issue::ahead;
#[cfg(test)]
pub(crate) use issue::Ran;
mod flights;
pub(crate) mod frame_time;
pub(crate) mod gpu_upload;
mod half_probe;
mod igdext;
#[cfg(test)]
mod in_turn;
mod kill_exits;
mod landing;
#[cfg(test)]
pub(crate) mod layer_for_test;
mod lists;
mod list_census;
pub(crate) mod list_fence;
pub(crate) mod mesh_lifetime;
pub(crate) mod mesh_order;
pub(crate) mod mesh_park;
pub(crate) mod mesh_trail;
mod meter;
pub(crate) mod middle;
mod objects;
pub(crate) mod own_queue;
pub(crate) mod pass_order;
pub(crate) mod pgo_reset;
mod present;
mod present_queue;
mod promoted_reads;
pub(crate) mod queue_lock;
mod queue_order;
pub(crate) mod queue_trail;
pub(crate) mod read_back_ring;
mod removal;
pub(crate) mod background_threads;
mod removal_watch;
mod retirement;
#[cfg(test)]
pub(crate) mod runtime_for_test;
#[cfg(test)]
mod software_for_test;
#[cfg(test)]
pub(crate) use software_for_test::{Alone, SoftwareDevice, software_device, software_device_alone};
mod scatter;
mod scratch;
mod sends;
pub(crate) use sends::{ChunkCopy, slots_shown_apart, texture_send_lean};
mod shaders;
mod states;
pub(crate) mod structure_access;
mod submit;
mod submit_check;
mod target_views;
mod title_memory;
mod user_rows;
pub(crate) mod vendor_profile;
mod video_memory;
mod zero_probe;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCWSTR, w};

use asked_device::Asked;

use crate::diag::refresh_asks::{Ask, Who};
use crate::memory::host_pools::Pool;
use crate::pipeline::driver_cache::places;

pub use copy_queue::send_by_plain_copies;
pub use present::menu_pointer;
pub use present::other_screen::plays as plays_on_the_other_screen;
pub use present_queue::elsewhere::try_other_screen;
pub(crate) use present::warm_release::release as release_warm_pipeline;
pub(crate) use behind_flights::{CARD_CONSTANTS, CONSTANTS_IN_PLACE};
pub(crate) use bind_trim::bind_trimmed;
pub(crate) use capabilities::{Compute, compute_features, log as log_capabilities};
pub(crate) use clock::{long_ago, moment, note_used, now_ms, now_us, tick};
pub(crate) use copy_queue::{CopiesSent, CopyClass, CopyLent, CopyUp, copy_pieces, execute_timed, presenting};
pub(crate) use deferred::StepFrom;
#[cfg(test)]
pub(crate) use deferred::done_together_for_test;
pub(crate) use half_probe::{buffer as probe_buffer, read_back};
pub(crate) use flights::{
    SignalSent, flights_write, flights_write_only, flying, late, late_met, late_signal, once_the_card_rests,
    settle_for_fence, settle_for_sync, signal_sent,
};
pub(crate) use landing::after_copies::told as fences_after_copies;
pub(crate) use landing::slots as landed_slots;
pub(crate) use lists::touched::minute_line as list_resets_line;
pub(crate) use lists::{ALIVE, FastMap, FastSet, HostList, KeptByList, REUSE_CAP_BYTES, Repeat, Reuse, range_names};
pub(crate) use objects::{
    desc_of, let_go_apart, lists_open_now, name, names_on, note_buffer, note_texture, references, retire, retire_apart,
    retire_aside, retire_sent, retired_waiting,
};
pub(crate) use present::room::why_not_shown;
pub(crate) use present::{one_at_a_time, stuck};
pub(crate) use present::{
    SwapChain, exclusive_window_event, held_by_the_screen, images_are_generated, match_display_format as display_format,
    presented, refresh_waited_for, screen_interval, shown_client, shown_dpi, shown_how, shown_window,
};
#[cfg(test)]
pub(crate) use present::middle::{chosen_for_test as middle_image_chosen_for_test, tests::Screen};
#[cfg(test)]
pub(crate) use present::{back_buffers, generator_lets_go};
pub(crate) use present::middle::{
    Refused as MiddleImageRefused, costs_steps as middle_image_costs_steps, refused as middle_image_refused, title_presents,
    turn_waited, update_waited,
};
pub(crate) use present_queue::halfway::followed as pictures_are_followed;
pub(crate) use adapter::screen::window_on_a_virtual_one;
pub(crate) use present_queue::elsewhere::ends_well as other_screen_ended_well;
#[cfg(test)]
pub(crate) use present_queue::elsewhere::tests::shown_on_for_test;
pub(crate) use present_queue::{Place, PresentQueue, kept_from_the_screen, swap_chain_queue, wrote_buffer};
pub use removal::{gave_way_to_a_loss, traced_now};
pub(crate) use removal::{
    Slower, card_goes_on, card_stands, dred_by_card, ended_well, flow_gave_way, flow_rests, log_removal_context, lost_before,
    our_shaders_gave_way, our_shaders_rest, slower, submitting_now, submitting_phase, thread_id, traced_after_a_loss, trail,
    try_snapshot,
};
#[cfg(test)]
pub(crate) use removal::submitting_for_test;
pub(crate) use shaders::{
    compile, root_param_constants, root_param_descriptor, root_signature_from_params,
};
pub(crate) use states::{compute_state, legal_for, texture_state, transition, use_class};
pub(crate) use submit::early::sends_early;
pub(crate) use submit::turn::call_over as submission_call_over;
pub(crate) use submit::{done_on_card, finished, send_early_said, started, submissions};
#[cfg(test)]
pub(crate) use sends::{LEAST_FOR_TEST, LISTS_FOR_TEST, SHOWN_APART_FOR_TEST, order_for_test};
#[cfg(test)]
pub(crate) use submit::{SAID_LATE_FOR_TEST, said_done_for_test};
#[cfg(test)]
pub(crate) use submit::early::{LEAST_FOR_TEST as LEAST_IN_GROUPS_FOR_TEST, told_for_test as sent_in_groups_for_test};
pub(crate) use submit_check::early_slot;
pub(crate) use title_memory::{copy_mapped, copy_title, read_into, read_title, write_mapped};
pub(crate) use video_memory::{
    available_physical_ram, card_budget_answered, private_resident, ram_idle_ms, whole_memory,
};
#[cfg(test)]
pub(crate) use buffers::pc_upload_heap;
pub(crate) use buffers::upload_heap;
pub(crate) use buffers::{FILL_ON_CPU, FILL_WAITED, fill_line, fill_way, fill_ways};
#[cfg(feature = "diagnostics")]
pub(crate) use buffers::MADE;
#[cfg(test)]
pub(crate) use depth_twins::IN_PACKETS_FORCED as TWINS_IN_PACKETS_FORCED;
#[cfg(test)]
pub(crate) use lists::{AskedOfList, late_open};
#[cfg(test)]
pub(crate) use scratch::InScratch;
#[cfg(feature = "diagnostics")]
pub(crate) use lists::{LISTS, STAMPS};
#[cfg(feature = "diagnostics")]
pub(crate) use objects::{heap_kind, let_go_at_null, shown_after_let_go, watch_shown};
#[cfg(feature = "diagnostics")]
pub(crate) use submit::timing_run;

use flights::WHY_SYNC;
use present::Presenter;
use removal::{dred_on, page_faults_on};

pub(crate) struct Host {
    pub(crate) device: ID3D12Device,
    queues: [ID3D12CommandQueue; 2],
    compute_queue: Option<compute_queue::ComputeQueue>,
    fences: [ID3D12Fence; 2],
    submitted: Mutex<[u64; 2]>,
    signalled: [std::sync::atomic::AtomicU64; 2],
    waited: Mutex<[u64; 2]>,
    ordered: [std::sync::atomic::AtomicU64; 2],
    sends_made: std::sync::atomic::AtomicBool,
    sends_at: std::sync::atomic::AtomicU64,
    copy_queue: ID3D12CommandQueue,
    batch_copies: copy_queue::batch::Policy,
    copy_fence: ID3D12Fence,
    copy_sent: std::sync::atomic::AtomicU64,
    copy_waited: Mutex<[u64; 2]>,
    tiles_fence: ID3D12Fence,
    tiles_sent: std::sync::atomic::AtomicU64,
    tiles_waited: std::sync::atomic::AtomicU64,
    event: HANDLE,
    rtv_size: u32,
    messages: Option<ID3D12InfoQueue>,
    presenter: Mutex<Option<Presenter>>,
    adapter: Option<IDXGIAdapter3>,
    pub(crate) static_samplers: Option<ID3D12RootSignature>,
}

unsafe impl Send for Host {}
unsafe impl Sync for Host {}

static ON_FAILURE: OnceLock<fn(&HostFailure) -> !> = OnceLock::new();

pub fn on_failure(report: fn(&HostFailure) -> !) {
    let _ = ON_FAILURE.set(report);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FailureKind {
    Removed,
    OutOfMemory,
    Other,
}

pub struct HostFailure<'a> {
    pub kind: FailureKind,
    pub code: u32,
    pub text: &'a str,
    pub context: &'a str,
}

const OUT_OF_MEMORY: u32 = 0x8007_000E;

fn named_hresult(text: &str) -> Option<u32> {
    text.match_indices("(0x").filter_map(|(at, _)| {
        let hex = text.get(at + 3..at + 11)?;
        (text.as_bytes().get(at + 11) == Some(&b')')).then(|| u32::from_str_radix(hex, 16).ok()).flatten()
    }).last()
}

static CARD: OnceLock<String> = OnceLock::new();

pub fn crash_details() -> String {
    let mut details = CARD
        .get()
        .cloned()
        .unwrap_or_else(|| "no host device made yet".to_owned());
    crate::presentation::framegen::dlssfg::append_present_history(&mut details);
    details
}

pub fn remove_device_for_test() -> bool {
    made().is_some_and(|host| fence_state::lose_for_test(host, asked_device::asked() == Asked::Software))
}

pub fn stall_submissions_for_test() -> ! {
    if let Some(host) = HOST.get().and_then(Option::as_ref) {
        std::mem::forget(host.submitted.lock().unwrap_or_else(|e| e.into_inner()));
    }
    loop {
        std::thread::park();
    }
}

static ON_REPORT: Mutex<Vec<fn()>> = Mutex::new(Vec::new());

pub fn on_report(report: fn()) {
    ON_REPORT.lock().unwrap_or_else(|e| e.into_inner()).push(report);
}

static ON_EVERY_REPORT: OnceLock<fn()> = OnceLock::new();

pub fn on_every_report(report: fn()) {
    let _ = ON_EVERY_REPORT.set(report);
}

static ON_FRAME_THREAD: OnceLock<fn()> = OnceLock::new();

pub fn on_frame_thread(start: fn()) {
    let _ = ON_FRAME_THREAD.set(start);
}

pub(crate) fn frame_thread() {
    if let Some(start) = ON_FRAME_THREAD.get() {
        start();
    }
    unbound_frame_thread();
}

pub(crate) fn unbound_frame_thread() {
    meter::note_frame_thread();
    raise_frame_thread();
}

fn raised_priority(raised: bool, number: Option<i32>) -> Option<i32> {
    const ABOVE_NORMAL: i32 = 1;
    raised.then(|| number.unwrap_or(ABOVE_NORMAL))
}

fn frame_thread_priority_number(value: Option<&std::ffi::OsStr>) -> Option<i32> {
    value?.to_str()?.trim().parse::<i32>().ok().map(|n| n.clamp(-2, 2))
}

fn raise_frame_thread() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    static WANTED: OnceLock<Option<i32>> = OnceLock::new();
    let wanted = *WANTED.get_or_init(|| {
        let raised = std::env::var_os("COROQ_FRAME_THREADS_RAISED").is_none_or(|v| v.to_string_lossy().trim() != "0");
        let number = frame_thread_priority_number(std::env::var_os("COROQ_FRAME_THREAD_PRIORITY").as_deref());
        let priority = raised_priority(raised, number);
        tracing::info!(
            priority = ?priority,
            "thread priorities: the layer's frame threads run raised (COROQ_FRAME_THREADS_RAISED=0: as made; \
             COROQ_FRAME_THREAD_PRIORITY)"
        );
        priority
    });
    if let Some(priority) = wanted {
        unsafe { SetThreadPriority(GetCurrentThread(), priority) };
    }
}

fn close_give_up_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_CLOSE_OOM_GIVE_UP").map_or(true, |v| v.trim() != "0"))
}

static CLOSES_GIVEN_UP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn closes_given_up() -> u64 {
    CLOSES_GIVEN_UP.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseOutcome {
    GiveUp,
    End,
}

pub(crate) fn close_outcome(code: windows::core::HRESULT, removed: bool, on: bool) -> CloseOutcome {
    if on && !removed && code == windows::Win32::Foundation::E_OUTOFMEMORY {
        CloseOutcome::GiveUp
    } else {
        CloseOutcome::End
    }
}

pub(crate) fn close_refused(e: &windows::core::Error, what: &str) -> bool {
    let removed = host().is_some_and(|h| unsafe { h.device.GetDeviceRemovedReason() }.is_err());
    if close_outcome(e.code(), removed, close_give_up_on()) != CloseOutcome::GiveUp {
        return false;
    }
    crate::submission::indirect::whole::left_out();
    #[cfg(not(test))]
    crate::memory::commit::wake();
    let n = CLOSES_GIVEN_UP.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        tracing::warn!(
            given_up = n,
            "{what} did not close for want of memory ({e}): given up, an empty list sent in its place, the layer \
             giving memory back; the run goes on (COROQ_CLOSE_OOM_GIVE_UP=0: the end of the run)"
        );
    }
    true
}

pub(crate) fn fail(what: std::fmt::Arguments) -> ! {
    fail_hr(windows::Win32::Foundation::S_OK, what)
}

#[cold]
pub(crate) fn fail_hr(code: windows::core::HRESULT, what: std::fmt::Arguments) -> ! {
    let Some(host) = made() else {
        finish_failure(None, what.to_string(), None, &[], mesh_trail::Scope::Flights(&[]));
    };
    let status = fence_state::removed_reason(&host.device).map_or(Ok(()), Err);
    finish_failure(Some(host), what.to_string(), removal::removal_reason(status, code), &[], mesh_trail::Scope::Flights(&[]))
}

fn asked_at_a_refusal() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_LOST_CARD_READS").map_or(true, |value| value.trim() != "0"))
}

#[cold]
pub(crate) fn ends_if_the_card_is_gone(found: std::fmt::Arguments) {
    if asked_at_a_refusal() && made().is_some_and(|host| fence_state::removed_reason(&host.device).is_some()) {
        fail(format_args!("host GPU device removed, found as {found}"));
    }
}

fn finish_failure(
    host: Option<&Host>,
    text: String,
    reason: Option<windows::core::Error>,
    runs: &[&HostList],
    scope: mesh_trail::Scope<'_>,
) -> ! {
    match (host, reason) {
        (Some(host), Some(reason)) => fence_state::report_with(host, format_args!("{text}"), Some(reason), runs, scope),
        (host, reason) => finish_with(host, text, reason, None, runs, scope),
    }
}

fn finish_with(
    host: Option<&Host>,
    mut text: String,
    reason: Option<windows::core::Error>,
    turn: Option<fence_state::Turn>,
    runs: &[&HostList],
    scope: mesh_trail::Scope<'_>,
) -> ! {
    objects::release::stop();
    let mut removed = None;
    let mut context = String::new();
    if let Some(host) = host {
        match turn.as_ref().map(|t| t.note) {
            Some(None) => {
                let data = host.removal_data(runs, scope);
                removal::publish_dred(&data);
                text.push_str(&data);
            }
            Some(Some(note)) => text.push_str(note),
            None => {}
        }
        if turn.is_some() {
            text.push_str(&removal::last_notes(runs));
        }
        if let Some(e) = reason {
            let (code, message) =
                fence_state::first_reason().unwrap_or_else(|| (e.code().0 as u32, e.message()));
            removed = Some(code);
            let pass = crate::diag::gpu_markers::lost_pass();
            let reason = removal::reason_with_pass(message.trim(), pass.as_deref());
            text = removal::removed_text(code, &reason, &text);
            if !text.contains("GPU markers:")
                && let Some(markers) = crate::diag::gpu_markers::report()
            {
                text.push_str("; ");
                text.push_str(&markers);
            }
            log_removal_context();
            context = removal::removal_context();
            context.push_str(&flights::oldest::told());
        }
        match host.log_messages() {
            Some(first) => text.push_str(&format!("; debug layer: {first}")),
            None if host.messages.is_none() => text.push_str(
                "; no debug layer messages (COROQ_D3D12_DEBUG=1, where the D3D12 has the layer)",
            ),
            None => {}
        }
    }
    let mut after = removal::after_removal();
    if removed.is_some()
        && after.is_empty()
        && dred_on()
        && let Some(host) = made()
        && let Some(progress) = dred_fallback::read(&host.device)
    {
        context.push('\n');
        context.push_str(&progress);
        after.push(progress);
    }
    if removed.is_some() || !after.is_empty() {
        text = removal::bounded_line(&text, after.len());
    }
    tracing::error!("{text}");
    for line in &after {
        tracing::error!(target: "coroq_gpu::host", "{line}");
    }
    if removed.is_some() {
        #[cfg(feature = "aftermath")]
        crate::diag::aftermath::wait_for_crash_dump();
    }
    let named = named_hresult(&text);
    let kind = match removed {
        Some(_) => FailureKind::Removed,
        None if named == Some(OUT_OF_MEMORY) || text.starts_with("no memory") => FailureKind::OutOfMemory,
        None => FailureKind::Other,
    };
    let failure = HostFailure {
        kind,
        code: removed.or(named).unwrap_or(if kind == FailureKind::OutOfMemory { OUT_OF_MEMORY } else { 0 }),
        text: &text,
        context: &context,
    };
    match ON_FAILURE.get() {
        Some(report) => report(&failure),
        None => std::process::abort(),
    }
}

static HOST: OnceLock<Option<Host>> = OnceLock::new();

#[cfg(test)]
pub(crate) fn keep_a_trail() {
    dred::enable(true, true);
}

#[cfg(test)]
pub(crate) fn stop_if_lost(device: &ID3D12Device, doing: &str) {
    if let Err(why) = unsafe { device.GetDeviceRemovedReason() } {
        println!("{doing}\tTHE CARD WAS LOST\t{}; {}", why.message(), dred_fallback::read(device).unwrap_or_default());
        std::process::exit(9);
    }
}

#[cfg(any(test, feature = "menu-captures", feature = "overlay-shot"))]
fn on_warp() -> windows::core::Result<Host> {
    assert_eq!(std::env::var("COROQ_D3D12_WARP").as_deref(), Ok("1"));
    assert!(HOST.get().is_none());
    #[cfg(test)]
    in_turn::wait_for_the_software_card();
    let adapter = unsafe {
        let factory: IDXGIFactory4 =
            CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        adapter::of_the_tests(&factory)
    };
    create(|| Some(adapter))
}

#[cfg(any(test, feature = "menu-captures", feature = "overlay-shot"))]
pub(crate) fn install_warp() {
    let warp = on_warp().expect("WARP device");
    assert!(HOST.set(Some(warp)).is_ok());
}

#[cfg(test)]
pub(crate) fn install_warp_or_say_why() {
    let made = on_warp().inspect_err(|e| HOST_ERROR.set((e.code().0, e.message())).expect("one error"));
    assert!(HOST.set(made.ok()).is_ok());
}

pub(crate) fn on_software_card() -> Result<(), String> {
    let taken = asked_device::asked() == Asked::Software && host().is_some();
    taken.then_some(()).ok_or_else(|| "Windows' software card is not in use".to_owned())
}

pub(crate) fn on_card(number: &str) -> Result<(), String> {
    let wanted = adapter::numbered(number).ok_or_else(|| format!("this PC has no graphics card of the number {number}"))?;
    let host = host().ok_or("no graphics card can be used")?;
    let taken = unsafe { host.device.GetAdapterLuid() };
    (taken == wanted).then_some(()).ok_or_else(|| format!("another graphics card than {number} was taken"))
}

static HOST_ERROR: OnceLock<(i32, String)> = OnceLock::new();

pub(crate) fn host() -> Option<&'static Host> {
    let host = HOST
        .get_or_init(|| {
            let made = match asked_device::asked() {
                Asked::Card => create(adapter::choose),
                Asked::Software => asked_device::software().and_then(|warp| create(|| Some(warp))),
                Asked::Nothing => return None,
            };
            match made {
                Ok(host) => {
                    crate::overlay::panel::system::log_settings();
                    crate::pipeline::host::emulated::lacks(&host);
                    Some(host)
                }
                Err(e) => {
                    tracing::error!(error = %e, "host device: no D3D12 device; command lists will not run");
                    let _ = HOST_ERROR.set((e.code().0, e.message()));
                    None
                }
            }
        })
        .as_ref();
    if host.is_some() {
        removal_watch::start();
        card_held::start();
        background_threads::start();
        static PREWARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !PREWARMED.load(Ordering::Relaxed) && !PREWARMED.swap(true, Ordering::Relaxed) {
            crate::submission::query::prewarm(8);
        }
    }
    host
}

pub(crate) fn without_device() -> bool {
    HOST.set(None).is_ok()
}

pub(crate) fn made() -> Option<&'static Host> {
    HOST.get().and_then(Option::as_ref)
}

pub(crate) fn ask_sampler_places() {
    if let Some(host) = made().filter(|host| host.static_samplers.is_some()) {
        places::settle(&host.device, &host.queues[0], host.adapter.as_ref());
    }
}

pub(crate) fn host_error() -> Option<&'static (i32, String)> {
    HOST_ERROR.get()
}

pub(crate) fn vendor() -> u32 {
    let Some(adapter) = host().and_then(|h| h.adapter.as_ref()) else { return 0 };
    unsafe { adapter.GetDesc1() }.map_or(0, |desc| desc.VendorId)
}

pub(crate) fn made_vendor() -> Option<u32> {
    let Some(adapter) = made()?.adapter.as_ref() else {
        return Some(0);
    };
    Some(unsafe { adapter.GetDesc1() }.map_or(0, |desc| desc.VendorId))
}

pub(crate) fn dedicated_memory() -> u64 {
    let Some(adapter) = made().and_then(|h| h.adapter.as_ref()) else { return 0 };
    unsafe { adapter.GetDesc1() }.map_or(0, |desc| desc.DedicatedVideoMemory as u64)
}

pub(crate) fn made_adapter() -> Option<(u32, u32, String)> {
    let desc = unsafe { made()?.adapter.as_ref()?.GetDesc1() }.ok()?;
    let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
    Some((desc.VendorId, desc.DeviceId, String::from_utf16_lossy(&desc.Description[..len])))
}

pub(crate) fn device_id() -> u32 {
    let Some(adapter) = host().and_then(|h| h.adapter.as_ref()) else { return 0 };
    unsafe { adapter.GetDesc1() }.map_or(0, |desc| desc.DeviceId)
}

pub(crate) fn profile_card() -> (u32, u32) {
    vendor_profile::posed(vendor(), device_id())
}

pub(crate) fn made_profile_vendor() -> Option<u32> {
    made_vendor().map(|vendor| vendor_profile::posed(vendor, 0).0)
}

pub(crate) fn driver_version() -> Option<u64> {
    let adapter = host()?.adapter.as_ref()?;
    unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.ok().map(|v| v as u64)
}

pub(crate) fn adapter_name() -> Option<String> {
    host()?.card_name()
}

pub(crate) fn adapter_identity() -> Option<String> {
    let host = host()?;
    host.adapter.as_ref().and_then(identity_of).or_else(|| {
        let luid = unsafe { host.device.GetAdapterLuid() };
        Some(format!("{:x}-{:x}", luid.HighPart, luid.LowPart))
    })
}

pub(crate) fn identity_of(adapter: &IDXGIAdapter3) -> Option<String> {
    let (desc, driver) = unsafe { (adapter.GetDesc1().ok()?, adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok()?) };
    Some(format!("{:x}-{:x}-{:x}-{:x}-{driver:x}", desc.VendorId, desc.DeviceId, desc.SubSysId, desc.Revision))
}

impl Host {
    fn drained(&self, submitted: &mut [u64; 2]) -> bool {
        issue::drain(issue::Why::Exit);
        self.settle(submitted, WHY_SYNC);
        (0..self.queues.len()).all(|q| {
            self.signal(submitted, q).and_then(|value| unsafe {
                self.fences[q].SetEventOnCompletion(value, HANDLE::default())
            }).is_ok()
        }) && {
            let copies = self.copy_sent.load(Ordering::Acquire);
            copies == 0 || unsafe { self.copy_fence.SetEventOnCompletion(copies, HANDLE::default()) }.is_ok()
        } && copy_queue::scatter_drain()
    }
}

pub(crate) fn idle() -> bool {
    let Some(Some(host)) = HOST.get() else { return true };
    host.drained(&mut host.submitted.lock().unwrap_or_else(|e| e.into_inner()))
}

static LEAVES: AtomicBool = AtomicBool::new(false);

pub(crate) fn leaves() -> bool {
    LEAVES.load(Ordering::Acquire)
}

pub fn exit_with_gpu_idle(exit: fn() -> !) -> ! {
    if let Some(Some(host)) = HOST.get() {
        crate::presentation::window::shutdown_trace(&format!(
            "GPU drain begins (borderless: {}, Reflex: {:?})",
            crate::presentation::display::fullscreen(),
            crate::presentation::reflex::in_effect()
        ));
        let mut presenter = host.presenter.lock().unwrap_or_else(|e| e.into_inner());
        let mut submitted = host.submitted.lock().unwrap_or_else(|e| e.into_inner());
        let drained = host.drained(&mut submitted) && present_queue::drained() && own_queue::drained();
        crate::presentation::window::shutdown_trace(&format!("GPU queues drained: {drained}"));
        if drained {
            crate::presentation::window::shutdown_trace("stopping Streamline frame generation");
            crate::presentation::framegen::streamline::leaving();
            crate::presentation::window::shutdown_trace("stopping XeSS frame generation");
            crate::presentation::framegen::xefg::swap_chain_changing();
            crate::presentation::window::shutdown_trace("releasing the presenter and swap chain");
            crate::diag::present_intervals::detach();
            crate::diag::long_present::detach();
            drop(presenter.take());
            crate::presentation::framegen::xefg::leaving();
            crate::presentation::antilag::shutdown();
            crate::presentation::window::shutdown_trace("presenter and swap chain released");
        }
        tracing::info!(drained, "shutdown: GPU queues settled");
        crate::diag::frame_file::flush();
        if drained {
            crate::diag::unclean_end::clean_exit();
        }
        LEAVES.store(true, Ordering::Release);
        exit()
    }
    crate::diag::frame_file::flush();
    crate::diag::unclean_end::clean_exit();
    LEAVES.store(true, Ordering::Release);
    exit()
}

fn create(choose: impl FnOnce() -> Option<IDXGIAdapter1>) -> windows::core::Result<Host> {
    crate::submission::draw::heap_watch_index();
    let join_uploads = crate::memory::heaps::join_uploads();
    tracing::info!(join_uploads, "upload heap growth");
    crate::diag::pix::load_pix_capturers();
    #[cfg(feature = "aftermath")]
    crate::diag::aftermath::enable();
    unsafe {
        let debug = std::env::var_os("COROQ_D3D12_DEBUG").is_some();
        if debug {
            #[cfg(test)]
            use layer_for_test::D3D12GetDebugInterface;
            let mut layer: Option<ID3D12Debug> = None;
            match D3D12GetDebugInterface(&mut layer) {
                Ok(()) => layer.iter().for_each(|l| l.EnableDebugLayer()),
                Err(e) => tracing::warn!(error = %e, "D3D12 debug layer: not available (COROQ_D3D12_DEBUG)"),
            }
            if let Some(gbv) = std::env::var_os("COROQ_D3D12_GBV")
                && let Some(l) = &layer
            {
                if let Ok(d1) = l.cast::<ID3D12Debug1>() {
                    d1.SetEnableGPUBasedValidation(true);
                }
                if gbv != "states"
                    && let Ok(d2) = l.cast::<ID3D12Debug2>()
                {
                    d2.SetGPUBasedValidationFlags(
                        D3D12_GPU_BASED_VALIDATION_FLAGS_DISABLE_STATE_TRACKING,
                    );
                }
                tracing::debug!("D3D12 debug layer: GPU-based validation on (COROQ_D3D12_GBV)");
            }
        }
        crate::diag::unclean_end::before();
        let chosen = choose();
        card_as::adapter(chosen.as_ref())?;
        let card = chosen.as_ref().and_then(|a| a.GetDesc1().ok()).or_else(adapter::device_description);
        vendor_profile::settle(card.map_or((0, 0), |d| (d.VendorId, d.DeviceId)));
        igdext::before_host_device(chosen.as_ref());
        if dred_on() || page_faults_on() {
            adapter::let_go();
            dred::enable(dred_on(), page_faults_on());
        }
        crate::presentation::framegen::streamline::start();
        let make = || {
            let mut device: Option<ID3D12Device> = None;
            match &chosen {
                #[cfg(test)]
                Some(a) if runtime_for_test::named() => return Ok(runtime_for_test::device(a)),
                Some(a) => D3D12CreateDevice(a, D3D_FEATURE_LEVEL_12_0, &mut device)?,
                None => D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device)?,
            }
            device.ok_or_else(windows::core::Error::empty)
        };
        let mut made = crate::diag::start_memory::watch(crate::diag::start_memory::Made::Own, || "the D3D12 device".to_owned(), make);
        let held = adapter::let_go();
        if held && !made.as_ref().is_ok_and(|device| device.GetDeviceRemovedReason().is_ok()) {
            drop(made);
            made = make();
        }
        let device = made?;
        tracing::info!(
            held,
            "host device: made while the card opened to choose it is still open: Windows gives the same device again \
             (COROQ_OPENED_CARD_HELD=0: let go first, and made anew)"
        );
        card_as::device(&device)?;
        #[cfg(test)]
        layer_for_test::tells(&device);
        if asked_device::asked() == Asked::Software {
            crate::tape::software_device_made(&device);
        }
        crate::diag::tdr::log();
        dred::say(&device, dred_on(), page_faults_on());
        dred::remove_after();
        places::ahead(&device);
        let static_samplers = crate::pipeline::sampler_order::make_first(&device);
        #[cfg(feature = "aftermath")]
        crate::diag::aftermath::enable_device_features(&device);
        enhanced_barriers(&device).map_err(|error| adapter::without_barriers(error, card.as_ref()))?;
        let mut o1 = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
        if device
            .CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS1, (&raw mut o1).cast(), size_of_val(&o1) as u32)
            .is_ok()
        {
            tracing::info!(min = o1.WaveLaneCountMin, max = o1.WaveLaneCountMax, "host device: wave lanes");
            crate::pipeline::translator::set_host_max_wave(o1.WaveLaneCountMax);
            crate::pipeline::amd::set_wave_lanes(o1.WaveLaneCountMin, o1.WaveLaneCountMax);
        }
        let mut o0 = D3D12_FEATURE_DATA_D3D12_OPTIONS::default();
        if device
            .CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, (&raw mut o0).cast(), size_of_val(&o0) as u32)
            .is_ok()
        {
            let doubles = o0.DoublePrecisionFloatShaderOps.as_bool();
            tracing::info!(
                doubles,
                "host device: double-precision float shader ops (without them 64-bit float wave sums are made of \
                 32-bit operations)"
            );
            crate::pipeline::translator::set_host_doubles(doubles);
        }
        let messages = debug
            .then(|| device.cast::<ID3D12InfoQueue>().ok())
            .flatten();
        let queue: ID3D12CommandQueue = match crate::presentation::framegen::streamline::device_made(&device) {
            Some(queue) => queue,
            None => device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })?,
        };
        let mut compute: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: crate::submission::queue::host_queues::COMPUTE_TYPE,
            ..Default::default()
        })?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let compute_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let copy_queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_COPY,
            ..Default::default()
        })?;
        let copy_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let tiles_fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let event = CreateEventW(None, false, false, None)?;
        let rtv_size = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
        let adapter = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|factory| factory.EnumAdapterByLuid::<IDXGIAdapter3>(device.GetAdapterLuid()))
            .ok();
        let ui_image_diag = crate::diag::ui_image::enabled();
        tracing::info!(ui_image_diag, "host device: D3D12 device made");
        let description = adapter.as_ref().and_then(|a| a.GetDesc1().ok());
        adapter::confirm(description.as_ref());
        crate::memory::sparse::configure_compat(&device, description.map_or(0, |d| d.VendorId));
        let description = description.map(vendor_profile::posed_description);
        let vendor = description.map_or(coroq_shader::emit::Vendor::Other, |d| {
            coroq_shader::emit::Vendor::from_pci(d.VendorId)
        });
        crate::pipeline::translator::set_host_vendor(vendor);
        if let Some(desc) = description {
            crate::pipeline::amd::configure(desc.VendorId, desc.DeviceId);
            crate::pipeline::intel::configure_as(desc.VendorId, capabilities::texels(&device));
        }
        native_half(&device, &queue, description.map(|d| d.VendorId));
        zeros_ordered(&device, &queue, description.map(|d| d.VendorId));
        if static_samplers.is_some() {
            places::settle(&device, &queue, adapter.as_ref());
        }
        let translator = crate::pipeline::translator::chosen();
        tracing::info!(
            ?vendor,
            kill_exits = translator.kill_exits(),
            kills_go_on = translator.kills_go_on(),
            "host device: translation profile (kill_exits: killed pixels leave at the kill; kills_go_on: every pixel goes on past the kill, the killed ones discarded at the export; COROQ_KILL_EXITS)"
        );
        tracing::info!(
            "host device: {} (COROQ_KILL_EXITS: auto by adapter, two programs of RX 9000 cards leaving at the kill; \
             0 off, 1 on, go-on; rdna-exclusions: five programs leave at the kill; quad-exclusions: six programs of \
             RX 7000 and 9000 cards read their quad at the kill)",
            kill_exits::line(
                std::env::var("COROQ_KILL_EXITS").ok().as_deref(),
                translator.kill_exits(),
                translator.kills_go_on(),
                translator.host_vendor()
            )
        );
        tracing::info!(
            helper_at_entry = translator.helper_at_entry(),
            "host device: pixels that go on past their kills ask whether they are helpers once, at the entry, not in \
             each texture loop (COROQ_HELPER_AT_ENTRY: auto on RDNA 2 and RDNA 3 cards and in four programs on \
             RDNA 4 cards, off on others; 0 off, 1 on)"
        );
        tracing::info!(
            lane_bits_stay = translator.lane_bits_stay(),
            "host device: yes/no values of a shader are worked out again in each block that reads them, not shared \
             between blocks (COROQ_AMD_LOCAL_LANE_BITS: auto on RDNA 2 cards, off on others; 0 off, 1 on)"
        );
        tracing::info!(
            places_values = translator.places_values(),
            "host device: a compute shader that repeats much of its arithmetic in several branches makes it once \
             (COROQ_AMD_PLACE_VALUES: auto on AMD cards, off on others; 0 off, 1 on)"
        );
        tracing::info!(
            whole_lane_reads = translator.whole_lane_reads(),
            "host device: a number of 16 bits read from another pixel or thread is read with the whole word it comes from \
             (COROQ_AMD_WHOLE_LANE_READS: auto on AMD cards, off on others; 0 off, 1 on)"
        );
        let parks = mesh_park::settle(std::env::var("COROQ_MESH_PARK").ok().as_deref(), translator.host_vendor());
        tracing::info!("host device: {parks} (COROQ_MESH_PARK: auto on Intel cards, off on others; 0 off, 1 on)");
        tracing::info!(
            "host device: {} (COROQ_USER_DATA_DYNAMIC_ROW: auto on NVIDIA cards, off on others; 0 off, 1 on)",
            user_rows::line(
                std::env::var("COROQ_USER_DATA_DYNAMIC_ROW").ok().as_deref(),
                translator.user_data_dynamic_row(),
                translator.host_vendor()
            )
        );
        if let Some(desc) = adapter.as_ref().and_then(|a| a.GetDesc1().ok()) {
            let (maker, chip) = vendor_profile::posed(desc.VendorId, desc.DeviceId);
            arc::configure(maker, chip, lost_before());
            submit_check::start(maker, chip);
            batch_lifetime::start(maker, chip);
            let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..len]);
            let driver = adapter.as_ref().and_then(|a| a.CheckInterfaceSupport(&IDXGIDevice::IID).ok()).map_or_else(
                || "unknown".to_owned(),
                |v| crate::overlay::panel::system::driver_version(v as u64, desc.VendorId),
            );
            tracing::info!("host device: card {name}, driver {driver}");
            let _ = CARD.set(format!("{name}, driver {driver}"));
        }
        gpu_upload::report(&device);
        let compute_queue = compute_queue::made(&device, &mut compute);
        Ok(Host {
            compute_queue,
            batch_copies: copy_queue::batch::Policy::query(&device),
            device,
            queues: [queue, compute],
            fences: [fence, compute_fence],
            submitted: Mutex::new([0; 2]),
            signalled: [const { std::sync::atomic::AtomicU64::new(0) }; 2],
            waited: Mutex::new([0; 2]),
            ordered: [const { std::sync::atomic::AtomicU64::new(0) }; 2],
            sends_made: std::sync::atomic::AtomicBool::new(false),
            sends_at: std::sync::atomic::AtomicU64::new(0),
            copy_queue,
            copy_fence,
            copy_sent: std::sync::atomic::AtomicU64::new(0),
            copy_waited: Mutex::new([0; 2]),
            tiles_fence,
            tiles_sent: std::sync::atomic::AtomicU64::new(0),
            tiles_waited: std::sync::atomic::AtomicU64::new(0),
            event,
            rtv_size,
            messages,
            presenter: Mutex::new(None),
            adapter,
            static_samplers,
        })
    }
}

fn native_half(device: &ID3D12Device, queue: &ID3D12CommandQueue, vendor: Option<u32>) {
    let asked = std::env::var("COROQ_NATIVE_HALF").ok();
    let tried = match asked.as_deref().map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => vendor == Some(vendor_profile::AMD),
    };
    let on = tried && half_probe::matches(device, queue).unwrap_or(false);
    tracing::info!(
        tried,
        on,
        "host device: f16 narrowing with the card's own conversions once a probe finds them exact \
         (COROQ_NATIVE_HALF: auto on AMD cards, 0 off, 1 on any card)"
    );
    crate::pipeline::translator::set_host_native_half(on);
}

pub(crate) const ZERO_ORDER: &str = "COROQ_NATIVE_ZERO_ORDER";

fn zeros_ordered(device: &ID3D12Device, queue: &ID3D12CommandQueue, vendor: Option<u32>) {
    let asked = std::env::var(ZERO_ORDER).ok();
    let tried = match asked.as_deref().map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => vendor == Some(vendor_profile::NVIDIA),
    };
    let on = tried && zero_probe::matches(device, queue).unwrap_or(false);
    tracing::info!(
        tried,
        on,
        "host device: the larger and the smaller of two zeros left to the card once a probe finds that it orders them \
         as the console ({ZERO_ORDER}: auto on NVIDIA cards, 0 off, 1 on any card)"
    );
    crate::pipeline::translator::set_host_zeros_ordered(on);
}

pub(crate) const BARRIER_QUERY_FAILED: &str = "D3D12_OPTIONS12 feature query failed";

fn enhanced_barriers(device: &ID3D12Device) -> windows::core::Result<()> {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
    unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS12, (&raw mut options).cast(), size_of_val(&options) as u32)
    }
    .map_err(|error| {
        tracing::warn!(%error, "host device: enhanced barriers query failed");
        windows::core::Error::new(error.code(), BARRIER_QUERY_FAILED)
    })?;
    if !options.EnhancedBarriersSupported.as_bool() {
        return Err(windows::core::Error::new(
            DXGI_ERROR_UNSUPPORTED,
            "the host device has no D3D12 enhanced barriers (D3D12_OPTIONS12.EnhancedBarriersSupported), which \
             the layer requires",
        ));
    }
    device.cast::<ID3D12Device10>().map_err(|e| {
        windows::core::Error::new(
            e.code(),
            "the host device is no ID3D12Device10 (D3D12 enhanced barriers: a texture made in a layout), which the \
             layer requires",
        )
    })?;
    crate::submission::allocators::closed_list(crate::submission::allocators::DIRECT, device)?
        .cast::<ID3D12GraphicsCommandList7>()
        .map(drop)
        .map_err(|e| {
            windows::core::Error::new(
                e.code(),
                "the host device's command lists are no ID3D12GraphicsCommandList7 (D3D12 enhanced barriers), \
                 which the layer requires",
            )
        })
}

impl Host {
    pub(crate) fn wait_for_memory(&self, fence: &ID3D12Fence, value: u64) -> bool {
        let queues = self.queues.iter().chain([&self.copy_queue]).chain(copy_queue::scatter_made());
        queues.fold(true, |all, queue| {
            let waits = unsafe { queue.Wait(fence, value) }.is_ok();
            queue_trail::wait(queue, fence, value);
            all && waits
        })
    }

    pub(crate) fn mesh_shaders(&self) -> bool {
        static MESH: OnceLock<bool> = OnceLock::new();
        *MESH.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
            let mut model = D3D12_FEATURE_DATA_SHADER_MODEL {
                HighestShaderModel: D3D_SHADER_MODEL_6_6,
            };
            let ok = unsafe {
                self.device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS7,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
                    && self
                        .device
                        .CheckFeatureSupport(
                            D3D12_FEATURE_SHADER_MODEL,
                            (&raw mut model).cast(),
                            size_of_val(&model) as u32,
                        )
                        .is_ok()
            };
            let mesh = ok
                && options.MeshShaderTier != D3D12_MESH_SHADER_TIER_NOT_SUPPORTED
                && model.HighestShaderModel.0 >= D3D_SHADER_MODEL_6_6.0;
            tracing::info!(supported = mesh, "host device: mesh shaders");
            mesh
        })
    }

    pub(crate) fn card_name(&self) -> Option<String> {
        let desc = unsafe { self.adapter.as_ref()?.GetDesc1() }.ok()?;
        let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        Some(String::from_utf16_lossy(&desc.Description[..end]))
    }

    pub(crate) fn barycentrics(&self) -> bool {
        static WEIGHTS: OnceLock<bool> = OnceLock::new();
        *WEIGHTS.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS3::default();
            let ok = unsafe {
                self.device.CheckFeatureSupport(
                    D3D12_FEATURE_D3D12_OPTIONS3,
                    (&raw mut options).cast(),
                    size_of_val(&options) as u32,
                )
            }
            .is_ok();
            ok && options.BarycentricsSupported.as_bool()
        })
    }

    pub(crate) fn format_casting(&self) -> (Option<&'static ID3D12Device10>, bool, bool) {
        static CASTING: OnceLock<(Option<ID3D12Device10>, bool, bool)> = OnceLock::new();
        let (device, relaxed, device10) = CASTING.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
            let ok = unsafe {
                self.device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS12,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
            };
            let relaxed = ok && options.RelaxedFormatCastingSupported.as_bool();
            let device = self.device.cast::<ID3D12Device10>().ok();
            let device10 = device.is_some();
            (device.filter(|_| relaxed), relaxed, device10)
        });
        (device.as_ref(), *relaxed, *device10)
    }

    pub(crate) fn device10(&self) -> Option<&'static ID3D12Device10> {
        static DEVICE: OnceLock<Option<ID3D12Device10>> = OnceLock::new();
        DEVICE.get_or_init(|| self.device.cast().ok()).as_ref()
    }

    pub(crate) fn depth_bounds(&self) -> bool {
        static BOUNDS: OnceLock<bool> = OnceLock::new();
        *BOUNDS.get_or_init(|| {
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS2::default();
            let ok = unsafe {
                self.device
                    .CheckFeatureSupport(
                        D3D12_FEATURE_D3D12_OPTIONS2,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
            };
            let supported = ok && options.DepthBoundsTestSupported.as_bool();
            tracing::info!(supported, "host device: depth bounds test");
            supported
        })
    }

    pub(crate) fn log_messages(&self) -> Option<String> {
        #[cfg(test)]
        submit::early::says_for_test();
        let Some(queue) = &self.messages else {
            return None;
        };
        let mut first_error = None;
        unsafe {
            for i in 0..queue.GetNumStoredMessages() {
                let mut size = 0;
                if queue.GetMessage(i, None, &mut size).is_err() || size == 0 {
                    continue;
                }
                let mut buffer = vec![0u64; size.div_ceil(8)];
                let message = buffer.as_mut_ptr().cast::<D3D12_MESSAGE>();
                if queue.GetMessage(i, Some(message), &mut size).is_ok() {
                    let m = &*message;
                    let text = std::slice::from_raw_parts(m.pDescription, m.DescriptionByteLength);
                    let text = String::from_utf8_lossy(text);
                    let text = text.trim_end_matches('\0');
                    if let Some(times) = debug_layer::worth_a_line(m.ID.0, text) {
                        tracing::warn!(id = m.ID.0, severity = m.Severity.0, times, "D3D12 debug layer: {text}");
                    }
                    if m.Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0 && first_error.is_none() {
                        first_error = Some(text.to_owned());
                    }
                }
            }
            queue.ClearStoredMessages();
        }
        first_error
    }
}
