// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod failure;
pub(crate) mod lamps;
pub(crate) mod light;
mod night;
pub(crate) mod records;
pub(crate) mod scene;
mod shading;
pub(crate) mod sky;
pub(crate) mod told;

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub(crate) use failure::failed;
pub use told::{Room, set_room_source, set_sun_source};
use windows::Win32::Graphics::Direct3D12::*;

fn tier_cap() -> Option<i32> {
    static CAP: OnceLock<Option<i32>> = OnceLock::new();
    *CAP.get_or_init(|| {
        let cap = parse_cap(std::env::var("COROQ_RT_TIER").ok().as_deref());
        if let Some(cap) = cap {
            tracing::info!(
                cap = format_args!("{}.{}", cap / 10, cap % 10),
                "host ray tracing: the device's tier is capped (COROQ_RT_TIER)"
            );
        }
        cap
    })
}

fn parse_cap(value: Option<&str>) -> Option<i32> {
    match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("0" | "none") => Some(0),
        Some("10" | "1.0") => Some(D3D12_RAYTRACING_TIER_1_0.0),
        _ => None,
    }
}

pub(crate) fn device_tier(device: &ID3D12Device) -> i32 {
    device_tier_with(device, tier_cap())
}

fn device_tier_with(device: &ID3D12Device, cap: Option<i32>) -> i32 {
    let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
    let asked = unsafe {
        device.CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS5,
            (&raw mut options).cast(),
            size_of_val(&options) as u32,
        )
    };
    let tier = match asked {
        Ok(()) => options.RaytracingTier.0,
        Err(error) => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    hresult = format_args!("{:#010X}", error.code().0 as u32),
                    %error,
                    "host ray tracing: the D3D12 OPTIONS5 feature query failed: no tier read, ray tracing off"
                );
            });
            0
        }
    };
    capped(tier, cap)
}

fn capped(tier: i32, cap: Option<i32>) -> i32 {
    cap.map_or(tier, |cap| tier.min(cap))
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !std::env::var("COROQ_RT_ABSENT").is_ok_and(|v| v.trim() == "0");
        if !on {
            tracing::info!(
                "host ray tracing: the path without it is the former one (COROQ_RT_ABSENT=0)"
            );
        }
        on
    })
}

pub(crate) fn lowers_structures() -> bool {
    static LOWERS: OnceLock<bool> = OnceLock::new();
    on() && *LOWERS
        .get_or_init(|| !std::env::var("COROQ_RT_ABSENT_BVH").is_ok_and(|v| v.trim() == "0"))
}

pub(crate) fn device_lacks_queries() -> bool {
    crate::raytracing::structures::device_tier()
        .is_some_and(|tier| tier < D3D12_RAYTRACING_TIER_1_1.0)
}

pub(crate) fn strips_barriers() -> bool {
    static STRIPS: OnceLock<bool> = OnceLock::new();
    if let Some(&strips) = STRIPS.get() {
        return strips;
    }
    let Some(tier) = crate::raytracing::structures::device_tier() else {
        return false;
    };
    *STRIPS.get_or_init(|| {
        let strips = on() && tier == D3D12_RAYTRACING_TIER_NOT_SUPPORTED.0;
        if strips {
            tracing::info!(
                "host ray tracing: none on this device, the title's barriers are given without \
                 their ray-tracing stages and accesses (COROQ_RT_ABSENT)"
            );
        }
        strips
    })
}

const RT_SYNC: u32 = D3D12_BARRIER_SYNC_RAYTRACING.0 as u32
    | D3D12_BARRIER_SYNC_EMIT_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO.0 as u32
    | D3D12_BARRIER_SYNC_BUILD_RAYTRACING_ACCELERATION_STRUCTURE.0 as u32
    | D3D12_BARRIER_SYNC_COPY_RAYTRACING_ACCELERATION_STRUCTURE.0 as u32;

const RT_ACCESS: u32 = D3D12_BARRIER_ACCESS_RAYTRACING_ACCELERATION_STRUCTURE_READ.0 as u32
    | D3D12_BARRIER_ACCESS_RAYTRACING_ACCELERATION_STRUCTURE_WRITE.0 as u32;

static STRIPPED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn without_ray_tracing(sync: [u32; 2], access: [u32; 2]) -> ([u32; 2], [u32; 2]) {
    if sync.iter().all(|s| s & RT_SYNC == 0) && access.iter().all(|a| a & RT_ACCESS == 0) {
        return (sync, access);
    }
    if STRIPPED.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!(
            sync_before = format_args!("{:#x}", sync[0]),
            sync_after = format_args!("{:#x}", sync[1]),
            "host ray tracing: none, a title barrier named ray-tracing stages or accesses; given \
             without them (said once)"
        );
    }
    let sync = sync.map(|s| s & !RT_SYNC);
    let access = access.map(|a| a & !RT_ACCESS);
    (sync, access)
}

pub(crate) const INDIRECT_WALKS: [&str; 12] = [
    "f22a76fcb967ee59",
    "9ac4b1d124bf5473",
    "306e8053bb5c7b83",
    "3adb6fc86da11a5b",
    "d5f6125b52723fc9",
    "f76abe011ea678b3",
    "ca91c1392fd098a4",
    "0f9382de73901605",
    "b58eb3ca6ee46427",
    "a74a0746279f960d",
    "f607780aa8e502d0",
    "5f13c9550dc4ab39",
];

fn walks_skipped_by_switch() -> bool {
    static SKIP: OnceLock<bool> = OnceLock::new();
    *SKIP.get_or_init(|| {
        !std::env::var("COROQ_RT_ABSENT_WALKS")
            .is_ok_and(|v| v.trim().eq_ignore_ascii_case("run"))
    })
}

pub(crate) fn may_skip_walks() -> bool {
    walks_skipped_by_switch() && on() && light_level().is_some()
}

pub(crate) fn shades_a_hit(hash: &str) -> bool {
    shading::listed(hash)
}

pub(crate) fn shades_what_is_hit() -> &'static [u64] {
    &shading::PROGRAMS
}

pub(crate) fn walk_skipped(hash: &str) -> bool {
    walks_left_out() && unused(hash, keeps_own_light())
}

fn unused(hash: &str, own_light: bool) -> bool {
    let left = |hash: &str| walks_unused(own_light).iter().any(|walk| hash.eq_ignore_ascii_case(walk));
    (only_walks(hash) && left(hash)) || shading::left_out(hash)
}

fn own_light_from(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"))
}

pub(crate) fn keeps_own_light() -> bool {
    static KEEPS: OnceLock<bool> = OnceLock::new();
    *KEEPS.get_or_init(|| own_light_from(std::env::var("COROQ_RT_ABSENT_LIGHT_OWN").ok().as_deref()))
}

const WALKS_OF_THE_PROBES: usize = 8;

fn walks_unused(own_light: bool) -> &'static [&'static str] {
    if own_light { &INDIRECT_WALKS[WALKS_OF_THE_PROBES..] } else { &INDIRECT_WALKS }
}

fn only_walks(hash: &str) -> bool {
    const SMALL_LETTERS: u32 = 0x2020_2020;
    let begins_one = |&letters: &[u8; 4]| WALKS_BEGIN.contains(&(u32::from_le_bytes(letters) | SMALL_LETTERS));
    hash.as_bytes().first_chunk().is_some_and(begins_one) && INDIRECT_WALKS.iter().any(|w| hash.eq_ignore_ascii_case(w))
}

const WALKS_BEGIN: [u32; INDIRECT_WALKS.len()] = {
    let (mut begin, mut i) = ([0; INDIRECT_WALKS.len()], 0);
    while i < begin.len() {
        if let Some(&letters) = INDIRECT_WALKS[i].as_bytes().first_chunk() {
            begin[i] = u32::from_le_bytes(letters);
        }
        i += 1;
    }
    begin
};

pub(crate) fn left_out_set() -> Option<u64> {
    let add = |set: u64, hash: &&str| set.rotate_left(7) ^ u64::from_str_radix(hash, 16).unwrap_or_default();
    walks_left_out().then(|| walks_unused(keeps_own_light()).iter().fold(shading::set(), add))
}

pub(crate) fn walks_left_out() -> bool {
    may_skip_walks() && walks_out() == Some(true)
}

static WALKS_OUT: OnceLock<bool> = OnceLock::new();

pub(crate) fn walks_answered() -> bool {
    WALKS_OUT.get().is_some()
}

fn walks_out() -> Option<bool> {
    if let Some(&absent) = WALKS_OUT.get() {
        return Some(absent);
    }
    let absent = if !crate::raytracing::structures::traces_for_the_title() {
        true
    } else {
        crate::raytracing::structures::device_tier()? < D3D12_RAYTRACING_TIER_1_1.0
    };
    Some(*WALKS_OUT.get_or_init(|| {
        if absent && may_skip_walks() {
            tracing::info!(
                programs = ?walks_unused(keeps_own_light()),
                shading = shading::count(),
                "host ray tracing: none, the indirect-light programs that only walk structures are \
                 left out (COROQ_RT_ABSENT_WALKS=run keeps them), and with them those that shade what a ray hit, \
                 as no ray hits anything ({}=run keeps these); {} (COROQ_RT_ABSENT_LIGHT_OWN)",
                shading::SWITCH,
                if keeps_own_light() {
                    "the rays of the screen probes find the sky, and outdoors its light stays"
                } else {
                    "the uniform light replaces the title's everywhere"
                }
            );
        }
        absent
    }))
}

pub(crate) const RESOLVE: &str = "34fb51b8a0312e82";

const LIGHT_LEVEL: f32 = 1.5;

const LIGHT_TINT: [f32; 3] = [1.0, 0.95, 0.88];

pub fn configure_light(uniform: bool) {
    let _ = startup_level(uniform);
}

pub(crate) fn light_level() -> Option<f32> {
    startup_level(true)
}

fn startup_level(uniform: bool) -> Option<f32> {
    static LEVEL: OnceLock<Option<f32>> = OnceLock::new();
    *LEVEL.get_or_init(|| {
        let env = std::env::var_os("COROQ_RT_ABSENT_LIGHT");
        let level = selected_level(
            uniform,
            env.as_deref().map(|v| v.to_str().unwrap_or_default()),
        );
        tracing::info!(
            rt_off_light = if level.is_some() { "uniform" } else { "off" },
            level = level.unwrap_or_default(),
            forced = env.is_some(),
            "host ray tracing: fallback lighting when rays are absent (COROQ_RT_ABSENT_LIGHT)"
        );
        level
    })
}

fn selected_level(uniform: bool, env: Option<&str>) -> Option<f32> {
    parse_level(env.or((!uniform).then_some("0")))
}

fn parse_level(value: Option<&str>) -> Option<f32> {
    match value.map(str::trim) {
        Some("0" | "off") => None,
        Some(v) => Some(
            v.parse::<f32>()
                .ok()
                .filter(|l| (0.05..=8.0).contains(l))
                .unwrap_or(LIGHT_LEVEL),
        ),
        None => Some(LIGHT_LEVEL),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct InPlace {
    pub(crate) word: u32,
    pub(crate) part: f32,
    pub(crate) reflected_too: bool,
}

pub(crate) fn light_in_place() -> Option<InPlace> {
    if let Some(level) = level_alone() {
        let (sky, part) = (sky_share(Sky::Slowly), uniform_part());
        if scene::stands() {
            told::at_level(scene::share_of_the_room(sky, part));
            let share = scene::share_of_the_floor(sky, part);
            return (share > 0.0).then(|| InPlace { word: rgb9e5(tinted(level * share)), part: 0.0, reflected_too: false });
        }
        let room = (INDOORS.get().is_some() && keeps_own_light()).then_some(part);
        let share = night::share(sky, room);
        told::at_level(share);
        return Some(if failed() {
            InPlace { word: rgb9e5(colour_of_the_hold(level, share, part)), part: 1.0, reflected_too: true }
        } else {
            InPlace { word: rgb9e5(tinted(level * share)), part, reflected_too: false }
        });
    }
    (crate::raytracing::structures::holding() && lights_the_hold()).then(|| {
        let room = INDOORS.get().map_or(1.0, |read| part_of(read()));
        let colour = colour_of_the_hold(light_level().unwrap_or(LIGHT_LEVEL), sky_share(Sky::AtOnce), room);
        InPlace { word: rgb9e5(colour), part: 1.0, reflected_too: true }
    })
}

const OPEN_AIR: [f32; 3] = [9.0, 10.5, 13.0];

fn colour_of_the_hold(level: f32, sky: f32, room: f32) -> [f32; 3] {
    std::array::from_fn(|c| sky * (OPEN_AIR[c] + (level * LIGHT_TINT[c] - OPEN_AIR[c]) * room))
}

fn lights_the_hold() -> bool {
    static LIT: OnceLock<bool> = OnceLock::new();
    *LIT.get_or_init(|| {
        let lit = hold_lit_from(std::env::var("COROQ_RT_HOLD_LIGHT").ok().as_deref());
        tracing::info!(
            on = lit,
            "host ray tracing: while it is held back, {} (COROQ_RT_HOLD_LIGHT)",
            if lit {
                "a light of our own stands where its rays would have brought theirs"
            } else {
                "what the memory held stays where its rays would have brought their light"
            }
        );
        lit
    })
}

fn hold_lit_from(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

fn level_alone() -> Option<f32> {
    rays_never_come().then(light_level).flatten()
}

pub(crate) fn rays_never_come() -> bool {
    walks_left_out() || failed()
}

fn tinted(lit: f32) -> [f32; 3] {
    LIGHT_TINT.map(|c| c * lit)
}

static INDOORS: OnceLock<fn() -> f32> = OnceLock::new();

pub fn set_indoors_source(read: fn() -> f32) {
    let _ = INDOORS.set(read);
}

pub(crate) fn in_a_room() -> bool {
    INDOORS.get().is_some_and(|read| part_of(read()) == 1.0)
}

pub(crate) fn uniform_part() -> f32 {
    static HELD: Mutex<Option<(f32, f64)>> = Mutex::new(None);
    static SAID: AtomicU32 = AtomicU32::new(0);
    let Some(read) = INDOORS.get().filter(|_| keeps_own_light()) else {
        return 1.0;
    };
    let now = STARTED.get_or_init(Instant::now).elapsed().as_secs_f64();
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let part = faded(*held, part_of(read()), now);
    let was = held.replace((part, now)).map(|(was, _)| was);
    drop(held);
    if (part == 1.0 || part == 0.0) && was != Some(part) && SAID.fetch_add(1, Ordering::Relaxed) < 40 {
        tracing::info!(
            "uniform light: the title says the camera is {}",
            if part == 1.0 { "indoors, it is alone there" } else { "outdoors, the light of the sky stays" }
        );
    }
    part
}

const FADE_S: f64 = 1.0;

fn part_of(indoors: f32) -> f32 {
    if indoors.is_finite() { (2.0 * indoors).clamp(0.0, 1.0) } else { 1.0 }
}

fn faded(held: Option<(f32, f64)>, wanted: f32, now: f64) -> f32 {
    let Some((was, then)) = held else { return wanted };
    let step = ((now - then) / FADE_S).clamp(0.0, 1.0) as f32;
    was + (wanted - was).clamp(-step, step)
}

static CLOCK: OnceLock<fn() -> Option<[u8; 32]>> = OnceLock::new();

pub fn set_clock_source(read: fn() -> Option<[u8; 32]>) {
    let _ = CLOCK.set(read);
}

fn sky_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = sky::sky_on(
            std::env::var("COROQ_RT_ABSENT_LIGHT_SKY")
                .ok()
                .as_deref(),
        );
        tracing::info!(
            sky = on,
            clock = CLOCK.get().is_some(),
            "uniform light: {} (COROQ_RT_ABSENT_LIGHT_SKY)",
            if on {
                "its level follows the title's sky, noon's level at most"
            } else {
                "its level is fixed at every hour, as in the 42"
            }
        );
        on
    })
}

static SHARE: Mutex<Option<(f32, f64)>> = Mutex::new(None);

static SAID: AtomicU32 = AtomicU32::new(u32::MAX);

static NO_CLOCK: AtomicU64 = AtomicU64::new(0);
static UNREAD: AtomicU64 = AtomicU64::new(0);

static STARTED: OnceLock<Instant> = OnceLock::new();

const NOT_PLAYED: u64 = u64::MAX;
static PLAYED: AtomicU64 = AtomicU64::new(NOT_PLAYED);

pub(crate) fn share_again(share: f32) {
    PLAYED.store(u64::from(share.to_bits()), Ordering::Relaxed);
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Sky {
    Slowly,
    AtOnce,
}

pub(crate) fn sky_share(follows: Sky) -> f32 {
    let played = PLAYED.load(Ordering::Relaxed);
    if played != NOT_PLAYED {
        return f32::from_bits(played as u32);
    }
    let share = share_now(follows);
    crate::tape::note(crate::tape::Hook::SkyShare, &[u64::from(share.to_bits())], &[]);
    share
}

fn share_now(follows: Sky) -> f32 {
    if !sky_on() {
        return 1.0;
    }
    let Some(read) = CLOCK.get() else {
        if NO_CLOCK.fetch_add(1, Ordering::Relaxed) == 0 {
            tracing::info!(
                "uniform light: no clock of the title for this build, its level stays noon's at \
                 every hour"
            );
        }
        return 1.0;
    };
    let mut held = SHARE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(time) = read().and_then(|clock| sky::title_time(&clock)) else {
        if UNREAD.fetch_add(1, Ordering::Relaxed) == 0 {
            tracing::info!(
                "uniform light: the title's clock is not set yet, the level stays as it was \
                 (said once)"
            );
        }
        return held.map_or(1.0, |(share, _)| share);
    };
    let now = STARTED.get_or_init(Instant::now).elapsed().as_secs_f64();
    let height = sky::sun_height(time);
    let share = sky::smoothed(held.filter(|_| follows == Sky::Slowly), sky::daylight(height), now);
    *held = Some((share, now));
    drop(held);
    say_share(share, time, height);
    share
}

fn say_share(share: f32, time: sky::TitleTime, height: f32) {
    let quarter = (share * 4.0).round() as u32;
    if SAID.swap(quarter, Ordering::Relaxed) != quarter {
        tracing::info!(
            share = format_args!("{share:.3}"),
            day = time.day,
            hours = format_args!("{:.2}", time.hours),
            sun_height_deg = format_args!("{:.1}", height.clamp(-1.0, 1.0).asin().to_degrees()),
            "uniform light: the sky's share of noon's level"
        );
    }
}

const RGB9E5_MAX: f32 = 511.0 / 512.0 * 65_536.0;

pub(crate) fn rgb9e5(colour: [f32; 3]) -> u32 {
    let c = colour.map(|v| {
        if v.is_finite() {
            v.clamp(0.0, RGB9E5_MAX)
        } else {
            0.0
        }
    });
    let largest = c[0].max(c[1]).max(c[2]);
    if largest <= 0.0 {
        return 0;
    }
    let mut exponent = (largest.log2().floor() as i32).max(-16) + 1;
    let mut step = 2f32.powi(exponent - 9);
    if (largest / step + 0.5).floor() >= 512.0 {
        exponent += 1;
        step *= 2.0;
    }
    let m = c.map(|v| ((v / step + 0.5).floor() as u32).min(511));
    m[0] | m[1] << 9 | m[2] << 18 | ((exponent + 15) as u32) << 27
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_titles_own_light_is_kept_unless_the_switch_says_otherwise() {
        for kept in [None, Some("1"), Some(""), Some("on")] {
            assert!(own_light_from(kept), "{kept:?}");
        }
        for replaced in ["0", " 0 ", "off", "OFF"] {
            assert!(!own_light_from(Some(replaced)), "{replaced}");
        }
        assert_eq!(walks_unused(false), INDIRECT_WALKS);
        for (at, walk) in INDIRECT_WALKS.into_iter().enumerate() {
            assert_eq!(unused(walk, true), at >= WALKS_OF_THE_PROBES, "{walk}: the light of the sky needs the rays of the probes");
            assert!(unused(walk, false), "{walk}");
        }
        assert!(!unused(RESOLVE, true) && !unused(RESOLVE, false));
    }

    #[test]
    fn the_uniform_light_is_alone_indoors_and_comes_and_goes_slowly() {
        for (indoors, part) in [(0.0, 0.0), (0.25, 0.5), (0.5, 1.0), (1.0, 1.0), (7.0, 1.0), (-1.0, 0.0), (f32::NAN, 1.0)] {
            assert_eq!(part_of(indoors), part, "{indoors}");
        }
        assert_eq!(faded(None, 1.0, 5.0), 1.0, "the first image is right at once");
        assert_eq!(faded(Some((0.0, 5.0)), 1.0, 5.25), 0.25);
        assert_eq!(faded(Some((1.0, 5.0)), 0.0, 5.25), 0.75);
        assert_eq!(faded(Some((0.9, 5.0)), 1.0, 9.0), 1.0);
        assert_eq!(faded(Some((0.5, 5.0)), 0.5, 4.0), 0.5, "a clock that goes back changes nothing");
        assert_eq!(uniform_part(), 1.0, "a build whose rooms are not known keeps the uniform light alone");
    }

    #[test]
    fn the_light_of_the_hold_is_the_skys_outdoors_and_the_uniform_one_in_a_room() {
        let near = |is: [f32; 3], wanted: [f32; 3]| is.iter().zip(wanted).all(|(is, wanted)| (is - wanted).abs() < 1e-4);
        let uniform = LIGHT_TINT.map(|c| c * LIGHT_LEVEL);
        assert!(near(colour_of_the_hold(LIGHT_LEVEL, 1.0, 0.0), OPEN_AIR));
        assert!(near(colour_of_the_hold(LIGHT_LEVEL, 1.0, 1.0), uniform));
        assert!(near(colour_of_the_hold(LIGHT_LEVEL, 0.5, 0.5), [0, 1, 2].map(|c| (OPEN_AIR[c] + uniform[c]) / 4.0)));
        assert_eq!(colour_of_the_hold(LIGHT_LEVEL, 0.0, 0.0), [0.0; 3], "at night");
        for on in [None, Some("1"), Some("")] {
            assert!(hold_lit_from(on), "{on:?}");
        }
        assert!(!hold_lit_from(Some(" 0 ")));
        assert_eq!(light_in_place(), None, "no ray is held back here");
    }

    #[test]
    fn a_program_that_only_walks_structures_is_left_out_whichever_form_a_console_uses() {
        const WALKS: [(&str, &str); 12] = [
            ("f22a76fcb967ee59", "ScreenProbes_TraceRays_RayBinning_BVH_Mixed_ShaderBinning_WithFar"),
            ("9ac4b1d124bf5473", "ScreenProbes_TraceRays_RayBinning_BVH_Mixed_ShaderBinning"),
            ("306e8053bb5c7b83", "ScreenProbes_TraceRays_RayBinning_BVH_Shared_ShaderBinning_WithFar"),
            ("3adb6fc86da11a5b", "ScreenProbes_TraceRays_RayBinning_BVH_Shared_ShaderBinning"),
            ("d5f6125b52723fc9", "ScreenProbes_TraceRays_BVH_Mixed_ShaderBinning_WithFar"),
            ("f76abe011ea678b3", "ScreenProbes_TraceRays_BVH_Mixed_ShaderBinning"),
            ("ca91c1392fd098a4", "ScreenProbes_TraceRays_BVH_Shared_ShaderBinning_WithFar"),
            ("0f9382de73901605", "ScreenProbes_TraceRays_BVH_Shared_ShaderBinning"),
            ("b58eb3ca6ee46427", "IrradianceCache_GatherVBuffer_WithFar"),
            ("a74a0746279f960d", "IrradianceCache_GatherVBuffer"),
            ("f607780aa8e502d0", "IrradianceCache_ShadowTrace_WithFar"),
            ("5f13c9550dc4ab39", "IrradianceCache_ShadowTrace"),
        ];
        const KEPT: [(&str, &str); 4] = [
            ("05767b5d544b0c7a", "ScreenProbes_TraceRays_Voxels"),
            ("a953d5b93efe8424", "ScreenProbes_TraceRays_Fallback"),
            ("64673ea7805c27be", "IrradianceCache_Gather_Voxels"),
            (RESOLVE, "the light that stands in for the rays"),
        ];
        for (hash, form) in WALKS {
            assert!(INDIRECT_WALKS.contains(&hash), "{form}");
        }
        for (hash, form) in KEPT {
            assert!(!INDIRECT_WALKS.contains(&hash), "{form}");
        }
        assert_eq!(INDIRECT_WALKS.len(), WALKS.len());
    }

    #[test]
    fn a_program_that_only_walks_structures_is_told_by_its_whole_hash_in_any_case() {
        let listed = |hash: &str| INDIRECT_WALKS.iter().any(|walk| hash.eq_ignore_ascii_case(walk));
        for walk in INDIRECT_WALKS {
            assert!(only_walks(walk) && only_walks(&walk.to_ascii_uppercase()), "{walk}");
            for at in 0..walk.len() {
                let near = format!("{}{}{}", &walk[..at], if &walk[at..=at] == "7" { "3" } else { "7" }, &walk[at + 1..]);
                assert_eq!(only_walks(&near), listed(&near), "{near}");
                assert!(!only_walks(&walk[..at]), "{walk} cut at {at}");
            }
            assert!(!only_walks(&format!("{walk}0")));
        }
        let mut hash = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..200_000 {
            hash = hash.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
            let near = INDIRECT_WALKS[(hash >> 60) as usize % INDIRECT_WALKS.len()];
            for of in [format!("{hash:016x}"), format!("{hash:016X}"), format!("{}{:012x}", &near[..4], hash >> 16)] {
                assert_eq!(only_walks(&of), listed(&of), "{of}");
            }
        }
    }
}
