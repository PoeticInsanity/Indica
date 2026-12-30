mod used_counts;
mod visibility;

use std::arch::x86_64::*;
use std::sync::atomic::{AtomicU64, Ordering};

use super::check_title_code;

struct Job {
    name: &'static str,
    rva: usize,
    len: usize,
    hash: &'static str,
    entry: &'static [u8],
}

const INDEX_LOOKUP: Job = Job {
    name: "index_lookup",
    rva: 0x0004_7dc0,
    len: 0xa1,
    hash: "a2a4590e25bd0303e9731ea1eee2b1d411a0a51562bf864e9ec35c15187a77bb",
    entry: &[0x56, 0x83, 0x79, 0x1c, 0x00],
};

const RELEASE_DEPENDENCIES: Job = Job {
    name: "release_dependencies",
    rva: 0x04e5_3ad0,
    len: 0x14a,
    hash: "728d93f692d1305d57b3944b1c646f23a5c5ab7aa7c347096745b5a051dbd7f8",
    entry: &[
        0x48, 0x0f, 0xbf, 0xc2, 0x48, 0xc7, 0xc2, 0xe0, 0xfd, 0xff, 0xff,
    ],
};

const RECYCLE_BUCKETS: Job = Job {
    name: "recycle_buckets",
    rva: 0x055a_e100,
    len: 0x82,
    hash: "25f6fc87a2277f70ea5903ac70e3b89a26568a514d652401bfb125e6132be428",
    entry: &[0x56, 0x48, 0x8b, 0x81, 0x10, 0x00, 0x0f, 0x00],
};

const SPHERE_SELECT: Job = Job {
    name: "sphere_select",
    rva: 0x054c_03e0,
    len: 0x147,
    hash: "bdded1a826987723709702497ffe21d968cc6ca0d314df0a7274915fc8c48f83",
    entry: &[0x56, 0x57, 0x48, 0x83, 0xec, 0x48],
};

struct Loop {
    start: usize,
    end: usize,
    before: &'static [u8],
    call: *const (),
    after: &'static [u8],
}

const ADD_LOOP: Loop = Loop {
    start: 0x04e5_4025,
    end: 0x04e5_4135,
    before: &[
        0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x48, 0x83, 0xec, 0x28, 0x89, 0xc2,
    ],
    call: add_dependencies as *const (),
    after: &[
        0x48, 0x83, 0xc4, 0x28, 0x41, 0x59, 0x41, 0x58, 0x5a, 0x59, 0x58,
    ],
};
const ADD_HASH: &str = "3a4b78fb2563100f6be6e4e2d8270e01d4f676c85fb86f05776803399c2a5c70";

const MERGE_LOOP: Loop = Loop {
    start: 0x04e5_421e,
    end: 0x04e5_45c8,
    before: &[],
    call: merge_pending as *const (),
    after: &[
        0x4c, 0x89, 0xf1, 0x4c, 0x89, 0xe2, 0x49, 0x89, 0xd8, 0x45, 0x89, 0xe9, 0x48, 0x89, 0xf8,
    ],
};
const MERGE_HASH: &str = "d1adfa199fa78e72c655613be52b0135679f6a102fbbd861927ec96e4b34f38c";

impl Loop {
    fn code(&self) -> Vec<u8> {
        let mut code = self.before.to_vec();
        code.extend([0x48, 0xb8]);
        code.extend((self.call as u64).to_le_bytes());
        code.extend([0xff, 0xd0]);
        code.extend(self.after);
        let next = self.start + code.len() + 5;
        code.push(0xe9);
        code.extend(((self.end - next) as u32).to_le_bytes());
        code
    }
}

fn replace_loops(base: usize, loops: &[Loop]) -> Result<(), String> {
    let edits: Vec<(usize, Vec<u8>, Vec<u8>)> = loops
        .iter()
        .map(|l| {
            let (at, code) = (base + l.start, l.code());
            let title = unsafe { std::slice::from_raw_parts(at as *const u8, code.len()) }.to_vec();
            (at, title, code)
        })
        .collect();
    let edits: Vec<(usize, &[u8], &[u8])> =
        edits.iter().map(|(at, title, code)| (*at, title.as_slice(), code.as_slice())).collect();
    unsafe { coroq_loader::patch_all(&edits) }.map_err(|e| e.to_string())
}

fn replace_dependency_loops(base: usize, info: &coroq_image::Image) -> Result<(), String> {
    for (l, hash) in [(&ADD_LOOP, ADD_HASH), (&MERGE_LOOP, MERGE_HASH)] {
        check_title_code(base, info, l.start, l.end - l.start, hash)?;
    }
    replace_loops(base, &[ADD_LOOP, MERGE_LOOP])
}

fn place(base: usize, info: &coroq_image::Image, job: &Job, with: usize) -> bool {
    let placed = check_title_code(base, info, job.rva, job.len, job.hash).and_then(|()| {
        unsafe { coroq_loader::replace(base + job.rva, job.entry, with) }.map_err(|e| e.to_string())
    });
    kept(job.name, placed)
}

fn kept(job: &str, placed: Result<(), String>) -> bool {
    if let Err(e) = &placed {
        tracing::warn!(
            job,
            "title_opt: native job skipped: {e}; keeping the title's own"
        );
    }
    placed.is_ok()
}

pub(super) fn install(base: usize, info: &coroq_image::Image, loops: bool) {
    used_counts::ask();
    let mut placed = Vec::with_capacity(6);
    if place(base, info, &INDEX_LOOKUP, lookup as *const () as usize) {
        placed.push(INDEX_LOOKUP.name);
    }
    let avx2 = is_x86_feature_detected!("avx2");
    if avx2 {
        if is_x86_feature_detected!("fma")
            && is_x86_feature_detected!("popcnt")
            && place(base, info, &SPHERE_SELECT, select as *const () as usize)
        {
            placed.push(SPHERE_SELECT.name);
        }
        if place(base, info, &RECYCLE_BUCKETS, recycle as *const () as usize) {
            placed.push(RECYCLE_BUCKETS.name);
        }
        if place(
            base,
            info,
            &RELEASE_DEPENDENCIES,
            release_dependencies as *const () as usize,
        ) {
            placed.push(RELEASE_DEPENDENCIES.name);
        }
        if loops && kept("dependency_loops", replace_dependency_loops(base, info)) {
            placed.push("dependency_loops");
        }
        if loops
            && is_x86_feature_detected!("popcnt")
            && kept("visibility_loops", visibility::replace(base, info))
        {
            placed.push("visibility_loops");
        }
    }
    tracing::info!(
        placed = placed.join(","),
        count = placed.len(),
        avx2,
        loops,
        "title_opt: native title jobs installed (COROQ_NATIVE_JOBS=1; COROQ_NATIVE_LOOPS=0 keeps the title's loops)"
    );
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Spheres {
    count: i32,
    x: *const f32,
    y: *const f32,
    z: *const f32,
    radius_squared: *const f32,
}

#[repr(align(64))]
struct Lookup([[u8; 8]; 256]);

static PACK: Lookup = {
    let mut rows = [[0; 8]; 256];
    let mut mask = 0usize;
    while mask < 256 {
        let mut bits = mask;
        let mut row = [mask.trailing_ones() as u8; 8];
        let mut i = 0;
        while bits != 0 {
            row[i] = bits.trailing_zeros() as u8;
            bits &= bits - 1;
            i += 1;
        }
        rows[mask] = row;
        mask += 1;
    }
    Lookup(rows)
};

#[target_feature(enable = "avx2,fma,popcnt")]
unsafe extern "win64" fn select(
    indices: *mut u32,
    distances: *mut f32,
    written: u32,
    spheres: *const Spheres,
    first: u32,
    end: u32,
    center: *const f32,
) -> u32 {
    match end.checked_sub(first) {
        None | Some(0) => written,
        Some(1) => unsafe {
            compact::<1>(indices, distances, written, spheres, first, end, center)
        },
        Some(2) => unsafe {
            select_batches::<2>(indices, distances, written, spheres, first, end, center)
        },
        _ => unsafe {
            select_batches::<0>(indices, distances, written, spheres, first, end, center)
        },
    }
}

#[inline(never)]
#[target_feature(enable = "avx2,fma,popcnt")]
unsafe extern "win64" fn select_batches<const N: u32>(
    indices: *mut u32,
    distances: *mut f32,
    written: u32,
    spheres: *const Spheres,
    first: u32,
    end: u32,
    center: *const f32,
) -> u32 {
    unsafe { compact::<N>(indices, distances, written, spheres, first, end, center) }
}

#[inline(always)]
unsafe fn compact<const N: u32>(
    indices: *mut u32,
    distances: *mut f32,
    mut written: u32,
    spheres: *const Spheres,
    first: u32,
    end: u32,
    center: *const f32,
) -> u32 {
    unsafe {
        let spheres = *spheres;
        let count = _mm256_set1_epi32(spheres.count);
        let x = _mm256_set1_ps(*center);
        let y = _mm256_set1_ps(*center.add(1));
        let z = _mm256_set1_ps(*center.add(2));
        let lanes = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
        let mut ids = _mm256_or_si256(_mm256_set1_epi32((first << 3) as i32), lanes);
        let blocks = if N == 0 { end - first } else { N };
        for i in 0..blocks {
            let block = first + i;
            let start = block as usize * 8;
            let dx = _mm256_sub_ps(_mm256_loadu_ps(spheres.x.add(start)), x);
            let dy = _mm256_sub_ps(_mm256_loadu_ps(spheres.y.add(start)), y);
            let dz = _mm256_sub_ps(_mm256_loadu_ps(spheres.z.add(start)), z);
            let xy = _mm256_fmadd_ps(dy, dy, _mm256_mul_ps(dx, dx));
            let d2 = _mm256_fmadd_ps(dz, dz, xy);
            let radius = _mm256_loadu_ps(spheres.radius_squared.add(start));
            let inside = _mm256_cmp_ps::<_CMP_LE_OS>(d2, radius);
            let valid = _mm256_and_ps(inside, _mm256_castsi256_ps(_mm256_cmpgt_epi32(count, ids)));
            let mask = _mm256_movemask_ps(valid) as u8;
            if mask != 0 {
                let order = _mm256_cvtepu8_epi32(_mm_loadl_epi64(
                    PACK.0[usize::from(mask)].as_ptr().cast(),
                ));
                let positions = _mm256_and_si256(ids, _mm256_castps_si256(valid));
                let values = _mm256_and_ps(d2, valid);
                _mm256_storeu_si256(
                    indices.add(written as usize).cast(),
                    _mm256_permutevar8x32_epi32(positions, order),
                );
                _mm256_storeu_ps(
                    distances.add(written as usize),
                    _mm256_permutevar8x32_ps(values, order),
                );
                written = written.wrapping_add(mask.count_ones());
            }
            ids = _mm256_add_epi32(ids, _mm256_set1_epi32(8));
        }
    }
    written
}

#[repr(C)]
struct Buckets {
    slots: *mut *mut Node,
    capacity: u32,
    _reserved: u32,
    count: u32,
    _storage: [u8; 20],
    free: *mut Node,
}

#[repr(C)]
struct Node {
    free_next: *mut Node,
    _payload: [u8; 24],
    next: *mut Node,
}

const USER_SPACE: std::ops::Range<usize> = 0x1_0000..0x8000_0000_0000;

static NOT_NODES: AtomicU64 = AtomicU64::new(0);

const _: () = {
    assert!(std::mem::offset_of!(Buckets, capacity) == 0x08);
    assert!(std::mem::offset_of!(Buckets, count) == 0x10);
    assert!(std::mem::offset_of!(Buckets, free) == 0x28);
    assert!(std::mem::offset_of!(Node, next) == 0x20);
};

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn recycle(owner: *mut u8) -> *mut Buckets {
    unsafe {
        let table = owner.add(0xf0010).cast::<*mut Buckets>().read();
        let capacity = (*table).capacity as usize;
        let mut left = (*table).count;
        if left != 0 && capacity != 0 {
            let slots = (*table).slots;
            let mut head = (*table).free;
            let mut i = 0;
            while left != 0 && capacity - i >= 16 {
                let mut used = 0;
                for j in (0..16).step_by(4) {
                    let row = _mm256_loadu_si256(slots.add(i + j).cast());
                    let empty = _mm256_cmpeq_epi64(row, _mm256_setzero_si256());
                    used |= (!(_mm256_movemask_pd(_mm256_castsi256_pd(empty)) as u32) & 15) << j;
                }
                while used != 0 && left != 0 {
                    let at = i + used.trailing_zeros() as usize;
                    used &= used - 1;
                    release_chain(slots.add(at), &mut head, &mut left);
                }
                i += 16;
            }
            while left != 0 && i < capacity {
                if !slots.add(i).read().is_null() {
                    release_chain(slots.add(i), &mut head, &mut left);
                }
                i += 1;
            }
            (*table).free = head;
        }
        (*table).count = 0;
        owner.add(0xf001c).cast::<u32>().write(0x3000);
        table
    }
}

#[inline(always)]
fn could_be_a_node(node: *mut Node) -> bool {
    let at = node.addr();
    at.is_multiple_of(align_of::<Node>()) && !at.is_power_of_two() && USER_SPACE.contains(&at)
}

#[cold]
#[inline(never)]
fn pass_over(node: *mut Node) {
    let times = NOT_NODES.fetch_add(1, Ordering::Relaxed) + 1;
    if times.is_power_of_two() {
        tracing::warn!(
            value = format_args!("{:#x}", node.addr()),
            times,
            "title_opt: a chain of the title's world table goes to an address no entry can have: the chain ends before it; \
             the title follows it and ends the run at title+{:#x}",
            RECYCLE_BUCKETS.rva + 0x4c
        );
    }
}

#[inline(always)]
unsafe fn release_chain(slot: *mut *mut Node, head: &mut *mut Node, left: &mut u32) {
    unsafe {
        let mut node = slot.read();
        while !node.is_null() {
            if !could_be_a_node(node) {
                pass_over(node);
                break;
            }
            let next = (*node).next;
            (*node).free_next = *head;
            *head = node;
            *left = left.wrapping_sub(1);
            node = next;
        }
        slot.write(std::ptr::null_mut());
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Pair {
    key: u32,
    value: u32,
}

#[repr(C)]
struct Indices {
    _header: [u8; 24],
    capacity: u32,
    entries: u32,
    slots: *const Pair,
    single: *const u8,
    _rest: [u8; 60],
    count: u16,
}

const _: () = {
    assert!(std::mem::offset_of!(Indices, capacity) == 0x18);
    assert!(std::mem::offset_of!(Indices, entries) == 0x1c);
    assert!(std::mem::offset_of!(Indices, slots) == 0x20);
    assert!(std::mem::offset_of!(Indices, single) == 0x28);
    assert!(std::mem::offset_of!(Indices, count) == 0x6c);
};

unsafe extern "win64" fn lookup(map: *const Indices, key: u32, result: *mut u32) -> bool {
    unsafe {
        if (*map).entries == 0 {
            let count = (*map).count as u32;
            if key < count {
                result.write_unaligned(key);
                return true;
            }
            if count == 1 && (*map).single.add(0x1c).cast::<u32>().read() == key {
                result.write_unaligned(0);
                return true;
            }
            return false;
        }
        let capacity = (*map).capacity;
        if key == u32::MAX || capacity == 0 {
            return false;
        }
        let mask = capacity - 1;
        let mut index = key & mask;
        let slots = (*map).slots;
        loop {
            let pair = slots.add(index as usize);
            let found = (*pair).key;
            if found == key {
                result.write_unaligned((*pair).value);
                return true;
            }
            if found == u32::MAX {
                return false;
            }
            index = (index + 1) & mask;
        }
    }
}

const STRIDE: usize = 0x220;

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn release_dependencies(graph: *mut u8, job: i16) {
    unsafe {
        if used_counts::only(graph) {
            update_dependencies::<false, true>(graph, job as u32);
        } else {
            update_dependencies::<false, false>(graph, job as u32);
        }
        graph.add(0x1850).write(1);
    }
}

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn add_dependencies(graph: *mut u8, job: u32) {
    unsafe {
        if used_counts::only(graph) {
            update_dependencies::<true, true>(graph, job);
        } else {
            update_dependencies::<true, false>(graph, job);
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn merge_pending(out: *mut u8, pending: *const u8) {
    unsafe {
        for offset in (0..STRIDE).step_by(32) {
            let active = _mm256_loadu_si256(pending.add(offset).cast());
            let blocked = _mm256_loadu_si256(out.add(STRIDE + offset).cast());
            _mm256_storeu_si256(out.add(offset).cast(), _mm256_or_si256(active, blocked));
        }
    }
}

#[inline(always)]
unsafe fn update_dependencies<const ADD: bool, const USED: bool>(graph: *mut u8, job: u32) {
    unsafe {
        let rows = graph.add(0x1aa0).cast::<*const u8>().read();
        let row = rows.add(job as usize * STRIDE);
        let counts = graph.add(0x310);
        let update = |offset: usize, half: bool| {
            let load = |p: *const u8| {
                if half {
                    _mm256_zextsi128_si256(_mm_loadu_si128(p.cast()))
                } else {
                    _mm256_loadu_si256(p.cast())
                }
            };
            let store = |p: *mut u8, value| {
                if half {
                    _mm_storeu_si128(p.cast(), _mm256_castsi256_si128(value));
                } else {
                    _mm256_storeu_si256(p.cast(), value);
                }
            };
            let mut carry = load(row.add(offset));
            let mut pending = _mm256_setzero_si256();
            let none = |bits| _mm256_testz_si256(bits, bits) != 0;
            let mut unchanged = none(carry);
            if USED && unchanged {
                return;
            }
            for bit in 0..7 {
                let plane = counts.add(bit * STRIDE + offset);
                let old = load(plane);
                if unchanged {
                    pending = _mm256_or_si256(pending, old);
                    continue;
                }
                let next = _mm256_xor_si256(old, carry);
                carry = if ADD { _mm256_and_si256(old, carry) } else { _mm256_andnot_si256(old, carry) };
                pending = _mm256_or_si256(pending, next);
                store(plane, next);
                unchanged = USED && bit == 3 && none(carry);
            }
            store(counts.add(7 * STRIDE + offset), pending);
        };
        let head = counts.addr() & 16;
        if head != 0 {
            update(0, true);
        }
        for offset in (head..STRIDE - head).step_by(32) {
            update(offset, false);
        }
        if head != 0 {
            update(STRIDE - 16, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::c_void, ptr::null};
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc,
        VirtualFree, VirtualProtect,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    type LookupFn = unsafe extern "win64" fn(*const Indices, u32, *mut u32) -> u8;
    type SelectFn = unsafe extern "win64" fn(
        *mut u32,
        *mut f32,
        u32,
        *const Spheres,
        u32,
        u32,
        *const f32,
    ) -> u32;
    type RecycleFn = unsafe extern "win64" fn(*mut u8) -> *mut Buckets;
    type ReleaseFn = unsafe extern "win64" fn(*mut u8, i16);

    pub(super) struct Rng(pub(super) u64);

    impl Rng {
        pub(super) fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        pub(super) fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }

        fn unit(&mut self) -> f32 {
            (self.next() >> 40) as f32 / (1u64 << 24) as f32
        }
    }

    #[repr(C, align(32))]
    #[derive(Clone, Copy)]
    struct Lane([f32; 8]);

    #[repr(C, align(32))]
    #[derive(Clone, Copy)]
    struct Chunk([u8; 32]);

    fn aligned_bytes(len: usize) -> Vec<Chunk> {
        vec![Chunk([0; 32]); len.div_ceil(32) + 1]
    }

    fn new_indices(
        capacity: u32,
        entries: u32,
        slots: *const Pair,
        single: *const u8,
        count: u16,
    ) -> Indices {
        Indices {
            _header: [0; 24],
            capacity,
            entries,
            slots,
            single,
            _rest: [0; 60],
            count,
        }
    }

    fn lookup_reference(map: &Indices, slots: &[Pair], single_key: u32, key: u32) -> Option<u32> {
        if map.entries == 0 {
            let count = u32::from(map.count);
            if key < count {
                return Some(key);
            }
            return (count == 1 && single_key == key).then_some(0);
        }
        if key == u32::MAX || map.capacity == 0 {
            return None;
        }
        let mask = map.capacity - 1;
        let mut index = key & mask;
        loop {
            let pair = slots[index as usize];
            if pair.key == key {
                return Some(pair.value);
            }
            if pair.key == u32::MAX {
                return None;
            }
            index = (index + 1) & mask;
        }
    }

    struct LookupCase {
        slots: Vec<Pair>,
        single: Vec<u8>,
        capacity: u32,
        entries: u32,
        count: u16,
        key: u32,
    }

    fn lookup_case(rng: &mut Rng) -> LookupCase {
        let capacity = if rng.below(9) == 0 {
            0
        } else {
            1u32 << rng.below(9)
        };
        let mut slots = (0..capacity.max(1))
            .map(|_| Pair {
                key: if rng.below(3) == 0 {
                    u32::MAX
                } else {
                    rng.below(64) as u32
                },
                value: rng.next() as u32,
            })
            .collect::<Vec<_>>();
        let hole = rng.below(u64::from(capacity.max(1))) as usize;
        slots[hole].key = u32::MAX;
        let mut single = vec![0u8; 0x40];
        let single_key = rng.below(8) as u32;
        single[0x1c..0x20].copy_from_slice(&single_key.to_le_bytes());
        let entries = if rng.below(3) == 0 {
            0
        } else {
            1 + rng.below(100) as u32
        };
        let count = [0u16, 1, 1, 2, 5, 100][rng.below(6) as usize];
        let key = match rng.below(10) {
            0 => u32::MAX,
            1 => single_key,
            _ => rng.below(72) as u32,
        };
        LookupCase {
            slots,
            single,
            capacity,
            entries,
            count,
            key,
        }
    }

    fn select_reference(
        x: &[f32],
        y: &[f32],
        z: &[f32],
        r: &[f32],
        count: i32,
        first: u32,
        end: u32,
        center: [f32; 3],
    ) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        if first >= end {
            return out;
        }
        for block in first..end {
            for lane in 0..8u32 {
                let id = block * 8 + lane;
                let at = id as usize;
                let dx = x[at] - center[0];
                let dy = y[at] - center[1];
                let dz = z[at] - center[2];
                let d2 = dz.mul_add(dz, dy.mul_add(dy, dx * dx));
                if d2 <= r[at] && (id as i32) < count {
                    out.push((id, d2.to_bits()));
                }
            }
        }
        out
    }

    struct SelectCase {
        x: Vec<Lane>,
        y: Vec<Lane>,
        z: Vec<Lane>,
        r: Vec<Lane>,
        count: i32,
        first: u32,
        end: u32,
        center: [f32; 3],
        written: u32,
    }

    fn flat(lanes: &[Lane]) -> &[f32] {
        unsafe { std::slice::from_raw_parts(lanes.as_ptr().cast(), lanes.len() * 8) }
    }

    fn select_case(rng: &mut Rng) -> SelectCase {
        let blocks = 1 + rng.below(12) as usize;
        let lanes = || (0..blocks).map(|_| Lane([0.0; 8])).collect::<Vec<_>>();
        let (mut x, mut y, mut z, mut r) = (lanes(), lanes(), lanes(), lanes());
        let center = [
            rng.unit() * 20.0 - 10.0,
            rng.unit() * 20.0 - 10.0,
            rng.unit() * 20.0 - 10.0,
        ];
        for b in 0..blocks {
            for l in 0..8 {
                x[b].0[l] = rng.unit() * 20.0 - 10.0;
                y[b].0[l] = rng.unit() * 20.0 - 10.0;
                z[b].0[l] = rng.unit() * 20.0 - 10.0;
                r[b].0[l] = if rng.below(6) == 0 {
                    let dx = x[b].0[l] - center[0];
                    let dy = y[b].0[l] - center[1];
                    let dz = z[b].0[l] - center[2];
                    dz.mul_add(dz, dy.mul_add(dy, dx * dx))
                } else {
                    rng.unit() * 150.0
                };
            }
        }
        let first = rng.below(blocks as u64 + 1) as u32;
        let end = if rng.below(8) == 0 {
            first.saturating_sub(1)
        } else {
            first + rng.below(blocks as u64 - first as u64 + 1) as u32
        };
        let count = rng.below(blocks as u64 * 8 + 8) as i32 - 3;
        let written = rng.below(6) as u32;
        SelectCase {
            x,
            y,
            z,
            r,
            count,
            first,
            end,
            center,
            written,
        }
    }

    fn run_select(
        case: &SelectCase,
        f: impl Fn(*mut u32, *mut f32, u32, *const Spheres, u32, u32, *const f32) -> u32,
    ) -> (u32, Vec<u32>, Vec<u32>) {
        let room = case.written as usize + case.x.len() * 8 + 16;
        let mut indices = vec![0xa5a5_a5a5u32; room];
        let mut distances = vec![f32::from_bits(0x5a5a_5a5a); room];
        let spheres = Spheres {
            count: case.count,
            x: flat(&case.x).as_ptr(),
            y: flat(&case.y).as_ptr(),
            z: flat(&case.z).as_ptr(),
            radius_squared: flat(&case.r).as_ptr(),
        };
        let written = f(
            indices.as_mut_ptr(),
            distances.as_mut_ptr(),
            case.written,
            &spheres,
            case.first,
            case.end,
            case.center.as_ptr(),
        );
        let n = written as usize;
        (
            written,
            indices[..n].to_vec(),
            distances[..n].iter().map(|d| d.to_bits()).collect(),
        )
    }

    struct RecycleState {
        owner: Vec<u64>,
        table: Box<Buckets>,
        slots: Vec<*mut Node>,
        nodes: Vec<Node>,
    }

    const NO_NODE: usize = usize::MAX;

    fn node(ptr: *mut Node, nodes: &[Node]) -> usize {
        if ptr.is_null() {
            return NO_NODE;
        }
        (ptr as usize - nodes.as_ptr() as usize) / size_of::<Node>()
    }

    fn recycle_state(seed: u64) -> RecycleState {
        let mut rng = Rng(seed);
        let capacity = match rng.below(5) {
            0 => 0,
            1 => 16 * (1 + rng.below(4) as usize),
            _ => rng.below(70) as usize,
        };
        let total = 1 + rng.below(80) as usize;
        let mut nodes = (0..total + 1)
            .map(|_| Node {
                free_next: std::ptr::null_mut(),
                _payload: [0; 24],
                next: std::ptr::null_mut(),
            })
            .collect::<Vec<_>>();
        let base = nodes.as_mut_ptr();
        let mut slots = vec![std::ptr::null_mut::<Node>(); capacity.max(1)];
        let mut placed = 0usize;
        if capacity != 0 {
            for n in 0..total {
                let slot = rng.below(capacity as u64) as usize;
                unsafe {
                    (*base.add(n)).next = slots[slot];
                    (*base.add(n)).free_next = base.add((n + 1) % total);
                }
                slots[slot] = unsafe { base.add(n) };
                placed += 1;
            }
        }
        let count = match rng.below(5) {
            0 => 0,
            1 => placed.saturating_sub(1 + rng.below(4) as usize),
            2 => placed + 1 + rng.below(4) as usize,
            _ => placed,
        } as u32;
        let free = if rng.below(2) == 0 {
            std::ptr::null_mut()
        } else {
            unsafe { base.add(total) }
        };
        let mut table = Box::new(Buckets {
            slots: slots.as_mut_ptr(),
            capacity: capacity as u32,
            _reserved: 0,
            count,
            _storage: [0; 20],
            free,
        });
        let mut owner = vec![0u64; 0xf0020 / 8];
        let owner_bytes = owner.as_mut_ptr().cast::<u8>();
        unsafe {
            owner_bytes
                .add(0xf0010)
                .cast::<*mut Buckets>()
                .write(&mut *table);
            owner_bytes.add(0xf001c).cast::<u32>().write(0x1234);
        }
        RecycleState {
            owner,
            table,
            slots,
            nodes,
        }
    }

    fn recycle_summary(
        state: &mut RecycleState,
        f: impl Fn(*mut u8) -> *mut Buckets,
    ) -> Vec<usize> {
        let returned = f(state.owner.as_mut_ptr().cast());
        let mut out = vec![usize::from(returned == &mut *state.table as *mut Buckets)];
        out.push(state.table.count as usize);
        out.push(node(state.table.free, &state.nodes));
        out.push(unsafe {
            state
                .owner
                .as_ptr()
                .cast::<u8>()
                .add(0xf001c)
                .cast::<u32>()
                .read()
        } as usize);
        out.extend(state.slots.iter().map(|&s| node(s, &state.nodes)));
        for n in &state.nodes {
            out.push(node(n.free_next, &state.nodes));
            out.push(node(n.next, &state.nodes));
        }
        out
    }

    fn recycle_reference(owner: *mut u8) -> *mut Buckets {
        unsafe {
            let table = owner.add(0xf0010).cast::<*mut Buckets>().read();
            let capacity = (*table).capacity as usize;
            let mut left = (*table).count;
            if capacity != 0 && left != 0 {
                let mut i = 0;
                loop {
                    let slot = (*table).slots.add(i);
                    let mut n = slot.read();
                    while !n.is_null() {
                        let next = (*n).next;
                        (*n).free_next = (*table).free;
                        (*table).free = n;
                        left = left.wrapping_sub(1);
                        n = next;
                    }
                    slot.write(std::ptr::null_mut());
                    i += 1;
                    if i >= capacity || left == 0 {
                        break;
                    }
                }
            }
            (*table).count = 0;
            owner.add(0xf001c).cast::<u32>().write(0x3000);
            table
        }
    }

    const GRAPH_LEN: usize = 0x1aa8;
    const ROW: usize = 0x220;

    struct ReleaseCase {
        rows: Vec<Chunk>,
        graph: Vec<Chunk>,
        shift: usize,
        job: i16,
    }

    fn release_case(rng: &mut Rng) -> ReleaseCase {
        let jobs = 1 + rng.below(6) as usize;
        let mut rows = aligned_bytes(jobs * ROW);
        for half in rows.iter_mut().flat_map(|c| c.0.chunks_exact_mut(16)) {
            match rng.below(4) {
                0 | 1 => {}
                2 => half[rng.below(16) as usize] = 1 << rng.below(8),
                _ => half.fill_with(|| rng.next() as u8 & rng.next() as u8),
            }
        }
        let shift = if rng.below(2) == 0 { 0 } else { 16 };
        let mut graph = aligned_bytes(GRAPH_LEN + 32);
        for c in graph.iter_mut() {
            for b in c.0.iter_mut() {
                *b = rng.next() as u8;
            }
        }
        let job = rng.below(jobs as u64) as i16;
        ReleaseCase {
            rows,
            graph,
            shift,
            job,
        }
    }

    fn release_run(case: &ReleaseCase, f: impl Fn(*mut u8, i16)) -> Vec<u8> {
        let mut graph = case.graph.clone();
        let bytes = unsafe { graph.as_mut_ptr().cast::<u8>().add(case.shift) };
        unsafe {
            bytes
                .add(0x1aa0)
                .cast::<*const u8>()
                .write_unaligned(case.rows.as_ptr().cast());
            bytes.add(0x1850).write(0);
        }
        f(bytes, case.job);
        unsafe { std::slice::from_raw_parts(bytes, GRAPH_LEN).to_vec() }
    }

    fn release_reference(graph: *mut u8, job: i16) {
        update_reference(graph, job, u8::wrapping_sub);
        unsafe { graph.add(0x1850).write(1) };
    }

    fn add_reference(graph: *mut u8, job: i16) {
        update_reference(graph, job, u8::wrapping_add);
    }

    fn update_reference(graph: *mut u8, job: i16, by: fn(u8, u8) -> u8) {
        unsafe {
            let rows = graph.add(0x1aa0).cast::<*const u8>().read_unaligned();
            let row = rows.add(job as u32 as usize * ROW);
            let counts = graph.add(0x310);
            for byte in 0..ROW {
                for bit in 0..8 {
                    let get = |plane: usize| (counts.add(plane * ROW + byte).read() >> bit) & 1;
                    let mut value = (0..7).fold(0u8, |v, plane| v | (get(plane) << plane));
                    if (row.add(byte).read() >> bit) & 1 != 0 {
                        value = by(value, 1) & 0x7f;
                    }
                    for plane in 0..8 {
                        let set = if plane == 7 {
                            value != 0
                        } else {
                            (value >> plane) & 1 != 0
                        };
                        let p = counts.add(plane * ROW + byte);
                        p.write((p.read() & !(1 << bit)) | (u8::from(set) << bit));
                    }
                }
            }
        }
    }

    fn merge_reference(graph: *mut u8) {
        unsafe {
            for byte in 0..ROW {
                let active = graph.add(0x11f0 + byte).read();
                graph.add(0x1410 + byte).write(active | graph.add(0x1630 + byte).read());
            }
        }
    }

    pub(super) fn avx2() -> bool {
        is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("fma")
            && is_x86_feature_detected!("popcnt")
    }

    #[test]
    fn pack_rows_list_set_lanes_in_order() {
        for mask in 0..256usize {
            let row = PACK.0[mask];
            let set = (0..8u8).filter(|&l| mask >> l & 1 != 0).collect::<Vec<_>>();
            assert_eq!(&row[..set.len()], set.as_slice(), "mask {mask:#x}");
        }
    }

    #[test]
    fn lookup_matches_probe_reference() {
        let mut rng = Rng(0x47dc_0000_1234_5678);
        for case in 0..20_000 {
            let c = lookup_case(&mut rng);
            let map = new_indices(
                c.capacity,
                c.entries,
                c.slots.as_ptr(),
                c.single.as_ptr(),
                c.count,
            );
            let single_key = u32::from_le_bytes(c.single[0x1c..0x20].try_into().unwrap());
            let want = lookup_reference(&map, &c.slots, single_key, c.key);
            let mut got = 0xdead_beefu32;
            let found = unsafe { lookup(&map, c.key, &mut got) };
            assert_eq!(found.then_some(got), want, "case {case}");
        }
    }

    #[test]
    fn select_matches_scalar_reference() {
        if !avx2() {
            return;
        }
        let mut rng = Rng(0x54c0_3e00_9e37_79b9);
        for n in 0..5_000 {
            let case = select_case(&mut rng);
            let (written, indices, distances) = run_select(&case, |i, d, w, s, f, e, c| unsafe {
                select(i, d, w, s, f, e, c)
            });
            let want = select_reference(
                flat(&case.x),
                flat(&case.y),
                flat(&case.z),
                flat(&case.r),
                case.count,
                case.first,
                case.end,
                case.center,
            );
            let prefix = case.written as usize;
            assert_eq!(written as usize, prefix + want.len(), "case {n}");
            let got = indices[prefix..]
                .iter()
                .zip(&distances[prefix..])
                .map(|(&i, &d)| (i, d))
                .collect::<Vec<_>>();
            assert_eq!(got, want, "case {n}");
        }
    }

    #[test]
    fn recycle_matches_scalar_reference() {
        if !avx2() {
            return;
        }
        for seed in 1..4_000u64 {
            let mut want = recycle_state(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            let mut got = recycle_state(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            let want = recycle_summary(&mut want, recycle_reference);
            let got = recycle_summary(&mut got, |o| unsafe { recycle(o) });
            assert_eq!(got, want, "seed {seed}");
        }
    }

    #[test]
    fn a_chain_that_goes_to_an_impossible_address_ends_there_and_the_others_are_recycled() {
        if !avx2() {
            return;
        }
        for stray in [0x8000usize, 1 << 25, 1 << 28, 1 << 35, 0x1234_5679, 0xFFFF_8000_0000_0000] {
            for (capacity, at) in [(64, 3), (64, 40), (37, 36)] {
                let mut state = recycle_state(7);
                let nodes = (0..capacity * 2).map(|_| Node { free_next: std::ptr::null_mut(), _payload: [0; 24], next: std::ptr::null_mut() });
                state.nodes = nodes.collect();
                let base = state.nodes.as_mut_ptr();
                state.slots = (0..capacity).map(|i| unsafe { base.add(i) }).collect();
                for i in 0..capacity {
                    unsafe { (*base.add(i)).next = base.add(capacity + i) };
                }
                let after_first = std::ptr::without_provenance_mut(stray);
                state.slots[at] = after_first;
                unsafe { (*base.add(at / 2)).next = after_first };
                state.table.slots = state.slots.as_mut_ptr();
                state.table.capacity = capacity as u32;
                state.table.count = 2 * capacity as u32;
                state.table.free = std::ptr::null_mut();
                let told = NOT_NODES.load(Ordering::Relaxed);
                unsafe { recycle(state.owner.as_mut_ptr().cast()) };
                assert!(NOT_NODES.load(Ordering::Relaxed) >= told + 2);
                assert!(state.slots.iter().all(|slot| slot.is_null()));
                assert_eq!(state.table.count, 0);
                let mut recycled = std::collections::BTreeSet::new();
                let mut next = state.table.free;
                while !next.is_null() {
                    assert!(recycled.insert(node(next, &state.nodes)));
                    next = unsafe { (*next).free_next };
                }
                let lost = [at, capacity + at, capacity + at / 2];
                let kept = (0..2 * capacity).filter(|i| !lost.contains(i));
                assert!(recycled.into_iter().eq(kept), "{stray:#x} in slot {at} of {capacity}");
            }
        }
    }

    #[test]
    fn release_dependencies_matches_bit_sliced_reference() {
        if !avx2() {
            return;
        }
        let mut rng = Rng(0x4e53_ad00_0bad_f00d);
        for n in 0..1_500 {
            let case = release_case(&mut rng);
            let want = release_run(&case, |g, j| release_reference(g, j));
            let got = release_run(&case, |g, j| unsafe { release_dependencies(g, j) });
            assert!(want == got, "case {n}");
        }
    }

    #[test]
    fn add_dependencies_matches_bit_sliced_reference() {
        if !avx2() {
            return;
        }
        let mut rng = Rng(0x4e54_0250_0bad_f00d);
        for n in 0..1_500 {
            let case = release_case(&mut rng);
            let want = release_run(&case, add_reference);
            let got = release_run(&case, |g, j| unsafe { add_dependencies(g, j as u32) });
            assert!(want == got, "case {n}");
        }
    }

    #[test]
    fn a_job_added_then_released_leaves_the_counts_as_they_were() {
        if !avx2() {
            return;
        }
        let mut rng = Rng(0x4e54_0251_0bad_f00d);
        for n in 0..500 {
            let case = release_case(&mut rng);
            let counts = |graph: Vec<u8>| graph[0x310..0x310 + 7 * ROW].to_vec();
            let before = counts(release_run(&case, |_, _| {}));
            let after = counts(release_run(&case, |g, j| unsafe {
                add_dependencies(g, j as u32);
                release_dependencies(g, j);
            }));
            assert!(before == after, "case {n}");
        }
    }

    fn case_with_what_waits_in_step(rng: &mut Rng) -> ReleaseCase {
        let mut case = release_case(rng);
        let counts = unsafe { case.graph.as_mut_ptr().cast::<u8>().add(case.shift + 0x310) };
        for byte in 0..ROW {
            unsafe {
                let waits = (0..7).fold(0, |all, plane| all | counts.add(plane * ROW + byte).read());
                counts.add(7 * ROW + byte).write(waits);
            }
        }
        case
    }

    #[target_feature(enable = "avx2")]
    unsafe fn used_only<const ADD: bool>(graph: *mut u8, job: i16) {
        unsafe { update_dependencies::<ADD, true>(graph, job as u32) };
    }

    #[test]
    fn only_the_blocks_a_task_uses_are_written_and_all_are_right() {
        if !avx2() {
            return;
        }
        let mut rng = Rng(0x4e53_ad01_0bad_f00d);
        for n in 0..1_500 {
            let case = case_with_what_waits_in_step(&mut rng);
            let want = release_run(&case, |g, j| update_reference(g, j, u8::wrapping_sub));
            assert!(want == release_run(&case, |g, j| unsafe { used_only::<false>(g, j) }), "release {n}");
            let want = release_run(&case, add_reference);
            assert!(want == release_run(&case, |g, j| unsafe { used_only::<true>(g, j) }), "add {n}");
        }
    }

    #[test]
    fn a_block_no_task_waits_in_is_left_alone() {
        if !avx2() {
            return;
        }
        let mut rng = Rng(0x4e53_ad02_0bad_f00d);
        let mut case = release_case(&mut rng);
        case.rows.iter_mut().for_each(|chunk| chunk.0.fill(0));
        let before = release_run(&case, |_, _| {});
        assert!(before == release_run(&case, |g, j| unsafe { used_only::<true>(g, j) }));
        assert!(before != release_run(&case, |g, j| unsafe { add_dependencies(g, j as u32) }));
    }

    #[test]
    fn a_graph_keeps_its_counts_right_task_after_task_and_a_wrong_one_is_put_right() {
        if !avx2() {
            return;
        }
        const TASKS: usize = 40;
        const NAMED_BY_NONE: usize = 9 * 32 + 5;
        const TIMES: usize = 200_000;
        let mut rng = Rng(0x4e53_ad04_0bad_f00d);
        let mut rows = aligned_bytes(TASKS * ROW);
        for half in rows.iter_mut().flat_map(|chunk| chunk.0.chunks_exact_mut(16)) {
            if rng.below(3) == 0 {
                half.fill_with(|| rng.next() as u8 & rng.next() as u8);
            }
        }
        let named = unsafe { std::slice::from_raw_parts_mut(rows.as_mut_ptr().cast::<u8>(), TASKS * ROW) };
        named.chunks_exact_mut(ROW).for_each(|row| row[8 * 32..11 * 32].fill(0));
        let mut graphs = [(); 2].map(|()| aligned_bytes(GRAPH_LEN + 64));
        let [ours, whole] = graphs.each_mut().map(|graph| graph.as_mut_ptr().cast::<u8>());
        for graph in [ours, whole] {
            unsafe {
                std::ptr::write_bytes(graph, 0, GRAPH_LEN + 64);
                graph.add(0x1aa0).cast::<*const u8>().write(rows.as_ptr().cast());
                graph.add(0x1aa8).cast::<u16>().write(TASKS as u16);
            }
        }
        let all = |graph: *mut u8| unsafe { std::slice::from_raw_parts(graph, GRAPH_LEN + 8) };
        let mut runs = [false; TASKS];
        let mut step = || {
            let task = rng.below(TASKS as u64) as usize;
            runs[task] = !runs[task];
            unsafe {
                if runs[task] {
                    add_dependencies(ours, task as u32);
                    add_reference(whole, task as i16);
                } else {
                    release_dependencies(ours, task as i16);
                    release_reference(whole, task as i16);
                }
            }
        };
        used_counts::LIT_FOR_TEST.set(true);
        for n in 0..5_000 {
            step();
            assert!(all(ours) == all(whole), "step {n}");
        }
        let wrong = unsafe { ours.add(0x310 + 7 * ROW + NAMED_BY_NONE) };
        let put_right = [(); 4].map(|()| {
            unsafe { wrong.write(1) };
            (0..TIMES).position(|_| {
                step();
                all(ours) == all(whole)
            })
        });
        used_counts::LIT_FOR_TEST.set(false);
        println!("put right after {put_right:?} tasks");
        assert!(put_right.iter().all(Option::is_some) && put_right.iter().any(|after| *after > Some(0)), "{put_right:?}");
    }

    #[test]
    #[ignore = "a bench: a task that starts and one that ends, two threads in turn on the same counts"]
    fn used_counts_bench() {
        use std::sync::atomic::AtomicUsize;
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};
        const JOBS: usize = 2048;
        const TIMES: usize = 40_000;
        assert!(avx2());
        for (processors, share) in [[4u32, 8], [6, 22]].into_iter().flat_map(|p| [5, 30, 100].map(|share| (p, share))) {
            let mut rng = Rng(0x4e53_ad03_0bad_f00d);
            let mut rows = aligned_bytes(JOBS * ROW);
            for chunk in &mut rows {
                if rng.below(100) < share {
                    chunk.0.fill_with(|| rng.next() as u8 & rng.next() as u8 & rng.next() as u8);
                }
            }
            let mut graph = aligned_bytes(GRAPH_LEN + 32);
            let at = graph.as_mut_ptr() as usize;
            unsafe { ((at + 0x1aa0) as *mut *const u8).write_unaligned(rows.as_ptr().cast()) };
            for (name, used) in [("all", false), ("used", true)].repeat(3) {
                let turn = &AtomicUsize::new(0);
                let ticks = std::thread::scope(|scope| {
                    let threads = [0, 1].map(|me| {
                        scope.spawn(move || unsafe {
                            assert_ne!(SetThreadAffinityMask(GetCurrentThread(), 1 << processors[me]), 0);
                            let graph = at as *mut u8;
                            let mut spent = 0;
                            for time in (me..TIMES).step_by(2) {
                                while turn.load(Ordering::Acquire) != time {
                                    std::hint::spin_loop();
                                }
                                let (ends, starts) = (time % JOBS, (time + 8) % JOBS);
                                let from = _rdtsc();
                                if used {
                                    if time >= 8 {
                                        used_only::<false>(graph, ends as i16);
                                    }
                                    used_only::<true>(graph, starts as i16);
                                } else {
                                    if time >= 8 {
                                        release_dependencies(graph, ends as i16);
                                    }
                                    add_dependencies(graph, starts as u32);
                                }
                                spent += _rdtsc() - from;
                                turn.store(time + 1, Ordering::Release);
                            }
                            spent
                        })
                    });
                    threads.map(|thread| thread.join().unwrap()).iter().sum::<u64>()
                });
                println!("{processors:?}, {share} % of the blocks used, {name}: {} ticks", ticks / TIMES as u64);
                unsafe { std::ptr::write_bytes((at + 0x310) as *mut u8, 0, 8 * ROW) };
            }
        }
    }

    #[test]
    fn merge_pending_matches_bytewise_reference() {
        if !avx2() {
            return;
        }
        let mut rng = Rng(0x4e54_21e0_0bad_f00d);
        for n in 0..500 {
            let case = release_case(&mut rng);
            let want = release_run(&case, |g, _| merge_reference(g));
            let got = release_run(&case, |g, _| unsafe { merge_pending(g.add(0x1410), g.add(0x11f0)) });
            assert!(want == got, "case {n}");
        }
    }

    #[test]
    fn a_replaced_loop_calls_ours_and_goes_on_where_the_title_s_ended() {
        use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind};
        for l in [&ADD_LOOP, &MERGE_LOOP] {
            let code = l.code();
            assert!(code.len() <= l.end - l.start);
            let all: Vec<_> = Decoder::with_ip(64, &code, l.start as u64, DecoderOptions::NONE).into_iter().collect();
            assert!(all.iter().all(|i| !i.is_invalid()));
            let call = all.iter().position(|i| i.mnemonic() == Mnemonic::Call).unwrap();
            assert_eq!((all[call - 1].mnemonic(), all[call - 1].op1_kind()), (Mnemonic::Mov, OpKind::Immediate64));
            assert_eq!(all[call - 1].immediate64(), l.call as u64);
            let last = all.last().unwrap();
            assert_eq!((last.mnemonic(), last.near_branch_target()), (Mnemonic::Jmp, l.end as u64));
            let moved: i32 = all.iter().map(|i| i.stack_pointer_increment()).sum::<i32>() + 8;
            assert_eq!(moved, 0, "the stack ends where it began");
        }
    }

    unsafe extern "win64" fn copy_bytes(to: *mut u8, from: *const u8, len: usize) -> *mut u8 {
        unsafe { std::ptr::copy_nonoverlapping(from, to, len) };
        to
    }

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE pointing at the retail image"]
    fn dependency_loops_match_retail() {
        use crate::title_opt::test_image::{RAX, RBX, RCX, RDI, RDX, RSI, Registers, TitleImage, retail_image};
        const COPY: usize = 0x05f4_0560;
        assert!(avx2());
        let (file, info) = retail_image();
        let spans = [(ADD_LOOP.start, ADD_LOOP.end), (MERGE_LOOP.start, MERGE_LOOP.end), (COPY, COPY + 6)];
        let title = TitleImage::retail(&file, &info, &spans);
        let ours = TitleImage::retail(&file, &info, &spans);
        replace_dependency_loops(ours.base(), &info).unwrap();
        assert!(replace_dependency_loops(ours.base(), &info).is_err(), "the title's code has changed");
        for image in [&title, &ours] {
            image.leave_at(ADD_LOOP.end);
            image.leave_at(MERGE_LOOP.end);
            image.jump_at(COPY, copy_bytes as *const () as usize);
        }
        let mut rng = Rng(0x04e5_4025_c0de_0008);
        let mut noise = Registers::default();
        let general = std::cell::RefCell::new(noise.clone());
        let add = |image: &TitleImage, graph: *mut u8, job: i16| {
            let mut with = general.borrow().clone();
            (with.general[RCX], with.general[RAX]) = (graph as u64, job as u64);
            let before = with.clone();
            unsafe { image.enter_at(ADD_LOOP.start, &mut with) };
            for n in (0..16).filter(|n| ![4, 10, 11, 14].contains(n)) {
                assert_eq!(with.general[n], before.general[n], "register {n} after the title's add loop");
            }
            assert_eq!(with.stack, before.stack);
        };
        let merge = |image: &TitleImage, graph: *mut u8| {
            let mut with = general.borrow().clone();
            let (out, pending) = (graph as u64 + 0x1410, graph as u64 + 0x11f0);
            (with.general[RCX], with.general[RDI]) = (out, out);
            (with.general[RDX], with.general[RSI]) = (pending, pending);
            (with.general[8], with.general[14]) = (ROW as u64, graph as u64);
            with.general[13] &= 0xffff_ffff;
            let before = with.clone();
            unsafe { image.enter_at(MERGE_LOOP.start, &mut with) };
            for (n, from) in [(RAX, RDI), (RCX, 14), (RDX, 12), (8, RBX), (9, 13)] {
                assert_eq!(with.general[n], before.general[from], "register {n} after the title's merge loop");
            }
            for n in [RBX, 5, RSI, RDI, 12, 13, 14, 15] {
                assert_eq!(with.general[n], before.general[n], "register {n} after the title's merge loop");
            }
        };
        for n in 0..20_000 {
            noise.general.fill_with(|| rng.next());
            noise.vector.as_flattened_mut().fill_with(|| rng.next() as u32);
            noise.stack.fill_with(|| rng.next());
            *general.borrow_mut() = noise.clone();
            let case = release_case(&mut rng);
            let want = release_run(&case, |g, j| add(&title, g, j));
            assert!(want == release_run(&case, |g, j| add(&ours, g, j)), "add at case {n}");
            assert!(want == release_run(&case, add_reference), "plain add at case {n}");
            let want = release_run(&case, |g, _| merge(&title, g));
            assert!(want == release_run(&case, |g, _| merge(&ours, g)), "merge at case {n}");
            assert!(want == release_run(&case, |g, _| merge_reference(g)), "plain merge at case {n}");
        }
        println!("dependency loops retail parity: 20000 adds and merges, mismatches=0");
    }

    struct RetailCode(*mut c_void);

    impl RetailCode {
        fn new(image: &[u8], info: &coroq_image::Image, job: &Job) -> Self {
            use iced_x86::{Decoder, DecoderOptions};
            let file = |rva: usize, len: usize| {
                let s = info
                    .sections
                    .iter()
                    .find(|s| s.rva as usize <= rva && rva + len <= (s.rva + s.file_size) as usize)
                    .expect("range inside a section");
                let at = s.file_offset as usize + rva - s.rva as usize;
                &image[at..at + len]
            };
            let code = file(job.rva, job.len);
            assert_eq!(blake3::hash(code).to_hex().as_str(), job.hash, "{}", job.name);
            let mut decoder = Decoder::with_ip(64, code, job.rva as u64, DecoderOptions::NONE);
            let mut fixups = Vec::new();
            let mut targets = Vec::<usize>::new();
            while decoder.can_decode() {
                let instr = decoder.decode();
                if instr.is_ip_rel_memory_operand() {
                    let offsets = decoder.get_constant_offsets(&instr);
                    assert_eq!(offsets.displacement_size(), 4);
                    let target = instr.ip_rel_memory_address() as usize;
                    if !targets.contains(&target) {
                        targets.push(target);
                    }
                    let field = instr.ip() as usize - job.rva + offsets.displacement_offset();
                    fixups.push((field, instr.next_ip() as usize - job.rva, target));
                }
            }
            const WINDOW: usize = 0x2000;
            let code_room = job.len.next_multiple_of(64);
            let len = code_room + targets.len() * WINDOW;
            unsafe {
                let page = VirtualAlloc(null(), len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
                assert!(!page.is_null());
                let at = page as usize;
                std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
                for (n, &target) in targets.iter().enumerate() {
                    let data = file(target, WINDOW);
                    std::ptr::copy_nonoverlapping(
                        data.as_ptr(),
                        (at + code_room + n * WINDOW) as *mut u8,
                        WINDOW,
                    );
                }
                for &(field, next, target) in &fixups {
                    let n = targets.iter().position(|&t| t == target).unwrap();
                    let new = (at + code_room + n * WINDOW) as i64 - (at + next) as i64;
                    let disp = i32::try_from(new).unwrap();
                    std::ptr::copy_nonoverlapping(
                        disp.to_le_bytes().as_ptr(),
                        (at + field) as *mut u8,
                        4,
                    );
                }
                let mut old = 0;
                assert_ne!(VirtualProtect(page, len, PAGE_EXECUTE_READ, &mut old), 0);
                assert_ne!(FlushInstructionCache(GetCurrentProcess(), page, len), 0);
                Self(page)
            }
        }

        fn entry<F>(&self) -> F {
            assert_eq!(size_of::<F>(), size_of::<usize>());
            unsafe { std::mem::transmute_copy(&self.0) }
        }
    }

    impl Drop for RetailCode {
        fn drop(&mut self) {
            unsafe { VirtualFree(self.0, 0, MEM_RELEASE) };
        }
    }

    #[test]
    #[ignore = "requires COROQ_NATIVE_JOBS_TEST_IMAGE pointing at the retail image"]
    fn native_jobs_match_retail() {
        assert!(avx2());
        let (image, info) = super::super::test_image::retail_image();

        let retail = RetailCode::new(&image, &info, &INDEX_LOOKUP);
        let retail_lookup: LookupFn = retail.entry();
        let mut rng = Rng(0x0047_dc00_c0de_0001);
        let (mut hits, mut misses) = (0, 0);
        for n in 0..50_000 {
            let c = lookup_case(&mut rng);
            let map = new_indices(
                c.capacity,
                c.entries,
                c.slots.as_ptr(),
                c.single.as_ptr(),
                c.count,
            );
            let (mut want, mut got) = (0xdead_beefu32, 0xdead_beefu32);
            let expected = unsafe { retail_lookup(&map, c.key, &mut want) } & 1;
            let actual = unsafe { lookup(&map, c.key, &mut got) };
            assert_eq!(u8::from(actual), expected, "lookup return at case {n}");
            assert_eq!(got, want, "lookup result at case {n}");
            if actual {
                hits += 1;
            } else {
                misses += 1;
            }
        }
        assert!(hits > 1000 && misses > 1000);

        let retail = RetailCode::new(&image, &info, &SPHERE_SELECT);
        let retail_select: SelectFn = retail.entry();
        let mut rng = Rng(0x054c_03e0_c0de_0002);
        let mut selected = 0usize;
        for n in 0..20_000 {
            let case = select_case(&mut rng);
            let want = run_select(&case, |i, d, w, s, f, e, c| unsafe {
                retail_select(i, d, w, s, f, e, c)
            });
            let got = run_select(&case, |i, d, w, s, f, e, c| unsafe {
                select(i, d, w, s, f, e, c)
            });
            assert_eq!(got, want, "sphere select at case {n}");
            selected += (got.0 - case.written) as usize;
        }
        assert!(selected > 10_000);

        let retail = RetailCode::new(&image, &info, &RECYCLE_BUCKETS);
        let retail_recycle: RecycleFn = retail.entry();
        for seed in 1..20_000u64 {
            let s = seed.wrapping_mul(0x2545_f491_4f6c_dd1d) | 1;
            let mut want = recycle_state(s);
            let mut got = recycle_state(s);
            let want = recycle_summary(&mut want, |o| unsafe { retail_recycle(o) });
            let got = recycle_summary(&mut got, |o| unsafe { recycle(o) });
            assert_eq!(got, want, "recycle at seed {seed}");
        }

        let retail = RetailCode::new(&image, &info, &RELEASE_DEPENDENCIES);
        let retail_release: ReleaseFn = retail.entry();
        let mut rng = Rng(0x04e5_3ad0_c0de_0004);
        for n in 0..10_000 {
            let case = release_case(&mut rng);
            let want = release_run(&case, |g, j| unsafe { retail_release(g, j) });
            let got = release_run(&case, |g, j| unsafe { release_dependencies(g, j) });
            assert!(want == got, "release dependencies at case {n}");
        }
        println!(
            "native jobs retail parity: lookup hits={hits} misses={misses}, spheres selected={selected}, mismatches=0"
        );
    }
}
