// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port for IndicaFX wiring (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use super::*;
use super::flights::settle_now;
use super::meter::Meter;
use super::submit::FINISHED;
use crate::overlay::bench::drain::{self, Work};
use crate::diag::dark_entry::{self, Route, Source};
use crate::diag::long_present::{self, Part};
use crate::presentation::keep_alive::By;

#[derive(Default)]
struct PresentsAhead {
    flying: std::collections::VecDeque<(u64, std::time::Instant)>,
    air: latency::Samples,
    call: latency::Samples,
    land: latency::Samples,
    latency: latency::Stats,
}

static PRESENTS_AHEAD: Mutex<Option<PresentsAhead>> = Mutex::new(None);

fn presents_ahead() -> std::sync::MutexGuard<'static, Option<PresentsAhead>> {
    PRESENTS_AHEAD.lock().unwrap_or_else(|e| e.into_inner())
}

fn record_unwaited_present(flown: u64, air: u64, call: std::time::Duration) {
    let mut p = presents_ahead();
    let p = p.get_or_insert_with(PresentsAhead::default);
    p.air.record(air);
    p.call.record(call.as_micros() as u64);
    p.flying.push_back((flown, std::time::Instant::now()));
}

fn present_max_inflight_of(value: &str) -> usize {
    match value.trim().parse::<usize>() {
        Ok(limit @ 0..=8) => limit,
        _ => {
            tracing::warn!(value, "presents: COROQ_PRESENT_MAX_INFLIGHT takes 0 (no limit) or 1 to 8; no limit");
            0
        }
    }
}

fn explicit_max_inflight() -> Option<usize> {
    static LIMIT: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    *LIMIT.get_or_init(|| {
        let limit = std::env::var_os("COROQ_PRESENT_MAX_INFLIGHT").map(|value| present_max_inflight_of(&value.to_string_lossy()));
        if let Some(limit) = limit {
            tracing::info!(
                limit,
                "presents: at most this many present copies the card has not finished, 0 for no limit, on every route \
                 (COROQ_PRESENT_MAX_INFLIGHT)"
            );
        }
        limit
    })
}

fn paced_in_flight(explicit: Option<usize>, plain: bool, buffers: u32) -> usize {
    explicit.unwrap_or_else(|| if plain { buffers.saturating_sub(2) as usize } else { 0 })
}

fn generator_effective() -> bool {
    use crate::presentation::framegen::dlssfg;
    dlssfg::requested_now() && (dlssfg::running().is_some() || dlssfg::will_generate())
}

pub(crate) fn images_are_generated() -> bool {
    use crate::presentation::framegen::{fsrswap, streamline, xefg};
    streamline::live() || xefg::live() || fsrswap::taken() || generator_effective()
}

fn plain_route(own_queue: bool, warping: bool) -> bool {
    !own_queue
        && !warping
        && !crate::presentation::framegen::streamline::live()
        && !crate::presentation::framegen::xefg::live()
        && !crate::presentation::framegen::fsrswap::taken()
        && !generator_effective()
        && crate::presentation::reflex::presenting() == 0
}

fn present_max_inflight(buffers: u32) -> usize {
    let explicit = explicit_max_inflight();
    if explicit.is_some() {
        return paced_in_flight(explicit, false, buffers);
    }
    let warping = crate::presentation::framewarp::setting() || crate::presentation::framewarp::input::wanted();
    let plain = plain_route(super::present_queue::swap_chain_queue().is_some(), warping);
    paced_in_flight(None, plain, buffers)
}

fn oldest_excess_flight<T>(ahead: &[(T, u64)], finished: u64, limit: usize) -> Option<u64> {
    if limit == 0 {
        return None;
    }
    let mut count = 0;
    let mut oldest = u64::MAX;
    for &(_, flown) in ahead {
        if flown > finished {
            count += 1;
            oldest = oldest.min(flown);
        }
    }
    (count >= limit).then_some(oldest)
}

#[cfg(test)]
mod inflight_tests {
    use super::{COMPOSED, STRAIGHT, covers, native_buffers_of, oldest_excess_flight, paced_in_flight, present_max_inflight_of, shown_as};

    #[test]
    fn a_window_covers_its_screen_or_the_desktop_composes_it() {
        let (first, second) = ([0, 0, 3440, 1440], [-1920, 200, 0, 1280]);
        assert!(covers([0, 0], [3440, 1440], first) && covers([-1920, 200], [1920, 1080], second));
        assert!(covers([-8, -8], [3456, 1456], first), "a maximised window goes past the edges");
        for (corner, size) in [([0, 0], [3440, 1439]), ([1, 0], [3440, 1440]), ([440, 0], [2560, 1440]), ([0, 0], [1920, 1080])] {
            assert!(!covers(corner, size, first), "{corner:?} {size:?}");
        }
    }

    #[test]
    fn a_window_is_known_as_shown_even_where_the_system_says_nothing() {
        assert_eq!([true, false].map(|covers| shown_as(None, || covers)), [STRAIGHT, COMPOSED]);
        for said in [COMPOSED, 1, STRAIGHT, 3] {
            assert_eq!(shown_as(Some(said), || unreachable!()), said);
        }
    }

    #[test]
    fn the_graphics_queue_swap_chain_takes_three_buffers_by_default() {
        assert_eq!(native_buffers_of(None), 3);
        assert_eq!(native_buffers_of(Some("invalid")), 3);
        assert_eq!(native_buffers_of(Some("1")), 2);
        assert_eq!(native_buffers_of(Some(" 3 ")), 3);
        assert_eq!(native_buffers_of(Some("4")), 4);
        assert_eq!(native_buffers_of(Some("8")), 4);
    }

    #[test]
    fn a_plain_route_holds_its_flights_to_the_buffers_less_two_and_an_explicit_limit_wins() {
        for buffers in 2..=4 {
            assert_eq!(paced_in_flight(None, true, buffers), (buffers - 2) as usize);
            assert_eq!(paced_in_flight(None, false, buffers), 0);
            for plain in [false, true] {
                assert_eq!(paced_in_flight(Some(3), plain, buffers), 3);
                assert_eq!(paced_in_flight(Some(0), plain, buffers), 0);
            }
        }
    }

    #[test]
    fn the_limit_takes_only_none_or_one_to_eight() {
        for limit in 0..=8 {
            assert_eq!(present_max_inflight_of(&format!(" {limit} ")), limit);
        }
        for value in ["", "-1", "9", "1.5", "yes", "18446744073709551616"] {
            assert_eq!(present_max_inflight_of(value), 0);
        }
    }

    #[test]
    fn the_oldest_unfinished_copy_is_waited_for_in_reused_slots() {
        let ahead = [((), 14), ((), 0), ((), 9), ((), 12), ((), 7)];
        assert_eq!(oldest_excess_flight(&ahead, 0, 0), None);
        assert_eq!(oldest_excess_flight(&ahead, 7, 4), None);
        assert_eq!(oldest_excess_flight(&ahead, 7, 3), Some(9));
        assert_eq!(oldest_excess_flight(&ahead, 7, 2), Some(9));
        assert_eq!(oldest_excess_flight(&ahead, 9, 2), Some(12));
        assert_eq!(oldest_excess_flight(&ahead, 12, 2), None);
        assert_eq!(oldest_excess_flight(&ahead, 12, 1), Some(14));
        assert_eq!(oldest_excess_flight(&ahead, 14, 1), None);
    }
}

pub(super) fn presents_landed(last: u64) {
    let mut p = presents_ahead();
    let Some(p) = p.as_mut() else { return };
    while let Some(&(flown, since)) = p.flying.front() {
        if flown > last {
            break;
        }
        p.flying.pop_front();
        p.land.record(since.elapsed().as_micros() as u64);
    }
}

pub(super) fn presents_ahead_line() {
    let mut p = presents_ahead();
    let Some(p) = p.as_mut() else { return };
    if p.call.count == 0 && p.latency.is_empty() {
        return;
    }
    let report = |line: std::fmt::Arguments<'_>| {
        if SwapChain::measuring_latency() {
            tracing::info!(target: "coroq_gpu::host", "{line}");
        } else {
            tracing::debug!(target: "coroq_gpu::host", "{line}");
        }
    };
    report(format_args!(
        "presents sent ahead: {} since the last line; earlier presents the card had not finished at each: {:.2} on \
         average, {} at most; the swap chain's Present call {:.2} ms on average, {:.1} ms the longest; from that call \
         to the present's flight landing {:.1} ms on average, {:.1} ms the longest ({} landed){}",
        p.call.count,
        p.air.mean(),
        p.air.max,
        p.call.mean() / 1000.0,
        p.call.max as f64 / 1000.0,
        p.land.mean() / 1000.0,
        p.land.max as f64 / 1000.0,
        p.land.count,
        p.latency,
    ));
    p.air = latency::Samples::default();
    p.call = latency::Samples::default();
    p.land = latency::Samples::default();
    p.latency = latency::Stats::default();
}

pub(crate) fn match_display_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    Some(match format.0 {
        27..=32 => DXGI_FORMAT_R8G8B8A8_UNORM,
        87 | 90 | 91 => DXGI_FORMAT_B8G8R8A8_UNORM,
        23..=25 => DXGI_FORMAT_R10G10B10A2_UNORM,
        9..=14 => DXGI_FORMAT_R16G16B16A16_FLOAT,
        _ => return None,
    })
}

const BACK_BUFFER_COUNT: u32 = 2;

const OWN_QUEUE_BUFFERS: u32 = 4;

const NATIVE_BUFFERS: u32 = 3;

fn native_buffers_of(value: Option<&str>) -> u32 {
    value.and_then(|v| v.trim().parse::<u32>().ok()).map_or(NATIVE_BUFFERS, |n| n.clamp(2, 4))
}

fn native_buffers() -> u32 {
    static COUNT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *COUNT.get_or_init(|| {
        let count = native_buffers_of(std::env::var("COROQ_SWAPCHAIN_BUFFERS").ok().as_deref());
        tracing::info!(
            count,
            "swap chain: {count} buffers where it presents from the graphics queue without Streamline, XeSS or Frame \
             Warp, and the present copies the card has not finished held to {} there unless asked otherwise \
             (COROQ_SWAPCHAIN_BUFFERS, 2 to 4)",
            count.saturating_sub(2)
        );
        count
    })
}

pub(crate) fn back_buffers() -> u32 {
    let buffers = match crate::presentation::framegen::streamline::buffers() {
        Some(buffers) => buffers,
        None if crate::presentation::framegen::xefg::asked() || crate::presentation::framewarp::setting() => BACK_BUFFER_COUNT,
        None => native_buffers(),
    };
    if super::present_queue::swap_chain_queue().is_some() { buffers.max(OWN_QUEUE_BUFFERS) } else { buffers }
}

fn follow_buffers(buffers: u32) {
    let fallback = super::present_queue::swap_chain_queue().is_none();
    crate::submission::slotfree::follow_swap_chain(if fallback { buffers } else { 0 });
}

fn vsync_period(vsync: bool) -> Option<std::time::Duration> {
    if !vsync || !crate::submission::frame::paced_interval().is_zero() {
        return None;
    }
    screen_interval()
}

pub(crate) fn screen_interval() -> Option<std::time::Duration> {
    vblanks::exact_refresh(shown_window()?).and_then(refresh_ns).map(std::time::Duration::from_nanos)
}

pub(crate) fn interval_waited_for() -> Option<std::time::Duration> {
    screen_interval().or_else(|| Some(SEEN_NS.load(Ordering::Relaxed)).filter(|&ns| ns != 0).map(std::time::Duration::from_nanos))
}

fn refresh_ns(refresh: vblanks::Refresh) -> Option<u64> {
    let (num, den) = (u128::from(refresh.num), u128::from(refresh.den));
    (num != 0 && den != 0).then(|| u64::try_from(den * 1_000_000_000 / num).unwrap_or(u64::MAX))
}

static SYNCED_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SYNCED_WITHOUT_ROOM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const SYNCED_TO_AN_UNKNOWN: u64 = u64::MAX;
static SEEN_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn vsynced() -> bool {
    SYNCED_NS.load(Ordering::Relaxed) != 0
}

pub(crate) fn refresh_waited_for() -> Option<std::time::Duration> {
    let ns = SYNCED_NS.load(Ordering::Relaxed);
    (ns != SYNCED_TO_AN_UNKNOWN).then(|| std::time::Duration::from_nanos(ns))
}

fn waits_for_a_rate_nobody_knows() -> bool {
    refresh_waited_for().is_none() && SEEN_NS.load(Ordering::Relaxed) == 0
}

pub(crate) fn held_by_the_screen() -> bool {
    vsynced() && !crate::submission::frame::under_the_screen()
}

fn synced_without_room(
    own: bool, forced: Option<crate::presentation::reflex::screen_sync::Forced>, refresh: Option<vblanks::Refresh>, not_known: bool,
) -> bool {
    use crate::presentation::reflex::screen_sync::Forced;
    let known = refresh.filter(|&refresh| refresh_ns(refresh).is_some());
    let holds = |vblanks::Refresh { num, den }| crate::submission::frame::screen_holds((num, den), pictures_a_step());
    let room = known.map_or(not_known, holds);
    (own || forced == Some(Forced::Fixed)) && !room
}

fn pictures_a_step() -> u32 {
    2 * (1 + crate::presentation::framegen::dlssfg::fewest_with_the_middle())
}

fn note_vsync(host: &Host, swap_chain: &SwapChain) {
    use crate::presentation::framegen::dlssfg;
    use crate::presentation::reflex::{driver_settings, screen_sync};
    let own = swap_chain.vsync() && !swap_chain.tearing();
    let forced = screen_sync::forced(host).filter(|_| !own);
    let refresh = if own || forced.is_some() { shown_window().and_then(vblanks::exact_refresh) } else { None };
    let ns = refresh.and_then(refresh_ns).unwrap_or(SYNCED_TO_AN_UNKNOWN);
    let synced = own || forced.is_some() && (dlssfg::set_to_generate() || crate::presentation::middle_image::shown());
    SYNCED_NS.store(if synced { ns } else { 0 }, Ordering::Relaxed);
    let waits = own || forced == Some(screen_sync::Forced::Fixed);
    let not_known = waits && refresh.is_none() && screen_clock::goes_on_one_not_known();
    let by_its_clock = match (shown_window(), refresh) {
        (Some(window), Some(refresh)) => {
            screen_clock::known(window, refresh);
            None
        }
        (Some(window), None) if not_known => screen_clock::proven(window, &swap_chain.raw),
        _ => None,
    };
    let seen = if not_known { screen_clock::seen().and_then(refresh_ns) } else { None };
    SEEN_NS.store(seen.unwrap_or(0), Ordering::Relaxed);
    SYNCED_WITHOUT_ROOM.store(synced_without_room(own, forced, refresh.or(by_its_clock), not_known), Ordering::Relaxed);
    let follows = forced == Some(screen_sync::Forced::Follows);
    let refresh = refresh.map(|refresh| (refresh.num, refresh.den));
    crate::submission::frame::screen_waited_for(refresh, follows, driver_settings::most_pictures());
    crate::submission::frame::note_vsync(vsync_period(own));
}

#[cfg(test)]
mod after_reads;
mod at_rest;
mod behind;
mod exclusive;
mod latency;
pub(super) mod middle;
pub(crate) mod one_at_a_time;
pub(super) mod other_screen;
pub(super) mod room;
mod screen_clock;
pub(crate) mod stuck;
mod tearing;
mod vblanks;
pub(crate) mod warm_release;

pub(crate) use exclusive::window_event as exclusive_window_event;
#[cfg(test)]
pub(crate) use latency::generator_lets_go;
pub(crate) use tearing::SwapChain;

pub(super) struct Presenter {
    pacing: latency::Binding,
    swap_chain: SwapChain,
    buffers: u32,
    layout: crate::presentation::display::Layout,
    format: DXGI_FORMAT,
    copy: HostList,
    ahead: Vec<(HostList, u64)>,
    meter: Meter,
    keep: Keep,
    composed: u64,
    stand_ins: super::present_queue::StandIns,
    hdr_tried: bool,
    whole: Option<middle::Whole>,
    generated: Option<u64>,
}

impl Presenter {
    fn is_read_no_more(&mut self) -> bool {
        let kept = self.keep.wait();
        at_rest::the_queue_that_shows() && kept
    }
}

#[derive(Default)]
struct Keep {
    picture: Option<KeptPicture>,
    lists: Vec<KeepList>,
    fence: Option<ID3D12Fence>,
    sent: u64,
    retiring: Vec<(u64, crate::overlay::Kept)>,
    refused: Option<([u32; 2], DXGI_FORMAT)>,
}

struct KeptPicture {
    texture: ID3D12Resource,
    size: [u32; 2],
    format: DXGI_FORMAT,
    fresh: bool,
    at: std::time::Instant,
}

impl KeptPicture {
    unsafe fn takes(&self, list: &ID3D12GraphicsCommandList, shown: &ID3D12Resource) {
        let (rest, write) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
        unsafe {
            list.ResourceBarrier(&[transition(&self.texture, rest, write)]);
            list.CopyResource(&self.texture, shown);
            list.ResourceBarrier(&[transition(&self.texture, write, rest)]);
        }
    }
}

struct KeepList {
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    sent: u64,
}

const KEEP_LISTS: usize = 4;

pub(super) fn picture_desc(
    [width, height]: [u32; 2],
    format: DXGI_FORMAT,
    flags: D3D12_RESOURCE_FLAGS,
) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        Flags: flags,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    }
}

impl Keep {
    fn finished(&self) -> u64 {
        self.fence.as_ref().map_or(0, |f| unsafe { f.GetCompletedValue() })
    }

    fn wait(&mut self) -> bool {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while self.finished() < self.sent && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        let finished = self.finished();
        self.retiring.retain(|(value, _)| *value > finished);
        finished >= self.sent
    }

    fn picture_for(&mut self, device: &ID3D12Device, size: [u32; 2], format: DXGI_FORMAT) -> bool {
        if self.picture.as_ref().is_some_and(|k| k.size == size && k.format == format) {
            return true;
        }
        if self.refused == Some((size, format)) {
            return false;
        }
        self.let_go("another size or format");
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = picture_desc(size, format, D3D12_RESOURCE_FLAG_NONE);
        let mut made: Option<ID3D12Resource> = None;
        let result = unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_SOURCE, None, &mut made)
        };
        match (result, made) {
            (Ok(()), Some(texture)) => {
                let mb = size[0] as f64 * f64::from(size[1]) * f64::from(bytes_per_pixel(format)) / 1048576.0;
                tracing::info!(
                    width = size[0],
                    height = size[1],
                    format = format.0,
                    "keep-alive: a copy of the title's light pictures made, {mb:.0} MB on the card (let go {} s after the last)",
                    crate::presentation::keep_alive::LET_GO.as_secs()
                );
                self.picture = Some(KeptPicture { texture, size, format, fresh: false, at: std::time::Instant::now() });
                true
            }
            (result, _) => {
                tracing::warn!(error = ?result.err(), width = size[0], height = size[1], "keep-alive: no copy of the picture (not tried again at this size)");
                self.refused = Some((size, format));
                false
            }
        }
    }

    fn shown(&self, size: [u32; 2], format: DXGI_FORMAT) -> Option<&KeptPicture> {
        self.picture.as_ref().filter(|kept| kept.fresh && kept.size == size && kept.format == format)
    }

    fn let_go(&mut self, why: &str) {
        if let Some(old) = self.picture.take() {
            self.wait();
            tracing::info!("keep-alive: the copy of the picture let go ({why})");
            drain::retire(Work::Replacement, old.texture);
        }
    }

    fn presented(&mut self, kept: bool) {
        let now = std::time::Instant::now();
        let stale = match self.picture.as_mut() {
            Some(k) => {
                k.fresh = kept;
                if kept {
                    k.at = now;
                }
                !kept && now.duration_since(k.at) >= crate::presentation::keep_alive::LET_GO
            }
            None => false,
        };
        if stale {
            self.let_go("no light picture for a while");
        }
    }
}

fn bytes_per_pixel(format: DXGI_FORMAT) -> u32 {
    if format == DXGI_FORMAT_R16G16B16A16_FLOAT { 8 } else { 4 }
}

fn snap(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    by_title: bool,
) -> Option<crate::diag::shown_snaps::Snap> {
    if !crate::diag::shown_snaps::due(by_title) {
        return None;
    }
    unsafe { list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]) };
    let snap = crate::diag::shown_snaps::record(device, list, back);
    unsafe { list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]) };
    snap
}

fn stays_until_read<'a>(shown: impl Iterator<Item = &'a std::sync::Arc<crate::textures::resource::HostTexture>>) {
    super::retire_sent(shown.cloned().collect::<Vec<_>>());
}

fn said_once(error: &windows::core::Error, what: &str) {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(target: "coroq_gpu::host", error = %error, "{what} (said once)");
    }
}

impl Host {
    pub(crate) fn present(
        &self,
        shown: &std::sync::Arc<crate::textures::resource::HostTexture>,
        over: &[std::sync::Arc<crate::textures::resource::HostTexture>],
        frame: u64,
    ) -> Option<bool> {
        let _zone = coroq_telemetry::zone!("present: copy and Present");
        dark_entry::at_host(frame);
        super::issue::drain(super::issue::Why::Present);
        let texture = &shown.texture;
        let desc = unsafe { texture.GetDesc() };
        let Some(scene_format) = match_display_format(desc.Format) else {
            tracing::warn!(target: "coroq_gpu::host", format = desc.Format.0, "present: a picture of this format cannot be presented");
            return None;
        };
        let hdr = crate::presentation::hdr::on();
        let format = if hdr { crate::presentation::hdr::FORMAT } else { scene_format };
        let over: Vec<(&std::sync::Arc<crate::textures::resource::HostTexture>, DXGI_FORMAT, u32, u32)> = over
            .iter()
            .filter_map(|plane| {
                let of = unsafe { plane.texture.GetDesc() };
                let Some(viewed) = match_display_format(of.Format) else {
                    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                    if !ONCE.swap(true, Ordering::Relaxed) {
                        tracing::warn!(target: "coroq_gpu::host", format = of.Format.0, "present: a plane of this format is not shown (said once)");
                    }
                    return None;
                };
                Some((plane, viewed, of.Width as u32, of.Height))
            })
            .collect();
        let own = (desc.Width as u32, desc.Height);
        if crate::presentation::upscale::first_picture::last_one_stays() {
            if crate::presentation::framegen::hudless::looking() {
                drop(crate::presentation::framegen::hudless::take(
                    texture,
                    over.is_empty(),
                    [own.0, own.1],
                    format,
                    "none: this picture is not shown, the last one stays on screen",
                ));
            }
            return None;
        }
        let mut trace = crate::presentation::framegen::trace::Frame::begin(frame, [own.0, own.1], format.0, over.len());
        let [width, height] = crate::presentation::planes::picture_size(
            [own.0, own.1],
            over.iter().map(|plane| [plane.2, plane.3]),
            crate::presentation::display::interface_centred(),
        );
        if !over.is_empty() {
            static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !ONCE.swap(true, Ordering::Relaxed) {
                tracing::debug!(
                    target: "coroq_gpu::host",
                    first = ?own,
                    over = ?over.iter().map(|plane| (plane.2, plane.3)).collect::<Vec<_>>(),
                    picture = ?(width, height),
                    frame,
                    "present: the title presents more than one plane; the later ones are blended over the first"
                );
            }
        }
        let mut presenter = long_present::locked(Part::SwapChain, &self.presenter);
        let refused = super::present_queue::elsewhere::gives_up();
        let shown_by_window = HWND(PRESENT_HWND.load(Ordering::Acquire) as *mut _);
        let moved = !refused && presenter.is_some() && super::present_queue::moves::asks_for_another_chain(shown_by_window, &self.device);
        if let Some(p) = presenter.as_mut()
            && (refused || moved || p.pacing.replace())
            && {
                let _part = long_present::inside(Part::Emptied);
                settle_now(WHY_SYNC);
                if refused || moved { crate::presentation::framegen::dlssfg::leaves_the_chain() } else { latency::generator_lets_go() }
            }
        {
            let _part = long_present::inside(Part::Emptied);
            if !super::present_queue::may_let_go(p.is_read_no_more(), "its replacement") {
                return None;
            }
            crate::diag::present_intervals::detach();
            long_present::detach();
            crate::diag::present_times::detach();
            drop(presenter.take());
            super::present_queue::leaves_if_refused();
            super::present_queue::moves::chain_let_go();
        }
        if presenter.is_none() {
            *presenter = match self.presenter([width, height], format) {
                Ok(p) => Some(p),
                Err(e) => {
                    tracing::warn!(target: "coroq_gpu::host", error = %e, "swap chain: not made");
                    latency::generator_lets_go();
                    return None;
                }
            };
        }
        let p = presenter.as_mut()?;
        p.whole = None;
        p.generated = None;
        super::present_queue::halfway::not_followed();
        let layout = crate::presentation::display::layout([width, height]);
        let [bw, bh] = layout.buffers;
        let lacks_buffers = crate::presentation::framegen::xefg::lacks_buffers();
        if (p.layout.buffers, p.format) != (layout.buffers, format) || lacks_buffers {
            trace.note(|d| d.resized = true);
            let _part = long_present::inside(Part::Emptied);
            settle_now(WHY_SYNC);
            let generated = crate::presentation::framegen::dlssfg::before_resize();
            crate::presentation::framewarp::before_resize();
            crate::presentation::framegen::streamline::swap_chain_changing();
            crate::presentation::framegen::xefg::swap_chain_changing();
            if !super::present_queue::may_let_go(p.is_read_no_more() && generated, "their new size") {
                return None;
            }
            let buffers = back_buffers();
            let resized = crate::presentation::framegen::xefg::asks_for_buffers(lacks_buffers, || {
                super::queue_lock::graphics::call(|| unsafe { p.swap_chain.resize(buffers, bw, bh, format) })
            });
            match resized {
                Ok(()) => {
                    p.format = format;
                    p.buffers = buffers;
                    follow_buffers(buffers);
                    crate::presentation::display::set_output_space(crate::presentation::display::OutputSpace::of(format, None));
                    p.hdr_tried = false;
                    tracing::info!(
                        target: "coroq_gpu::host",
                        width = bw,
                        height = bh,
                        picture = ?layout.picture,
                        format = format.0,
                        frame,
                        "swap chain: buffers made again for another size or format"
                    );
                    self.log_video_memory("right after the swap chain's buffers were made again");
                }
                Err(e) => {
                    tracing::warn!(target: "coroq_gpu::host", error = %e, width = bw, height = bh, "swap chain: not resized");
                    return None;
                }
            }
        } else if p.layout != layout {
            tracing::info!(target: "coroq_gpu::host", buffers = ?layout.buffers, picture = ?layout.picture, frame, "display: the picture placed anew");
        }
        p.layout = layout;
        if hdr && !p.hdr_tried {
            p.hdr_tried = true;
            crate::presentation::hdr::show_on(&p.swap_chain.raw);
        }
        let keep_now = crate::presentation::keep_alive::wanted() && p.keep.picture_for(&self.device, layout.buffers, format);
        let (scene_space, interface_space) = crate::presentation::hdr::frame();
        let crate::presentation::planes::Laying { lit, copied: whole, filter } = crate::presentation::planes::laying(
            hdr,
            format,
            (scene_space, scene_format),
            over.is_empty(),
            layout.copies([width, height]) && own == (width, height),
        );
        let source = |route| Source {
            size: [own.0, own.1],
            format: desc.Format.0,
            over: over.len(),
            layout,
            output: format.0,
            hdr,
            route,
        };
        let looking = crate::presentation::splash::look::wanted(frame);
        let curtain_looking = crate::overlay::curtain::wanted(frame);
        let read_at_once = crate::diag::capture::wanted(frame)
            || crate::diag::capture::is_full_capture_frame(frame)
            || looking
            || curtain_looking && !crate::overlay::curtain::looks_later();
        let read_now = read_at_once
            || curtain_looking && crate::overlay::curtain::look_stops_generation(crate::presentation::framegen::another_generates());
        trace.read_now = read_now;
        crate::presentation::upscale::sharpen::trim_idle();
        crate::presentation::framegen::hudless::release_idle();
        let with_the_middle = crate::presentation::middle_image::generated_asked() != crate::presentation::middle_image::Generated::Never;
        let followed = with_the_middle || crate::presentation::middle_image::neural_asked();
        let around = if followed { super::middle::around() } else { super::middle::Around::default() };
        let enhanced = crate::presentation::upscale::nr::present_among(self, shown, ([own.0, own.1], scene_format), around);
        let enhanced = crate::presentation::upscale::nr::candy::present(self, shown, enhanced, [own.0, own.1], scene_format);
        if enhanced.is_some() && crate::presentation::framegen::hudless::looking() {
            drop(crate::presentation::framegen::hudless::take(
                texture,
                over.is_empty(),
                [own.0, own.1],
                format,
                "none: neural rendering shows a picture of its own, this one is let go of",
            ));
        }
        let answer = enhanced.as_ref().and_then(|enhanced| enhanced.after.as_ref());
        let shown = enhanced.as_ref().map_or(shown, |enhanced| &enhanced.picture);
        let texture = &shown.texture;
        crate::presentation::upscale::sharpen::trim_disabled();
        crate::presentation::framewarp::trim_disabled();
        let laid: Vec<crate::presentation::framegen::dlssfg::Over> = over.iter().map(|plane| (plane.0, plane.1)).collect();
        let streamline = crate::presentation::framegen::streamline::live();
        let xefg = crate::presentation::framegen::xefg::live();
        if with_the_middle {
            trace.around = around;
        }
        if !streamline
            && !xefg
            && !matches!(p.pacing, latency::Binding::Waitable(_))
            && crate::presentation::framegen::dlssfg::present(
                self,
                &p.swap_chain,
                (shown, answer),
                &laid,
                [own.0, own.1],
                layout,
                (scene_format, format),
                &mut trace,
            )
        {
            static TRIM: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
                std::env::var("COROQ_FG_TRIM_STAND_INS").as_deref() != Ok("0")
            });
            if *TRIM && let Some(queue) = super::present_queue::swap_chain_queue() {
                p.stand_ins.release_unused(queue);
            }
            if with_the_middle {
                p.generated = middle::may_follow().then_some(frame).filter(|_| trace.around.one_after);
            }
            if trace.around.one_after {
                super::present_queue::halfway::followed_by_the_generator();
            }
            vblanks::release();
            note_vsync(self, &p.swap_chain);
            p.keep.presented(false);
            crate::presentation::keep_alive::title_presented();
            let timed = self.frame_time_end(frame, true);
            p.meter.frame(timed);
            dark_entry::input(frame, || source(Route::Paced), None);
            return Some(false);
        }
        if let Some((fence, value)) = answer {
            self.queue_after(crate::submission::queue::host_queues::GRAPHICS, fence, *value);
        }
        let own_queue = super::present_queue::swap_chain_queue();
        let stand_in = own_queue.and_then(|queue| p.stand_ins.take(&self.device, queue, layout.buffers, format));
        if super::present_queue::elsewhere::gives_up()
            || own_queue.is_some() && stand_in.is_none() && super::present_queue::stand_ins::nothing_to_draw_in(&self.device)
        {
            return None;
        }
        unsafe {
            let index = p.swap_chain.raw.GetCurrentBackBufferIndex();
            let Ok(back) = p.swap_chain.raw.GetBuffer::<ID3D12Resource>(index) else {
                return None;
            };
            let mut air = 0;
            let slot = if late() && !read_at_once {
                let mut finished = FINISHED.load(Ordering::Acquire);
                let limit = present_max_inflight(p.buffers);
                while let Some(oldest) = oldest_excess_flight(&p.ahead, finished, limit) {
                    super::flights::relay_wait(super::flights::WHY_PRESENT, |_| FINISHED.load(Ordering::Acquire) >= oldest);
                    finished = FINISHED.load(Ordering::Acquire);
                }
                let mut reusable = None;
                for (i, (_, batch)) in p.ahead.iter().enumerate() {
                    if *batch > finished {
                        air += 1;
                    } else if reusable.is_none() {
                        reusable = Some(i);
                    }
                }
                reusable.or_else(|| {
                    let list = self.new_list().ok()?;
                    list.close();
                    let index = p.ahead.len();
                    p.ahead.push((list, 0));
                    Some(index)
                })
            } else {
                None
            };
            let copy = slot.map_or(&p.copy, |i| &p.ahead[i].0);
            copy.reset();
            if let Some(scene) = enhanced.as_ref() {
                copy.hold(Box::new(scene.picture.clone()));
            }
            crate::diag::gpu_markers::name(copy.markers.list.load(Ordering::Relaxed), "the present's copy");
            let list = &copy.list;
            crate::diag::card_time::open_engine_list_timing(list, false, "layer: the present's copy");
            let warped = crate::presentation::framewarp::record(
                self,
                copy,
                &crate::presentation::framewarp::Shown {
                    texture: shown,
                    size: [own.0, own.1],
                    format: scene_format,
                    one_plane: over.is_empty(),
                    generating: streamline || xefg || crate::presentation::framegen::fsrswap::taken(),
                },
            );
            let composed: &ID3D12Resource = warped.as_ref().map_or(texture, |w| &w.texture);
            let composed_format = warped.as_ref().map_or(scene_format, |w| w.format);
            let whole = whole && composed_format == scene_format;
            let reads = if whole { crate::submission::barriers::ACCESS_COPY_SOURCE } else { crate::submission::barriers::ACCESS_SHADER_RESOURCE };
            let (mut read, mut unread) = crate::submission::barriers::bracket(shown, reads);
            for plane in &over {
                crate::submission::barriers::bracket_into(
                    plane.0,
                    crate::submission::barriers::ACCESS_SHADER_RESOURCE,
                    &mut read,
                    &mut unread,
                );
            }
            crate::submission::barriers::record_textures(list, &read);
            let (target, rest) = match &stand_in {
                Some((_, texture)) => (texture, D3D12_RESOURCE_STATE_COPY_SOURCE),
                None => (&back, D3D12_RESOURCE_STATE_PRESENT),
            };
            let drawn = !whole || !over.is_empty();
            let mut state = rest;
            let to = |state: &mut D3D12_RESOURCE_STATES, next: D3D12_RESOURCE_STATES| {
                list.ResourceBarrier(&[transition(target, *state, next)]);
                *state = next;
            };
            if whole {
                to(&mut state, D3D12_RESOURCE_STATE_COPY_DEST);
                list.CopyResource(target, composed);
            }
            let laid_as = middle::Whole { frame, lit: lit.then_some((scene_space, interface_space)), copied: whole, filter };
            if drawn {
                to(&mut state, D3D12_RESOURCE_STATE_RENDER_TARGET);
                self.lay_planes(list, target, (&layout, format), (composed, composed_format), &laid, laid_as);
            }
            let sl_bare = streamline && !lit && crate::presentation::framegen::streamline::bare_wanted();
            if sl_bare {
                let copy_picture = crate::presentation::framegen::hudless::take(texture, over.is_empty(), [own.0, own.1], format, "DLSS (Streamline)");
                crate::presentation::framegen::streamline::draw_bare(
                    self,
                    copy,
                    &layout,
                    format,
                    composed,
                    scene_format,
                    filter,
                    whole,
                    over.is_empty(),
                    copy_picture,
                    crate::overlay::shown(),
                    |ui, ui_format| {
                        let mut any = false;
                        for plane in &over {
                            any |= crate::presentation::planes::record(self, list, ui, &layout, ui_format, &plane.0.texture, plane.1, true);
                        }
                        any
                    },
                );
            }
            let small = crate::overlay::bench::flicker::due()
                .then(|| {
                    use crate::submission::barriers::{ACCESS_SHADER_RESOURCE, bracket, record_textures};
                    record_textures(list, &unread);
                    let (there, from) = bracket(shown, ACCESS_SHADER_RESOURCE);
                    record_textures(list, &there);
                    let small = crate::overlay::bench::flicker::record(self, list, texture, scene_format, [own.0, own.1], frame);
                    record_textures(list, &from);
                    record_textures(list, &read);
                    small
                })
                .flatten();
            let capture = crate::diag::capture::wanted(frame)
                .then(|| {
                    if drawn {
                        to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                        crate::diag::capture::record_texture_readback(&self.device, list, target)
                    } else {
                        crate::diag::capture::record_texture_readback(&self.device, list, composed)
                    }
                })
                .flatten();
            let look = looking
                .then(|| {
                    if state != D3D12_RESOURCE_STATE_COPY_SOURCE {
                        to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    }
                    crate::presentation::splash::look::record(&self.device, list, target, layout.picture)
                })
                .flatten();
            let curtain_look = curtain_looking
                .then(|| {
                    use crate::submission::barriers::{ACCESS_COPY_SOURCE, bracket, record_textures};
                    let size = [own.0, own.1, own.0, own.1];
                    let on_output = if whole {
                        crate::overlay::curtain::record(&self.device, list, texture, [0, 0, size[2], size[3]], [own.0, own.1])
                    } else {
                        record_textures(list, &unread);
                        let (there, from) = bracket(shown, ACCESS_COPY_SOURCE);
                        record_textures(list, &there);
                        let look = crate::overlay::curtain::record(&self.device, list, texture, [0, 0, size[2], size[3]], [own.0, own.1]);
                        record_textures(list, &from);
                        record_textures(list, &read);
                        look
                    };
                    on_output.or_else(|| {
                        if state != D3D12_RESOURCE_STATE_COPY_SOURCE {
                            to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                        }
                        crate::overlay::curtain::record(&self.device, list, target, layout.picture, [width, height])
                    })
                })
                .flatten();
            let mut kept = false;
            if keep_now && let Some(k) = p.keep.picture.as_ref() {
                if state != D3D12_RESOURCE_STATE_COPY_SOURCE {
                    to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                }
                k.takes(list, target);
                kept = true;
            }
            let shot = crate::overlay::bench::shots::due(layout.buffers, format)
                .then(|| {
                    if state != D3D12_RESOURCE_STATE_COPY_SOURCE {
                        to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    }
                    crate::overlay::bench::shots::record(&self.device, list, target, layout.picture)
                })
                .flatten();
            let screenshot = crate::presentation::screenshot::due()
                .then(|| {
                    if state != D3D12_RESOURCE_STATE_COPY_SOURCE {
                        to(&mut state, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    }
                    crate::presentation::screenshot::record(&self.device, list, target, layout.picture)
                })
                .flatten();
            if state != D3D12_RESOURCE_STATE_COPY_DEST {
                to(&mut state, D3D12_RESOURCE_STATE_COPY_DEST);
            }
            let overlay = if crate::overlay::shown() { crate::overlay::record(self, list, target, format, bw, bh, false) } else { None };
            #[cfg(feature = "diagnostics")]
            let probe = if slot.is_some() { None } else { crate::diag::capture::record_black_probe(&self.device, list, texture) };
            #[cfg(feature = "diagnostics")]
            let rows = crate::diag::pass_recorder::rows(list, texture, frame);
            crate::submission::barriers::record_textures(list, &unread);
            let in_the_window = if streamline && crate::diag::shown_snaps::asked() {
                crate::presentation::framegen::streamline::pictures_in_the_window(&p.swap_chain.raw)
            } else {
                Vec::new()
            };
            let snaps = if in_the_window.is_empty() {
                Vec::from_iter(snap(&self.device, list, target, true))
            } else {
                crate::diag::shown_snaps::record_window(&self.device, list, &in_the_window)
            };
            drop(in_the_window);
            list.ResourceBarrier(&[transition(target, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
            if crate::presentation::framegen::fsrswap::taken() {
                let hudless = (crate::presentation::framegen::hudless::looking() && !lit && filter.is_none())
                    .then(|| crate::presentation::framegen::hudless::take(texture, over.is_empty(), [own.0, own.1], format, "FSR (AMD's swap chain)"))
                    .flatten();
                let shown = crate::presentation::framegen::fsrswap::Shown {
                    buffers: layout.buffers,
                    format,
                    rect: layout.picture,
                    own: [own.0, own.1],
                    hudless,
                    read_now,
                    around: trace.around,
                };
                crate::presentation::framegen::fsrswap::before_present(list, shown);
            }
            let sl_shown = streamline.then(|| {
                let hudless = (crate::presentation::framegen::hudless::looking() && !lit && filter.is_none() && !sl_bare)
                    .then(|| crate::presentation::framegen::hudless::take(texture, over.is_empty(), [own.0, own.1], format, "DLSS (Streamline)"))
                    .flatten();
                crate::presentation::framegen::streamline::Shown { rect: layout.picture, own: [own.0, own.1], hudless }
            });
            if let Some(shown) = &sl_shown {
                crate::presentation::framegen::streamline::prepare(copy, &trace, [bw, bh], shown);
            }
            crate::diag::card_time::close_engine_list_timing(list);
            copy.close();
            if let Some(queue) = own_queue {
                if let Some((i, _)) = &stand_in
                    && let Err(e) = p.stand_ins.before_drawing(*i, queue)
                {
                    said_once(&e, "present queue: the graphics queue could not wait for the stand-in's last copy");
                }
                if kept
                    && let Some(fence) = p.keep.fence.as_ref()
                    && let Err(e) = queue.graphics_after(fence, p.keep.sent)
                {
                    said_once(&e, "present queue: the graphics queue could not wait for the keep-alive's last list");
                }
            }
            super::queue_trail::sends::shows_the_image(&copy.list.direct_list());
            let (flown, behind) = match slot {
                Some(i) => {
                    let (flown, behind) = self.execute_own(copy);
                    p.ahead[i].1 = flown;
                    stays_until_read(std::iter::once(shown).chain(over.iter().map(|plane| plane.0)));
                    (flown, behind)
                }
                None => {
                    self.execute(&[copy]);
                    (0, 0)
                }
            };
            if let Some(queue) = own_queue {
                let (_, graphics) = self.graphics();
                let drawn = if flown != 0 { behind } else { graphics.GetCompletedValue() };
                p.composed = drawn;
                match &stand_in {
                    Some((i, _)) => match p.stand_ins.copy_in(&self.device, queue, *i, &back, (graphics, drawn)) {
                        Ok(_) => super::present_queue::wrote_buffer(true),
                        Err(e) => said_once(&e, "present queue: the stand-in was not copied into the swap chain's buffer"),
                    },
                    None => {
                        super::present_queue::wrote_buffer(false);
                        if let Err(e) = queue.wait_for(graphics, drawn) {
                            said_once(&e, "present queue: the swap chain's own queue could not wait for the composition");
                        }
                    }
                }
            }
            #[cfg(feature = "diagnostics")]
            crate::diag::pass_recorder::mark_rows_submitted(rows, flown);
            for snap in snaps {
                crate::diag::shown_snaps::sent(self, snap, crate::presentation::keep_alive::By::Title);
            }
            if let Some(shot) = shot {
                crate::overlay::bench::shots::sent(self, shot);
            }
            if let Some(small) = small {
                crate::overlay::bench::flicker::sent(small);
            }
            if let Some(screenshot) = screenshot {
                crate::presentation::screenshot::sent(self, screenshot);
            }
            if let Some(panel) = overlay {
                crate::overlay::sent(panel);
            }
            if let Some((buffer, footprint)) = capture {
                crate::diag::capture::save_readback_png(frame, &buffer, &footprint);
            }
            if let Some(look) = &look {
                crate::presentation::splash::look::read(look);
            }
            if let Some(look) = curtain_look {
                crate::overlay::curtain::sent(look, flown);
            }
            let may_follow = middle::may_follow();
            let follows = may_follow.then_some(own_queue).flatten();
            trace.around.one_after &= may_follow;
            {
                let _zone = coroq_telemetry::zone!("swap chain Present");
                let called = std::time::Instant::now();
                exclusive::leave_before_present(&p.swap_chain.raw);
                let chain = p.swap_chain.raw.as_raw() as usize;
                let shown_later = follows.map(|_| crate::diag::frame_file::shown_later(chain, false));
                if shown_later.is_none() {
                    crate::diag::frame_file::presenting(chain, false);
                }
                crate::diag::teleport::observe_camera();
                if let Some(picture) = sl_shown {
                    crate::presentation::framegen::streamline::before_present(crate::presentation::reflex::presenting(), [bw, bh], &mut trace, picture);
                }
                if xefg {
                    let hudless = (crate::presentation::framegen::hudless::looking() && !lit && filter.is_none())
                        .then(|| crate::presentation::framegen::hudless::take(texture, over.is_empty(), [own.0, own.1], format, "XeSS"))
                        .flatten();
                    let picture = crate::presentation::framegen::xefg::Shown { back: back.as_raw(), buffers: [bw, bh], rect: layout.picture, hudless };
                    crate::presentation::framegen::xefg::before_present(crate::presentation::reflex::presenting(), &mut trace, picture);
                }
                let through_xess = xefg && crate::presentation::framegen::xefg::takes_the_middle();
                let through_a_runtime = through_xess
                    || streamline && crate::presentation::framegen::streamline::takes_the_middle()
                    || trace.around.one_after && crate::presentation::framegen::fsrswap::takes_the_middle();
                if through_a_runtime {
                    super::present_queue::halfway::followed_by_the_generator();
                }
                crate::presentation::framegen::fsrswap::submitted();
                note_vsync(self, &p.swap_chain);
                let vsync = p.swap_chain.vsync();
                let beyond_the_chain = streamline && crate::presentation::framegen::streamline::on()
                    || xefg && crate::presentation::framegen::xefg::on()
                    || crate::presentation::framegen::fsrswap::taken();
                let generating = beyond_the_chain || generator_effective();
                let held = vblanks::present_vblanks(
                    shown_window(),
                    vblanks::Presenting {
                        vsync,
                        tearing: p.swap_chain.tearing(),
                        generating: generating || follows.is_some(),
                        warping: vblanks::warps_apart(warped.is_some() || crate::presentation::framewarp::input::wanted()),
                        cap_pacing: !crate::submission::frame::adaptive_holding(),
                    },
                );
                if let Some((queue, row)) = follows.zip(shown_later) {
                    super::present_queue::halfway::whole(queue, (self.graphics().1, p.composed), row);
                    crate::presentation::antilag::frame_rendered();
                    crate::presentation::antilag::frame_type(false);
                } else if let Some(queue) = own_queue {
                    let shown_at_once = !vsync && p.swap_chain.tearing() && !generating && warped.is_none();
                    let free = shown_at_once && crate::submission::frame::limit_us() == 0;
                    super::present_queue::even::presents(queue, (self.graphics().1, p.composed), free);
                    super::present_queue::halfway::alone(queue, (self.graphics().1, p.composed));
                }
                let apart = {
                    let _part = long_present::inside(Part::OneAtATime);
                    one_at_a_time::before(beyond_the_chain, Some((self.graphics().1, behind)))
                };
                let stamp = crate::diag::present_times::stamp();
                let present_start = crate::diag::load_stall::stamp();
                let reflex_frame = crate::presentation::reflex::presenting();
                let present_t0 = std::time::Instant::now();
                crate::presentation::reflex::present_call_begin(reflex_frame);
                p.swap_chain.makes_room();
                let result = super::queue_lock::graphics::call(|| {
                    let _part = long_present::inside(Part::Present);
                    p.swap_chain.present_held(held)
                });
                crate::presentation::reflex::present_call_end(reflex_frame);
                let present_us = present_t0.elapsed().as_micros() as u64;
                drop(apart);
                if result.is_ok() { crate::overlay::latency::title_shown(); }
                crate::presentation::reflex::note_present(present_us);
                crate::presentation::antilag::presented(present_us, !vsync && !generating && held == 0);
                let shown = presented(result);
                p.whole = (shown && (follows.is_some() || through_a_runtime)).then_some(laid_as);
                if shown && through_a_runtime && !crate::presentation::framegen::xefg::paces() {
                    crate::overlay::perf::shown(present_t0, false);
                }
                if crate::presentation::framewarp::moves_images() {
                    crate::presentation::framewarp::trace::shown("title");
                }
                crate::diag::load_stall::presented(present_start, false);
                if !(xefg && crate::presentation::framegen::xefg::watched()) {
                    crate::diag::present_times::presented(
                        &p.swap_chain.raw,
                        crate::diag::present_times::Picture::Title,
                        stamp,
                    );
                    crate::diag::present_times::began(crate::overlay::latency::tick());
                }
                dark_entry::presented(By::Title, shown);
                crate::presentation::framegen::fsrswap::presented(shown);
                super::present_queue::plain_presented();
                if streamline {
                    crate::presentation::framegen::streamline::after_present(shown, &mut trace);
                }
                if xefg {
                    crate::presentation::framegen::xefg::after_present(shown, &mut trace);
                }
                shown_how(&p.swap_chain.raw);
                if super::middle::refreshes_are_wanted() {
                    let warps = warped.is_some() || crate::presentation::framewarp::input::wanted();
                    let otherwise = [
                        (own_queue.is_none(), "the images have no queue of their own"),
                        (vsync, "vertical sync is on"),
                        (!p.swap_chain.tearing(), "the screen shows no image at once"),
                        (generating, "images are generated"),
                        (through_xess, "XeSS shows the images"),
                        (warps, "Frame Warp moves the images"),
                    ];
                    let otherwise = otherwise.into_iter().find(|(otherwise, _)| *otherwise).map(|(_, why)| why);
                    super::present_queue::refreshes::presented(&p.swap_chain.raw, otherwise);
                }
                crate::presentation::keep_alive::shown(crate::presentation::keep_alive::By::Title);
                if flown != 0 {
                    record_unwaited_present(flown, air, called.elapsed());
                }
                let _part = long_present::inside(Part::Screen);
                if shown && !streamline && !xefg && !crate::presentation::framegen::fsrswap::taken() {
                    latency::presented(&p.swap_chain.raw);
                }
                if shown && !crate::submission::frame::adaptive_holding() {
                    vblanks::drain(&p.swap_chain.raw, held);
                }
            }
            p.keep.presented(kept);
            crate::presentation::keep_alive::title_presented();
            let timed = self.frame_time_end(frame, false);
            p.meter.frame(timed);
            #[cfg(feature = "diagnostics")]
            let level = probe.as_ref().and_then(crate::diag::capture::probe_level);
            #[cfg(not(feature = "diagnostics"))]
            let level = None;
            dark_entry::input(
                frame,
                || {
                    source(if lit {
                        Route::Hdr
                    } else if whole {
                        Route::Copy
                    } else {
                        Route::Draw
                    })
                },
                level,
            );
            Some(level.is_some_and(crate::diag::capture::probe_dark))
        }
    }

    fn lay_planes(
        &self,
        list: &ID3D12GraphicsCommandList,
        target: &ID3D12Resource,
        (layout, format): (&crate::presentation::display::Layout, DXGI_FORMAT),
        (scene, viewed): (&ID3D12Resource, DXGI_FORMAT),
        over: &[crate::presentation::framegen::dlssfg::Over],
        laid_as: middle::Whole,
    ) {
        use crate::presentation::{hdr, planes};
        if let Some((scene_space, interface_space)) = laid_as.lit {
            planes::bars(self, list, target, layout);
            let scene = planes::Lit { texture: scene, viewed, space: scene_space };
            let interface = over.first().map(|(plane, viewed)| planes::Lit {
                texture: &plane.texture,
                viewed: *viewed,
                space: interface_space.unwrap_or(hdr::space::G22_P709),
            });
            planes::record_hdr(self, list, target, (layout, format), &scene, interface.as_ref(), laid_as.filter);
            return;
        }
        if !laid_as.copied {
            planes::bars(self, list, target, layout);
            planes::record_scene(self, list, target, (layout, format), (scene, viewed), laid_as.filter);
        }
        for (plane, viewed) in over {
            planes::record(self, list, target, layout, format, &plane.texture, *viewed, true);
        }
    }

    pub(crate) fn shows_nothing(&self) -> bool {
        self.presenter.lock().unwrap_or_else(|e| e.into_inner()).is_none()
    }

    pub(crate) fn show_kept(&self) -> crate::presentation::keep_alive::Showing {
        use crate::presentation::keep_alive::Showing;
        super::issue::drain(super::issue::Why::Present);
        let mut presenter = match self.presenter.try_lock() {
            Ok(presenter) => presenter,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Showing::Busy,
        };
        let Some(p) = presenter.as_mut() else { return Showing::Nothing };
        let size = p.layout.buffers;
        let format = p.format;
        let picture = p.keep.shown(size, format).map(|k| k.texture.clone());
        let curtain = crate::overlay::curtain::opaque();
        if crate::presentation::framegen::streamline::live()
            || crate::presentation::framegen::xefg::live()
            || crate::presentation::framegen::fsrswap::on()
        {
            let proxy_on = crate::presentation::framegen::streamline::on()
                || crate::presentation::framegen::xefg::on()
                || crate::presentation::framegen::fsrswap::on();
            if proxy_on || (picture.is_none() && !curtain) {
                return Showing::Nothing;
            }
        } else if picture.is_none() && !curtain {
            return crate::presentation::framegen::dlssfg::show_again(self);
        }
        if !crate::presentation::framegen::dlssfg::idle() {
            return Showing::Busy;
        }
        let finished = p.keep.finished();
        p.keep.retiring.retain(|(value, _)| *value > finished);
        if p.keep.fence.is_none() {
            match unsafe { self.device.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE) } {
                Ok(fence) => p.keep.fence = Some(fence),
                Err(e) => {
                    tracing::warn!(error = %e, "keep-alive: no fence");
                    return Showing::Failed;
                }
            }
        }
        let index = match p.keep.lists.iter().position(|l| l.sent <= finished) {
            Some(i) => i,
            None if p.keep.lists.len() >= KEEP_LISTS => return Showing::Busy,
            None => {
                let made = unsafe {
                    (|| -> windows::core::Result<KeepList> {
                        let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                        let list: ID3D12GraphicsCommandList = self.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                        list.Close()?;
                        Ok(KeepList { allocator, list, sent: 0 })
                    })()
                };
                match made {
                    Ok(list) => {
                        p.keep.lists.push(list);
                        p.keep.lists.len() - 1
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "keep-alive: no list");
                        return Showing::Failed;
                    }
                }
            }
        };
        let value = p.keep.sent + 1;
        let [width, height] = size;
        let own_queue = super::present_queue::swap_chain_queue();
        let mut panels: Vec<crate::overlay::Kept> = Vec::new();
        let mut snapped = None;
        let ran = unsafe {
            let own = &p.keep.lists[index];
            (|| -> windows::core::Result<()> {
                let back = p
                    .swap_chain
                    .raw
                    .GetBuffer::<ID3D12Resource>(p.swap_chain.raw.GetCurrentBackBufferIndex())?;
                own.allocator.Reset()?;
                own.list.Reset(&own.allocator, None)?;
                let list = &own.list;
                list.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_DEST)]);
                if let Some(texture) = &picture {
                    list.CopyResource(&back, texture);
                }
                if crate::overlay::shown()
                    && let Some(kept) = crate::overlay::record(self, list, &back, format, width, height, own_queue.is_some())
                {
                    panels.push(kept);
                }
                snapped = snap(&self.device, list, &back, false);
                list.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PRESENT)]);
                list.Close()?;
                let fence = p.keep.fence.as_ref().ok_or_else(windows::core::Error::empty)?;
                match own_queue {
                    Some(queue) => queue.run(&[(self.graphics().1, p.composed)], list, Some((fence, value))).map(drop),
                    None => self.run_own(list, fence, value),
                }
            })()
        };
        if let Err(e) = ran {
            if let Some(snap) = snapped {
                crate::diag::shown_snaps::not_sent(snap);
            }
            tracing::warn!(error = %e, "keep-alive: a list of ours did not run");
            return Showing::Failed;
        }
        if let Some(snap) = snapped {
            crate::diag::shown_snaps::sent(self, snap, crate::presentation::keep_alive::By::KeepAlive);
        }
        p.keep.sent = value;
        p.keep.lists[index].sent = value;
        p.keep.retiring.extend(panels.into_iter().map(|kept| (value, kept)));
        super::present_queue::wrote_buffer(own_queue.is_some());
        crate::presentation::framegen::fsrswap::present_plain();
        let apart = one_at_a_time::before(false, p.keep.fence.as_ref().map(|fence| (fence, value)));
        p.swap_chain.makes_room();
        let result = super::queue_lock::graphics::call(|| unsafe { p.swap_chain.present() });
        drop(apart);
        dark_entry::presented(By::KeepAlive, result.0 == 0);
        if result.is_err() {
            let why = room::why_not_shown();
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if matches!(why, Showing::Failed) && !SAID.swap(true, Ordering::Relaxed) {
                tracing::warn!(result = format_args!("{:#010x}", result.0 as u32), message = %result.message(), "keep-alive: Present failed");
            }
            return why;
        }
        Showing::Shown
    }

    fn presenter(&self, picture: [u32; 2], format: DXGI_FORMAT) -> windows::core::Result<Presenter> {
        let hwnd = match find_guest_window() {
            Some(hwnd) => hwnd,
            None => window(picture[0], picture[1])?,
        };
        PRESENT_HWND.store(hwnd.0 as usize, Ordering::Release);
        crate::presentation::display::window_changed();
        let layout = crate::presentation::display::layout(picture);
        let [width, height] = layout.buffers;
        self.log_video_memory("right before the swap chain is made");
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            use crate::presentation::display::tearing as choice;
            let allowed = choice::current();
            let supported = crate::platform::supports_tearing(&factory);
            let timing = tearing::Timing::new(allowed, supported, choice::sync_enabled());
            let desc = timing.descriptor(width, height, format, back_buffers());
            let mut made_with = desc.BufferCount;
            let xefg = crate::presentation::framegen::xefg::swap_chain(
                &factory,
                &self.queues[crate::submission::queue::host_queues::GRAPHICS],
                hwnd,
                &desc,
            );
            let proxied = if xefg.is_some() {
                None
            } else {
                crate::presentation::framegen::streamline::swap_chain_factory(&factory, &self.queues[crate::submission::queue::host_queues::GRAPHICS]).map(
                    |(proxy, queue)| {
                        let made = proxy
                            .CreateSwapChainForHwnd(&queue, hwnd, &desc, None, None)
                            .and_then(|s| s.cast::<IDXGISwapChain3>());
                        (proxy, made)
                    },
                )
            };
            let mut maker = factory.clone();
            let plain = || {
                let (graphics, _) = self.graphics();
                let holder = if crate::presentation::framegen::fsrswap::asked() {
                    super::present_queue::Holder::FsrSwapChain
                } else {
                    super::present_queue::Holder::Nobody
                };
                let screen = super::adapter::shown_on(hwnd, self.device.GetAdapterLuid());
                super::present_queue::elsewhere::is_about(screen, || super::adapter::pair_under(hwnd, self.device.GetAdapterLuid()));
                let queue = super::present_queue::make(&self.device, graphics, holder, screen).map_or(graphics, |own| &own.queue);
                let wrapped = holder == super::present_queue::Holder::FsrSwapChain;
                let buffers = back_buffers();
                latency::Binding::create(timing, wrapped, |policy| {
                    let desc = policy.descriptor(width, height, format, buffers);
                    factory.CreateSwapChainForHwnd(queue, hwnd, &desc, None, None)?.cast::<IDXGISwapChain3>()
                })
                .map(|made| (made, buffers))
            };
            use crate::presentation::framegen::swap_maker::{self, Maker};
            let maker_of_chain = match (&xefg, &proxied) {
                (Some(_), _) => Maker::Xess,
                (None, Some((_, Ok(_)))) => Maker::Streamline,
                _ => Maker::Engine,
            };
            let proxy = |raw| (SwapChain { raw, timing }, latency::Binding::Disabled);
            let mut plain_made = || {
                plain().map(|(made, buffers)| {
                    made_with = buffers;
                    made
                })
            };
            let (SwapChain { raw: swap_chain, timing }, pacing) = match (xefg, proxied) {
                (Some(swap_chain), _) => (
                    SwapChain {
                        raw: swap_chain,
                        timing: tearing::Timing {
                            present_flags: crate::presentation::framegen::xefg::present_flags(timing.present_flags),
                            ..timing
                        },
                    },
                    latency::Binding::Disabled,
                ),
                (None, Some((by, Ok(swap_chain)))) => {
                    crate::presentation::framegen::streamline::swap_chain_made(Ok(()));
                    maker = by;
                    proxy(swap_chain)
                }
                (None, Some((_, Err(e)))) => {
                    crate::presentation::framegen::streamline::swap_chain_made(Err(e.to_string()));
                    plain_made()?
                }
                (None, None) => plain_made()?,
            };
            follow_buffers(made_with);
            let swap_chain = crate::presentation::framegen::fsrswap::wrap(swap_chain, &self.queues[crate::submission::queue::host_queues::GRAPHICS]);
            let maker_of_chain = if crate::presentation::framegen::fsrswap::taken() { Maker::Amd } else { maker_of_chain };
            swap_maker::made_by(maker_of_chain);
            super::present_queue::moves::chain_made(hwnd, matches!(maker_of_chain, Maker::Engine));
            exclusive::keep_alt_enter_off(hwnd, &maker, &factory, &swap_chain);
            crate::diag::screen_frames::watch(&swap_chain);
            let own_queue = super::present_queue::swap_chain_queue().is_some();
            for line in super::adapter::display_lines(hwnd, self.device.GetAdapterLuid(), own_queue) {
                tracing::info!(target: "coroq_gpu::host", "window: {line}");
            }
            let copy = self.new_list()?;
            copy.close();
            crate::diag::present_intervals::watch(&swap_chain);
            if matches!(maker_of_chain, Maker::Engine) {
                long_present::watch(&swap_chain);
            }
            crate::presentation::reflex::flip_times::watch(hwnd);
            pacing.publish();
            tracing::info!(
                target: "coroq_gpu::host",
                width,
                height,
                picture = ?layout.picture,
                format = format.0,
                tearing_requested = allowed,
                tearing_supported = supported,
                tearing = timing.present_flags == DXGI_PRESENT_ALLOW_TEARING,
                chain_flags = timing.chain_flags.0,
                sync_interval = timing.interval,
                present_flags = timing.present_flags.0,
                buffers = made_with,
                own_queue = super::present_queue::swap_chain_queue().is_some(),
                "swap chain: presenting to a window"
            );
            crate::presentation::display::set_output_space(crate::presentation::display::OutputSpace::of(format, None));
            crate::diag::overlays::say_now_and_later();
            self.log_video_memory("right after the swap chain is made");
            Ok(Presenter {
                pacing,
                swap_chain: SwapChain {
                    raw: swap_chain,
                    timing,
                },
                buffers: made_with,
                layout,
                format,
                copy,
                ahead: Vec::new(),
                meter: Meter::new(),
                keep: Keep::default(),
                composed: 0,
                stand_ins: super::present_queue::StandIns::default(),
                hdr_tried: false,
                whole: None,
                generated: None,
            })
        }
    }
}

fn find_guest_window() -> Option<HWND> {
    if let Some(hwnd) = crate::presentation::window::game() { return Some(hwnd); }
    extern "system" fn visit(hwnd: HWND, found: LPARAM) -> windows::core::BOOL {
        let mut process = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut process));
            if process == windows::Win32::System::Threading::GetCurrentProcessId()
                && !crate::presentation::splash::is_window(hwnd)
                && IsWindowVisible(hwnd).as_bool()
                && (!foreign_window_filter() || plausible_window(hwnd))
            {
                *(found.0 as *mut Option<HWND>) = Some(hwnd);
                return false.into();
            }
        }
        true.into()
    }
    let mut found: Option<HWND> = None;
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut found as isize)) };
    if found.is_some() {
        tracing::info!("swap chain: the title made no window yet; another window of this process is presented to");
    }
    found
}

fn foreign_window_filter() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_FOREIGN_WINDOW_FILTER").map_or(true, |v| v.trim() != "0");
        tracing::info!(
            on,
            "swap chain: a window of this process the title did not make is presented to {} (COROQ_FOREIGN_WINDOW_FILTER)",
            if on { "only if it is no tool or overlay window and at least 320x200" } else { "whatever it is" }
        );
        on
    })
}

const MIN_FOREIGN_WINDOW: (i32, i32) = (320, 200);

fn plausible_window(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetClientRect, GetWindowLongPtrW};
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let mut client = windows::Win32::Foundation::RECT::default();
    if unsafe { GetClientRect(hwnd, &mut client) }.is_err() {
        return false;
    }
    foreign_candidate(ex_style, client.right - client.left, client.bottom - client.top)
}

fn foreign_candidate(ex_style: u32, width: i32, height: i32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT};
    ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0) == 0
        && width >= MIN_FOREIGN_WINDOW.0
        && height >= MIN_FOREIGN_WINDOW.1
}

static PRESENT_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn shown_window() -> Option<HWND> {
    let hwnd = HWND(PRESENT_HWND.load(Ordering::Acquire) as *mut _);
    (!hwnd.0.is_null()).then_some(hwnd)
}

fn in_pixels<T>(ask: impl FnOnce(HWND) -> Option<T>) -> Option<T> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    }
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
    let hwnd = shown_window()?;
    let was = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let said = ask(hwnd);
    if was != 0 {
        unsafe { SetThreadDpiAwarenessContext(was) };
    }
    said
}

fn client_size(hwnd: HWND) -> Option<[u32; 2]> {
    let mut client = windows::Win32::Foundation::RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client) }.ok()?;
    let size = [client.right - client.left, client.bottom - client.top];
    size.iter().all(|&side| side > 0).then(|| size.map(|side| side as u32))
}

pub(crate) fn shown_dpi() -> Option<(u32, u32)> {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
    #[link(name = "shcore")]
    unsafe extern "system" {
        fn GetDpiForMonitor(monitor: *mut std::ffi::c_void, kind: u32, x: *mut u32, y: *mut u32) -> i32;
    }
    const MDT_EFFECTIVE_DPI: u32 = 0;
    in_pixels(|hwnd| {
        let (mut x, mut y) = (0u32, 0u32);
        let asked = unsafe { GetDpiForMonitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
        (asked >= 0 && y > 0).then_some(y).zip(client_size(hwnd).map(|[_, height]| height))
    })
}

pub(crate) fn shown_client() -> Option<([i32; 2], [u32; 2])> {
    in_pixels(|hwnd| {
        let mut corner = windows::Win32::Foundation::POINT::default();
        let placed = unsafe { windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut corner) };
        placed.as_bool().then_some([corner.x, corner.y]).zip(client_size(hwnd))
    })
}

const COMPOSED: i32 = 0;
const STRAIGHT: i32 = 2;

fn covers_its_screen() -> bool {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    let Some((corner, size)) = shown_client() else { return false };
    let screen = in_pixels(|hwnd| {
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let known = unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut screen) };
        known.as_bool().then_some(screen.rcMonitor)
    });
    screen.is_some_and(|screen| covers(corner, size, [screen.left, screen.top, screen.right, screen.bottom]))
}

fn covers([x, y]: [i32; 2], [width, height]: [u32; 2], [left, top, right, bottom]: [i32; 4]) -> bool {
    let end = |from: i32, long: u32| i64::from(from) + i64::from(long);
    x <= left && y <= top && end(x, width) >= i64::from(right) && end(y, height) >= i64::from(bottom)
}

fn said_by_the_system(swap_chain: &windows::Win32::Graphics::Dxgi::IDXGISwapChain3) -> windows::core::Result<i32> {
    use windows::Win32::Graphics::Dxgi::{DXGI_FRAME_STATISTICS_MEDIA, IDXGISwapChainMedia};
    let media = windows::core::Interface::cast::<IDXGISwapChainMedia>(swap_chain)?;
    let mut stats = DXGI_FRAME_STATISTICS_MEDIA::default();
    unsafe { media.GetFrameStatisticsMedia(&mut stats) }?;
    Ok(stats.CompositionMode.0)
}

fn shown_as(told: Option<i32>, covers_its_screen: impl FnOnce() -> bool) -> i32 {
    told.unwrap_or_else(|| if covers_its_screen() { STRAIGHT } else { COMPOSED })
}

pub(crate) fn shown_how(swap_chain: &windows::Win32::Graphics::Dxgi::IDXGISwapChain3) {
    static PRESENTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static LAST: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
    if !PRESENTS.fetch_add(1, Ordering::Relaxed).is_multiple_of(120) {
        return;
    }
    let told = said_by_the_system(swap_chain);
    super::present_queue::refreshes::shown_how(shown_as(told.as_ref().ok().copied(), covers_its_screen));
    let mode = match told {
        Ok(mode) => mode,
        Err(e) => {
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, Ordering::Relaxed) {
                tracing::info!(
                    target: "coroq_gpu::host",
                    code = format_args!("{:#010x}", e.code().0 as u32),
                    message = %e.message(),
                    "swap chain: the system does not say how it shows the frames: a window that covers its screen is taken as shown \
                     straight, any other as composed (said once)"
                );
            }
            return;
        }
    };
    if LAST.swap(mode, Ordering::Relaxed) == mode {
        return;
    }
    let how = match mode {
        COMPOSED => "composed by the desktop (DWM)",
        1 => "in an overlay plane (MPO)",
        STRAIGHT => "by independent flip, straight to the screen",
        _ => "composition failed",
    };
    let buffers = unsafe { swap_chain.GetDesc1() }.map(|d| [d.Width, d.Height]).ok();
    tracing::info!(
        target: "coroq_gpu::host",
        mode,
        buffers = ?buffers,
        window = ?crate::presentation::display::window_size(),
        "swap chain: the system shows the frames {how} (said when it changes)"
    );
}

pub(crate) fn presented(result: windows::core::HRESULT) -> bool {
    if result.is_ok() { crate::presentation::splash::first_present(); }
    let shown = crate::overlay::presents::presented(result);
    if result.0 == 0 {
        return shown;
    }
    static SAID: Mutex<Vec<i32>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.contains(&result.0) {
        said.push(result.0);
        tracing::warn!(
            target: "coroq_gpu::host",
            result = format_args!("{:#010x}", result.0 as u32),
            message = %result.message(),
            waitable = latency::active(),
            "swap chain: Present did not plainly succeed (said once per result)"
        );
    }
    shown
}

fn window(width: u32, height: u32) -> windows::core::Result<HWND> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("coroq-window".into())
        .spawn(move || {
            let made = create_engine_window(width, height);
            let ok = made.is_ok();
            let _ = sender.send(made.map(|h| h.0 as usize));
            if ok {
                run_message_loop();
            }
        })
        .map_err(|_| windows::core::Error::empty())?;
    let hwnd = receiver
        .recv()
        .map_err(|_| windows::core::Error::empty())??;
    Ok(HWND(hwnd as *mut _))
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCDESTROY { crate::presentation::window::destroyed(hwnd.0); }
    if message == WM_CLOSE && crate::presentation::window::close() {
        return LRESULT(0);
    }
    crate::presentation::window::theme_message(hwnd.0, message);
    if crate::presentation::display::alt_enter(hwnd.0, message, wparam.0, lparam.0) {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

pub fn menu_pointer() -> Option<(f32,f32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    let hwnd=HWND(PRESENT_HWND.load(Ordering::Acquire) as *mut _);
    let mut point=POINT::default();
    let mut bounds=RECT::default();
    unsafe {
        if hwnd.0.is_null() || GetForegroundWindow()!=hwnd {return None;}
        GetCursorPos(&mut point).ok()?;
        ScreenToClient(hwnd,&mut point).ok().ok()?;
        GetClientRect(hwnd,&mut bounds).ok()?;
    }
    (bounds.right>0 && bounds.bottom>0).then(|| (point.x as f32/bounds.right as f32,point.y as f32/bounds.bottom as f32))
}

fn create_engine_window(width: u32, height: u32) -> windows::core::Result<HWND> {
    const WINDOW_CLASS: PCWSTR = w!("coroq");
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: WINDOW_CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassExW(&class);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        AdjustWindowRect(&mut rect, WS_OVERLAPPEDWINDOW, false)?;
        let (_, x, y, w, h) = crate::presentation::window::placement(WS_OVERLAPPEDWINDOW.0, 0, width as i32, height as i32)
            .unwrap_or((0, CW_USEDEFAULT, CW_USEDEFAULT, rect.right - rect.left, rect.bottom - rect.top));
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            WINDOW_CLASS,
            w!("Indica"),
            WS_OVERLAPPEDWINDOW,
            x, y, w, h,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        crate::presentation::window::dress(hwnd.0, true);
        Ok(hwnd)
    }
}

fn run_message_loop() {
    let mut message = MSG::default();
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
