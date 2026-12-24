// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::*;
use std::mem::offset_of;
use std::sync::atomic::{
    AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};
use std::time::Instant;

use coroq_hle::diag::turns::Turns;

use super::title_has;

mod last;
#[cfg(test)]
mod tests;

const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "COROQ_FAR_LIGHTS";

const EACH: usize = 0x4DD_4340;
const EACH_BYTES: [u8; 19] =
    [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x28, 0x01, 0x00, 0x00];
const CALLS: [(usize, [u8; 5]); 2] =
    [(0x35D_190A, [0xE8, 0x31, 0x2A, 0x80, 0x01]), (0x35D_19B8, [0xE8, 0x83, 0x29, 0x80, 0x01])];
const TINTS: usize = 0x898_1F90;
const ONE_APART: usize = 0x8D4_2AC8;

const LANES: usize = 8;
const AHEAD: usize = 6 * LANES;
const BYTE: f32 = 1.0 / 255.0;
const ON_THE_STREET: u32 = 1;
const STILL: u8 = 4;
const PLAIN: u32 = 0x3FFF;
const MOVES_BY_ITSELF: u16 = 0x8000;

#[repr(C)]
struct Group {
    at: *const [f32; 3],
    _to_color: u64,
    color: *const u32,
    _to_size: u64,
    size: *const f32,
    _to_speed: [u64; 5],
    speed: *const u16,
    _to_row: u64,
    row: *const u16,
    _to_column: u64,
    column: *const u16,
    _to_picture: u64,
    picture: *const u16,
    _to_kind: [u64; 21],
    kind: u16,
}

const _: () = assert!(offset_of!(Group, picture) == 0x80 && offset_of!(Group, kind) == 0x130);

#[repr(C)]
#[derive(Clone, Copy)]
struct Light {
    group: *const Group,
    color: u32,
    index: u16,
    strength: u8,
    flags: u8,
}

const _: () = assert!(size_of::<Light>() == 16);

#[repr(C)]
#[derive(Clone, Copy)]
struct Corner {
    at: [f32; 3],
    color: u32,
    place: u32,
    picture: u32,
}

const _: () = assert!(size_of::<Corner>() == 24);

type Each = unsafe extern "win64" fn(*mut Corner, *const Light, u32);

struct Tints {
    by: [[f32; 2]; 4],
    plus: [[f32; 2]; 3],
}

impl Tints {
    unsafe fn read(at: *const [f32; 4]) -> Tints {
        let [dark, street, plus_dark, plus_street] = std::array::from_fn(|k| unsafe { at.add(k).read_volatile() });
        Tints {
            by: std::array::from_fn(|k| [dark[k], street[k]].map(|by| if k < 3 { by * BYTE } else { by })),
            plus: std::array::from_fn(|k| [plus_dark[k], plus_street[k]]),
        }
    }
}

#[repr(align(32))]
struct Row([u32; LANES]);

fn shines_by_turns(speed: u16) -> bool {
    (1..=0x7C00).contains(&speed)
}

fn told_as_a_number(half: u16) -> u32 {
    let quiet = if half & 0x7FFF > 0x7C00 { 0x200 } else { 0 };
    u32::from(half | quiet)
}

#[inline]
unsafe fn place_of(light: &Light, group: &Group) -> (u32, u16, bool) {
    let index = usize::from(light.index);
    if light.flags & STILL != 0 {
        return (0, u16::MAX, unsafe { *group.picture.add(index) } & MOVES_BY_ITSELF != 0);
    }
    if !shines_by_turns(unsafe { *group.speed.add(index) }) {
        return (0, u16::MAX, false);
    }
    let [picture, column, row] = [group.picture, group.column, group.row].map(|of| unsafe { *of.add(index) });
    (told_as_a_number(column) | told_as_a_number(row) << 16, picture, picture & MOVES_BY_ITSELF == 0)
}

#[target_feature(enable = "avx2,fma,f16c")]
#[inline]
fn row(of: [u32; LANES]) -> __m256i {
    let of = |lane: usize| of[lane].cast_signed();
    _mm256_setr_epi32(of(0), of(1), of(2), of(3), of(4), of(5), of(6), of(7))
}

#[target_feature(enable = "avx2,fma,f16c")]
unsafe fn eight(out: *mut Corner, lights: *const Light, tints: &Tints) -> u32 {
    let mut read = [[0u32; LANES]; 5];
    let mut speeds = 0;
    for lane in 0..LANES {
        let light = unsafe { &*lights.add(lane) };
        let (group, index) = (unsafe { &*light.group }, usize::from(light.index));
        read[0][lane] = unsafe { *group.color.add(index) };
        read[1][lane] = unsafe { *group.size.add(index) }.to_bits();
        read[2][lane] = light.color;
        read[3][lane] = group.kind.into();
        read[4][lane] = u32::from(light.strength) | u32::from(light.flags) << 8;
        speeds |= unsafe { *group.speed.add(index) };
    }
    let [own, size, given, kind, told] = read;
    let (own, size, given, kind, told) = (row(own), row(size), row(given), row(kind), row(told));
    let quiet = speeds == 0 && _mm256_testz_si256(told, _mm256_set1_epi32(i32::from(STILL) << 8)) != 0;

    let (mut left, mut places, mut picture) = (0, [0u32; LANES], _mm256_set1_epi32(PLAIN.cast_signed()));
    if !quiet {
        let mut pictures = [0u32; LANES];
        for lane in 0..LANES {
            let light = unsafe { &*lights.add(lane) };
            let (place, picture, title_s) = unsafe { place_of(light, &*light.group) };
            left |= u32::from(title_s) << lane;
            places[lane] = place;
            pictures[lane] = u32::from(picture) & PLAIN;
        }
        picture = row(pictures);
    }

    let street = _mm256_castsi256_ps(_mm256_slli_epi32::<23>(told));
    let either = |of: [f32; 2]| _mm256_blendv_ps(_mm256_set1_ps(of[0]), _mm256_set1_ps(of[1]), street);
    let (most, half, low) = (_mm256_set1_ps(255.0), _mm256_set1_ps(0.5), _mm256_set1_epi32(0xFF));
    let channel = |values: __m256i, k: usize| {
        let value = _mm256_cvtepi32_ps(_mm256_and_si256(values, low));
        let tinted = _mm256_fmadd_ps(value, either(tints.by[k]), either(tints.plus[k]));
        let shown = _mm256_fmadd_ps(most, tinted, half);
        _mm256_cvttps_epi32(_mm256_min_ps(_mm256_max_ps(shown, _mm256_setzero_ps()), most))
    };
    let values = _mm256_blendv_epi8(given, own, _mm256_cmpeq_epi32(given, _mm256_setzero_si256()));
    let red = channel(values, 0);
    let green = _mm256_slli_epi32::<8>(channel(_mm256_srli_epi32::<8>(values), 1));
    let blue = _mm256_slli_epi32::<16>(channel(_mm256_srli_epi32::<16>(values), 2));
    let top = _mm256_and_si256(own, _mm256_set1_epi32(0xFF00_0000u32.cast_signed()));
    let shown = _mm256_or_si256(_mm256_or_si256(red, green), _mm256_or_si256(blue, top));
    let strength = _mm256_mul_ps(_mm256_set1_ps(BYTE), _mm256_cvtepi32_ps(_mm256_and_si256(told, low)));
    let strength = _mm256_mul_ps(_mm256_mul_ps(strength, either(tints.by[3])), _mm256_castsi256_ps(size));
    let strength = _mm256_slli_epi32::<16>(_mm256_cvtepu16_epi32(_mm256_cvtps_ph::<3>(strength)));
    let kind = _mm256_and_si256(_mm256_slli_epi32::<14>(kind), _mm256_set1_epi32(0xC000));
    let pictured = _mm256_or_si256(_mm256_or_si256(picture, kind), strength);

    let (mut colors, mut pictures) = (Row([0; LANES]), Row([0; LANES]));
    unsafe {
        _mm256_store_si256(colors.0.as_mut_ptr().cast(), shown);
        _mm256_store_si256(pictures.0.as_mut_ptr().cast(), pictured);
    }
    for lane in 0..LANES {
        let light = unsafe { &*lights.add(lane) };
        let at = unsafe { *(*light.group).at.add(light.index.into()) };
        unsafe {
            *out.add(lane) = Corner { at, color: colors.0[lane], place: places[lane], picture: pictures.0[lane] };
        }
    }
    left
}

#[inline]
unsafe fn ask_for_group(light: *const Light) {
    let group = unsafe { (*light).group };
    for line in [offset_of!(Group, at), offset_of!(Group, speed), offset_of!(Group, kind)] {
        unsafe { _mm_prefetch::<_MM_HINT_T0>(group.byte_add(line).cast()) };
    }
}

#[inline]
unsafe fn ask_for(light: *const Light) {
    let light = unsafe { &*light };
    let (group, index) = (unsafe { &*light.group }, usize::from(light.index));
    unsafe {
        _mm_prefetch::<_MM_HINT_T0>(group.at.wrapping_add(index).cast());
        _mm_prefetch::<_MM_HINT_T0>(group.at.wrapping_add(index + LANES / 2).cast());
        _mm_prefetch::<_MM_HINT_T0>(group.color.wrapping_add(index).cast());
        _mm_prefetch::<_MM_HINT_T0>(group.size.wrapping_add(index).cast());
        _mm_prefetch::<_MM_HINT_T0>(group.speed.wrapping_add(index).cast());
    }
}

#[target_feature(enable = "avx2,fma,f16c")]
unsafe fn by_eight(out: *mut Corner, lights: *const Light, count: usize, tints: &Tints, title_s: Each) -> u32 {
    let mut given = 0;
    let mut leave = |mut left: u32, from: usize| {
        given += left.count_ones();
        while left != 0 {
            let at = from + left.trailing_zeros() as usize;
            unsafe { title_s(out.add(at), lights.add(at), 1) };
            left &= left - 1;
        }
    };
    for from in (0..count.min(2 * AHEAD)).step_by(LANES) {
        unsafe { ask_for_group(lights.add(from)) };
    }
    for from in (0..count.min(AHEAD)).step_by(LANES) {
        unsafe { ask_for(lights.add(from)) };
    }
    let whole = count - count % LANES;
    for from in (0..whole).step_by(LANES) {
        if from + 2 * AHEAD < count {
            unsafe { ask_for_group(lights.add(from + 2 * AHEAD)) };
        }
        if from + AHEAD < count {
            unsafe { ask_for(lights.add(from + AHEAD)) };
        }
        let left = unsafe { eight(out.add(from), lights.add(from), tints) };
        if left != 0 {
            leave(left, from);
        }
    }
    let rest = count - whole;
    if rest != 0 {
        let last = unsafe { std::slice::from_raw_parts(lights.add(whole), rest) };
        let some: [Light; LANES] = std::array::from_fn(|lane| last[lane.min(rest - 1)]);
        let mut corners = [Corner { at: [0.0; 3], color: 0, place: 0, picture: 0 }; LANES];
        let left = unsafe { eight(corners.as_mut_ptr(), some.as_ptr(), tints) };
        unsafe { std::ptr::copy_nonoverlapping(corners.as_ptr(), out.add(whole), rest) };
        leave(left & ((1 << rest) - 1), whole);
    }
    given
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static TURNS: Turns = Turns::of(SWITCH);
static PIECES: AtomicU64 = AtomicU64::new(0);
static LIGHTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static NANOSECONDS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static GIVEN: AtomicU64 = AtomicU64::new(0);

unsafe extern "win64" fn lights_of_a_piece(out: *mut Corner, lights: *const Light, count: u32) {
    let base = BASE.load(Acquire);
    let title_s: Each = unsafe { std::mem::transmute(base + EACH) };
    let apart = unsafe { ((base + ONE_APART) as *const u8).read_volatile() } != 0;
    let (at_once, began) = (count != 0 && !apart && TURNS.on(), Instant::now());
    let given = if at_once {
        let tints = unsafe { Tints::read((base + TINTS) as *const [f32; 4]) };
        unsafe { by_eight(out, lights, count as usize, &tints, title_s) }
    } else {
        unsafe { title_s(out, lights, count) };
        0
    };
    NANOSECONDS[usize::from(at_once)].fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
    LIGHTS[usize::from(at_once)].fetch_add(count.into(), Relaxed);
    GIVEN.fetch_add(given.into(), Relaxed);
    let pieces = PIECES.fetch_add(1, Relaxed) + 1;
    if pieces.is_power_of_two() && pieces.trailing_zeros() % 4 == 2 && count != 0 {
        tell(pieces, unsafe { std::slice::from_raw_parts(lights, count as usize) });
    }
}

#[cold]
fn tell(pieces: u64, piece: &[Light]) {
    let [(one, one_ns), (eight, eight_ns)] = [0, 1].map(|way| {
        let lights = LIGHTS[way].load(Relaxed);
        (lights, NANOSECONDS[way].load(Relaxed) as f64 / lights.max(1) as f64)
    });
    tracing::info!(
        "far lights: {pieces} pieces: {one} lights made one at a time as the title does, {one_ns:.1} ns each, and {eight} \
         made eight at a time, {eight_ns:.1} ns each, {} of them left to the title; this piece has {} from {} groups",
        GIVEN.load(Relaxed),
        piece.len(),
        piece.chunk_by(|a, b| a.group == b.group).count()
    );
}

fn requested(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn eight_at_a_time_here() -> bool {
    is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c")
}

unsafe fn place(base: usize) -> Result<(), String> {
    unsafe {
        title_has(base, &[(EACH, &EACH_BYTES), (CALLS[0].0, &CALLS[0].1), (CALLS[1].0, &CALLS[1].1)])?;
        BASE.store(base, Release);
        for (rva, bytes) in &CALLS {
            coroq_loader::call_site(base + rva, bytes, lights_of_a_piece as *const () as usize)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub(crate) fn install(blake3_hex: &str, base: usize) {
    const AS_BEFORE: &str = "the title makes the lights seen from afar one at a time";
    last::install(blake3_hex, base);
    if !requested(std::env::var(SWITCH).ok().as_deref()) {
        tracing::info!("far lights: {AS_BEFORE} ({SWITCH}=0)");
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(IMAGE) || !eight_at_a_time_here() {
        tracing::info!("far lights: not placed for this build or this processor; {AS_BEFORE}");
        return;
    }
    match unsafe { place(base) } {
        Ok(()) => tracing::info!("far lights: made eight at a time, at title+{EACH:#x} ({SWITCH}=0: one at a time)"),
        Err(e) => tracing::warn!("far lights: not placed: {e}; {AS_BEFORE}"),
    }
}
