use std::arch::x86_64::*;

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

fn code_matches(job: &Job, code: &[u8]) -> bool {
    code.len() == job.len && blake3::hash(code).to_hex().as_str() == job.hash
}

fn mapped_code(job: &Job, info: &coroq_image::Image) -> bool {
    let end = job.rva + job.len;
    end <= info.size_of_image as usize
        && info.sections.iter().any(|s| {
            let start = s.rva as usize;
            s.characteristics & 0x2000_0000 != 0
                && start <= job.rva
                && end - start <= (s.virtual_size.min(s.file_size) as usize)
        })
}

fn place(base: usize, info: &coroq_image::Image, job: &Job, with: usize) -> bool {
    if !mapped_code(job, info) {
        tracing::warn!(
            job = job.name,
            "title_opt: native job skipped (missing executable image range)"
        );
        return false;
    }
    let target = base + job.rva;
    let code = unsafe { std::slice::from_raw_parts(target as *const u8, job.len) };
    if !code_matches(job, code) {
        tracing::warn!(
            job = job.name,
            "title_opt: native job skipped (title code differs); keeping the title's own"
        );
        return false;
    }
    match unsafe { coroq_loader::replace(target, job.entry, with) } {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(
                job = job.name,
                "title_opt: native job skipped: {e}; keeping the title's own"
            );
            false
        }
    }
}

pub(super) fn install(base: usize, info: &coroq_image::Image) {
    let mut placed = Vec::with_capacity(4);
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
    }
    tracing::info!(
        placed = placed.join(","),
        count = placed.len(),
        avx2,
        "title_opt: native title jobs installed (COROQ_NATIVE_JOBS=1)"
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
unsafe fn release_chain(slot: *mut *mut Node, head: &mut *mut Node, left: &mut u32) {
    unsafe {
        let mut node = slot.read();
        while !node.is_null() {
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

#[target_feature(enable = "avx2")]
unsafe extern "win64" fn release_dependencies(graph: *mut u8, job: i16) {
    const STRIDE: usize = 0x220;
    unsafe {
        let rows = graph.add(0x1aa0).cast::<*const u8>().read();
        let row = rows.add(job as u32 as usize * STRIDE);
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
            let mut borrow = load(row.add(offset));
            let mut pending = _mm256_setzero_si256();
            for bit in 0..7 {
                let plane = counts.add(bit * STRIDE + offset);
                let old = load(plane);
                let next = _mm256_xor_si256(old, borrow);
                borrow = _mm256_andnot_si256(old, borrow);
                pending = _mm256_or_si256(pending, next);
                store(plane, next);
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
        graph.add(0x1850).write(1);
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

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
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
        for c in rows.iter_mut() {
            for b in c.0.iter_mut() {
                *b = rng.next() as u8 & rng.next() as u8;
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
        unsafe {
            let rows = graph.add(0x1aa0).cast::<*const u8>().read_unaligned();
            let row = rows.add(job as u32 as usize * ROW);
            let counts = graph.add(0x310);
            for byte in 0..ROW {
                for bit in 0..8 {
                    let get = |plane: usize| (counts.add(plane * ROW + byte).read() >> bit) & 1;
                    let mut value = (0..7).fold(0u8, |v, plane| v | (get(plane) << plane));
                    if (row.add(byte).read() >> bit) & 1 != 0 {
                        value = value.wrapping_sub(1) & 0x7f;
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
            graph.add(0x1850).write(1);
        }
    }

    fn avx2() -> bool {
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
            assert!(
                code_matches(job, code),
                "{} differs from the retail code",
                job.name
            );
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
        let path = std::env::var_os("COROQ_NATIVE_JOBS_TEST_IMAGE").expect("retail image path");
        let image = std::fs::read(path).expect("read retail image");
        assert_eq!(
            blake3::hash(&image).to_hex().as_str(),
            super::super::TITLE_IMAGE_BLAKE3
        );
        let info = coroq_image::Image::parse(&image).unwrap();
        for job in [
            &INDEX_LOOKUP,
            &SPHERE_SELECT,
            &RECYCLE_BUCKETS,
            &RELEASE_DEPENDENCIES,
        ] {
            assert!(mapped_code(job, &info), "{}", job.name);
        }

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
