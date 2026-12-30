use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use coroq_game::hooks::SpinFixes;
use coroq_hle::modules::input::gameinput::truekeys;

const TTAS_SPINFIX_OPT: &str = "COROQ_TTAS_SPINFIX";
const READ_BY_TRUEKEYS: usize = 10;
const DROPS_THE_SAVED_REGISTERS: [u8; 2] = [0xC4, 0x30];
const CS_FREE_OWNER: u64 = 0xFFFF_FFFF_0000_0000;
const CS_TTAS_SPIN_CAP_DEFAULT: u32 = 1024;
const CS_TTAS_SPIN_CAP_INTEL_DEFAULT: u32 = 512;

#[inline]
fn resolve_cs_ttas_spin_cap(override_raw: Option<&str>, intel_long_pause: bool) -> (Option<u32>, u32) {
    let explicit = override_raw
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&v| v <= 16_384);
    let default = if intel_long_pause {
        CS_TTAS_SPIN_CAP_INTEL_DEFAULT
    } else {
        CS_TTAS_SPIN_CAP_DEFAULT
    };
    (explicit, default)
}

#[inline]
fn cs_ttas_spin_cap() -> (Option<u32>, u32) {
    static CAP: std::sync::OnceLock<(Option<u32>, u32)> = std::sync::OnceLock::new();
    *CAP.get_or_init(|| {
        resolve_cs_ttas_spin_cap(
            std::env::var("COROQ_TTAS_SPIN_CAP").ok().as_deref(),
            coroq_hle::platform::thread_policy::is_intel_long_pause_cpu(),
        )
    })
}
const MPMC_RING_MASK: u32 = 0x7FF;
const MPMC_RING_STRIDE: u32 = 0x800;

static SPIN_CLAIMED: AtomicBool = AtomicBool::new(false);
static TLS_INDEX: AtomicU32 = AtomicU32::new(u32::MAX);
static TID_OFFSET: AtomicUsize = AtomicUsize::new(0);
static GET_TID: AtomicUsize = AtomicUsize::new(0);
static SLOW_WAIT: AtomicUsize = AtomicUsize::new(0);
static FRAMEHEAP_ALIGN_TABLE: AtomicUsize = AtomicUsize::new(0);
static FRAMEHEAP_BIAS: AtomicUsize = AtomicUsize::new(0);
static FRAMEHEAP_BASE: AtomicUsize = AtomicUsize::new(0);
static FRAMEHEAP_BUFFERS: AtomicUsize = AtomicUsize::new(0);
static FRAMEHEAP_STATE: AtomicUsize = AtomicUsize::new(0);
static FRAMEHEAP_BUFFER_STRIDE: AtomicUsize = AtomicUsize::new(0);
static FRAMEHEAP_ALLOC_ORIG: AtomicUsize = AtomicUsize::new(0);

fn ttas_spinfix_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let parse_opt = |name: &str| -> Option<bool> {
            let v = std::env::var(name).ok()?;
            match v.trim().to_ascii_lowercase().as_str() {
                "0" | "false" | "off" | "no" => Some(false),
                "1" | "true" | "on" | "yes" => Some(true),
                _ => None,
            }
        };
        parse_opt("COROQ_TTAS_SPINFIX").unwrap_or(true)
    })
}

#[cfg(all(target_arch = "x86_64", target_os = "windows"))]
#[inline]
fn current_tls_array() -> usize {
    let array: usize;
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly)) };
    array
}

#[cfg(not(all(target_arch = "x86_64", target_os = "windows")))]
#[inline]
fn current_tls_array() -> usize {
    0
}

#[cold]
#[inline(never)]
fn fetch_title_tid(slot: *mut u32, thunk: &AtomicUsize) -> u32 {
    let get_tid: extern "system" fn() -> u32 =
        unsafe { std::mem::transmute(thunk.load(Ordering::Relaxed)) };
    let tid = get_tid();
    if !slot.is_null() {
        unsafe { slot.write(tid) };
    }
    tid
}

#[inline(always)]
fn resolve_title_tid(
    index: u32,
    array: impl FnOnce() -> usize,
    offset: &AtomicUsize,
    thunk: &AtomicUsize,
) -> u32 {
    if index != u32::MAX {
        let tls = array();
        if tls != 0 {
            let block = unsafe { *((tls as *const usize).add(index as usize)) };
            if block != 0 {
                let slot = (block + offset.load(Ordering::Relaxed)) as *mut u32;
                let cached = unsafe { slot.read() };
                if cached != u32::MAX {
                    return cached;
                }
                return fetch_title_tid(slot, thunk);
            }
        }
    }
    fetch_title_tid(std::ptr::null_mut(), thunk)
}

#[inline(always)]
fn try_cs(lock: usize, tid: u32) -> Result<(), u64> {
    let owner = unsafe { &*(lock as *const AtomicU64) };
    let depth = (lock + 0x10) as *mut u32;
    let seen = owner.load(Ordering::Relaxed);
    if (seen >> 32) as u32 == tid {
        unsafe { depth.write(depth.read().wrapping_add(1)) };
        return Ok(());
    }
    if seen != CS_FREE_OWNER {
        return Err(seen);
    }
    owner.compare_exchange(
        CS_FREE_OWNER,
        ((tid as u64) << 32) | 1,
        Ordering::Acquire,
        Ordering::Relaxed,
    )?;
    unsafe { depth.write(1) };
    Ok(())
}

#[inline(always)]
fn acquire_critical_section_ttas(
    lock: usize,
    tid: u32,
    slow_wait: impl FnMut(usize, u32, u64) -> u64,
) {
    if let Err(observed) = try_cs(lock, tid) {
        contended(lock, tid, observed, slow_wait);
    }
}

#[cold]
#[inline(never)]
fn contended(
    lock: usize,
    tid: u32,
    mut observed: u64,
    mut slow_wait: impl FnMut(usize, u32, u64) -> u64,
) {
    let owner_word = unsafe { &*(lock as *const AtomicU64) };
    let recursion = (lock + 0x10) as *mut u32;
    let spin_cap = unsafe { *((lock + 0x1c) as *const u32) };
    let desired = ((tid as u64) << 32) | 1;
    let (cap, default_cap) = cs_ttas_spin_cap();
    let existing = spin_cap.min(cap.unwrap_or(default_cap));
    let mut rem = existing;
    let mut backoff = 1u32;
    while rem > 0 {
        if observed == CS_FREE_OWNER {
            match owner_word.compare_exchange_weak(
                CS_FREE_OWNER,
                desired,
                Ordering::Acquire,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    unsafe { *recursion = 1 };
                    return;
                }
                Err(cur) => observed = cur,
            }
        } else {
            for _ in 0..backoff {
                std::hint::spin_loop();
            }
            if backoff < 4 {
                backoff <<= 1;
            }
            observed = owner_word.load(Ordering::Relaxed);
            rem -= 1;
        }
    }

    loop {
        while observed != CS_FREE_OWNER {
            let waited = slow_wait(lock, tid, observed);
            if (waited as u8) != 0 {
                return;
            }
            observed = owner_word.load(Ordering::Relaxed);
        }
        match owner_word.compare_exchange(
            CS_FREE_OWNER,
            desired,
            Ordering::Acquire,
            Ordering::Relaxed,
        ) {
            Ok(_) => {
                unsafe { *recursion = 1 };
                return;
            }
            Err(cur) => observed = cur,
        }
    }
}

extern "system" fn critical_lock_hook(lock: usize) {
    let tid = resolve_title_tid(
        TLS_INDEX.load(Ordering::Acquire),
        current_tls_array,
        &TID_OFFSET,
        &GET_TID,
    );
    acquire_critical_section_ttas(lock, tid, |l, t, obs| {
        let slow_wait: extern "system" fn(usize, u32, u64) -> u64 =
            unsafe { std::mem::transmute(SLOW_WAIT.load(Ordering::Relaxed)) };
        slow_wait(l, t, obs)
    });
}

#[inline]
extern "system" fn mpmc_pop_hook(queue: usize) -> u64 {
    let dequeue_pos = unsafe { &*((queue + 0x04) as *const std::sync::atomic::AtomicU32) };
    let seqs = (queue + 0x08) as *const std::sync::atomic::AtomicU32;
    let items = (queue + 0x2008) as *const u64;

    let mut pos = dequeue_pos.load(Ordering::Relaxed);
    loop {
        let idx = (pos & MPMC_RING_MASK) as usize;
        let seq_cell = unsafe { &*seqs.add(idx) };
        let expected = pos.wrapping_add(1);
        let seq = seq_cell.load(Ordering::Acquire);
        let diff = seq.wrapping_sub(expected) as i32;
        if diff == 0 {
            match dequeue_pos.compare_exchange_weak(
                pos,
                expected,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    let item = unsafe { *items.add(idx) };
                    seq_cell.store(pos.wrapping_add(MPMC_RING_STRIDE), Ordering::Release);
                    return item;
                }
                Err(new_pos) => {
                    std::hint::spin_loop();
                    pos = new_pos;
                }
            }
        } else if diff < 0 {
            return 0;
        } else {
            std::hint::spin_loop();
            pos = dequeue_pos.load(Ordering::Relaxed);
        }
    }
}

#[inline]
fn binary_gcd_u64(mut u: u64, mut v: u64) -> u64 {
    if u == 0 {
        return v;
    }
    if v == 0 {
        return u;
    }
    let shift = (u | v).trailing_zeros();
    u >>= u.trailing_zeros();
    loop {
        v >>= v.trailing_zeros();
        if u > v {
            std::mem::swap(&mut u, &mut v);
        }
        v -= u;
        if v == 0 {
            return u << shift;
        }
    }
}

#[inline]
fn frameheap_lcm_exact(table_align: u64, caller_align: u64) -> Option<u64> {
    if table_align == 0 || caller_align == 0 {
        return None;
    }
    if table_align.is_power_of_two()
        && caller_align.is_power_of_two()
        && (table_align.trailing_zeros() + caller_align.trailing_zeros() < 64)
    {
        return Some(table_align.max(caller_align));
    }
    if table_align == 0x30 && caller_align.is_power_of_two() && caller_align <= (1u64 << 57) {
        return Some(if caller_align <= 16 { 0x30 } else { caller_align * 3 });
    }
    let g = binary_gcd_u64(table_align, caller_align);
    let lcm = table_align.wrapping_mul(caller_align) / g;
    (lcm != 0).then_some(lcm)
}

#[inline]
fn rem_fast_u64(x: u64, align: u64) -> u64 {
    if align.is_power_of_two() {
        x & (align - 1)
    } else if align == 0x30 {
        x % 0x30
    } else if align == 0x60 {
        x % 0x60
    } else if align == 0xC0 {
        x % 0xC0
    } else {
        x % align
    }
}

#[inline]
fn frameheap_align_up_exact(off: u64, delta: u64, align: u64) -> u64 {
    let sum = delta.wrapping_add(off);
    if rem_fast_u64(sum, align) == 0 {
        off
    } else {
        let a = align.wrapping_add(sum).wrapping_sub(1);
        let b = align.wrapping_add(off).wrapping_sub(1);
        b.wrapping_sub(rem_fast_u64(a, align))
    }
}

#[inline]
fn frameheap_align_down_exact(off: u64, delta: u64, align: u64) -> u64 {
    let sum = delta.wrapping_add(off);
    off.wrapping_sub(rem_fast_u64(sum, align))
}

#[inline]
fn frameheap_bump_cas(
    state_slot: &std::sync::atomic::AtomicU64,
    size32: u32,
    is_reverse: bool,
    delta: u64,
    lcm: u64,
) -> Option<u32> {
    let mut state = state_slot.load(Ordering::Relaxed);
    if !is_reverse {
        loop {
            let low32 = state as u32 as u64;
            let high32 = (state >> 32) as u32;
            let aligned = frameheap_align_up_exact(low32, delta, lcm) as u32;
            let end = aligned.wrapping_add(size32);
            if (end as i32) > (high32 as i32) {
                return None;
            }
            let next = (end as i32 as i64 as u64) | (state & 0xFFFF_FFFF_0000_0000);
            match state_slot.compare_exchange_weak(
                state,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(aligned),
                Err(cur) => {
                    std::hint::spin_loop();
                    state = cur;
                }
            }
        }
    } else {
        loop {
            let top = ((state >> 32) as u32).wrapping_sub(size32) & 0xFFFF_FF80;
            let aligned = frameheap_align_down_exact(top as u64, delta, lcm) as u32;
            if (state as i32) > (aligned as i32) {
                return None;
            }
            let next = (state as i32 as i64 as u64) | ((aligned as u64) << 32);
            match state_slot.compare_exchange_weak(
                state,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(aligned),
                Err(cur) => {
                    std::hint::spin_loop();
                    state = cur;
                }
            }
        }
    }
}

#[cold]
#[inline(never)]
fn frameheap_fallback(size: u64, reverse: u64, class: u64, align: u64, heap: u64) -> u64 {
    let trampoline = FRAMEHEAP_ALLOC_ORIG.load(Ordering::Acquire);
    assert_ne!(trampoline, 0, "missing frameheap trampoline");
    let original: extern "system" fn(u64, u64, u64, u64, u64) -> u64 =
        unsafe { std::mem::transmute(trampoline) };
    original(size, reverse, class, align, heap)
}

extern "system" fn frameheap_alloc_hook(
    size: u64,
    is_reverse: u64,
    class_idx: u64,
    caller_align: u64,
    heap_idx: u64,
) -> u64 {
    let class = (class_idx as u32) as usize;
    let table_align =
        unsafe { *((FRAMEHEAP_ALIGN_TABLE.load(Ordering::Relaxed) + class * 8) as *const u64) };
    let Some(lcm) = frameheap_lcm_exact(table_align, caller_align) else {
        return frameheap_fallback(size, is_reverse, class_idx, caller_align, heap_idx);
    };

    let heap = (heap_idx as u32) as usize;
    let from_the_top = (is_reverse as u8) != 0;
    let once_set_up = || frameheap_figures_once_set_up(heap, from_the_top);
    match unsafe { frameheap_place(&FrameheapAt::installed(), size as u32, from_the_top, lcm, heap, once_set_up) } {
        Some(place) => place,
        None => frameheap_fallback(size, is_reverse, class_idx, caller_align, heap_idx),
    }
}

#[cold]
#[inline(never)]
fn frameheap_figures_once_set_up(heap: usize, from_the_top: bool) -> FrameheapFigures {
    unsafe { FrameheapAt::installed().figures_once_set_up(heap, from_the_top, coroq_loader::FRAME_POOL_WAIT) }
}

struct FrameheapAt {
    bias: usize,
    base: usize,
    buffers: usize,
    buffer_stride: usize,
    state: usize,
}

struct FrameheapFigures {
    bias: u64,
    heap_base: u64,
    buf_base: u64,
}

impl FrameheapAt {
    #[inline(always)]
    fn installed() -> Self {
        Self {
            bias: FRAMEHEAP_BIAS.load(Ordering::Relaxed),
            base: FRAMEHEAP_BASE.load(Ordering::Relaxed),
            buffers: FRAMEHEAP_BUFFERS.load(Ordering::Relaxed),
            buffer_stride: FRAMEHEAP_BUFFER_STRIDE.load(Ordering::Relaxed),
            state: FRAMEHEAP_STATE.load(Ordering::Relaxed),
        }
    }

    #[inline(always)]
    unsafe fn figures(&self, heap: usize) -> FrameheapFigures {
        unsafe {
            let buf_base = (*((self.buffers + heap * self.buffer_stride) as *const AtomicU64)).load(Ordering::Acquire);
            let heap_base = (*((self.base + heap * 8) as *const AtomicU64)).load(Ordering::Acquire);
            let bias = (*((self.bias + heap * 4) as *const AtomicU32)).load(Ordering::Relaxed) as u64;
            FrameheapFigures { bias, heap_base, buf_base }
        }
    }

    unsafe fn figures_once_set_up(&self, heap: usize, from_the_top: bool, most: Duration) -> FrameheapFigures {
        let figures = unsafe { self.figures(heap) };
        if figures.heap_base != 0 && figures.buf_base != 0 {
            return figures;
        }
        let places = [self.state + heap * 8, self.base + heap * 8, self.buffers + heap * self.buffer_stride];
        coroq_loader::wait_for_frame_pool(heap, from_the_top, places, most);
        unsafe { self.figures(heap) }
    }
}

#[inline(always)]
unsafe fn frameheap_place(
    at: &FrameheapAt,
    size: u32,
    from_the_top: bool,
    lcm: u64,
    heap: usize,
    once_set_up: impl FnOnce() -> FrameheapFigures,
) -> Option<u64> {
    let FrameheapFigures { mut bias, mut heap_base, mut buf_base } = unsafe { at.figures(heap) };
    if heap_base & buf_base == 0 {
        FrameheapFigures { bias, heap_base, buf_base } = once_set_up();
    }
    let delta = bias.wrapping_add(heap_base).wrapping_sub(buf_base);
    let state_slot = unsafe { &*((at.state + heap * 8) as *const AtomicU64) };
    let offset = frameheap_bump_cas(state_slot, size, from_the_top, delta, lcm)?;
    Some((offset as u64).wrapping_add(heap_base))
}

pub(crate) fn install(hash: &str, base: usize) {
    if !ttas_spinfix_enabled() {
        tracing::info!("hook: {TTAS_SPINFIX_OPT}=0: the title's spin loops, as before");
        return;
    }
    let Some(fixes) = coroq_game::hooks::find_build_hooks(hash).and_then(|h| h.spin_fixes) else {
        tracing::warn!("hook: none for this build ({TTAS_SPINFIX_OPT})");
        return;
    };
    if SPIN_CLAIMED
        .compare_exchange(false, true, Ordering::Relaxed, Ordering::Relaxed)
        .is_err()
    {
        tracing::warn!("hook: {TTAS_SPINFIX_OPT} already initialized");
        return;
    }
    TID_OFFSET.store(fixes.tls_tid_at, Ordering::Relaxed);
    GET_TID.store(base + fixes.get_current_tid, Ordering::Relaxed);
    SLOW_WAIT.store(base + fixes.critical_slow_wait, Ordering::Relaxed);
    FRAMEHEAP_ALIGN_TABLE.store(base + fixes.frameheap_align_table, Ordering::Relaxed);
    FRAMEHEAP_BIAS.store(base + fixes.frameheap_bias, Ordering::Relaxed);
    FRAMEHEAP_BASE.store(base + fixes.frameheap_base, Ordering::Relaxed);
    FRAMEHEAP_BUFFERS.store(base + fixes.frameheap_buffers, Ordering::Relaxed);
    FRAMEHEAP_STATE.store(base + fixes.frameheap_state, Ordering::Relaxed);
    FRAMEHEAP_BUFFER_STRIDE.store(fixes.frameheap_buffer_stride, Ordering::Relaxed);
    TLS_INDEX.store(
        coroq_loader::title_tls_index().unwrap_or(u32::MAX),
        Ordering::Release,
    );

    let with_truekeys = truekeys::in_charge();
    let [lock_ok, mpmc_ok, heap_ok] =
        unsafe { install_spin_sites(base, &fixes, with_truekeys, &FRAMEHEAP_ALLOC_ORIG) };
    let lock = lock_code(&fixes, with_truekeys);
    for (rva, len, placed) in [
        (fixes.critical_lock.rva, lock.len(), &lock_ok),
        (fixes.mpmc_pop.rva, fixes.mpmc_pop.entry.len(), &mpmc_ok),
        (fixes.frameheap_alloc.rva, fixes.frameheap_alloc.entry.len(), &heap_ok),
    ] {
        if placed.is_ok() {
            super::fence_wait::title_code_patched(rva, len);
        }
    }
    if with_truekeys && lock_ok.is_ok() {
        tracing::info!(
            "hook: 0x{:x} keeps the first {READ_BY_TRUEKEYS} bytes of the title's lock: TrueKeys compares them before \
             it draws its trigger pressure",
            fixes.critical_lock.rva
        );
    }
    let (cap, default_cap) = cs_ttas_spin_cap();
    match (&lock_ok, &mpmc_ok, &heap_ok) {
        (Ok(()), Ok(()), Ok(())) => tracing::info!(
            spin_cap = cap.unwrap_or(default_cap),
            "hook: {TTAS_SPINFIX_OPT} active (0x{:x} TTAS lock, 0x{:x} MPMC pause, 0x{:x} DIV-free frameheap)",
            fixes.critical_lock.rva,
            fixes.mpmc_pop.rva,
            fixes.frameheap_alloc.rva
        ),
        _ => tracing::warn!(
            "hook: {TTAS_SPINFIX_OPT} partial status: lock={lock_ok:?}, mpmc={mpmc_ok:?}, frameheap={heap_ok:?}"
        ),
    }
}

fn lock_code(fixes: &SpinFixes, with_truekeys: bool) -> Vec<u8> {
    let next = if with_truekeys { fixes.critical_lock_next } else { &[] };
    [fixes.critical_lock.entry, next].concat()
}

unsafe fn install_spin_sites(
    base: usize,
    fixes: &SpinFixes,
    with_truekeys: bool,
    original: &AtomicUsize,
) -> [Result<(), coroq_loader::DetourError>; 3] {
    let (kept, before): (usize, &[u8]) =
        if with_truekeys { (READ_BY_TRUEKEYS, &DROPS_THE_SAVED_REGISTERS) } else { (0, &[]) };
    unsafe {
        [
            coroq_loader::replace_behind(
                base + fixes.critical_lock.rva,
                &lock_code(fixes, with_truekeys),
                kept,
                before,
                critical_lock_hook as *const () as usize,
            ),
            coroq_loader::replace(
                base + fixes.mpmc_pop.rva,
                fixes.mpmc_pop.entry,
                mpmc_pop_hook as *const () as usize,
            ),
            coroq_loader::detour(
                base + fixes.frameheap_alloc.rva,
                fixes.frameheap_alloc.entry,
                fixes.frameheap_alloc.rip_relative,
                frameheap_alloc_hook as *const () as usize,
                original,
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

    #[test]
    fn missing_title_tls_uses_the_thread_id_thunk() {
        extern "system" fn get_tid() -> u32 {
            731
        }
        assert_eq!(coroq_loader::title_tls_index(), None);
        let fixes = coroq_game::hooks::find_build_hooks(TITLE_BUILD).unwrap().spin_fixes.unwrap();
        let base = get_tid as *const () as usize - fixes.get_current_tid;
        let get = AtomicUsize::new(base + fixes.get_current_tid);
        let offset = AtomicUsize::new(4);
        assert_eq!(
            resolve_title_tid(u32::MAX, || unreachable!(), &offset, &get),
            731
        );
        assert_eq!(resolve_title_tid(1, || 0, &offset, &get), 731);
        let mut block = [0, u32::MAX];
        let array = [0, block.as_mut_ptr() as usize];
        let read = |index| resolve_title_tid(index, || array.as_ptr() as usize, &offset, &get);
        assert_eq!(read(0), 731);
        assert_eq!(read(1), 731);
        assert_eq!(block[1], 731);
        block[1] = 99;
        assert_eq!(read(1), 99);
        assert_eq!(block[1], 99);
    }

    #[test]
    fn spin_sites_skip_only_the_mismatched_prologue() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
        };

        let mut fixes = coroq_game::hooks::find_build_hooks(TITLE_BUILD).unwrap().spin_fixes.unwrap();
        fixes.critical_lock.rva = 0x100;
        fixes.mpmc_pop.rva = 0x200;
        fixes.frameheap_alloc.rva = 0x300;
        let sites = [fixes.critical_lock, fixes.mpmc_pop, fixes.frameheap_alloc];
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE).cast::<u8>();
            assert!(!page.is_null());
            for bad in sites {
                for site in sites {
                    std::ptr::copy_nonoverlapping(site.entry.as_ptr(), page.add(site.rva), site.entry.len());
                }
                *page.add(bad.rva + bad.entry.len() - 1) ^= 1;
                let original = AtomicUsize::new(0);
                let results = install_spin_sites(page as usize, &fixes, false, &original);
                for (site, result) in sites.into_iter().zip(results) {
                    if site.rva == bad.rva {
                        assert!(matches!(result, Err(coroq_loader::DetourError::OtherCode(_))));
                        assert_eq!(*page.add(site.rva), site.entry[0]);
                    } else {
                        result.unwrap();
                        assert_eq!(*page.add(site.rva), 0xe9);
                    }
                }
                assert_eq!(original.load(Ordering::Acquire) != 0, bad.rva != fixes.frameheap_alloc.rva);
            }
            VirtualFree(page.cast(), 0, MEM_RELEASE);
        }
    }

    #[repr(C, align(8))]
    struct MockCritSec {
        owner: AtomicU64,
        wait_sema: u64,
        recursion: u32,
        pad: [u32; 2],
        spin_cap: u32,
    }

    #[test]
    fn beside_truekeys_the_lock_is_ours_behind_the_bytes_it_compares() {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree,
        };

        extern "system" fn get_tid() -> u32 {
            731
        }
        let mut fixes = coroq_game::hooks::find_build_hooks(TITLE_BUILD).unwrap().spin_fixes.unwrap();
        fixes.critical_lock.rva = 0x100;
        fixes.mpmc_pop.rva = 0x200;
        fixes.frameheap_alloc.rva = 0x300;
        let titles_own = lock_code(&fixes, true);
        GET_TID.store(get_tid as *const () as usize, Ordering::Relaxed);
        let mut cs = MockCritSec {
            owner: AtomicU64::new(CS_FREE_OWNER),
            wait_sema: 0,
            recursion: 0,
            pad: [0; 2],
            spin_cap: 0,
        };
        unsafe {
            let page =
                VirtualAlloc(std::ptr::null(), 4096, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE).cast::<u8>();
            assert!(!page.is_null());
            let lock = page.add(fixes.critical_lock.rva);
            std::ptr::copy_nonoverlapping(titles_own.as_ptr(), lock, titles_own.len());
            let [placed, ..] = install_spin_sites(page as usize, &fixes, true, &AtomicUsize::new(0));
            placed.unwrap();
            let now = std::slice::from_raw_parts(lock, titles_own.len());
            assert_eq!(now[..READ_BY_TRUEKEYS], titles_own[..READ_BY_TRUEKEYS]);
            assert_eq!(now[READ_BY_TRUEKEYS..][..3], [0xC4, 0x30, 0xE9]);
            let take: extern "system" fn(&mut MockCritSec) = std::mem::transmute(lock);
            for times in 1..=3 {
                take(&mut cs);
                assert_eq!((cs.owner.load(Ordering::Relaxed), cs.recursion), (731 << 32 | 1, times));
            }
            VirtualFree(page.cast(), 0, MEM_RELEASE);
        }
    }

    #[test]
    fn ttas_critical_section_recursion_and_slow_wait() {
        let mut cs = MockCritSec {
            owner: AtomicU64::new(CS_FREE_OWNER),
            wait_sema: 0,
            recursion: 0,
            pad: [0; 2],
            spin_cap: 16,
        };
        let addr = (&raw mut cs) as usize;
        acquire_critical_section_ttas(addr, 42, |_, _, _| unreachable!());
        assert_eq!(cs.owner.load(Ordering::Relaxed), (42u64 << 32) | 1);
        assert_eq!(cs.recursion, 1);
        acquire_critical_section_ttas(addr, 42, |_, _, _| unreachable!());
        assert_eq!(cs.recursion, 2);

        cs.owner.store((42u64 << 32) | 0x1234, Ordering::Relaxed);
        cs.recursion = u32::MAX;
        assert_eq!(try_cs(addr, 42), Ok(()));
        assert_eq!(cs.recursion, 0);
        assert_eq!(cs.owner.load(Ordering::Relaxed), (42u64 << 32) | 0x1234);

        let mut contended = MockCritSec {
            owner: AtomicU64::new((99u64 << 32) | 1),
            wait_sema: 0,
            recursion: 1,
            pad: [0; 2],
            spin_cap: 4,
        };
        let c_addr = (&raw mut contended) as usize;
        let mut slow_calls = 0u32;
        acquire_critical_section_ttas(c_addr, 77, |lock_ptr, tid, obs| {
            slow_calls += 1;
            assert_eq!(obs, (99u64 << 32) | 1);
            unsafe {
                (&*(lock_ptr as *const AtomicU64)).store(((tid as u64) << 32) | 1, Ordering::Release);
                *((lock_ptr + 0x10) as *mut u32) = 1;
            }
            0x101
        });
        assert_eq!(slow_calls, 1);
        acquire_critical_section_ttas(c_addr, 78, |_, _, _| {
            contended.owner.store(CS_FREE_OWNER, Ordering::Release);
            0x100
        });
        assert_eq!(contended.owner.load(Ordering::Relaxed), (78u64 << 32) | 1);
        assert_eq!(contended.recursion, 1);
    }

    #[test]
    fn frameheap_lcm_and_bump_cas_match_exact() {
        assert_eq!(frameheap_lcm_exact(0x10, 0x100), Some(0x100));
        assert_eq!(frameheap_lcm_exact(0x30, 0x10), Some(0x30));
        assert_eq!(frameheap_lcm_exact(0x30, 0x20), Some(0x60));
        assert_eq!(frameheap_lcm_exact(0, 0x10), None);

        let slot = AtomicU64::new((4096u64 << 32) | 0x10);
        let off = frameheap_bump_cas(&slot, 0x40, false, 0, 0x100).unwrap();
        assert_eq!(off, 0x100);
        assert_eq!(slot.load(Ordering::Relaxed) as u32, 0x140);
        assert_eq!(frameheap_bump_cas(&slot, 8192, false, 0, 0x100), None);
    }

    const FRAMEHEAP: u64 = 0x2_0000_0000;
    const FRAMEHEAP_TOP: u32 = 0x4000;
    const FRAMEHEAP_SOON: Duration = Duration::from_millis(30);

    #[derive(Default)]
    struct Frameheap {
        bias: [AtomicU32; 6],
        base: [AtomicU64; 6],
        buffers: [[AtomicU64; 3]; 6],
        state: [AtomicU64; 6],
    }

    impl Frameheap {
        fn at(&self) -> FrameheapAt {
            FrameheapAt {
                bias: self.bias.as_ptr() as usize,
                base: self.base.as_ptr() as usize,
                buffers: self.buffers.as_ptr() as usize,
                buffer_stride: size_of::<[AtomicU64; 3]>(),
                state: self.state.as_ptr() as usize,
            }
        }

        fn cursor(&self, heap: usize, bottom: u32) {
            self.state[heap].store(u64::from(FRAMEHEAP_TOP) << 32 | u64::from(bottom), Ordering::Release);
        }

        fn bases(&self, heap: usize, bias: u32, buffer: u64) {
            let first = FRAMEHEAP + u64::from(bias);
            self.base[heap].store(first + buffer, Ordering::Release);
            self.bias[heap].store(bias, Ordering::Release);
            self.buffers[heap][0].store(first, Ordering::Release);
        }

        fn ask(&self, heap: usize, from_the_top: bool, stride: u64, most: Duration) -> Option<u64> {
            let (at, lcm) = (self.at(), frameheap_lcm_exact(stride, 1).unwrap());
            let once_set_up = || unsafe { at.figures_once_set_up(heap, from_the_top, most) };
            unsafe { frameheap_place(&at, 0x100, from_the_top, lcm, heap, once_set_up) }
        }
    }

    fn frameheap_place_by_trying(from_the_top: bool, stride: u64, bottom: u32, shift: u64) -> Option<u64> {
        let aligned = |place: &u32| (shift + u64::from(*place)).is_multiple_of(stride);
        let last = FRAMEHEAP_TOP - 0x100;
        let place = if from_the_top {
            (bottom..=last & !0x7f).rev().find(aligned)
        } else {
            (bottom..=last).find(aligned)
        };
        place.map(u64::from)
    }

    #[test]
    fn the_places_of_a_frame_pool_are_those_found_by_trying() {
        for (heap, bias, buffer) in [(0, 0, 0u64), (1, 0x80, 0x8000), (3, 0x90, 0x1_0010), (5, 0x100, 0)] {
            for stride in [16, 48] {
                for bottom in [0, 0x35, 0x3e00, 0x3f01] {
                    for from_the_top in [false, true] {
                        let pools = Frameheap::default();
                        pools.cursor(heap, bottom);
                        pools.bases(heap, bias, buffer);
                        let base = FRAMEHEAP + u64::from(bias) + buffer;
                        let place = frameheap_place_by_trying(from_the_top, stride, bottom, u64::from(bias) + buffer);
                        let got = pools.ask(heap, from_the_top, stride, Duration::ZERO);
                        assert_eq!(got, place.map(|place| base + place), "{heap} {stride} {bottom:#x} {from_the_top}");
                        let left = pools.state[heap].load(Ordering::Acquire);
                        let expected = match place {
                            None => (bottom, FRAMEHEAP_TOP),
                            Some(place) if from_the_top => (bottom, place as u32),
                            Some(place) => (place as u32 + 0x100, FRAMEHEAP_TOP),
                        };
                        assert_eq!((left as u32, (left >> 32) as u32), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn bases_with_no_bit_in_common_are_not_taken_for_missing_ones() {
        let pools = Frameheap::default();
        pools.cursor(2, 0);
        pools.base[2].store(0x1_0000_0000, Ordering::Release);
        pools.buffers[2][0].store(0xffff_0000, Ordering::Release);
        let started = std::time::Instant::now();
        assert_eq!(pools.ask(2, false, 16, Duration::from_secs(20)), Some(0x1_0000_0000));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_base_that_comes_after_the_cursor_is_waited_for() {
        for (heap, from_the_top) in [(1, true), (4, false)] {
            let pools = Frameheap::default();
            pools.cursor(heap, 0);
            let got = std::thread::scope(|threads| {
                threads.spawn(|| {
                    std::thread::sleep(FRAMEHEAP_SOON);
                    pools.bases(heap, 0x90, 0);
                });
                pools.ask(heap, from_the_top, 48, Duration::from_secs(20))
            });
            let place = frameheap_place_by_trying(from_the_top, 48, 0, 0x90).unwrap();
            assert_eq!(got, Some(FRAMEHEAP + 0x90 + place));
        }
    }

    #[test]
    fn the_first_pool_waits_for_the_base_its_first_flip_writes() {
        let pools = Frameheap::default();
        pools.buffers[0][0].store(FRAMEHEAP, Ordering::Release);
        pools.cursor(0, 0);
        let got = std::thread::scope(|threads| {
            threads.spawn(|| {
                std::thread::sleep(FRAMEHEAP_SOON);
                pools.base[0].store(FRAMEHEAP, Ordering::Release);
            });
            pools.ask(0, false, 16, Duration::from_secs(20))
        });
        assert_eq!(got, Some(FRAMEHEAP));
    }

    #[test]
    fn a_pool_never_set_up_is_waited_for_once_and_answered_as_before() {
        let pools = Frameheap::default();
        let most = Duration::from_millis(40);
        let timed = |most: Duration| {
            let started = std::time::Instant::now();
            (pools.ask(5, true, 16, most), started.elapsed())
        };
        let (got, waited) = timed(most);
        assert_eq!(got, None);
        assert!(waited >= most);
        pools.cursor(5, 0);
        let (got, waited) = timed(Duration::from_secs(20));
        assert_eq!(got, Some(u64::from(FRAMEHEAP_TOP - 0x100)));
        assert!(waited < Duration::from_secs(5));
    }

    #[test]
    fn mpmc_pop_wraps_both_position_and_sequence() {
        let mut q = vec![0u64; 0x6008 / 8];
        let ptr = q.as_mut_ptr() as usize;
        unsafe {
            ((ptr + 4) as *mut u32).write(u32::MAX);
            ((ptr + 8 + 2047 * 4) as *mut u32).write(0);
            ((ptr + 0x2008 + 2047 * 8) as *mut u64).write(17);
            ((ptr + 8) as *mut u32).write(1);
            ((ptr + 0x2008) as *mut u64).write(19);
            assert_eq!(mpmc_pop_hook(ptr), 17);
            assert_eq!(((ptr + 8 + 2047 * 4) as *const u32).read(), 2047);
            assert_eq!(mpmc_pop_hook(ptr), 19);
            assert_eq!(mpmc_pop_hook(ptr), 0);
        }
    }

    #[test]
    fn mpmc_concurrent_producers_and_consumers_recycle_every_slot() {
        const JOBS: usize = 8192;
        let mut q = vec![0u64; 0x6008 / 8];
        let ptr = q.as_mut_ptr() as usize;
        let seq = |i: usize| unsafe { &*((ptr + 8 + 4 * i) as *const AtomicU32) };
        for i in 0..2048 {
            seq(i).store(i as u32, Ordering::Relaxed);
        }
        let next = AtomicU32::new(0);
        let seen = (0..JOBS)
            .map(|_| AtomicBool::new(false))
            .collect::<Vec<_>>();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    for _ in 0..JOBS / 2 {
                        let pos = next.fetch_add(1, Ordering::Relaxed);
                        let i = (pos & MPMC_RING_MASK) as usize;
                        while seq(i).load(Ordering::Acquire) != pos {
                            assert!(std::time::Instant::now() < deadline);
                            std::thread::yield_now();
                        }
                        unsafe { ((ptr + 0x2008 + i * 8) as *mut u64).write(pos as u64 + 1) };
                        seq(i).store(pos + 1, Ordering::Release);
                    }
                });
                scope.spawn(|| {
                    for _ in 0..JOBS / 2 {
                        loop {
                            let job = mpmc_pop_hook(ptr);
                            if job != 0 {
                                assert!(!seen[job as usize - 1].swap(true, Ordering::Relaxed));
                                break;
                            }
                            assert!(std::time::Instant::now() < deadline);
                            std::thread::yield_now();
                        }
                    }
                });
            }
        });
        assert!(seen.iter().all(|s| s.load(Ordering::Relaxed)));
        assert_eq!(mpmc_pop_hook(ptr), 0);
    }

    #[test]
    fn mpmc_pop_hook_drains_and_returns_zero_when_empty() {
        #[repr(C)]
        struct MockQueue {
            enqueue_pos: AtomicU32,
            dequeue_pos: AtomicU32,
            seqs: [AtomicU32; 2048],
            items: [u64; 2048],
        }
        let mut q = Box::new(MockQueue {
            enqueue_pos: AtomicU32::new(1),
            dequeue_pos: AtomicU32::new(0),
            seqs: std::array::from_fn(|i| AtomicU32::new(i as u32)),
            items: [0u64; 2048],
        });
        q.items[0] = 0xDEAD_BEEF;
        q.seqs[0].store(1, Ordering::Release);
        let ptr = (&raw mut *q) as usize;
        assert_eq!(mpmc_pop_hook(ptr), 0xDEAD_BEEF);
        assert_eq!(q.seqs[0].load(Ordering::Acquire), MPMC_RING_STRIDE);
        assert_eq!(mpmc_pop_hook(ptr), 0);
    }
}
