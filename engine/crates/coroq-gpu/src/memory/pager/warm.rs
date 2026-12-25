// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{MAX_ORDER, PAGE};
use crate::memory::commit::{Room, SMALL_PC_MB};

pub(super) const CAP_NORMAL: u64 = 512 << 20;
const CAP_SMALL_PC: u64 = 192 << 20;
const CAP_LOW: u64 = 128 << 20;
const CAP_TIGHT: u64 = 64 << 20;
const CAP_CRITICAL: u64 = 0;
const HEADROOM_LOW: u64 = 6 << 30;
const HEADROOM_TIGHT: u64 = 3 << 30;
const HEADROOM_CRITICAL: u64 = 1536 << 20;
const HEADROOM_REFRESH: Duration = Duration::from_millis(250);
const CAP_KEPT_MOST: u64 = 2 << 30;
const KEPT_SPARE: u64 = 8 << 30;
const KEPT_SHARE: u64 = 4;
const TAIL_SHARE: u64 = 4;
const FIT_AMONG: usize = 16;

pub(super) const RECLAIM_ROUNDS: usize = 2;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_PAGER_WARM").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            "streamed memory: blocks given back {} (COROQ_PAGER_WARM: unset or 1 kept warm, 0 decommitted at once); \
             decommits run outside the pager's locks, adjacent runs merged",
            if on {
                "stay committed in a pool of up to 512 MiB (192 MiB on a PC of 16 GB, more where \
                 COROQ_PAGER_WARM_MB asks for it), less as the PC's commit headroom falls (none under 1.5 GiB)"
            } else {
                "are decommitted at once"
            }
        );
        on
    })
}

pub(super) fn keeps() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_STREAM_KEEP_COMMIT").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "streamed memory: {} (COROQ_STREAM_KEEP_COMMIT: on unless 0)",
            if on {
                "a hand-out takes the warm block whose committed pages fit it best among the 16 newest of its size; a \
                 full arena gives back only the warm blocks in the way; while the commit margin is short the pages \
                 kept past a block's chunk are given back"
            } else {
                "a hand-out takes the newest warm block of its size and a full arena gives the whole pool back"
            }
        );
        on
    })
}

fn most() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| {
        let most = most_asked(std::env::var("COROQ_PAGER_WARM_MB").ok().as_deref());
        tracing::info!(
            "streamed memory: on a PC of more than 16 GB the warm pool holds {} MB at the most (COROQ_PAGER_WARM_MB: \
             512 unless asked, 2048 at the most; what goes past 512 MB is a quarter of what the PC has to spare over \
             8 GB)",
            most >> 20
        );
        most
    })
}

fn most_asked(asked: Option<&str>) -> u64 {
    asked
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(CAP_NORMAL, |mb| mb.saturating_mul(1 << 20).clamp(CAP_NORMAL, CAP_KEPT_MOST))
}

fn small_pc(room: &Room) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    (1..=SMALL_PC_MB).contains(&room.total_mb)
        && *ON.get_or_init(|| {
            let on = std::env::var("COROQ_PAGER_WARM_SMALL_PC").ok().is_none_or(|v| v.trim() != "0");
            let most = if on { CAP_SMALL_PC } else { CAP_NORMAL };
            tracing::info!(
                "streamed memory: on this PC of 16 GB or less the warm pool holds {} MB at the most \
                 (COROQ_PAGER_WARM_SMALL_PC, =0: {} MB)",
                most >> 20,
                CAP_NORMAL >> 20
            );
            on
        })
}

fn cap_for(keeps: bool, small_pc: bool, most: u64, room: Room) -> u64 {
    let known = (room != Room::UNKNOWN).then(|| room.margin_mb.saturating_mul(1 << 20));
    let cap = cap_for_headroom(known);
    if small_pc {
        return cap.min(CAP_SMALL_PC);
    }
    if !keeps || known.is_none() || cap < CAP_NORMAL || room.total_mb <= SMALL_PC_MB {
        return cap;
    }
    let spare = room.margin_mb.min(room.available_mb).saturating_mul(1 << 20).saturating_sub(KEPT_SPARE);
    (cap + spare / KEPT_SHARE).min(most) & !(PAGE as u64 - 1)
}

pub(super) fn tails_most(cap: u64, back: bool) -> u64 {
    if back || cap <= CAP_LOW { cap / TAIL_SHARE } else { u64::MAX }
}

static GROWN: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

pub(super) fn grown(pages: u32, took: Duration) {
    GROWN[0].fetch_add(1, Relaxed);
    GROWN[1].fetch_add(u64::from(pages) * PAGE as u64, Relaxed);
    GROWN[2].fetch_add(took.as_nanos() as u64, Relaxed);
}

fn cap_for_headroom(headroom: Option<u64>) -> u64 {
    match headroom {
        None => CAP_NORMAL,
        Some(h) if h < HEADROOM_CRITICAL => CAP_CRITICAL,
        Some(h) if h < HEADROOM_TIGHT => CAP_TIGHT,
        Some(h) if h < HEADROOM_LOW => CAP_LOW,
        Some(_) => CAP_NORMAL,
    }
}

#[derive(Clone, Copy)]
struct CapCache {
    checked: Instant,
    cap: u64,
}

static CAP_CACHE: Mutex<Option<CapCache>> = Mutex::new(None);
static LAST_CAP: AtomicU64 = AtomicU64::new(CAP_NORMAL);

pub(super) fn cap() -> u64 {
    if !on() {
        return 0;
    }
    let now = Instant::now();
    if let Ok(guard) = CAP_CACHE.try_lock() {
        if let Some(c) = *guard
            && now.saturating_duration_since(c.checked) < HEADROOM_REFRESH
        {
            return c.cap;
        }
        drop(guard);
        let room = crate::memory::commit::room();
        let cap = cap_for(keeps(), small_pc(&room), most(), room);
        LAST_CAP.store(cap, Relaxed);
        if let Ok(mut guard) = CAP_CACHE.try_lock() {
            *guard = Some(CapCache { checked: now, cap });
        }
        return cap;
    }
    LAST_CAP.load(Relaxed)
}

const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
struct Node {
    page: u32,
    order: u8,
    committed: u32,
    age_prev: u32,
    age_next: u32,
    ord_prev: u32,
    ord_next: u32,
    exact_prev: u32,
    exact_next: u32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pending {
    pub(super) page: u32,
    pub(super) order: Option<usize>,
    pub(super) committed: u32,
}

pub(super) struct Pool {
    nodes: Vec<Node>,
    free: Vec<u32>,
    age_head: u32,
    age_tail: u32,
    by_order: [u32; MAX_ORDER + 1],
    by_exact: HashMap<(u8, u32), u32>,
    bytes: u64,
    len: usize,
}

impl Pool {
    pub(super) fn new() -> Pool {
        Pool {
            nodes: Vec::new(),
            free: Vec::new(),
            age_head: NONE,
            age_tail: NONE,
            by_order: [NONE; MAX_ORDER + 1],
            by_exact: HashMap::new(),
            bytes: 0,
            len: 0,
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(super) fn push(&mut self, page: u32, order: usize, committed: u32) -> bool {
        let Some(order_u8) = u8::try_from(order).ok().filter(|_| order <= MAX_ORDER) else {
            return false;
        };
        if committed == 0 || committed > (1u32 << order) {
            return false;
        }
        let reused = self.free.pop();
        let idx = match reused {
            Some(idx) => idx,
            None => match u32::try_from(self.nodes.len()).ok().filter(|&i| i != NONE) {
                Some(idx) => idx,
                None => return false,
            },
        };
        let age_prev = self.age_tail;
        if age_prev != NONE {
            self.nodes[age_prev as usize].age_next = idx;
        } else {
            self.age_head = idx;
        }
        self.age_tail = idx;
        let ord_prev = self.by_order[order];
        if ord_prev != NONE {
            self.nodes[ord_prev as usize].ord_next = idx;
        }
        self.by_order[order] = idx;
        let exact_prev = if order > 0 {
            let prev = self.by_exact.insert((order_u8, committed), idx).unwrap_or(NONE);
            if prev != NONE {
                self.nodes[prev as usize].exact_next = idx;
            }
            prev
        } else {
            NONE
        };
        let node = Node {
            page,
            order: order_u8,
            committed,
            age_prev,
            age_next: NONE,
            ord_prev,
            ord_next: NONE,
            exact_prev,
            exact_next: NONE,
        };
        if reused.is_some() {
            self.nodes[idx as usize] = node;
        } else {
            self.nodes.push(node);
        }
        self.bytes = self.bytes.saturating_add(u64::from(committed) * PAGE as u64);
        self.len += 1;
        true
    }

    fn unlink(&mut self, idx: u32) -> (u32, usize, u32) {
        let node = self.nodes[idx as usize];
        let order = usize::from(node.order);
        if node.age_prev != NONE {
            self.nodes[node.age_prev as usize].age_next = node.age_next;
        } else {
            self.age_head = node.age_next;
        }
        if node.age_next != NONE {
            self.nodes[node.age_next as usize].age_prev = node.age_prev;
        } else {
            self.age_tail = node.age_prev;
        }
        if node.ord_prev != NONE {
            self.nodes[node.ord_prev as usize].ord_next = node.ord_next;
        }
        if node.ord_next != NONE {
            self.nodes[node.ord_next as usize].ord_prev = node.ord_prev;
        } else {
            self.by_order[order] = node.ord_prev;
        }
        if node.order > 0 {
            if node.exact_prev != NONE {
                self.nodes[node.exact_prev as usize].exact_next = node.exact_next;
            }
            if node.exact_next != NONE {
                self.nodes[node.exact_next as usize].exact_prev = node.exact_prev;
            } else if node.exact_prev != NONE {
                if let Some(tail) = self.by_exact.get_mut(&(node.order, node.committed)) {
                    *tail = node.exact_prev;
                }
            } else {
                self.by_exact.remove(&(node.order, node.committed));
            }
        }
        let slot = &mut self.nodes[idx as usize];
        slot.age_prev = NONE;
        slot.age_next = NONE;
        slot.ord_prev = NONE;
        slot.ord_next = NONE;
        slot.exact_prev = NONE;
        slot.exact_next = NONE;
        self.free.push(idx);
        self.len -= 1;
        self.bytes = self.bytes.saturating_sub(u64::from(node.committed) * PAGE as u64);
        (node.page, order, node.committed)
    }

    pub(super) fn pop_for(&mut self, order: usize, needed: u32, fitting: bool) -> Option<(u32, u32)> {
        let top = *self.by_order.get(order)?;
        if top == NONE {
            return None;
        }
        let chosen = if self.nodes[top as usize].committed == needed || order == 0 {
            top
        } else {
            let exact = self.by_exact.get(&(order as u8, needed)).copied();
            exact.unwrap_or_else(|| if fitting { self.fitting(top, needed) } else { top })
        };
        let (page, _, committed) = self.unlink(chosen);
        Some((page, committed))
    }

    fn fitting(&self, newest: u32, needed: u32) -> u32 {
        let older = |&at: &u32| Some(self.nodes[at as usize].ord_prev).filter(|&at| at != NONE);
        std::iter::successors(Some(newest), older)
            .take(FIT_AMONG)
            .min_by_key(|&at| {
                let committed = self.nodes[at as usize].committed;
                (needed.saturating_sub(committed), committed)
            })
            .unwrap_or(newest)
    }

    fn oldest_first(&self) -> impl Iterator<Item = (u32, Node)> + '_ {
        let next = |&at: &u32| Some(self.nodes[at as usize].age_next).filter(|&at| at != NONE);
        std::iter::successors(Some(self.age_head).filter(|&at| at != NONE), next)
            .map(|at| (at, self.nodes[at as usize]))
    }

    pub(super) fn window_for(&self, order: usize, free_in: impl Fn(u32) -> u32) -> Option<u32> {
        let size = 1u32 << order;
        let mut windows = std::collections::BTreeMap::<u32, (u32, u32)>::new();
        for (_, node) in self.oldest_first() {
            let window = windows.entry(node.page & !(size - 1)).or_default();
            window.0 += (1u32 << node.order).min(size);
            window.1 += node.committed;
        }
        windows
            .into_iter()
            .filter(|&(at, (warm, _))| warm + free_in(at) == size)
            .min_by_key(|&(_, (_, committed))| committed)
            .map(|(at, _)| at)
    }

    pub(super) fn evict_window(&mut self, at: u32, order: usize, pending: &mut Vec<Pending>) {
        let size = 1u32 << order;
        let inside: Vec<u32> =
            self.oldest_first().filter(|(_, node)| node.page & !(size - 1) == at).map(|(idx, _)| idx).collect();
        EVICTED.fetch_add(inside.len() as u64, Relaxed);
        for idx in inside {
            let (page, order, committed) = self.unlink(idx);
            pending.push(Pending { page, order: Some(order), committed });
        }
    }

    pub(super) fn pop_above(&mut self, order: usize) -> Option<(u32, usize, u32)> {
        let k = (order + 1..=MAX_ORDER).find(|&k| self.by_order[k] != NONE)?;
        Some(self.unlink(self.by_order[k]))
    }

    pub(super) fn evict_oldest(&mut self, pending: &mut Vec<Pending>) -> bool {
        if self.age_head == NONE {
            return false;
        }
        let (page, order, committed) = self.unlink(self.age_head);
        pending.push(Pending { page, order: Some(order), committed });
        EVICTED.fetch_add(1, Relaxed);
        true
    }

    pub(super) fn evict_over(&mut self, cap: u64, pending: &mut Vec<Pending>) {
        while self.bytes > cap {
            if !self.evict_oldest(pending) {
                break;
            }
        }
    }

    pub(super) fn drain_all(&mut self, pending: &mut Vec<Pending>) -> u64 {
        let mut drained = 0u64;
        let mut cur = self.age_head;
        while cur != NONE {
            let node = self.nodes[cur as usize];
            pending.push(Pending { page: node.page, order: Some(usize::from(node.order)), committed: node.committed });
            drained += 1;
            cur = node.age_next;
        }
        self.nodes.clear();
        self.free.clear();
        self.age_head = NONE;
        self.age_tail = NONE;
        self.by_order.fill(NONE);
        self.by_exact.clear();
        self.bytes = 0;
        self.len = 0;
        EVICTED.fetch_add(drained, Relaxed);
        drained
    }
}

pub(super) static HITS: AtomicU64 = AtomicU64::new(0);
pub(super) static MISSES: AtomicU64 = AtomicU64::new(0);
pub(super) static EVICTED: AtomicU64 = AtomicU64::new(0);
pub(super) static BYTES: AtomicU64 = AtomicU64::new(0);
pub(super) static TAIL_BYTES: AtomicU64 = AtomicU64::new(0);

pub(super) static ARENA_GEN: AtomicU64 = AtomicU64::new(0);

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_WAIT: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

pub(super) struct Active;

impl Active {
    pub(super) fn take() -> Active {
        ACTIVE.fetch_add(1, Ordering::AcqRel);
        Active
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        if ACTIVE.fetch_sub(1, Ordering::AcqRel) == 1 {
            let _g = ACTIVE_WAIT.0.lock().unwrap_or_else(|e| e.into_inner());
            ACTIVE_WAIT.1.notify_all();
        }
    }
}

pub(super) fn wait_active() {
    if ACTIVE.load(Ordering::Acquire) == 0 {
        return;
    }
    let mut g = ACTIVE_WAIT.0.lock().unwrap_or_else(|e| e.into_inner());
    while ACTIVE.load(Ordering::Acquire) != 0 {
        g = ACTIVE_WAIT.1.wait(g).unwrap_or_else(|e| e.into_inner());
    }
}

pub(super) struct Batch {
    pub(super) base: usize,
    pub(super) arena_gen: u64,
    pub(super) single: bool,
    pub(super) items: Vec<Pending>,
    pub(super) _active: Active,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run {
    pub(super) page: u32,
    pub(super) pages: u32,
}

struct Runs {
    runs: Vec<Run>,
    cur: Option<Run>,
    cur_res: Option<usize>,
}

impl Runs {
    fn with_capacity(n: usize) -> Runs {
        Runs { runs: Vec::with_capacity(n), cur: None, cur_res: None }
    }

    fn push(&mut self, page: u32, pages: u32, res: Option<usize>) {
        if pages == 0 {
            return;
        }
        if let Some(prev) = self.cur {
            let same = matches!((self.cur_res, res), (Some(a), Some(b)) if a == b);
            if same
                && prev.page.checked_add(prev.pages) == Some(page)
                && prev.pages.checked_add(pages).and_then(|p| (p as usize).checked_mul(PAGE)).is_some()
            {
                self.cur = Some(Run { page: prev.page, pages: prev.pages + pages });
                return;
            }
            self.runs.push(prev);
        }
        self.cur = Some(Run { page, pages });
        self.cur_res = res;
    }

    fn finish(mut self) -> Vec<Run> {
        if let Some(last) = self.cur {
            self.runs.push(last);
        }
        self.runs
    }
}

pub(super) fn runs_of(
    base: usize,
    items: &mut [Pending],
    single: bool,
    mut region_of: impl FnMut(usize) -> Option<(usize, usize)>,
) -> Vec<Run> {
    if items.is_empty() {
        return Vec::new();
    }
    items.sort_unstable_by_key(|item| item.page);
    let mut acc = Runs::with_capacity(items.len());
    if single {
        for item in items.iter() {
            acc.push(item.page, item.committed, Some(base));
        }
        return acc.finish();
    }
    let addr_of = |page: u32| (page as usize).checked_mul(PAGE).and_then(|off| base.checked_add(off));
    for item in items.iter() {
        if item.committed == 0 {
            continue;
        }
        let Some((end_page, end_addr)) =
            item.page.checked_add(item.committed).and_then(|end| Some((end, addr_of(end)?)))
        else {
            acc.push(item.page, item.committed, None);
            continue;
        };
        let mut cursor = item.page;
        while cursor < end_page {
            let Some(at) = addr_of(cursor) else {
                acc.push(cursor, 1, None);
                cursor += 1;
                continue;
            };
            let Some((alloc_base, mut region_end)) = region_of(at).filter(|&(_, end)| end > at) else {
                acc.push(cursor, 1, None);
                cursor += 1;
                continue;
            };
            while region_end < end_addr {
                let Some((next_base, next_end)) = region_of(region_end) else { break };
                if next_base != alloc_base || next_end <= region_end {
                    break;
                }
                region_end = next_end;
            }
            let pages = u32::try_from(region_end.min(end_addr).saturating_sub(at) / PAGE).unwrap_or(u32::MAX);
            if pages == 0 {
                acc.push(cursor, 1, None);
                cursor += 1;
            } else {
                let n = pages.min(end_page - cursor);
                acc.push(cursor, n, Some(alloc_base));
                cursor += n;
            }
        }
    }
    acc.finish()
}

fn query(addr: usize) -> Option<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION> {
    use windows_sys::Win32::System::Memory::{MEM_FREE, MEMORY_BASIC_INFORMATION, VirtualQuery};
    let mut mbi = std::mem::MaybeUninit::<MEMORY_BASIC_INFORMATION>::uninit();
    let size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>();
    if unsafe { VirtualQuery(addr as *const _, mbi.as_mut_ptr(), size) } < size {
        return None;
    }
    let mbi = unsafe { mbi.assume_init() };
    if mbi.State == MEM_FREE || mbi.AllocationBase.is_null() || mbi.RegionSize == 0 {
        return None;
    }
    Some(mbi)
}

pub(crate) fn region_of(addr: usize) -> Option<(usize, usize)> {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Memory::{MemoryRegionInfo, WIN32_MEMORY_REGION_INFORMATION};
    type Ask = unsafe extern "system" fn(HANDLE, *const c_void, i32, *mut c_void, usize, *mut usize) -> i32;
    static ASK: OnceLock<Option<Ask>> = OnceLock::new();
    let ask = *ASK.get_or_init(|| {
        let found = unsafe { crate::platform::proc_address("kernelbase.dll", c"QueryVirtualMemoryInformation") };
        found.map(|at| unsafe { std::mem::transmute::<*const c_void, Ask>(at) })
    });
    let Some(ask) = ask else {
        return query(addr).map(|m| (m.AllocationBase as usize, (m.BaseAddress as usize).saturating_add(m.RegionSize)));
    };
    let (mut region, mut told) = (WIN32_MEMORY_REGION_INFORMATION::default(), 0);
    let (me, len) = (unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() }, size_of_val(&region));
    let known = unsafe { ask(me, addr as *const c_void, MemoryRegionInfo, (&raw mut region).cast(), len, &mut told) } != 0;
    let base = region.AllocationBase as usize;
    (known && base != 0).then(|| (base, base.saturating_add(region.RegionSize)))
}

pub(super) fn single_reservation(base: usize, len: usize) -> bool {
    let Some(end) = base.checked_add(len).filter(|_| len != 0) else {
        return false;
    };
    let mut expected = None;
    let mut cursor = base;
    while cursor < end {
        let Some((alloc_base, next)) = region_of(cursor) else {
            return false;
        };
        if *expected.get_or_insert(alloc_base) != alloc_base || next <= cursor {
            return false;
        }
        cursor = next;
    }
    true
}

pub(super) fn said() -> String {
    let mb = |b: &AtomicU64| b.load(Relaxed) as f64 / (1 << 20) as f64;
    format!(
        "; warm blocks {:.1} MB of a pool of {:.1} MB, pages kept past their chunk {:.1} MB (hits {}, misses {}, \
         evicted {} since the start); warm blocks the thread that took them had to commit further {} ({:.1} MB, \
         {:.1} ms since the start)",
        mb(&BYTES),
        mb(&LAST_CAP),
        mb(&TAIL_BYTES),
        HITS.load(Relaxed),
        MISSES.load(Relaxed),
        EVICTED.load(Relaxed),
        GROWN[0].load(Relaxed),
        mb(&GROWN[1]),
        GROWN[2].load(Relaxed) as f64 / 1e6,
    )
}

#[cfg(test)]
mod warm_tests {
    use super::*;

    #[test]
    fn cap_follows_headroom() {
        assert_eq!(cap_for_headroom(None), CAP_NORMAL);
        assert_eq!(cap_for_headroom(Some(8 << 30)), CAP_NORMAL);
        assert_eq!(cap_for_headroom(Some(5 << 30)), CAP_LOW);
        assert_eq!(cap_for_headroom(Some(2 << 30)), CAP_TIGHT);
        assert_eq!(cap_for_headroom(Some(1 << 30)), CAP_CRITICAL);
    }

    #[test]
    fn pool_takes_exact_then_newest_and_evicts_oldest() {
        let mut pool = Pool::new();
        assert!(pool.push(0, 2, 3));
        assert!(pool.push(4, 2, 4));
        assert!(pool.push(8, 2, 3));
        assert_eq!(pool.pop_for(2, 4, false), Some((4, 4)));
        assert_eq!(pool.pop_for(2, 1, false), Some((8, 3)));
        let mut pending = Vec::new();
        assert!(pool.evict_oldest(&mut pending));
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].page, 0);
        assert!(pool.is_empty());
        assert_eq!(pool.bytes(), 0);
    }

    #[test]
    fn the_shortest_block_that_covers_is_taken_then_the_longest() {
        let mut pool = Pool::new();
        for (page, committed) in [(0, 7), (8, 6), (16, 3), (24, 6), (32, 2)] {
            assert!(pool.push(page, 3, committed));
        }
        assert_eq!(pool.pop_for(3, 5, true), Some((24, 6)));
        assert_eq!(pool.pop_for(3, 5, true), Some((8, 6)));
        assert_eq!(pool.pop_for(3, 5, true), Some((0, 7)));
        assert_eq!(pool.pop_for(3, 5, true), Some((16, 3)));
        assert_eq!(pool.pop_for(3, 2, true), Some((32, 2)));
        assert_eq!(pool.pop_for(3, 5, true), None);
    }

    #[test]
    fn only_the_newest_blocks_of_a_size_are_looked_at_for_a_fit() {
        let mut pool = Pool::new();
        assert!(pool.push(0, 3, 6));
        for i in 1..=FIT_AMONG as u32 {
            assert!(pool.push(i * 8, 3, 8));
        }
        assert_eq!(pool.pop_for(3, 5, true), Some((FIT_AMONG as u32 * 8, 8)));
        assert_eq!(pool.pop_for(3, 5, true), Some((0, 6)));
    }

    fn pc(total_gb: u64, margin_gb: u64, available_gb: u64) -> Room {
        Room {
            margin_mb: margin_gb << 10,
            available_mb: available_gb << 10,
            total_mb: total_gb << 10,
            committed_mb: 0,
            limit_mb: 0,
            job_limit_mb: 0,
        }
    }

    #[test]
    fn a_pc_of_16_gb_keeps_at_most_192_mb_and_less_when_its_margin_is_short() {
        const MB: u64 = 1 << 20;
        for (margin, pool) in [(40, 192), (12, 192), (8, 192), (5, 128), (2, 64), (1, 0)] {
            let room = pc(16, margin, 9);
            for keeps in [true, false] {
                assert_eq!(cap_for(keeps, true, CAP_KEPT_MOST, room), pool * MB, "{margin}");
                let off = cap_for(keeps, false, CAP_KEPT_MOST, room);
                assert_eq!(off, cap_for_headroom(Some(margin << 30)), "{margin}, switched off");
            }
        }
        assert_eq!(cap_for(true, false, CAP_KEPT_MOST, Room::UNKNOWN), CAP_NORMAL);
        assert!(!small_pc(&Room::UNKNOWN) && !small_pc(&pc(32, 40, 9)));
    }

    #[test]
    fn asked_for_more_the_pool_takes_a_quarter_of_what_both_margins_spare() {
        const MB: u64 = 1 << 20;
        for (margin, available, pool) in
            [(40, 8, 512), (8, 40, 512), (40, 10, 1024), (10, 40, 1024), (13, 17, 1792), (60, 50, 2048), (5, 50, 128)]
        {
            let cap = cap_for(true, false, CAP_KEPT_MOST, pc(64, margin, available));
            assert_eq!(cap, pool * MB, "{margin} {available}");
        }
        assert_eq!(cap_for(false, false, CAP_KEPT_MOST, pc(64, 60, 50)), CAP_NORMAL);
    }

    #[test]
    fn unasked_the_pool_stays_within_512_mb_however_much_the_pc_has_to_spare() {
        for (total, margin, available) in [(32, 20, 20), (64, 28, 17), (64, 60, 50), (128, 200, 110)] {
            let cap = cap_for(true, false, most_asked(None), pc(total, margin, available));
            assert_eq!(cap, CAP_NORMAL, "{total} {margin} {available}");
        }
        assert_eq!(cap_for(true, false, most_asked(None), pc(64, 5, 50)), CAP_LOW);
    }

    #[test]
    fn the_pool_asked_for_lies_between_512_mb_and_2_gb() {
        const MB: u64 = 1 << 20;
        for (asked, most) in [("1024", 1024), (" 700 ", 700), ("0", 512), ("9999999", 2048), ("much", 512), ("", 512)] {
            assert_eq!(most_asked(Some(asked)), most * MB, "{asked}");
        }
        assert_eq!(most_asked(None), CAP_NORMAL);
    }

    #[test]
    fn kept_pages_are_bounded_only_while_the_margin_is_short() {
        assert_eq!(tails_most(CAP_NORMAL, false), u64::MAX);
        assert_eq!(tails_most(CAP_SMALL_PC, false), u64::MAX);
        assert_eq!(tails_most(CAP_KEPT_MOST, false), u64::MAX);
        for back in [false, true] {
            assert_eq!(tails_most(CAP_LOW, back), 32 << 20);
            assert_eq!(tails_most(CAP_CRITICAL, back), 0);
        }
    }

    #[test]
    fn given_back_they_are_a_quarter_of_the_pool() {
        assert_eq!(tails_most(CAP_SMALL_PC, true), 48 << 20);
        assert_eq!(tails_most(CAP_NORMAL, true), 128 << 20);
    }

    #[test]
    fn a_full_arena_loses_the_window_that_commits_least() {
        let mut pool = Pool::new();
        for (page, order, committed) in [(0, 1, 2), (2, 1, 2), (4, 0, 1), (6, 1, 1), (8, 1, 2), (12, 2, 1)] {
            assert!(pool.push(page, order, committed));
        }
        let free = |at: u32| [0, 1, 0, 0][at as usize / 4];
        assert_eq!(pool.window_for(2, free), Some(12));
        let mut pending = Vec::new();
        pool.evict_window(12, 2, &mut pending);
        assert_eq!(pending.iter().map(|p| (p.page, p.order, p.committed)).collect::<Vec<_>>(), [(12, Some(2), 1)]);
        assert_eq!(pool.window_for(2, free), Some(4));
        pending.clear();
        pool.evict_window(4, 2, &mut pending);
        assert_eq!(pending.iter().map(|p| p.page).collect::<Vec<_>>(), [4, 6]);
        assert_eq!(pool.bytes(), 6 * PAGE as u64);
        assert_eq!(pool.window_for(2, free), Some(0));
        assert_eq!(pool.window_for(3, |_| 0), None);
    }

    #[test]
    fn runs_merge_adjacent_items_in_one_reservation() {
        let mut items = vec![
            Pending { page: 4, order: Some(2), committed: 4 },
            Pending { page: 0, order: Some(2), committed: 4 },
            Pending { page: 9, order: None, committed: 2 },
        ];
        let runs = runs_of(0x1000_0000, &mut items, true, |_| unreachable!());
        assert_eq!(runs, vec![Run { page: 0, pages: 8 }, Run { page: 9, pages: 2 }]);
    }

    #[test]
    fn runs_split_at_reservation_boundaries() {
        let base = 0x1000_0000usize;
        let boundary = base + 6 * PAGE;
        let region = |at: usize| Some(if at < boundary { (base, boundary) } else { (boundary, base + 64 * PAGE) });
        let mut items = vec![Pending { page: 0, order: Some(3), committed: 8 }];
        let runs = runs_of(base, &mut items, false, region);
        assert_eq!(runs, vec![Run { page: 0, pages: 6 }, Run { page: 6, pages: 2 }]);
    }
}
