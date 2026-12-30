// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(feature = "diagnostics")]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static BUILDER_PATCHED: AtomicBool = AtomicBool::new(false);

static DLL_PREBUILD_ENTRY: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn is_builder_patched() -> bool {
    BUILDER_PATCHED.load(Ordering::Relaxed)
}

fn read_guest<T: Copy + Default>(at: u64) -> Option<T> {
    super::structures::fast_read::read(at)
}

pub(crate) fn measure_packed_indices(ib: u64) -> u64 {
    let ib = crate::memory::streamed::card_pieces::readable(ib, 12, crate::memory::streamed::card_pieces::Reader::PackedIndices);
    let (Some(d0), Some(d1)) = (read_guest::<u32>(ib), read_guest::<u32>(ib + 4)) else {
        return 0;
    };
    let len = (u64::from(d0 & 0x1FFFF) * 16) as usize;
    with_records_scratch(len, |records| {
        let read = len != 0 && super::structures::fast_read::read_into(ib + 12, records);
        packed_length(d0, d1, read.then_some(&records[..]))
    })
}

const RECORDS_SCRATCH_KEEP: usize = 256 << 10;

thread_local! {
    static RECORDS_SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn with_records_scratch<R>(len: usize, f: impl FnOnce(&mut [u8]) -> R) -> R {
    RECORDS_SCRATCH.with(|cell| match cell.try_borrow_mut() {
        Ok(mut scratch) => {
            if scratch.len() < len {
                scratch.resize(len, 0);
            }
            let out = f(&mut scratch[..len]);
            if scratch.capacity() > RECORDS_SCRATCH_KEEP {
                scratch.truncate(RECORDS_SCRATCH_KEEP);
                scratch.shrink_to(RECORDS_SCRATCH_KEEP);
            }
            out
        }
        Err(_) => f(&mut vec![0u8; len]),
    })
}

fn packed_length(d0: u32, d1: u32, records: Option<&[u8]>) -> u64 {
    let blocks = u64::from(d0 & 0x1FFFF);
    let triangles = 12 + 16 * blocks;
    let indices = triangles + 4 * u64::from(d1);
    let furthest = match records {
        Some(records) => records
            .chunks_exact(16)
            .map(|r| {
                let x = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
                let y = u32::from_le_bytes([r[4], r[5], r[6], r[7]]);
                u64::from(((x << 2) & 0x1_0000) | (y & 0xFFFF))
            })
            .max()
            .unwrap_or(0),
        None => 0x1FFFF,
    };
    indices + 2 * furthest + 256 + 4
}

pub(crate) fn structure_view(view: &crate::submission::descriptor::View) -> Option<u64> {
    if !is_builder_patched() {
        return None;
    }
    let crate::submission::descriptor::View::Shader(_, Some(d)) = view else {
        return None;
    };
    if d[1] != 11 {
        return None;
    }
    let at = u64::from(d[4]) | u64::from(d[5]) << 32;
    (at != 0).then_some(at)
}

pub(crate) fn structure_read_by_a_program(view: &crate::submission::descriptor::View) -> Option<u64> {
    structure_view(view).map(crate::memory::fed_heap::look_alikes::read_by_a_program)
}

pub extern "system" fn prebuild(this: usize, inputs: *const u8, stream: *const u8, info: *mut u8) {
    let _zone = coroq_telemetry::zone!("ray tracing: the title asks a structure's sizes");
    match crate::raytracing::structures::answer_prebuild(inputs as u64, stream as u64) {
        Some(sizes) if !info.is_null() => {
            unsafe { info.cast::<[u64; 3]>().write_unaligned(sizes) };
        }
        Some(_) => {}
        None => {
            let console: extern "system" fn(usize, *const u8, *const u8, *mut u8) =
                unsafe { std::mem::transmute(DLL_PREBUILD_ENTRY.load(Ordering::Acquire)) };
            console(this, inputs, stream, info);
        }
    }
}

pub extern "system" fn build(_this: usize, list: usize, count: u32, descs: *const u8) {
    let _zone = coroq_telemetry::zone!("ray tracing: the title builds structures");
    crate::raytracing::structures::build_structures(list, count, descs);
}

pub extern "system" fn rehydrate(_this: usize, list: usize, count: u32, descs: *const u8, cpu: *const u64) -> i32 {
    let _zone = coroq_telemetry::zone!("ray tracing: the title rehydrates structures");
    crate::raytracing::structures::rehydrate_structures(list, count, descs, cpu);
    0
}

pub extern "system" fn copy(_this: usize, list: usize, dest: u64, source: u64, mode: u32) {
    let _zone = coroq_telemetry::zone!("ray tracing: the title copies a structure");
    crate::raytracing::structures::copy_structure(list, dest, source, mode);
}

pub fn structure_block(size: u64, title: impl FnOnce(u64) -> u64) -> u64 {
    crate::raytracing::structures::create_guest_allocation(size, title)
}

pub fn structure_freed(at: u64) -> bool {
    crate::raytracing::structures::free_guest_allocation(at)
}

pub fn now_hooked(console_prebuild: usize) {
    DLL_PREBUILD_ENTRY.store(console_prebuild, Ordering::Release);
    BUILDER_PATCHED.store(true, Ordering::Release);
    tracing::info!(
        "ray-tracing structure builder: the title's calls into it are hooked (prebuild, build, rehydrate, copy), \
         and its structure memory's two functions (a block, a free); the host answers them while it has ray tracing"
    );
}

pub(crate) fn hooked_again() {
    BUILDER_PATCHED.store(true, Ordering::Release);
}

const SERIES_X_ARENA: u64 = 500 << 20;

const WHOLE_ARENA_CARD: u64 = 9 << 30;

fn arena_for(title: u64, reserved: bool, card: u64) -> u64 {
    if reserved || card >= WHOLE_ARENA_CARD { title.max(SERIES_X_ARENA) } else { title }
}

fn arena_widened(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub fn structure_arena(title: u64) -> u64 {
    if !arena_widened(std::env::var("COROQ_RT_STRUCTURE_ROOM").ok().as_deref()) {
        tracing::info!(mb = title >> 20, "host ray tracing: the title's own room for its structures (COROQ_RT_STRUCTURE_ROOM=0)");
        return title;
    }
    let Some(reserved) = super::structures::reserves_blocks() else { return title };
    let bytes = arena_for(title, reserved, crate::memory::ballast::effective_size());
    tracing::info!(
        title_mb = title >> 20,
        mb = bytes >> 20,
        "host ray tracing: the title's room for its structures, never less than in Series X; {} \
         (COROQ_RT_STRUCTURE_ROOM=0: the title's own)",
        if reserved { "only what is used takes card memory" } else { "all of it takes card memory" }
    );
    bytes
}

static ARENA_POINTER_AT: AtomicUsize = AtomicUsize::new(0);

static ALLOC_FAILURES_AT: AtomicUsize = AtomicUsize::new(0);

pub fn arena_at(global: usize, failures: Option<usize>) {
    ARENA_POINTER_AT.store(global, Ordering::Release);
    ALLOC_FAILURES_AT.store(failures.unwrap_or(0), Ordering::Release);
}

fn lookup_arena_method(slot: u64) -> Option<(u64, u64)> {
    let global = ARENA_POINTER_AT.load(Ordering::Acquire) as u64;
    let arena = read_guest::<u64>(global).filter(|&a| a != 0)?;
    let entry = read_guest::<u64>(read_guest::<u64>(arena)? + slot).filter(|&f| f != 0)?;
    Some((arena, entry))
}

pub(crate) fn query_arena_range(at: u64) -> u64 {
    let Some((arena, entry)) = lookup_arena_method(0x48) else { return 0 };
    let size: extern "system" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(entry as usize) };
    size(arena, at)
}

pub(crate) fn arena_owns(at: u64) -> bool {
    let Some((arena, entry)) = lookup_arena_method(0xC0) else { return false };
    let owns: extern "system" fn(u64, u64) -> u8 = unsafe { std::mem::transmute(entry as usize) };
    owns(arena, at) != 0
}

pub(crate) fn read_alloc_failures() -> Option<u64> {
    let at = ALLOC_FAILURES_AT.load(Ordering::Acquire) as u64;
    if at == 0 {
        return None;
    }
    Some(read_guest::<u64>(at)?.max(read_guest::<u64>(at + 8)?))
}

static MOST_WITHOUT_ROOM: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static ALLOC_FAILURES_READ_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

const ALLOC_FAILURES_EVERY_MS: u64 = 5_000;

pub(crate) fn note_alloc_failures() {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + ALLOC_FAILURES_EVERY_MS;
    let last = ALLOC_FAILURES_READ_MS.load(Ordering::Relaxed);
    if now < last + ALLOC_FAILURES_EVERY_MS
        || ALLOC_FAILURES_READ_MS.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_err()
    {
        return;
    }
    let Some(failed) = read_alloc_failures() else { return };
    if failed > MOST_WITHOUT_ROOM.fetch_max(failed, Ordering::Relaxed) {
        tracing::info!(
            failed,
            "host ray tracing: {failed} structures of the title found no room in one frame, the most seen so far; each \
             is left out of the scene its rays run through"
        );
    }
}

#[cfg(feature = "diagnostics")]
static WALKER_BINDS: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

#[cfg(feature = "diagnostics")]
pub(crate) fn walker_bound(hash: &str) {
    let mut w = WALKER_BINDS.lock().unwrap_or_else(|e| e.into_inner());
    match w.iter_mut().find(|e| e.0 == hash) {
        Some(e) => e.1 += 1,
        None => w.push((hash.to_owned(), 1)),
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    let mut walks = std::mem::take(&mut *WALKER_BINDS.lock().unwrap_or_else(|e| e.into_inner()));
    if !walks.is_empty() {
        walks.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let text: Vec<String> = walks
            .iter()
            .map(|(hash, n)| {
                let name = WALKER_NAMES.iter().find(|w| w.0 == hash).map_or("", |w| w.1);
                format!("{hash} {name} {:.2}", *n as f64 / frames)
            })
            .collect();
        tracing::debug!(
            "  programs that walk structures, binds for a dispatch per frame ({} programs): {}",
            walks.len(),
            text.join(", ")
        );
    }
    crate::memory::by_address::report(frames);
}

#[cfg(feature = "diagnostics")]
const WALKER_NAMES: [(&str, &str); 15] = [
    ("0873f80dd84a3c5c", "RaytraceShadows_Mixed"),
    ("17829ac71aab4e8d", "RTDistantShadowTraceTemporalUpsample4X32_Tiled"),
    ("32ed072b9f845048", "LaserLightShadowRaytracing"),
    (super::irradiance::PRIMARY_WITH_FAR, "Primary_GatherVBuffer_WithFar"),
    ("36f04a4ed0ad1d9b", "GatherAlphaVBuffer_WithFar"),
    ("559d9f0184e15fe3", "TraceShadowRays_Checkerboard"),
    ("6d7fe7745ab9c6d8", "RaytraceVBuffer_RayBinning_ShaderBinning_Mixed_WithFar"),
    ("a1b20bc47e3c9597", "RTDistantShadowTrace32_Tiled"),
    ("afeea48bbb9913ad", "RTDistantShadowTraceLeakPlugTemporalUpsample4X32_Tiled"),
    ("b0f711280e298008", "RTDistantLODLightShadow"),
    (super::irradiance::GATHER_WITH_FAR, "IrradianceCache_GatherVBuffer_WithFar"),
    ("caf96a3229145fa6", "CollisionRaytraced"),
    ("e8c962358d862e3f", "RTDistantShadowTraceLeakPlug32_Tiled"),
    ("f22a76fcb967ee59", "ScreenProbes_TraceRays_RayBinning_BVH_Mixed_ShaderBinning_WithFar"),
    ("f607780aa8e502d0", "IrradianceCache_ShadowTrace_WithFar"),
];

#[cfg(feature = "diagnostics")]
pub(crate) fn timing_line(by: &[(String, (u64, u64, u64))], frames: f64) {
    let hash_of = |what: &str| -> Option<String> {
        let at = what.find("[compute ")? + "[compute ".len();
        Some(what[at..].chars().take(16).collect())
    };
    let ms = |us: u64| us as f64 / 1e3 / frames;
    let mut walks: Vec<(&'static str, u64, u64, u64)> = Vec::new();
    for (what, (n, us, longest)) in by {
        let Some(hash) = hash_of(what) else { continue };
        if let Some((_, name)) = WALKER_NAMES.iter().find(|(h, _)| *h == hash) {
            match walks.iter_mut().find(|w| w.0 == *name) {
                Some(w) => (w.1, w.2, w.3) = (w.1 + n, w.2 + us, w.3.max(*longest)),
                None => walks.push((name, *n, *us, *longest)),
            }
        }
    }
    walks.sort_by_key(|w| std::cmp::Reverse(w.2));
    let walk_text: Vec<String> = walks
        .iter()
        .map(|(name, n, us, longest)| {
            format!("{name} {:.2} ms in {:.1} (longest {:.2} ms)", ms(*us), *n as f64 / frames, *longest as f64 / 1e3)
        })
        .collect();
    tracing::debug!(
        "  the card's time (timing run), ray tracing: the programs that walk structures {:.1} ms a frame: {}",
        ms(walks.iter().map(|w| w.2).sum()),
        if walk_text.is_empty() { "none".to_owned() } else { walk_text.join(", ") },
    );
}

pub(crate) fn skip_binning(hash: &str, compute: bool, memory: bool, structures: bool, heap: bool, enabled: bool) -> bool {
    enabled && compute && memory && !structures && !heap && hash == "6d7fe7745ab9c6d8"
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;
    const SERIES_S: u64 = 250 * MB;
    const SERIES_X: u64 = 500 * MB;
    const TOP_QUALITY: u64 = 700 * MB;

    #[test]
    fn both_consoles_have_the_same_room_for_the_structures_of_their_rays() {
        for card in [6_144, 8_188, 10_053, 12_282, 24_564].map(|mb: u64| mb * MB) {
            assert_eq!(arena_for(SERIES_S, true, card), SERIES_X);
            assert_eq!(arena_for(SERIES_X, true, card), SERIES_X);
            assert_eq!(arena_for(TOP_QUALITY, true, card), TOP_QUALITY);
        }
    }

    #[test]
    fn a_card_that_holds_the_whole_room_gets_the_larger_one_from_10_gb() {
        assert_eq!(arena_for(SERIES_S, false, 6_144 * MB), SERIES_S);
        assert_eq!(arena_for(SERIES_S, false, 8_188 * MB), SERIES_S);
        assert_eq!(arena_for(SERIES_S, false, 10_053 * MB), SERIES_X);
        assert_eq!(arena_for(SERIES_X, false, 8_188 * MB), SERIES_X);
        assert_eq!(arena_for(TOP_QUALITY, false, 8_188 * MB), TOP_QUALITY);
    }

    #[test]
    fn the_title_s_own_room_comes_back_with_the_switch() {
        assert!(arena_widened(None));
        assert!(arena_widened(Some("1")));
        assert!(!arena_widened(Some("0")));
        assert!(!arena_widened(Some(" 0 ")));
    }
}
