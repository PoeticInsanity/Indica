// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::VecDeque;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::diag::capture::Texels;
use crate::diag::snaps::{self, Writer};
use crate::host::transition;
use crate::presentation::keep_alive::By;

const POOL: usize = 8;
const RING: usize = 40;

struct Setup {
    folder: PathBuf,
    every: Duration,
    after: Duration,
    middles: u64,
    generated: bool,
    pairs: bool,
    starts: bool,
    times: bool,
}

fn setup() -> Option<&'static Setup> {
    static SETUP: OnceLock<Option<Setup>> = OnceLock::new();
    SETUP
        .get_or_init(|| {
            let folder = PathBuf::from(std::env::var_os("COROQ_SHOWN_SNAPS")?);
            let number = |name: &str, default: u64| {
                std::env::var(name).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default)
            };
            let every = Duration::from_millis(number("COROQ_SHOWN_SNAPS_MS", 150).max(16));
            let after = Duration::from_secs(number("COROQ_SHOWN_SNAPS_AFTER_S", 3));
            let generated = number("COROQ_SHOWN_SNAPS_GENERATED", 0) == 1;
            let pairs = number("COROQ_SHOWN_SNAPS_PAIRS", 0) == 1;
            let starts = number("COROQ_SHOWN_SNAPS_STARTS", 0) == 1;
            let times = number("COROQ_SHOWN_SNAPS_TIMES", 0) == 1;
            let middles = number("COROQ_SHOWN_SNAPS_MIDDLES", 1).clamp(1, (POOL as u64 - 1) / if generated { 4 } else { 2 });
            if let Err(e) = std::fs::create_dir_all(&folder) {
                tracing::warn!(error = %e, folder = %folder.display(), "shown snapshots: no folder; none taken");
                return None;
            }
            base();
            tracing::info!(
                folder = %folder.display(),
                every_ms = every.as_millis() as u64,
                after_s = after.as_secs(),
                generated,
                pairs,
                starts,
                times,
                "shown snapshots: the pictures as they go to the swap chain, saved around the world entry, each of the first \
                 after a change of mode and each one shown without the upscaler among them (COROQ_SHOWN_SNAPS); with the generated ones between two of the title's if asked \
                 (COROQ_SHOWN_SNAPS_GENERATED=1), and with the title's next one each time (COROQ_SHOWN_SNAPS_PAIRS=1); or only the image in the middle where the \
                 hand turned the camera much faster at once, and the title's next one (COROQ_SHOWN_SNAPS_STARTS=1); their names and times \
                 alone, no picture written, if asked (COROQ_SHOWN_SNAPS_TIMES=1)"
            );
            Some(Setup { folder, every, after, middles, generated, pairs, starts, times })
        })
        .as_ref()
}

impl Setup {
    fn is_time(&self, now: u64) -> bool {
        let last = LAST.load(Relaxed);
        last == 0 || now.saturating_sub(last) >= self.every.as_nanos() as u64
    }
}

fn base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

pub(crate) fn clock() -> Duration {
    base().elapsed()
}

static LAST: AtomicU64 = AtomicU64::new(0);
static WORLD_AT: AtomicU64 = AtomicU64::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);
static LAST_ONE: AtomicU8 = AtomicU8::new(0);
static MIDDLES: AtomicU64 = AtomicU64::new(0);
static BESIDE: AtomicBool = AtomicBool::new(false);
const WHOLE: u8 = 1;
const MIDDLE: u8 = 2;

pub(crate) fn due(by_title: bool) -> bool {
    let Some(setup) = setup() else { return false };
    if STOPPED.load(Relaxed) {
        return false;
    }
    let now = base().elapsed().as_nanos() as u64;
    if crate::diag::capture::scene_shown() {
        let world = match WORLD_AT.compare_exchange(0, now.max(1), Relaxed, Relaxed) {
            Ok(_) => now,
            Err(at) => at,
        };
        if now.saturating_sub(world) > setup.after.as_nanos() as u64 {
            STOPPED.store(true, Relaxed);
            tracing::info!("shown snapshots: stopped, {} s after the world entry", setup.after.as_secs());
            return false;
        }
    }
    if by_title {
        let (last, beside) = (LAST_ONE.swap(0, Relaxed), BESIDE.swap(false, Relaxed));
        if last == WHOLE && !beside && setup.pairs {
            return true;
        }
        if last == WHOLE && beside {
            MIDDLES.fetch_add(1, Relaxed);
        }
        if last == MIDDLE || last == WHOLE && beside {
            if MIDDLES.load(Relaxed) < setup.middles {
                LAST_ONE.store(WHOLE, Relaxed);
            }
            return true;
        }
    }
    let without = by_title && crate::presentation::upscale::recovery::one_was_shown_without();
    let first = without || by_title && crate::presentation::upscale::change::one_of_the_first();
    let due = first || !setup.starts && setup.is_time(now);
    if due && by_title {
        MIDDLES.store(0, Relaxed);
        LAST_ONE.store(WHOLE, Relaxed);
    }
    due
}

pub(crate) fn hand_turns_much_faster_at_once() {
    let is_time = |setup: &&Setup| setup.starts && setup.is_time(base().elapsed().as_nanos() as u64);
    if !STOPPED.load(Relaxed) && setup().filter(is_time).is_some() {
        LAST_ONE.store(WHOLE, Relaxed);
    }
}

pub(crate) fn due_in_the_middle() -> bool {
    let due = LAST_ONE.compare_exchange(WHOLE, MIDDLE, Relaxed, Relaxed).is_ok();
    if due {
        MIDDLES.fetch_add(1, Relaxed);
    }
    due
}

pub(crate) fn due_when_generated() -> bool {
    if !setup().is_some_and(|setup| setup.generated) {
        return due(false);
    }
    let due = !STOPPED.load(Relaxed) && LAST_ONE.load(Relaxed) != 0;
    if due {
        BESIDE.store(true, Relaxed);
    }
    due
}

struct Slot {
    buffer: ID3D12Resource,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    busy: bool,
}

struct Pool {
    key: (u64, u32, DXGI_FORMAT),
    slots: Vec<Slot>,
}

static PICTURES: Mutex<Option<Pool>> = Mutex::new(None);

pub(crate) struct Snap {
    slot: usize,
    at: Duration,
    texels: Texels,
    window: Option<usize>,
    middle: bool,
}

impl Snap {
    pub(crate) fn of_the_middle(self) -> Snap {
        Snap { middle: true, ..self }
    }
}

pub(crate) fn asked() -> bool {
    setup().is_some() && !STOPPED.load(Relaxed)
}

fn room_for(most: usize) -> bool {
    let pool = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    pool.as_ref().is_none_or(|p| p.slots.iter().filter(|s| s.busy).count() + most <= POOL)
}

pub(crate) fn record_window(device: &ID3D12Device, list: &ID3D12GraphicsCommandList, newest_first: &[ID3D12Resource]) -> Vec<Snap> {
    if !due(false) || !room_for(newest_first.len()) {
        return Vec::new();
    }
    let (rest, read) = (D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_COPY_SOURCE);
    let mut taken = Vec::with_capacity(newest_first.len());
    for (age, buffer) in newest_first.iter().enumerate() {
        unsafe { list.ResourceBarrier(&[transition(buffer, rest, read)]) };
        taken.extend(record(device, list, buffer).map(|snap| Snap { window: Some(age), ..snap }));
        unsafe { list.ResourceBarrier(&[transition(buffer, read, rest)]) };
    }
    taken
}

pub(crate) fn record(device: &ID3D12Device, list: &ID3D12GraphicsCommandList, back: &ID3D12Resource) -> Option<Snap> {
    let desc = unsafe { back.GetDesc() };
    let texels = match desc.Format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => Texels::Rgba8,
        DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => Texels::Bgra8,
        other => Texels::Pq10 { white: crate::diag::capture::pq_white(other)? },
    };
    let key = (desc.Width, desc.Height, desc.Format);
    let mut pool = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    if pool.as_ref().is_some_and(|p| p.key != key) {
        if pool.as_ref().is_some_and(|p| p.slots.iter().any(|s| s.busy)) {
            return None;
        }
        *pool = None;
    }
    let pool = pool.get_or_insert_with(|| Pool { key, slots: Vec::new() });
    let index = match pool.slots.iter().position(|s| !s.busy) {
        Some(i) => i,
        None if pool.slots.len() < POOL => {
            let (buffer, footprint) = snaps::read_back_buffer(device, &desc)?;
            pool.slots.push(Slot { buffer, footprint, busy: false });
            pool.slots.len() - 1
        }
        None => return None,
    };
    let slot = &mut pool.slots[index];
    slot.busy = true;
    unsafe { snaps::record_copy(list, back, &slot.buffer, slot.footprint) };
    let at = base().elapsed();
    LAST.store((at.as_nanos() as u64).max(1), Relaxed);
    Some(Snap { slot: index, at, texels, window: None, middle: false })
}

pub(crate) fn sent(host: &crate::host::Host, snap: Snap, by: By) {
    let Some(writer) = writer() else {
        free(snap.slot);
        return;
    };
    let value = writer.sent.fetch_add(1, Relaxed) + 1;
    if host.signal_own(&writer.fence, value).is_err() {
        free(snap.slot);
        return;
    }
    let _ = writer.send.lock().unwrap_or_else(|e| e.into_inner()).send((snap, value, by));
}

pub(crate) fn not_sent(snap: Snap) {
    free(snap.slot);
}

fn free(slot: usize) {
    if let Some(pool) = PICTURES.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        && let Some(s) = pool.slots.get_mut(slot)
    {
        s.busy = false;
    }
}

fn writer() -> Option<&'static Writer<(Snap, u64, By)>> {
    static WRITER: OnceLock<Option<Writer<(Snap, u64, By)>>> = OnceLock::new();
    WRITER
        .get_or_init(|| Writer::start("coroq-shown-snaps", &setup()?.folder, write))
        .as_ref()
}

fn made<T>(times: bool, picture: impl FnOnce() -> Option<T>) -> Option<Option<T>> {
    if times { Some(None) } else { picture().map(Some) }
}

fn write(receive: Receiver<(Snap, u64, By)>, fence: ID3D12Fence, folder: PathBuf) {
    let mut list = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("shown.txt")).ok();
    let mut ring: VecDeque<PathBuf> = VecDeque::new();
    let mut n = 0u64;
    let mut world_said = false;
    let times = setup().is_some_and(|setup| setup.times);
    for (snap, value, by) in receive {
        if !snaps::passed(&fence, value) {
            tracing::warn!("shown snapshots: a copy not run after 30 s; its picture is not saved");
            continue;
        }
        let world = WORLD_AT.load(Relaxed);
        if world != 0
            && !world_said
            && let Some(list) = list.as_mut()
        {
            world_said = true;
            let _ = writeln!(list, "world-entry {:.3}", world as f64 / 1e9);
        }
        let picture = {
            let pool = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
            pool.as_ref().and_then(|p| p.slots.get(snap.slot).map(|s| (s.buffer.clone(), s.footprint)))
        };
        if let Some((buffer, footprint)) = picture {
            let f = footprint.Footprint;
            let png = made(times, || unsafe {
                let mut data = std::ptr::null_mut();
                if buffer.Map(0, None, Some(&mut data)).is_ok() {
                    let rows = std::slice::from_raw_parts(data.cast::<u8>(), f.RowPitch as usize * f.Height as usize);
                    let png = crate::diag::capture::half_png(f.Width, f.Height, f.RowPitch as usize, snap.texels, rows);
                    buffer.Unmap(0, None);
                    Some(png)
                } else {
                    None
                }
            });
            free(snap.slot);
            if let Some(png) = png {
                n += 1;
                let by = match (snap.window, by) {
                    _ if snap.middle => "middle".to_owned(),
                    (Some(age), _) => format!("window{age}"),
                    (None, By::Title) => "title".to_owned(),
                    (None, By::Generated) => "generated".to_owned(),
                    (None, By::KeepAlive) => "keep".to_owned(),
                };
                let name = format!("shown-{n:05}-{}-{by}.png", snap.at.as_millis());
                let path = folder.join(&name);
                if png.is_none_or(|png| std::fs::write(&path, png).is_ok()) {
                    if let Some(list) = list.as_mut() {
                        let _ = writeln!(list, "{name} {:.3} {by}", snap.at.as_secs_f64());
                    }
                    if !times {
                        ring.push_back(path);
                    }
                }
                if WORLD_AT.load(Relaxed) == 0 {
                    while ring.len() > RING {
                        if let Some(old) = ring.pop_front() {
                            let _ = std::fs::remove_file(old);
                        }
                    }
                } else {
                    ring.clear();
                }
            }
        } else {
            free(snap.slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::submission::draw::title_for_test::{a_process_for, in_a_process_of_its_own, is_the_child};

    fn in_a_run_of_its_own(name: &str, generated: &str, pairs: &str) -> bool {
        if is_the_child() {
            return true;
        }
        let folder = std::env::temp_dir().join(format!("coroq-shown-snaps-{name}-{}", std::process::id()));
        let starts = if pairs == "starts" { "1" } else { "0" };
        let asked = [
            ("COROQ_SHOWN_SNAPS_MS", "60000"),
            ("COROQ_SHOWN_SNAPS_GENERATED", generated),
            ("COROQ_SHOWN_SNAPS_PAIRS", pairs),
            ("COROQ_SHOWN_SNAPS_STARTS", starts),
        ];
        let mut child = a_process_for(module_path!(), name, false);
        let output = child.env("COROQ_SHOWN_SNAPS", &folder).envs(asked).output().expect("a process");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        false
    }

    #[test]
    fn a_picture_is_made_only_when_it_is_to_be_written() {
        assert_eq!(made(true, || -> Option<u8> { panic!("no picture is made for its time alone") }), Some(None));
        assert_eq!(made(false, || Some(7)), Some(Some(7)));
        assert_eq!(made(false, || None::<u8>), None);
    }

    #[test]
    fn the_generated_images_of_a_step_are_kept_between_its_whole_ones() {
        if !in_a_run_of_its_own("the_generated_images_of_a_step_are_kept_between_its_whole_ones", "1", "0") {
            return;
        }
        assert!(!due_when_generated(), "no whole image before it");
        assert!(due(true), "the first");
        LAST.store(1, Relaxed);
        assert_eq!([due_when_generated(), due_in_the_middle(), due_when_generated(), due(true)], [true; 4], "a step with an image in the middle");
        assert_eq!([due_when_generated(), due_in_the_middle(), due_when_generated(), due(true)], [false; 4], "until the next time");
        LAST.store(0, Relaxed);
        assert!(due(true), "the next time");
        LAST.store(1, Relaxed);
        assert_eq!([due_when_generated(), due_when_generated(), due(true)], [true; 3], "a step with generated images alone");
        assert_eq!([due_when_generated(), due(true)], [false; 2]);
    }

    #[test]
    fn without_a_word_a_generated_image_is_kept_only_when_its_time_has_come() {
        if !in_a_run_of_its_own("without_a_word_a_generated_image_is_kept_only_when_its_time_has_come", "0", "0") {
            return;
        }
        assert!(due(true), "the first");
        LAST.store(1, Relaxed);
        assert_eq!([due_when_generated(), due_in_the_middle(), due_when_generated(), due(true)], [false, true, false, true]);
        assert!(!due(true), "a run closed");
    }

    #[test]
    fn asked_for_in_pairs_the_next_image_of_the_title_is_kept_too() {
        if !in_a_run_of_its_own("asked_for_in_pairs_the_next_image_of_the_title_is_kept_too", "0", "1") {
            return;
        }
        assert!(due(true), "the first");
        LAST.store(1, Relaxed);
        assert_eq!([due(true), due(true), due(true)], [true, false, false], "the next one, and no more");
        LAST.store(0, Relaxed);
        assert!(due(true), "the next time");
        LAST.store(1, Relaxed);
        assert_eq!([due_in_the_middle(), due(true), due(true)], [true, true, false], "with an image in the middle, as without a word");
    }

    #[test]
    fn asked_for_the_starts_only_an_image_the_hand_leads_is_kept_and_the_next_one_of_the_title() {
        let name = "asked_for_the_starts_only_an_image_the_hand_leads_is_kept_and_the_next_one_of_the_title";
        if !in_a_run_of_its_own(name, "0", "starts") {
            return;
        }
        assert_eq!([due(true), due_in_the_middle(), due(true)], [false; 3], "nothing by the clock");
        hand_turns_much_faster_at_once();
        assert_eq!([due_in_the_middle(), due(true), due_in_the_middle(), due(true)], [true, true, false, false]);
        LAST.store((base().elapsed().as_nanos() as u64).max(1), Relaxed);
        hand_turns_much_faster_at_once();
        assert_eq!([due_in_the_middle(), due(true)], [false; 2], "too soon after the last");
    }

    #[test]
    fn the_pictures_of_the_window_are_kept_with_their_age_and_only_together() {
        let name = "the_pictures_of_the_window_are_kept_with_their_age_and_only_together";
        if !is_the_child() {
            return in_a_process_of_its_own(module_path!(), name, true);
        }
        let folder = std::env::temp_dir().join(format!("coroq-shown-snaps-{}", std::process::id()));
        unsafe {
            std::env::set_var("COROQ_SHOWN_SNAPS", &folder);
            std::env::set_var("COROQ_SHOWN_SNAPS_MS", "16");
        }
        crate::host::install_warp();
        let device = crate::host::host().expect("the host").device.clone();
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 64,
            Height: 32,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let buffers = [(); 2].map(|()| {
            let mut made: Option<ID3D12Resource> = None;
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_PRESENT, None, &mut made) }
                .expect("a texture");
            made.expect("a texture")
        });
        let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let list: ID3D12GraphicsCommandList = unsafe {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(kind).expect("an allocator");
            device.CreateCommandList(0, kind, &allocator, None).expect("a list")
        };
        let mut kept = Vec::new();
        for _ in 0..POOL {
            std::thread::sleep(Duration::from_millis(20));
            let taken = record_window(&device, &list, &buffers);
            if taken.is_empty() {
                break;
            }
            assert_eq!(taken.iter().map(|s| s.window).collect::<Vec<_>>(), [Some(0), Some(1)]);
            kept.extend(taken);
        }
        assert_eq!(kept.len(), POOL);
        not_sent(kept.pop().expect("one"));
        std::thread::sleep(Duration::from_millis(20));
        assert!(record_window(&device, &list, &buffers).is_empty(), "one free place is not enough for two pictures");
        unsafe { list.Close() }.expect("closed");
        std::fs::remove_dir_all(&folder).expect("the folder gone");
    }
}
