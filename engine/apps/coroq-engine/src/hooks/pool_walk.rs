// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod lock;
mod renewal;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use coroq_game::free_list::{self, Direction, FreeListSites, NODE_BYTES, Node, SIZE_AT, Walk};

static FROM_HEAD: AtomicUsize = AtomicUsize::new(0);
static FROM_TAIL: AtomicUsize = AtomicUsize::new(0);
static FREE: AtomicUsize = AtomicUsize::new(0);

static SITES: OnceLock<(FreeListSites, usize)> = OnceLock::new();

static GUARD: AtomicBool = AtomicBool::new(true);
static REALLOC_FREE: AtomicBool = AtomicBool::new(true);

static REFUSED: AtomicU64 = AtomicU64::new(0);
static LINKED: AtomicU64 = AtomicU64::new(0);

const NO_LINK: u16 = 0xFFFF;

const REFUSED_SAID: u64 = 16;
const REFUSED_PER_LINE: u64 = 1024;

type Fit = extern "system" fn(usize, usize) -> usize;

unsafe fn load<T: Copy>(address: usize) -> T {
    unsafe { (address as *const T).read_unaligned() }
}

unsafe fn global<T: Copy>(address: usize) -> T {
    unsafe { (address as *const T).read_volatile() }
}

struct Stop {
    walk: Walk,
    head: u16,
    sentinel: u16,
    count: u32,
    blocks: u32,
}

unsafe fn refused(
    s: &FreeListSites,
    image: usize,
    direction: Direction,
    size: u32,
) -> Option<Stop> {
    unsafe {
        let nodes: usize = global(image + s.nodes);
        if nodes == 0 {
            return None;
        }
        let count: u32 = global(image + s.count);
        let head: u16 = global(image + s.head);
        let sentinel: u16 = global(image + s.sentinel);
        let node = |i: u16| {
            let at = nodes + usize::from(i) * NODE_BYTES;
            Node {
                links: load(at),
                size: load(at + SIZE_AT),
            }
        };
        let walk = free_list::walk(head, sentinel, count, size, direction, node);
        if let Walk::Ends(_) = walk {
            return None;
        }
        Some(Stop {
            walk,
            head,
            sentinel,
            count,
            blocks: global(image + s.blocks),
        })
    }
}

fn said(stop: &Stop, direction: Direction, size: u32) {
    let n = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
    if n > REFUSED_SAID && !n.is_multiple_of(REFUSED_PER_LINE) {
        return;
    }
    let side = match direction {
        Direction::FromHead => "from the head",
        Direction::FromTail => "from the sentinel",
    };
    let end_past = stop.sentinel > 0x7FFF || stop.head > 0x7FFF;
    let why = match stop.walk {
        Walk::Outside { from, link } => {
            format!("would never end: node {from:#x} links to node {link:#x}, outside the array")
        }
        Walk::Endless { steps, last } if end_past => format!(
            "would never end: no block large enough and no end after {steps} nodes, the last {last:#x}; \
             an end node past 0x7fff, which the title's comparison never sees"
        ),
        Walk::Endless { steps, last } => format!(
            "would never end: no block large enough and no end after {steps} nodes, the last {last:#x}; \
             a cycle in the list"
        ),
        Walk::Broken { node, link } => format!(
            "found node {node:#x}, whose link {link:#x} it would write through outside the array: a \
             block already taken out of the list, still reached from a neighbour"
        ),
        Walk::Ends(_) => return,
    };
    tracing::warn!(
        "pool walk: the title's walk {side} of a pool's free blocks for a block of {size} {why} (head \
         {:#x}, sentinel {:#x}, {} nodes, {} blocks): the allocation is refused, as for a full pool \
         (refusal {n}; COROQ_POOL_WALK_GUARD=0 leaves it as it was)",
        stop.head,
        stop.sentinel,
        stop.count,
        stop.blocks,
    );
}

pub(crate) fn switch_on(value: Option<&str>, default: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes") => true,
        Some("" | "0" | "off" | "false" | "no") => false,
        _ => default,
    }
}

unsafe fn still_linked(s: &FreeListSites, image: usize, owner: u16) -> Option<Node> {
    unsafe {
        let nodes: usize = global(image + s.nodes);
        let count: u32 = global(image + s.count);
        if nodes == 0 || u32::from(owner) >= count {
            return None;
        }
        let at = nodes + usize::from(owner) * NODE_BYTES;
        let node = Node {
            links: load(at),
            size: load(at + SIZE_AT),
        };
        (node.size != 0 || node.links != [NO_LINK; 4]).then_some(node)
    }
}

fn free_original(owner: usize) -> usize {
    let original: extern "system" fn(usize) -> usize = unsafe { std::mem::transmute(FREE.load(Ordering::Acquire)) };
    original(owner)
}

fn linked_said(owner: u16, node: &Node, size: usize, freed: bool) {
    let n = LINKED.fetch_add(1, Ordering::Relaxed) + 1;
    if n > REFUSED_SAID && !n.is_power_of_two() {
        return;
    }
    let then = if freed {
        "it is freed first (COROQ_VEH_REALLOC_FREE)"
    } else {
        "linking it again breaks the pool's lists (COROQ_VEH_REALLOC_FREE=1 frees it first)"
    };
    tracing::warn!(
        "pool walk: an alloc of {size} for owner node {owner:#x} that is still linked (links {:x?}, size {}), \
         never freed ({n} this run): {then}",
        node.links,
        node.size,
    );
}

fn fit(direction: Direction, original: &AtomicUsize, node: usize, size: usize) -> usize {
    lock::held(|| {
        let original: Fit = unsafe { std::mem::transmute(original.load(Ordering::Acquire)) };
        let asked = size as u32;
        let Some((s, image)) = SITES.get() else {
            return original(node, size);
        };
        if let Some(linked) = unsafe { still_linked(s, *image, node as u16) } {
            let realloc_free = REALLOC_FREE.load(Ordering::Relaxed);
            linked_said(node as u16, &linked, size, realloc_free);
            if realloc_free {
                free_original(node);
            }
        }
        if GUARD.load(Ordering::Relaxed)
            && let Some(stop) = unsafe { refused(s, *image, direction, asked) }
        {
            said(&stop, direction, asked);
            return 0;
        }
        original(node, size)
    })
}

extern "system" fn fit_from_head(node: usize, size: usize) -> usize {
    fit(Direction::FromHead, &FROM_HEAD, node, size)
}

extern "system" fn fit_from_tail(node: usize, size: usize) -> usize {
    fit(Direction::FromTail, &FROM_TAIL, node, size)
}

extern "system" fn freed(owner: usize) -> usize {
    lock::held(|| free_original(owner))
}

fn wanted(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_none_or(|v| v != "0")
}

pub fn install(blake3_hex: &str, base: usize) {
    const WITHOUT: &str = "a broken list of free blocks spins a task worker until the title's watchdog stops the game";
    let guard = wanted(std::env::var_os("COROQ_POOL_WALK_GUARD").as_deref());
    let realloc_free = switch_on(std::env::var("COROQ_VEH_REALLOC_FREE").ok().as_deref(), guard);
    GUARD.store(guard, Ordering::Relaxed);
    REALLOC_FREE.store(realloc_free, Ordering::Relaxed);
    if !guard {
        tracing::info!(
            "hook: the pool's free block walks left as they were (COROQ_POOL_WALK_GUARD=0): {WITHOUT}"
        );
    }
    if !guard && !realloc_free {
        return;
    }
    let Some(s) = free_list::sites(blake3_hex) else {
        tracing::warn!("hook: none for this build (the pool's free block walks): {WITHOUT}");
        return;
    };
    let _ = SITES.set((s, base));
    let lock = lock::enabled();
    let free = s.free;
    match unsafe { coroq_loader::detour(base + free.rva, free.entry, free.rip_relative, freed as *const () as usize, &FREE) } {
        Ok(()) => tracing::debug!("hook: the pool's free at title+{:#x} (run under the pool's lock)", free.rva),
        Err(e) => {
            FREE.store(base + free.rva, Ordering::Release);
            tracing::warn!("hook: the pool's free at title+{:#x} not placed: {e}; it runs outside the pool's lock", free.rva);
        }
    }
    for (f, hook, original) in [
        (s.from_head, fit_from_head as *const () as usize, &FROM_HEAD),
        (s.from_tail, fit_from_tail as *const () as usize, &FROM_TAIL),
    ] {
        match unsafe {
            coroq_loader::detour(base + f.rva, f.entry, f.rip_relative, hook, original)
        } {
            Ok(()) => tracing::debug!(
                "hook: a pool's free block walk at title+{:#x} (bounded by its node count, COROQ_POOL_WALK_GUARD=0 off)",
                f.rva
            ),
            Err(e) => tracing::warn!(
                "hook: a pool's free block walk at title+{:#x} not placed: {e}; {WITHOUT}",
                f.rva
            ),
        }
    }
    renewal::install(blake3_hex, base, lock, guard);
    tracing::info!(
        "pool walk: walks bounded {guard}, allocs and frees one at a time {lock} (COROQ_VEH_LOCK), an alloc for a \
         still-linked owner node frees it first {realloc_free} (COROQ_VEH_REALLOC_FREE)"
    );
}
