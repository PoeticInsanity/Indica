// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::arch::x86_64::*;

use super::{Loop, replace_loops};
use crate::title_opt::check_title_code;

const CULLING: usize = 0x0009_6f50;
const CULLING_END: usize = 0x000a_dbb1;
const CULLING_HASH: &str = "c261c088340a81ee9a1b547a828b7da3fb6f7c4d16984b075d6c964fd4332e06";

const SELECT_CALL: &[u8] = &[0x4c, 0x89, 0xe1, 0x4c, 0x89, 0xea, 0x44, 0x8b, 0x44, 0x24, 0x74];
const LOOPS: [Loop; 3] = [
    Loop {
        start: 0x0009_7daf,
        end: 0x0009_8126,
        before: SELECT_CALL,
        call: select::<true> as *const (),
        after: &[],
    },
    Loop {
        start: 0x0009_88a8,
        end: 0x0009_8ba7,
        before: SELECT_CALL,
        call: select::<false> as *const (),
        after: &[],
    },
    Loop {
        start: 0x000a_5a2d,
        end: 0x000a_5a8e,
        before: &[0x48, 0x8b, 0x4c, 0x24, 0x78, 0x48, 0x8b, 0x54, 0x24, 0x68, 0x49, 0x89, 0xc0],
        call: scatter as *const (),
        after: &[],
    },
];

pub(super) fn replace(base: usize, info: &coroq_image::Image) -> Result<(), String> {
    check_title_code(base, info, CULLING, CULLING_END - CULLING, CULLING_HASH)?;
    replace_loops(base, &LOOPS)
}

const FIELDS: usize = 10;

#[repr(C)]
struct Objects {
    _header: usize,
    handles: *mut u64,
    ids: *mut u32,
    distances: *mut u32,
    fields: [*mut u32; FIELDS],
    _unused: [usize; 3],
    extra: *mut u32,
    _reserved: [usize; 2],
    flags: *mut u32,
    hits: *mut u64,
    hidden: *mut u64,
    _padding: usize,
    indices: *mut i32,
}

const _: () = {
    assert!(std::mem::offset_of!(Objects, handles) == 0x08);
    assert!(std::mem::offset_of!(Objects, ids) == 0x10);
    assert!(std::mem::offset_of!(Objects, distances) == 0x18);
    assert!(std::mem::offset_of!(Objects, fields) == 0x20);
    assert!(std::mem::offset_of!(Objects, extra) == 0x88);
    assert!(std::mem::offset_of!(Objects, flags) == 0xa0);
    assert!(std::mem::offset_of!(Objects, hits) == 0xa8);
    assert!(std::mem::offset_of!(Objects, hidden) == 0xb0);
    assert!(std::mem::offset_of!(Objects, indices) == 0xc0);
};

const VIEW_BIT: usize = 0x718;
const VIEW_LAYER: usize = 0x720;
const VIEW_REQUIRED: usize = 0x722;
const VIEW_CATEGORY: usize = 0x726;

const fn packing<const N: usize>(width: usize) -> [[u8; 16]; N] {
    let mut table = [[0x80; 16]; N];
    let mut kept = 0;
    while kept < N {
        let (mut left, mut out) = (kept, 0);
        while left != 0 {
            let start = left.trailing_zeros() as usize * width;
            let mut byte = 0;
            while byte < width {
                table[kept][out] = (start + byte) as u8;
                out += 1;
                byte += 1;
            }
            left &= left - 1;
        }
        kept += 1;
    }
    table
}

static WORDS: [[u8; 16]; 16] = packing(4);
static PAIRS: [[u8; 16]; 4] = packing(8);

#[inline(always)]
unsafe fn pack_pairs(to: *mut u64, value: __m256i, kept: u32) {
    unsafe {
        let (low, high) = ((kept & 3) as usize, (kept >> 2 & 3) as usize);
        let order = _mm256_set_m128i(
            _mm_loadu_si128(PAIRS[high].as_ptr().cast()),
            _mm_loadu_si128(PAIRS[low].as_ptr().cast()),
        );
        let packed = _mm256_shuffle_epi8(value, order);
        _mm_storeu_si128(to.cast(), _mm256_castsi256_si128(packed));
        _mm_storeu_si128(to.add(low.count_ones() as usize).cast(), _mm256_extracti128_si256::<1>(packed));
    }
}

#[inline(always)]
unsafe fn numbers(first: usize) -> __m256i {
    unsafe { _mm256_add_epi32(_mm256_set1_epi32(first as i32), _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7)) }
}

#[inline(always)]
unsafe fn pack<const HANDLES: bool, const EIGHT: bool>(
    into: *mut Objects,
    from: *const Objects,
    at: usize,
    out: usize,
    kept: u32,
) {
    unsafe {
        let low = (kept & 15) as usize;
        let next = out + low.count_ones() as usize;
        let order = _mm256_set_m128i(
            _mm_loadu_si128(WORDS[(kept >> 4 & 15) as usize].as_ptr().cast()),
            _mm_loadu_si128(WORDS[low].as_ptr().cast()),
        );
        let store = |to: *mut u32, value: __m256i| {
            let packed = _mm256_shuffle_epi8(value, order);
            _mm_storeu_si128(to.add(out).cast(), _mm256_castsi256_si128(packed));
            if EIGHT {
                _mm_storeu_si128(to.add(next).cast(), _mm256_extracti128_si256::<1>(packed));
            }
        };
        let copy = |to: *mut u32, from: *const u32| {
            let from = from.add(at);
            let value = if EIGHT {
                _mm256_loadu_si256(from.cast())
            } else {
                _mm256_zextsi128_si256(_mm_loadu_si128(from.cast()))
            };
            store(to, value);
        };
        for field in 0..FIELDS {
            copy((*into).fields[field], (*from).fields[field]);
        }
        copy((*into).extra, (*from).extra);
        if HANDLES {
            copy((*into).ids, (*from).ids);
            if !(*from).distances.is_null() {
                copy((*into).distances, (*from).distances);
            }
        }
        store((*into).indices.cast(), numbers(at));
        let four = |at: usize, out: usize, kept: u32| {
            let pairs = |to: *mut u64, from: *const u64| {
                pack_pairs(to.add(out), _mm256_loadu_si256(from.add(at).cast()), kept);
            };
            pairs((*into).hidden, (*from).hidden);
            if HANDLES {
                pairs((*into).handles, (*from).handles);
            }
        };
        four(at, out, kept);
        if EIGHT {
            four(at + 4, next, kept >> 4);
        }
    }
}

#[inline(always)]
unsafe fn copy_eight<const HANDLES: bool>(into: *mut Objects, from: *const Objects, at: usize, out: usize) {
    unsafe {
        let copy = |to: *mut u32, from: *const u32| {
            _mm256_storeu_si256(to.add(out).cast(), _mm256_loadu_si256(from.add(at).cast()));
        };
        let pairs = |to: *mut u64, from: *const u64| {
            for four in [0, 4] {
                let value = _mm256_loadu_si256(from.add(at + four).cast());
                _mm256_storeu_si256(to.add(out + four).cast(), value);
            }
        };
        for field in 0..FIELDS {
            copy((*into).fields[field], (*from).fields[field]);
        }
        copy((*into).extra, (*from).extra);
        _mm256_storeu_si256((*into).indices.add(out).cast(), numbers(at));
        pairs((*into).hidden, (*from).hidden);
        if HANDLES {
            copy((*into).ids, (*from).ids);
            if !(*from).distances.is_null() {
                copy((*into).distances, (*from).distances);
            }
            pairs((*into).handles, (*from).handles);
        }
    }
}

#[inline(always)]
unsafe fn clear(objects: *mut Objects, count: usize) {
    unsafe {
        for at in (0..count).step_by(4) {
            let at = at.min(count - 4);
            _mm_storeu_si128((*objects).flags.add(at).cast(), _mm_setzero_si128());
            _mm256_storeu_si256((*objects).hits.add(at).cast(), _mm256_setzero_si256());
        }
    }
}

#[target_feature(enable = "avx2,popcnt")]
unsafe extern "win64" fn select<const HANDLES: bool>(
    into: *mut Objects,
    from: *mut Objects,
    count: u32,
    view: *const u8,
) -> u32 {
    unsafe {
        let bit = 1i64.wrapping_shl(u32::from(*view.add(VIEW_BIT)));
        let view_bit = _mm256_set1_epi64x(bit);
        let category = _mm256_set1_epi32(i32::from(*view.add(VIEW_CATEGORY)) << 23);
        let layer = _mm256_set1_epi32(i32::from(view.add(VIEW_LAYER).cast::<u16>().read_unaligned()) << 12);
        let required = _mm256_set1_epi32(1i32.wrapping_shl(u32::from(*view.add(VIEW_REQUIRED))));
        let zero = _mm256_setzero_si256();
        let missing = |tags, bits| _mm256_cmpeq_epi32(_mm256_and_si256(tags, bits), zero);
        let shown = |hidden| {
            let clear = _mm256_cmpeq_epi64(_mm256_and_si256(hidden, view_bit), zero);
            _mm256_movemask_pd(_mm256_castsi256_pd(clear)) as u32
        };
        let count = count as usize;
        let slots = count.next_multiple_of(4);
        let (mut out, mut touched) = (0, 0);
        for at in (0..slots).step_by(8) {
            let eight = slots - at >= 8;
            let low = _mm256_loadu_si256((*from).hidden.add(at).cast());
            let high = if eight { _mm256_loadu_si256((*from).hidden.add(at + 4).cast()) } else { low };
            if _mm256_testc_si256(_mm256_and_si256(low, high), view_bit) != 0 {
                continue;
            }
            let load = |field: *const u32| {
                if eight {
                    _mm256_loadu_si256(field.add(at).cast())
                } else {
                    _mm256_zextsi128_si256(_mm_loadu_si128(field.add(at).cast()))
                }
            };
            let tags = load((*from).fields[1]);
            let disabled = _mm256_cmpgt_epi32(tags, _mm256_set1_epi32(-1));
            let rejected = _mm256_or_si256(
                _mm256_or_si256(disabled, missing(load((*from).fields[0]), category)),
                _mm256_or_si256(missing(tags, layer), missing(tags, required)),
            );
            let open = shown(low) | if eight { shown(high) << 4 } else { 0 };
            let hides = open & _mm256_movemask_ps(_mm256_castsi256_ps(rejected)) as u32;
            let hide = |at: usize, rejected, hidden| {
                let bits = _mm256_and_si256(_mm256_cvtepi32_epi64(rejected), view_bit);
                _mm256_storeu_si256((*from).hidden.add(at).cast(), _mm256_or_si256(hidden, bits));
            };
            if hides & 15 != 0 {
                hide(at, _mm256_castsi256_si128(rejected), low);
            }
            if hides >> 4 != 0 {
                hide(at + 4, _mm256_extracti128_si256::<1>(rejected), high);
            }
            let left = open & !hides;
            let four = |left: u32| if left != 0 && bit < 0 { 15 } else { left };
            let (first, last) = (four(left & 15), four(left >> 4));
            let kept = (first | last << 4) & ((1 << (count - at).min(8)) - 1);
            if kept == 255 {
                copy_eight::<HANDLES>(into, from, at, out);
                touched = out + 8;
            } else if first != 0 && last != 0 {
                pack::<HANDLES, true>(into, from, at, out, kept);
                touched = out + (kept & 15).count_ones() as usize + 4;
            } else if first != 0 {
                pack::<HANDLES, false>(into, from, at, out, kept);
                touched = out + 4;
            } else if last != 0 {
                pack::<HANDLES, false>(into, from, at + 4, out, kept >> 4);
                touched = out + 4;
            }
            out += kept.count_ones() as usize;
        }
        clear(into, touched);
        out as u32
    }
}

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn scatter(into: *mut Objects, from: *const Objects, count: usize) {
    unsafe {
        let mut at = 0;
        while at < count {
            let first = (*from).indices.add(at).read();
            if count - at >= 8 {
                let actual = _mm256_loadu_si256((*from).indices.add(at).cast());
                let apart = _mm256_xor_si256(actual, numbers(first as usize));
                if _mm256_testz_si256(apart, apart) != 0 {
                    let to = first as isize;
                    let merge = |to: *mut __m256i, from: *const __m256i| {
                        _mm256_storeu_si256(to, _mm256_or_si256(_mm256_loadu_si256(to), _mm256_loadu_si256(from)));
                    };
                    merge((*into).flags.offset(to).cast(), (*from).flags.add(at).cast());
                    for four in [0, 4] {
                        let (to, at) = (to + four as isize, at + four);
                        merge((*into).hidden.offset(to).cast(), (*from).hidden.add(at).cast());
                        merge((*into).hits.offset(to).cast(), (*from).hits.add(at).cast());
                    }
                    at += 8;
                    continue;
                }
            }
            let end = (at + 8).min(count);
            while at < end {
                if at + 16 < count {
                    let ahead = (*from).indices.add(at + 16).read() as isize;
                    _mm_prefetch::<_MM_HINT_T0>((*into).hidden.wrapping_offset(ahead).cast());
                    _mm_prefetch::<_MM_HINT_T0>((*into).hits.wrapping_offset(ahead).cast());
                    _mm_prefetch::<_MM_HINT_T0>((*into).flags.wrapping_offset(ahead).cast());
                }
                let to = (*from).indices.add(at).read() as isize;
                *(*into).hidden.offset(to) |= *(*from).hidden.add(at);
                *(*into).flags.offset(to) |= *(*from).flags.add(at);
                *(*into).hits.offset(to) |= *(*from).hits.add(at);
                at += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Rng, avx2};
    use super::*;
    use crate::title_opt::test_image::{RAX, Registers, TitleImage, retail_image};

    const MOST: usize = 512;
    const TABLES: usize = FIELDS + 8;
    const EXTRA: usize = FIELDS;
    const IDS: usize = FIELDS + 1;
    const DISTANCES: usize = FIELDS + 2;
    const FLAGS: usize = FIELDS + 3;
    const INDICES: usize = FIELDS + 4;
    const HANDLES: usize = FIELDS + 5;
    const HITS: usize = FIELDS + 6;
    const HIDDEN: usize = FIELDS + 7;

    struct Set {
        tables: Vec<TitleImage>,
        slots: usize,
    }

    impl Set {
        fn new() -> Set {
            Set { tables: (0..TABLES).map(|_| TitleImage::plain(MOST * size_of::<u64>())).collect(), slots: 0 }
        }

        fn fill(&mut self, slots: usize, rng: &mut Rng) {
            assert!(slots <= MOST);
            self.slots = slots;
            for table in &self.tables {
                table.fill(rng.next() as u8);
            }
        }

        fn words(&self, table: usize) -> &mut [u32] {
            assert!(table < HANDLES);
            unsafe { std::slice::from_raw_parts_mut(self.tables[table].last(self.slots), self.slots) }
        }

        fn pairs(&self, table: usize) -> &mut [u64] {
            assert!(table >= HANDLES);
            unsafe { std::slice::from_raw_parts_mut(self.tables[table].last(self.slots), self.slots) }
        }

        fn objects(&self, distances: bool) -> Objects {
            let words = |table: usize| self.tables[table].last::<u32>(self.slots);
            let pairs = |table: usize| self.tables[table].last::<u64>(self.slots);
            Objects {
                _header: 0,
                handles: pairs(HANDLES),
                ids: words(IDS),
                distances: if distances { words(DISTANCES) } else { std::ptr::null_mut() },
                fields: std::array::from_fn(words),
                _unused: [0; 3],
                extra: words(EXTRA),
                _reserved: [0; 2],
                flags: words(FLAGS),
                hits: pairs(HITS),
                hidden: pairs(HIDDEN),
                _padding: 0,
                indices: words(INDICES).cast(),
            }
        }

        fn contents(&self) -> Vec<Vec<u8>> {
            self.tables.iter().map(|t| t.bytes().to_vec()).collect()
        }
    }

    struct Case {
        seed: u64,
        count: usize,
        distances: bool,
        view: [u8; 0x728],
        bit: u8,
    }

    fn mask(rng: &mut Rng, one: u32) -> u32 {
        match rng.below(6) {
            0 => 0,
            1 => u32::MAX,
            _ => one,
        }
    }

    fn case(rng: &mut Rng, n: usize) -> Case {
        let count = match n {
            0..64 => n + 1,
            _ if rng.below(8) == 0 => 1 + rng.below(MOST as u64) as usize,
            _ => 1 + rng.below(72) as usize,
        };
        let mut view = [0u8; 0x728];
        view.fill_with(|| rng.next() as u8);
        let bit = match rng.below(6) {
            0 => 63,
            1 => rng.next() as u8,
            _ => rng.below(64) as u8,
        };
        let layer = 1u32 << rng.below(16);
        view[VIEW_BIT] = bit;
        view[VIEW_REQUIRED] = if rng.below(4) == 0 { rng.next() as u8 } else { rng.below(32) as u8 };
        view[VIEW_CATEGORY] = if rng.below(12) == 0 { 0 } else { 1 << rng.below(8) };
        view[VIEW_LAYER..VIEW_LAYER + 2].copy_from_slice(&(mask(rng, layer) as u16).to_le_bytes());
        Case { seed: rng.next() | 1, count, distances: rng.below(3) != 0, view, bit }
    }

    fn fill(case: &Case, into: &mut Set, from: &mut Set) {
        let mut rng = Rng(case.seed);
        let slots = case.count.next_multiple_of(4);
        into.fill(slots, &mut rng);
        from.fill(slots, &mut rng);
        let bit = 1u64 << (case.bit & 63);
        for table in 0..HANDLES {
            from.words(table).fill_with(|| rng.next() as u32);
        }
        for table in [HANDLES, HITS, HIDDEN] {
            from.pairs(table).fill_with(|| rng.next());
        }
        let mut at = 0;
        while at < slots {
            let end = (at + 1 + rng.below(20) as usize).min(slots);
            let (hidden, kept) = (rng.below(4), rng.below(3));
            for slot in at..end {
                let value = &mut from.pairs(HIDDEN)[slot];
                match hidden {
                    0 => *value |= bit,
                    1 | 2 => *value &= !bit,
                    _ => {}
                }
                match kept {
                    0 => (from.words(0)[slot], from.words(1)[slot]) = (u32::MAX, u32::MAX),
                    1 => (from.words(0)[slot], from.words(1)[slot]) = (mask(&mut rng, 0x7f80_0000), mask(&mut rng, 1 << 31)),
                    _ => {}
                }
            }
            at = end;
        }
    }

    fn select_plain<const HANDLED: bool>(into: *mut Objects, from: *mut Objects, count: u32, view: *const u8) -> u32 {
        unsafe {
            let bit = 1u64 << (*view.add(VIEW_BIT) & 63);
            let category = u32::from(*view.add(VIEW_CATEGORY)) << 23;
            let layer = u32::from(view.add(VIEW_LAYER).cast::<u16>().read_unaligned()) << 12;
            let required = 1u32 << (*view.add(VIEW_REQUIRED) & 31);
            let count = count as usize;
            let mut out = 0;
            for first in (0..count).step_by(4) {
                let hidden = std::slice::from_raw_parts_mut((*from).hidden.add(first), 4);
                for (lane, hidden) in hidden.iter_mut().enumerate() {
                    let (category_bits, tags) =
                        ((*from).fields[0].add(first + lane).read(), (*from).fields[1].add(first + lane).read());
                    let lacks = [category_bits & category, tags & layer, tags & required, tags & 1 << 31].contains(&0);
                    *hidden |= if lacks { bit } else { 0 };
                }
                if hidden.iter().all(|h| h & bit != 0) {
                    continue;
                }
                let kept: Vec<usize> =
                    (0..4).filter(|&lane| first + lane < count && (hidden[lane] & bit) as i64 <= 0).collect();
                let words = |to: *mut u32, value: &dyn Fn(usize) -> u32| {
                    let four: Vec<u32> =
                        (0..4).map(|slot| kept.get(slot).map_or(0, |&lane| value(first + lane))).collect();
                    to.add(out).cast::<[u32; 4]>().write_unaligned(four.try_into().unwrap());
                };
                let pairs = |to: *mut u64, value: &dyn Fn(usize) -> u64| {
                    let mut to = to.add(out);
                    for lanes in [0..2, 2..4] {
                        let taken: Vec<u64> =
                            kept.iter().filter(|lane| lanes.contains(*lane)).map(|&lane| value(first + lane)).collect();
                        let two = [taken.first().copied().unwrap_or(0), taken.get(1).copied().unwrap_or(0)];
                        to.cast::<[u64; 2]>().write_unaligned(two);
                        to = to.add(taken.len());
                    }
                };
                for field in 0..FIELDS {
                    words((*into).fields[field], &|at| (*from).fields[field].add(at).read());
                }
                words((*into).extra, &|at| (*from).extra.add(at).read());
                words((*into).indices.cast(), &|at| at as u32);
                pairs((*into).hidden, &|at| (*from).hidden.add(at).read());
                if HANDLED {
                    words((*into).ids, &|at| (*from).ids.add(at).read());
                    if !(*from).distances.is_null() {
                        words((*into).distances, &|at| (*from).distances.add(at).read());
                    }
                    pairs((*into).handles, &|at| (*from).handles.add(at).read());
                }
                (*into).flags.add(out).cast::<[u32; 4]>().write_unaligned([0; 4]);
                (*into).hits.add(out).cast::<[u64; 4]>().write_unaligned([0; 4]);
                out += kept.len();
            }
            out as u32
        }
    }

    type Select<'a> = &'a dyn Fn(*mut Objects, *mut Objects, u32, *const u8) -> u32;
    type Contents = Vec<Vec<u8>>;

    fn selected(case: &Case, sets: &mut (Set, Set), with: Select) -> (u32, Contents, Contents) {
        fill(case, &mut sets.0, &mut sets.1);
        let (mut into, mut from) = (sets.0.objects(true), sets.1.objects(case.distances));
        let out = with(&mut into, &mut from, case.count as u32, case.view.as_ptr());
        (out, sets.0.contents(), sets.1.contents())
    }

    fn compare_selects(cases: usize, seed: u64, ways: &[(bool, Select, Select)]) -> [usize; 3] {
        let mut sets = (Set::new(), Set::new());
        let mut rng = Rng(seed);
        let mut seen = [0; 3];
        for n in 0..cases {
            let case = case(&mut rng, n);
            for &(handles, want, got) in ways {
                let want = selected(&case, &mut sets, want);
                let got = selected(&case, &mut sets, got);
                assert_eq!(got.0, want.0, "case {n}, handles {handles}: {} objects", case.count);
                assert!(got.1 == want.1, "case {n}, handles {handles}: the objects kept differ");
                assert!(got.2 == want.2, "case {n}, handles {handles}: the objects read differ");
                seen[match want.0 as usize {
                    0 => 0,
                    all if all == case.count => 1,
                    _ => 2,
                }] += 1;
            }
        }
        seen
    }

    fn ours<const HANDLES: bool>(into: *mut Objects, from: *mut Objects, count: u32, view: *const u8) -> u32 {
        unsafe { select::<HANDLES>(into, from, count, view) }
    }

    #[test]
    fn eight_objects_at_a_time_keep_the_ones_a_plain_loop_keeps() {
        if !avx2() {
            return;
        }
        let seen = compare_selects(
            12_000,
            0x0009_7daf_9e37_79b9,
            &[(true, &select_plain::<true>, &ours::<true>), (false, &select_plain::<false>, &ours::<false>)],
        );
        assert!(seen.iter().all(|&n| n > 500), "{seen:?}");
    }

    struct Merge {
        seed: u64,
        count: usize,
        objects: usize,
    }

    fn merge_case(rng: &mut Rng, n: usize) -> Merge {
        let objects = 4 * (1 + rng.below(MOST as u64 / 4) as usize);
        let count = if n < 64 { (n + 1).min(objects) } else { 1 + rng.below(objects as u64) as usize };
        Merge { seed: rng.next() | 1, count, objects }
    }

    fn merged(case: &Merge, sets: &mut (Set, Set), with: &dyn Fn(*mut Objects, *const Objects, usize)) -> [Contents; 2] {
        let mut rng = Rng(case.seed);
        let (into, from) = (&mut sets.0, &mut sets.1);
        into.fill(case.objects, &mut rng);
        from.fill(case.count, &mut rng);
        for set in [&*into, &*from] {
            set.words(FLAGS).fill_with(|| rng.next() as u32 & rng.next() as u32);
            for table in [HITS, HIDDEN] {
                set.pairs(table).fill_with(|| rng.next() & rng.next());
            }
        }
        let shuffled = rng.below(8) == 0;
        let mut spare = case.objects - case.count;
        let mut next = 0;
        for index in from.words(INDICES) {
            if spare > 0 && rng.below(6) == 0 {
                let skipped = 1 + rng.below(spare as u64) as usize;
                (next, spare) = (next + skipped, spare - skipped);
            }
            *index = if shuffled { rng.below(case.objects as u64) as u32 } else { next as u32 };
            next += 1;
        }
        let (mut objects, kept) = (into.objects(true), from.objects(true));
        with(&mut objects, &kept, case.count);
        [into.contents(), from.contents()]
    }

    fn scatter_plain(into: *mut Objects, from: *const Objects, count: usize) {
        unsafe {
            for at in 0..count {
                let to = (*from).indices.add(at).read() as isize;
                *(*into).hidden.offset(to) |= (*from).hidden.add(at).read();
                *(*into).flags.offset(to) |= (*from).flags.add(at).read();
                *(*into).hits.offset(to) |= (*from).hits.add(at).read();
            }
        }
    }

    fn compare_merges(cases: usize, seed: u64, want: &dyn Fn(*mut Objects, *const Objects, usize)) {
        let mut sets = (Set::new(), Set::new());
        let mut rng = Rng(seed);
        for n in 0..cases {
            let case = merge_case(&mut rng, n);
            let want = merged(&case, &mut sets, want);
            let got = merged(&case, &mut sets, &|into, from, count| unsafe { scatter(into, from, count) });
            assert!(got == want, "case {n}: {} of {} objects", case.count, case.objects);
        }
    }

    #[test]
    fn what_a_view_found_goes_back_to_its_objects_as_with_a_plain_loop() {
        if !avx2() {
            return;
        }
        compare_merges(8_000, 0x000a_5a2d_9e37_79b9, &scatter_plain);
    }

    #[test]
    fn nothing_kept_writes_nothing_back() {
        let mut sets = (Set::new(), Set::new());
        let case = Merge { seed: 5, count: 0, objects: 8 };
        let nothing = merged(&case, &mut sets, &|_, _, _| {});
        assert!(merged(&case, &mut sets, &|into, from, count| unsafe { scatter(into, from, count) }) == nothing);
    }

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE pointing at the retail image"]
    fn visibility_loops_match_retail() {
        assert!(avx2());
        let (file, info) = retail_image();
        let culling = [(CULLING, CULLING_END)];
        let title = TitleImage::retail(&file, &info, &culling);
        let ours = TitleImage::retail(&file, &info, &culling);
        replace(ours.base(), &info).unwrap();
        assert!(replace(ours.base(), &info).is_err(), "the title's code has changed");
        for (image, l) in [&title, &ours].into_iter().flat_map(|image| LOOPS.iter().map(move |l| (image, l))) {
            image.leave_at(l.end);
        }
        let mut rng = Rng(0x0097_daf0_c0de_0005);
        let mut noise = Registers::default();
        noise.general.fill_with(|| rng.next());
        noise.vector.as_flattened_mut().fill_with(|| rng.next() as u32);
        noise.stack.fill_with(|| rng.next());

        let select_at = |image: &TitleImage, l: &Loop, into: *mut Objects, from: *mut Objects, count: u32, view: *const u8| {
            let mut with = noise.clone();
            with.general[RAX] = u64::from(count.div_ceil(4));
            with.general[9] = view as u64;
            (with.general[12], with.general[13]) = (into as u64, from as u64);
            with.vector[7][0] = count;
            with.stack[0x70 / 8] = u64::from(count) << 32 | with.stack[0x70 / 8] & 0xffff_ffff;
            let before = with.clone();
            unsafe { image.enter_at(l.start, &mut with) };
            for kept in [12, 13, 15] {
                assert_eq!(with.general[kept], before.general[kept], "r{kept} after {:#x}", l.start);
            }
            assert_eq!(with.general[RAX] >> 32, 0);
            with.general[RAX] as u32
        };
        let way = |image: &TitleImage, l: &Loop| {
            let (image, l) = (std::ptr::from_ref(image), std::ptr::from_ref(l));
            move |into, from, count, view| unsafe { select_at(&*image, &*l, into, from, count, view) }
        };
        let seen = compare_selects(
            60_000,
            0x0097_daf0_c0de_0006,
            &[
                (true, &way(&title, &LOOPS[0]), &way(&ours, &LOOPS[0])),
                (false, &way(&title, &LOOPS[1]), &way(&ours, &LOOPS[1])),
                (true, &way(&title, &LOOPS[0]), &select_plain::<true>),
                (false, &way(&title, &LOOPS[1]), &select_plain::<false>),
            ],
        );
        assert!(seen.iter().all(|&n| n > 2_000), "{seen:?}");

        let scatter_at = |image: &TitleImage, into: *mut Objects, from: *const Objects, count: usize| {
            let mut with = noise.clone();
            with.general[RAX] = count as u64;
            (with.stack[0x68 / 8], with.stack[0x78 / 8]) = (from as u64, into as u64);
            unsafe { image.enter_at(LOOPS[2].start, &mut with) };
        };
        compare_merges(40_000, 0x000a_5a2d_c0de_0007, &|into, from, count| scatter_at(&title, into, from, count));
        let mut sets = (Set::new(), Set::new());
        for n in 0..10_000 {
            let case = merge_case(&mut rng, n);
            let want = merged(&case, &mut sets, &scatter_plain);
            let got = merged(&case, &mut sets, &|into, from, count| scatter_at(&ours, into, from, count));
            assert!(got == want, "case {n}");
        }
        println!("visibility retail parity: none, all and some kept in {seen:?} cases, mismatches=0");
    }
}
