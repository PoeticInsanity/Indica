// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use coroq_game::subrender::{Act, By, ElementFill, RecordingThreadPatch, ThreadTable};

mod phases;
mod side_tables;
mod slots;

pub(super) use phases::{before_fill, first_bind, table_locked};

const BUILT: usize = 5;
const UNASKED: usize = 8;
const MOST: usize = BUILT + side_tables::ADDED;
const CONTEXTS: usize = 12;
const _: () = assert!(1 + MOST <= CONTEXTS);

struct ThreadLayout {
    table: &'static RecordingThreadPatch,
    base: usize,
    homes: Vec<usize>,
    added: &'static [u8],
}

static THREAD_LAYOUT: OnceLock<ThreadLayout> = OnceLock::new();

fn entry_index(by: By, k: usize, index: u8) -> usize {
    match by {
        By::Slot => index as usize + 1,
        By::Worker => index as usize,
        By::Thread | By::Rank => BUILT + k,
    }
}

fn entry_counts(by: By, highest: u8) -> (usize, usize) {
    match by {
        By::Slot => (BUILT + 1, highest as usize + 2),
        By::Worker => (BUILT, highest as usize + 1),
        By::Thread | By::Rank => (BUILT, 16),
    }
}

fn relocated_size(t: &ThreadTable, highest: u8) -> usize {
    let (built, all) = entry_counts(t.by, highest);
    t.len - built * t.stride + all * t.stride
}

impl ThreadLayout {
    fn for_each_extra_entry(&self, i: usize, mut each: impl FnMut(usize, usize)) {
        let t = &self.table.tables[i];
        let (built, _) = entry_counts(t.by, 0);
        for &row in t.rows {
            let first = self.homes[i] + row;
            for (k, &index) in self.added.iter().enumerate() {
                each(first + entry_index(t.by, k, index) * t.stride, first + (built - 1) * t.stride);
            }
        }
    }
}

extern "C" fn find_slot_cell(entry: usize, slot: usize, kind: usize) -> *const AtomicU64 {
    let cells = side_tables::slot_cells(entry);
    &cells[((slot - BUILT) * 2 + kind).min(cells.len() - 1)]
}

fn clear_slot_cells(entry: usize, _: usize) {
    for cell in side_tables::made_slot_cells(entry).into_iter().flatten() {
        cell.store(0, Ordering::Relaxed);
    }
}

extern "C" fn copy_depth_view(row: usize, scaled: usize, index: usize) -> usize {
    let view = side_tables::depth_view((row, scaled >> 4, index));
    unsafe {
        let first = *((*(row as *const usize) + index * 8) as *const usize);
        std::ptr::copy_nonoverlapping(first as *const u8, view as *mut u8, 32);
    }
    view
}

unsafe extern "C" {
    fn coroq_shadow_view_r12();
    fn coroq_shadow_view_r15();
    fn coroq_track_load_first();
    fn coroq_track_store_first();
    fn coroq_track_clear_second();
    fn coroq_track_load_second();
    fn coroq_track_store_second();
    fn coroq_track_clear_first();
}

std::arch::global_asm!(
    "
    .globl coroq_track_cell
coroq_track_cell:
    pushfq
    push rbp
    mov rbp, rsp
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    lea rsp, [rsp - 0x80]
    and rsp, -16
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    movups [rsp + 0x60], xmm4
    movups [rsp + 0x70], xmm5
    mov rcx, [rbp + 40]
    mov rdx, [rbp + 32]
    mov r8, [rbp + 24]
    call {cell}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    movups xmm4, [rsp + 0x60]
    movups xmm5, [rsp + 0x70]
    lea rsp, [rbp - 48]
    pop r11
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rcx
    pop rbp
    popfq
    ret

    .globl coroq_shadow_view
coroq_shadow_view:
    pushfq
    push rbp
    mov rbp, rsp
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    lea rsp, [rsp - 0x80]
    and rsp, -16
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    movups [rsp + 0x60], xmm4
    movups [rsp + 0x70], xmm5
    mov rcx, [rbp + 40]
    mov rdx, [rbp + 32]
    mov r8, [rbp + 24]
    call {view}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    movups xmm4, [rsp + 0x60]
    movups xmm5, [rsp + 0x70]
    lea rsp, [rbp - 48]
    pop r11
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rcx
    pop rbp
    popfq
    ret

    .globl coroq_shadow_view_r12
coroq_shadow_view_r12:
    pushfq
    cmp eax, 80
    jae 1f
    mov rax, [rax + rdx]
    mov r12, [rax + rcx*8]
    popfq
    ret
1:  push rdx
    push rax
    push rcx
    call coroq_shadow_view
    lea rsp, [rsp + 24]
    mov r12, rax
    popfq
    ret

    .globl coroq_shadow_view_r15
coroq_shadow_view_r15:
    pushfq
    cmp eax, 80
    jae 1f
    mov rax, [rax + rdx]
    mov r15, [rax + rcx*8]
    popfq
    ret
1:  push rdx
    push rax
    push rcx
    call coroq_shadow_view
    lea rsp, [rsp + 24]
    mov r15, rax
    popfq
    ret

    .globl coroq_track_load_first
coroq_track_load_first:
    cmp edi, 5
    jae 1f
    mov r12, [r13 + rdi*8]
    ret
1:  push rax
    push r13
    push rdi
    push 0
    call coroq_track_cell
    lea rsp, [rsp + 24]
    mov r12, [rax]
    pop rax
    ret

    .globl coroq_track_store_first
coroq_track_store_first:
    cmp edi, 5
    jae 1f
    mov [r13 + rdi*8], r12
    ret
1:  push rax
    push r13
    push rdi
    push 0
    call coroq_track_cell
    lea rsp, [rsp + 24]
    mov [rax], r12
    pop rax
    ret

    .globl coroq_track_clear_second
coroq_track_clear_second:
    pushfq
    cmp edi, 5
    jae 1f
    mov qword ptr [r13 + rdi*8 + 0x28], 0
    popfq
    ret
1:  push rax
    push r13
    push rdi
    push 1
    call coroq_track_cell
    lea rsp, [rsp + 24]
    mov qword ptr [rax], 0
    pop rax
    popfq
    ret

    .globl coroq_track_load_second
coroq_track_load_second:
    cmp r12d, 5
    jae 1f
    mov rbx, [r14 + r12*8 + 0x28]
    ret
1:  push rax
    push r14
    push r12
    push 1
    call coroq_track_cell
    lea rsp, [rsp + 24]
    mov rbx, [rax]
    pop rax
    ret

    .globl coroq_track_store_second
coroq_track_store_second:
    cmp r12d, 5
    jae 1f
    mov [r14 + r12*8 + 0x28], rbx
    ret
1:  push rax
    push r14
    push r12
    push 1
    call coroq_track_cell
    lea rsp, [rsp + 24]
    mov [rax], rbx
    pop rax
    ret

    .globl coroq_track_clear_first
coroq_track_clear_first:
    pushfq
    cmp r12d, 5
    jae 1f
    mov qword ptr [r14 + r12*8], 0
    popfq
    ret
1:  push rax
    push r14
    push r12
    push 0
    call coroq_track_cell
    lea rsp, [rsp + 24]
    mov qword ptr [rax], 0
    pop rax
    popfq
    ret
    ",
    cell = sym find_slot_cell,
    view = sym copy_depth_view,
);

static RENDER_PHASES_ENTRY: AtomicUsize = AtomicUsize::new(0);

extern "system" fn ready_extra_threads(list: usize, b: usize, c: usize, d: usize) -> u64 {
    static READY_ONCE: std::sync::Once = std::sync::Once::new();
    READY_ONCE.call_once(|| {
        let Some(live) = THREAD_LAYOUT.get() else { return };
        let s = live.table;
        for (i, t) in s.tables.iter().enumerate() {
            if t.fill == ElementFill::Copy {
                live.for_each_extra_entry(i, |element, last| unsafe {
                    std::ptr::copy_nonoverlapping(last as *const u8, element as *mut u8, t.stride);
                    for &at in t.fix {
                        let pointer = (element + at) as *mut usize;
                        if let Some(inside) = pointer.read().checked_sub(last).filter(|&inside| inside < t.stride) {
                            pointer.write(element + inside);
                        }
                    }
                });
            }
        }
        let create: extern "system" fn(u32) -> usize = unsafe { std::mem::transmute(live.base + s.semaphore_create) };
        live.for_each_extra_entry(s.wait_semaphores, |element, _| unsafe { (element as *mut usize).write(create(0)) });
        coroq_loader::replay_for(live.added);
    });
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(RENDER_PHASES_ENTRY.load(Ordering::Acquire)) };
    coroq_hle::diag::frame_chain::phases_begin();
    phases::before_phases(list);
    coroq_hle::platform::thread_policy::phase::run_phases_enter();
    phases::render_seat::settle();
    super::world_loader::picture();
    super::frame_pages::more::picture();
    let result = original(list, b, c, d);
    coroq_hle::platform::thread_policy::phase::run_phases_exit();
    phases::after_phases();
    coroq_hle::diag::frame_chain::phases_end();
    result
}

fn detour_phases_start(s: &RecordingThreadPatch, base: usize) -> bool {
    let rva = s.run_phases;
    let Some(end) = unsafe { coroq_loader::function_ends(base, &[rva as u32]) }[0] else {
        tracing::warn!("render phases: no function at title+{rva:#x}");
        return false;
    };
    let hook = ready_extra_threads as *const () as usize;
    let (start, end) = (base + rva, base + end as usize);
    match unsafe { coroq_loader::detour_found(start, end, hook, &RENDER_PHASES_ENTRY) } {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("render phases: title+{rva:#x} not detoured: {e}");
            false
        }
    }
}

static RESET_ENTRY: AtomicUsize = AtomicUsize::new(0);

extern "system" fn reset(a: usize, b: usize, c: usize, d: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(RESET_ENTRY.load(Ordering::Acquire)) };
    let result = original(a, b, c, d);
    if let Some(live) = THREAD_LAYOUT.get() {
        let i = live.table.reset.1;
        let stride = live.table.tables[i].stride;
        live.for_each_extra_entry(i, |element, _| unsafe { std::ptr::write_bytes(element as *mut u8, 0xFF, stride) });
    }
    result
}

fn fill_extra_entries(first: usize, k: usize) {
    let Some(live) = THREAD_LAYOUT.get() else { return };
    let built = &live.table.built[k];
    let (count, _) = entry_counts(built.by, 0);
    let rel = i32::from_le_bytes([built.call.bytes[1], built.call.bytes[2], built.call.bytes[3], built.call.bytes[4]]);
    let callee = (live.base + built.call.rva + 5).wrapping_add_signed(rel as isize);
    for &row in built.rows {
        let last = first.wrapping_add_signed(row);
        for (k, &index) in live.added.iter().enumerate() {
            let added = match built.into {
                Some(table) => live.homes[table] + entry_index(built.by, k, index) * built.stride,
                None => last + (entry_index(built.by, k, index) - (count - 1)) * built.stride,
            };
            unsafe {
                match built.act {
                    Act::Call => {
                        let call: extern "system" fn(usize) -> usize = std::mem::transmute(callee);
                        call(added);
                    }
                    Act::Copy => std::ptr::copy_nonoverlapping(last as *const u8, added as *mut u8, built.stride),
                }
            }
        }
    }
}

static VIEWPORT_MAKER_ENTRY: AtomicUsize = AtomicUsize::new(0);
static VIEWPORT_REFRESH_ENTRY: AtomicUsize = AtomicUsize::new(0);

fn copy_extra_viewports() {
    let Some(live) = THREAD_LAYOUT.get() else { return };
    let v = &live.table.slot_viewports;
    let table = live.homes[v.table] as *mut usize;
    unsafe {
        let last = table.add(BUILT + 1).read();
        if last == 0 {
            return;
        }
        let allocate: extern "system" fn(usize) -> usize = std::mem::transmute(live.base + v.allocate);
        for &index in live.added {
            for entry in [index as usize + 1, index as usize + 2] {
                let mut viewport = table.add(entry).read();
                if viewport == 0 {
                    viewport = allocate(v.size);
                    if viewport == 0 {
                        continue;
                    }
                }
                std::ptr::copy_nonoverlapping(last as *const u8, viewport as *mut u8, v.size);
                table.add(entry).write(viewport);
            }
        }
    }
}

extern "system" fn fill_viewports_after_make(a: usize, b: usize, c: usize, d: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(VIEWPORT_MAKER_ENTRY.load(Ordering::Acquire)) };
    let result = original(a, b, c, d);
    copy_extra_viewports();
    result
}

extern "system" fn fill_viewports_after_refresh(a: usize, b: usize, c: usize, d: usize) -> u64 {
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(VIEWPORT_REFRESH_ENTRY.load(Ordering::Acquire)) };
    let result = original(a, b, c, d);
    copy_extra_viewports();
    result
}

fn layout_particle_arrays(s: &RecordingThreadPatch) -> ([(usize, usize, u8); 3], usize) {
    let all = *s.added.iter().max().unwrap_or(&0) as usize + 1;
    let mut at = s.particles.size;
    let arrays = s.particles.arrays.map(|(_, stride, fill)| {
        let array = (at, all * stride, fill);
        at += (all * stride).next_multiple_of(8);
        array
    });
    (arrays, at.next_multiple_of(16))
}

static PARTICLE_MAKER_ENTRY: AtomicUsize = AtomicUsize::new(0);

extern "system" fn fill_particle_arrays(this: usize, b: usize, c: usize, d: usize) -> usize {
    let original: extern "system" fn(usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(PARTICLE_MAKER_ENTRY.load(Ordering::Acquire)) };
    let result = original(this, b, c, d);
    if let Some(live) = THREAD_LAYOUT.get() {
        for (at, bytes, fill) in layout_particle_arrays(live.table).0 {
            unsafe { std::ptr::write_bytes((this + at) as *mut u8, fill, bytes) };
        }
    }
    result
}

fn measure_async_queue(s: &RecordingThreadPatch) -> usize {
    (s.async_queue.events_at + (*s.added.iter().max().unwrap_or(&0) as usize + 2) * 8).next_multiple_of(16)
}

extern "system" fn construct_async_queue(this: usize, b: usize, c: usize, d: usize) -> usize {
    let Some(live) = THREAD_LAYOUT.get() else { return 0 };
    let q = &live.table.async_queue;
    let rel = i32::from_le_bytes([q.construct.bytes[1], q.construct.bytes[2], q.construct.bytes[3], q.construct.bytes[4]]);
    let target = (live.base + q.construct.rva + 5).wrapping_add_signed(rel as isize);
    unsafe {
        let constructor: extern "system" fn(usize, usize, usize, usize) -> usize = std::mem::transmute(target);
        let result = constructor(this, b, c, d);
        let create: extern "system" fn() -> usize = std::mem::transmute(live.base + q.event_create);
        for slot in BUILT + 1..(measure_async_queue(live.table) - q.events_at) / 8 {
            ((this + q.events_at + slot * 8) as *mut usize).write(create());
        }
        result
    }
}

fn build_index_store_stub(s: &RecordingThreadPatch) -> Vec<u8> {
    let mut stub = s.index_store.old.to_vec();
    stub.extend([0x40, 0x80, 0xFE, BUILT as u8, 0x72, 0x04]);
    stub.extend([0x40, 0x80, 0xC6, s.added[0] - BUILT as u8]);
    stub.extend([0x40, 0x88, 0xB0]);
    stub.extend((s.index_at as u32).to_le_bytes());
    stub.push(0xC3);
    stub
}

fn build_tag_stub(s: &RecordingThreadPatch) -> Vec<u8> {
    let mut stub = s.tag_index.old.to_vec();
    stub.extend([0x41, 0x80, 0xFA, s.added[0], 0x72, 0x04]);
    stub.extend([0x41, 0x83, 0xEA, s.added[0] - BUILT as u8]);
    stub.push(0xC3);
    stub
}

fn for_processors(processors: usize, most: usize) -> usize {
    if most <= BUILT { most } else { (processors / 2).clamp(BUILT + 1, most) }
}

fn by_processors_on(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

fn unset_count(most: usize, by_processors: bool, processors: impl FnOnce() -> usize) -> usize {
    if by_processors { for_processors(processors(), most) } else { most }
}

fn by_topology(most: usize) -> Option<usize> {
    use coroq_hle::platform::thread_policy::{hybrid_topology, recommended_subrender_workers_for_topology};
    if std::env::var_os("COROQ_RECORDERS_BY_TOPOLOGY").is_none_or(|v| v != "1") {
        return None;
    }
    let logical = coroq_hle::platform::processors::usable();
    let hybrid = hybrid_topology();
    let n = most.min(recommended_subrender_workers_for_topology(logical, hybrid));
    tracing::info!(
        "recording threads: {n} for {logical} logical processors{} (COROQ_RECORDERS_BY_TOPOLOGY=1)",
        hybrid
            .filter(|t| t.is_hybrid)
            .map_or_else(String::new, |t| format!(", {} P-cores with {} processors", t.p_phys_cores, t.p_lps.len()))
    );
    Some(n)
}

fn unasked_thread_count(most: usize) -> Option<usize> {
    if let Some(n) = by_topology(most) {
        return (n > BUILT).then_some(n);
    }
    let switch = std::env::var("COROQ_RECORDERS_BY_PROCESSORS").ok();
    let on = by_processors_on(switch.as_deref());
    let mut seen = 0;
    let n = unset_count(most, on, || {
        seen = coroq_hle::platform::processors::usable();
        seen
    });
    if on {
        tracing::info!(
            "recording threads: {n} for {seen} logical processors (half of them, {} to {most}; \
             COROQ_RECORDERS_BY_PROCESSORS=0: {most})",
            BUILT + 1
        );
    }
    (n > BUILT).then_some(n)
}

fn asked_thread_count(text: &str, most: usize) -> Option<usize> {
    text.trim().parse().ok().filter(|n| (BUILT..=most).contains(n))
}

fn read_thread_count(most: usize) -> Option<usize> {
    let Ok(text) = std::env::var("COROQ_SUBRENDER_WORKERS") else {
        return unasked_thread_count(most.min(UNASKED));
    };
    let asked = asked_thread_count(&text, most);
    if asked.is_none() {
        tracing::warn!("recording threads: COROQ_SUBRENDER_WORKERS={text} is not {BUILT} to {most}; the title keeps its {BUILT}");
    }
    asked.filter(|&n| n > BUILT)
}

fn switched_off(old: &[u8]) -> Vec<u8> {
    let mut off = old.to_vec();
    if let Some(value) = off.last_mut() {
        *value = 0;
    }
    off
}

fn turn_async_compute_off(s: &RecordingThreadPatch, base: usize) -> Result<(), String> {
    let site = &s.async_compute;
    unsafe { coroq_loader::patch(base + site.rva, site.old, &switched_off(site.old)) }
        .map_err(|e| format!("async compute's switch at title+{:#x} not patched: {e}", site.rva))
}

const ASYNC_KINDS: &str = "COROQ_ASYNC_KINDS";

fn kinds_asked(text: &str) -> Option<u32> {
    let text = text.trim();
    u32::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).ok().filter(|&kinds| kinds != 0)
}

fn with_kinds(old: &[u8], asked: u32) -> Option<(u32, Vec<u8>)> {
    let &[0xB8, a, b, c, d, 0x89, ref rest @ ..] = old else {
        return None;
    };
    let kinds = u32::from_le_bytes([a, b, c, d]) | asked;
    Some((kinds, [&[0xB8][..], &kinds.to_le_bytes(), &[0x89], rest].concat()))
}

fn allow_async_kinds(s: &RecordingThreadPatch, base: usize, asked: u32) -> Result<u32, String> {
    let site = &s.async_kinds;
    let (kinds, new) = with_kinds(site.old, asked).ok_or("the kinds of asynchronous work start in another way in this build")?;
    unsafe { coroq_loader::patch(base + site.rva, site.old, &new) }
        .map_err(|e| format!("the kinds of asynchronous work at title+{:#x} not patched: {e}", site.rva))?;
    Ok(kinds)
}

fn follow_the_kinds_asked(s: &RecordingThreadPatch, base: usize) {
    let Ok(text) = std::env::var(ASYNC_KINDS) else {
        return;
    };
    let allowed = kinds_asked(&text)
        .ok_or_else(|| format!("{ASYNC_KINDS}={text} is no mask in hexadecimal"))
        .and_then(|asked| allow_async_kinds(s, base, asked));
    match allowed {
        Ok(kinds) => tracing::info!("recording threads: the title may put the kinds of work {kinds:#x} on its asynchronous queue ({ASYNC_KINDS})"),
        Err(e) => tracing::warn!("recording threads: {e}; the title keeps its own kinds"),
    }
}

fn follow_the_async_setting(s: &RecordingThreadPatch, base: usize) {
    if !coroq_hle::settings::async_compute_refused() {
        follow_the_kinds_asked(s, base);
        return;
    }
    match turn_async_compute_off(s, base) {
        Ok(()) => {
            coroq_hle::settings::hold_async_compute_off();
            tracing::info!("recording threads: the title's {BUILT}; async compute off, as the settings ask");
        }
        Err(e) => tracing::warn!("recording threads: {e}; the title keeps its async compute"),
    }
}

fn lend_async_contexts(s: &'static RecordingThreadPatch, base: usize, threads: usize) -> bool {
    use phases::lent::{self, Asked};
    let kinds = match Asked::by_the_switch() {
        Asked::Nothing => return false,
        Asked::All => None,
        Asked::Only(kinds) => Some(kinds),
    };
    let lent = lent::install(s, base, threads, kinds);
    if let Err(e) = &lent {
        tracing::warn!("recording threads: {e}; async compute stays off");
    }
    lent.is_ok()
}

fn tell_threads(threads: usize) {
    if std::env::var_os("COROQ_SUBRENDER_WORKERS").is_none() {
        coroq_hle::diag::in_use::chose("recording_threads", threads);
    }
}

pub fn recording_threads(blake3_hex: &str, base: usize) {
    tell_threads(BUILT);
    let Some(s) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.subrender) else {
        tracing::warn!("hook: none for this build (recording threads); the title keeps its {BUILT}");
        return;
    };
    let most = (BUILT + s.added.len().min(coroq_loader::MAX_ADDED)).min(MOST);
    let Some(threads) = read_thread_count(most) else {
        follow_the_async_setting(s, base);
        phases::install(&s.phases, base, BUILT, (blake3_hex, s.run_phases), || detour_phases_start(s, base));
        return;
    };
    let added = &s.added[..threads - BUILT];
    let Some(tls) = coroq_loader::title_tls_index() else {
        tracing::warn!("recording threads: the title's TLS index is not known; the title keeps its {BUILT}");
        return;
    };
    let _ = coroq_hle::record_lean::on(coroq_hle::record_lean::Piece::Subrender);
    let highest = *s.added.iter().max().unwrap_or(&0);

    let moved: Vec<coroq_loader::Moved> = s
        .tables
        .iter()
        .map(|t| coroq_loader::Moved { rva: t.rva as u32, len: t.len as u32, room: relocated_size(t, highest) as u32, sites: coroq_loader::Sites::Searched(t.sites), extra: t.extra, fields: t.fields, subtracting: &[] })
        .collect();
    let homes = match unsafe { coroq_loader::move_data(base, &moved) } {
        Ok(homes) => homes,
        Err(e) => {
            tracing::warn!("recording threads: the title's arrays not moved: {e}; the title keeps its {BUILT}");
            return;
        }
    };
    let sites: u32 = s.tables.iter().map(|t| t.sites).sum();
    tracing::debug!("hook: recording threads: {} arrays moved, {sites} instructions aimed at them", s.tables.len());
    let live = THREAD_LAYOUT.get_or_init(|| ThreadLayout { table: s, base, homes, added });
    for (i, t) in s.tables.iter().enumerate() {
        if t.fill == ElementFill::Ones {
            live.for_each_extra_entry(i, |element, _| unsafe { std::ptr::write_bytes(element as *mut u8, 0xFF, t.stride) });
        }
    }

    match apply_extra_threads(s, base, tls, threads) {
        Ok(replayed) => {
            tracing::info!("recording threads: {threads} (index bytes {added:?} for the added ones), {replayed} setters reach each");
            tell_threads(threads);
            phases::install(&s.phases, base, threads, (blake3_hex, s.run_phases), || true);
            if !lend_async_contexts(s, base, threads) {
                coroq_hle::settings::take_async_compute();
                tracing::info!("recording threads: async compute off");
            }
        }
        Err(e) => tracing::warn!("recording threads: {e}; the title keeps its {BUILT}"),
    }
}

pub fn room_in_phase_queue(blake3_hex: &str, base: usize) {
    if let Some(s) = coroq_game::hooks::find_build_hooks(blake3_hex).and_then(|h| h.subrender) {
        phases::room::install(&s.phases, base);
    }
}

fn apply_extra_threads(s: &'static RecordingThreadPatch, base: usize, tls: u32, threads: usize) -> Result<usize, String> {
    let patch = |what: &str, rva: usize, old: &[u8], new: &[u8]| unsafe {
        coroq_loader::patch(base + rva, old, new).map_err(|e| format!("{what} at title+{rva:#x} not patched: {e}"))
    };
    let ends = |starts: &[usize]| -> Result<Vec<(usize, usize)>, String> {
        let rvas: Vec<u32> = starts.iter().map(|&f| f as u32).collect();
        unsafe { coroq_loader::function_ends(base, &rvas) }
            .iter()
            .zip(starts)
            .map(|(end, &start)| end.map(|end| (base + start, base + end as usize)).ok_or(format!("title+{start:#x} is no function of the image")))
            .collect()
    };
    let detour = |what: &str, rva: usize, hook: usize, original: &AtomicUsize| -> Result<(), String> {
        let (start, end) = ends(&[rva])?[0];
        unsafe { coroq_loader::detour_found(start, end, hook, original) }.map_err(|e| format!("{what} at title+{rva:#x} not placed: {e}"))
    };
    let with_last = |site: &coroq_game::subrender::PatchedInstruction, last: &[u8]| -> Vec<u8> {
        let mut new = site.old.to_vec();
        let at = new.len() - last.len();
        new[at..].copy_from_slice(last);
        new
    };

    coroq_loader::replay_bytes(tls, s.flag_at, s.index_at);
    let dirty = THREAD_LAYOUT.get().map_or(0, |live| live.homes[s.dirty_words]);
    coroq_loader::replay_dirty(std::array::from_fn(|row| dirty + s.tables[s.dirty_words].rows[row]));
    let starts: Vec<usize> = s.replay.iter().map(|&(start, _)| start).collect();
    let functions: Vec<(usize, usize, u32)> = ends(&starts)?.iter().zip(s.replay).map(|(&(start, end), &(_, dirty))| (start, end, dirty)).collect();
    let failed = unsafe { coroq_loader::replay_install(&functions) };
    if let Some((at, e)) = failed.first() {
        return Err(format!("{} of {} setters not detoured, the first at {at:#x}: {e}", failed.len(), s.replay.len()));
    }

    let p = &s.particles;
    let (arrays, size) = layout_particle_arrays(s);
    patch("the particle manager's size", p.alloc.rva, p.alloc.old, &with_last(&p.alloc, &(size as u32).to_le_bytes()))?;
    patch("the particle manager's size", p.free.rva, p.free.old, &with_last(&p.free, &(size as u32).to_le_bytes()))?;
    detour("the particle manager's constructor", p.constructor, fill_particle_arrays as *const () as usize, &PARTICLE_MAKER_ENTRY)?;
    for &(rva, array) in p.uses {
        patch("a particle array's offset", rva, &(p.arrays[array].0 as u32).to_le_bytes(), &(arrays[array].0 as u32).to_le_bytes())?;
    }
    let q = &s.async_queue;
    let size = (measure_async_queue(s) as u32).to_le_bytes();
    patch("the async queue's size", q.alloc.rva, q.alloc.old, &with_last(&q.alloc, &size))?;
    patch("the async queue's size", q.free.rva, q.free.old, &with_last(&q.free, &size))?;
    unsafe { coroq_loader::call_site(base + q.construct.rva, &q.construct.bytes, construct_async_queue as *const () as usize) }
        .map_err(|e| format!("the async queue's constructor call not replaced: {e}"))?;
    for (k, b) in s.built.iter().enumerate() {
        unsafe { coroq_loader::call_after(base + b.call.rva, &b.call.bytes, fill_extra_entries, k) }
            .map_err(|e| format!("the call at title+{:#x} not replaced: {e}", b.call.rva))?;
    }
    for (site, size) in s.grown {
        patch("an object's size", site.rva, site.old, &with_last(site, &size.to_le_bytes()))?;
    }
    detour("the slot viewports' maker", s.slot_viewports.create, fill_viewports_after_make as *const () as usize, &VIEWPORT_MAKER_ENTRY)?;
    detour("the slot viewports' refresh", s.slot_viewports.refresh, fill_viewports_after_refresh as *const () as usize, &VIEWPORT_REFRESH_ENTRY)?;
    detour("the reset of an array", s.reset.0, reset as *const () as usize, &RESET_ENTRY)?;

    unsafe { coroq_loader::call_stub(base + s.tag_index.rva, s.tag_index.old, &build_tag_stub(s)) }
        .map_err(|e| format!("the waiter's tag at title+{:#x} not patched: {e}", s.tag_index.rva))?;
    unsafe { coroq_loader::call_stub(base + s.index_store.rva, s.index_store.old, &build_index_store_stub(s)) }
        .map_err(|e| format!("the index byte's store at title+{:#x} not patched: {e}", s.index_store.rva))?;
    for bound in &s.rank_bounds {
        patch("a rank bound", bound.rva, bound.old, &with_last(bound, &[(BUILT + s.added.len() - 1) as u8]))?;
    }
    let routines: [unsafe extern "C" fn(); 6] = [
        coroq_track_load_first,
        coroq_track_store_first,
        coroq_track_clear_second,
        coroq_track_load_second,
        coroq_track_store_second,
        coroq_track_clear_first,
    ];
    for (site, routine) in s.track_slots.iter().zip(routines) {
        let mut stub = vec![0xFF, 0x25, 0, 0, 0, 0];
        stub.extend((routine as usize as u64).to_le_bytes());
        unsafe { coroq_loader::call_stub(base + site.rva, site.old, &stub) }
            .map_err(|e| format!("a state record's slot at title+{:#x} not patched: {e}", site.rva))?;
    }
    let views: [unsafe extern "C" fn(); 2] = [coroq_shadow_view_r12, coroq_shadow_view_r15];
    for (site, routine) in s.shadow_views.iter().zip(views) {
        let mut stub = vec![0xFF, 0x25, 0, 0, 0, 0];
        stub.extend((routine as usize as u64).to_le_bytes());
        unsafe { coroq_loader::call_stub(base + site.rva, site.old, &stub) }
            .map_err(|e| format!("a shadow map's view at title+{:#x} not patched: {e}", site.rva))?;
    }
    unsafe { coroq_loader::call_after(base + s.track_made.rva, &s.track_made.bytes, clear_slot_cells, 0) }
        .map_err(|e| format!("the state record's clearing at title+{:#x} not replaced: {e}", s.track_made.rva))?;
    if threads <= slots::IN_A_BYTE {
        patch("the contexts' slot mask", s.context_slots.rva, s.context_slots.old, &with_last(&s.context_slots, &[((1u32 << threads) - 1) as u8]))?;
    } else {
        let wide = slots::in_a_word(s, base, threads).ok_or(format!("no mask of {threads} context slots fits the title's code"))?;
        patch("the take of a context's slot", s.context_slot_take.rva, s.context_slot_take.old, &wide.take)?;
        patch("the return of a context's slot", s.context_slot_return.rva, s.context_slot_return.old, &wide.give_back)?;
        unsafe { coroq_loader::call_stub(base + s.context_slots.rva, s.context_slots.old, &wide.start) }
            .map_err(|e| format!("the contexts' slot mask at title+{:#x} not patched: {e}", s.context_slots.rva))?;
    }
    detour("frame_run_render_phases", s.run_phases, ready_extra_threads as *const () as usize, &RENDER_PHASES_ENTRY)?;
    turn_async_compute_off(s, base)?;
    patch("the count", s.count.rva, s.count.old, &with_last(&s.count, &(threads as u32).to_le_bytes()))?;
    Ok(s.replay.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::title_image;

    const ASYNC_SWITCH: usize = 0xA94_3959;

    fn table() -> &'static RecordingThreadPatch {
        coroq_game::hooks::find_build_hooks(title_image::BUILD).and_then(|h| h.subrender).unwrap()
    }

    #[test]
    fn async_compute_is_off_once_its_switch_starts_at_zero() {
        let site = &table().async_compute;
        title_image::assert_holds(site.rva, site.old);
        assert_eq!(title_image::aims_at(site.rva, site.old, 2, 1), ASYNC_SWITCH);
        let off = switched_off(site.old);
        let last = site.old.len() - 1;
        assert_eq!((site.old[last], off[last]), (1, 0));
        assert_eq!(off[..last], site.old[..last]);
    }

    #[test]
    fn the_kinds_of_asynchronous_work_grow_in_place() {
        const KINDS: usize = 0x76B_8FE0;
        let s = table();
        let site = &s.async_kinds;
        title_image::assert_holds(site.rva, site.old);
        assert_eq!(title_image::aims_at(site.rva, site.old, 7, 0), KINDS);
        let (kinds, new) = with_kinds(site.old, 0x20A0).unwrap();
        assert_eq!((kinds, &new[..5]), (0xFEEF, &[0xB8, 0xEF, 0xFE, 0, 0][..]));
        assert_eq!(new[5..], site.old[5..]);
        assert_eq!(with_kinds(s.async_compute.old, 0x20A0), None);
        let asked = ["0x1", " ff40 ", "0", "", "kinds", "100000000"].map(kinds_asked);
        assert_eq!(asked, [Some(1), Some(0xFF40), None, None, None, None]);
        let page = site.rva & !0xFFF;
        let base = title_image::with_pages(page + 0x2000, &[page..page + 0x2000]);
        assert!(allow_async_kinds(s, base, 1).is_err());
        title_image::write(base + site.rva, site.old);
        assert_eq!(allow_async_kinds(s, base, 0x20A0), Ok(0xFEEF));
        assert_eq!(unsafe { std::slice::from_raw_parts((base + site.rva) as *const u8, new.len()) }, new);
        assert!(allow_async_kinds(s, base, 0x20A0).is_err());
    }

    #[test]
    fn a_switch_that_holds_other_code_is_left_alone() {
        let s = table();
        let at = s.async_compute.rva;
        let page = at & !0xFFF;
        let base = title_image::with_pages(page + 0x2000, &[page..page + 0x2000]);
        let held = || unsafe { std::slice::from_raw_parts((base + at) as *const u8, s.async_compute.old.len()) }.to_vec();
        assert!(turn_async_compute_off(s, base).is_err());
        assert_eq!(held(), vec![0; s.async_compute.old.len()]);
        title_image::write(base + at, s.async_compute.old);
        turn_async_compute_off(s, base).unwrap();
        assert_eq!(held(), switched_off(s.async_compute.old));
        assert!(turn_async_compute_off(s, base).is_err());
        assert_eq!(held(), switched_off(s.async_compute.old));
    }

    #[test]
    fn more_than_eight_threads_are_only_for_who_asks() {
        let most = MOST.min(UNASKED);
        for processors in 1..=256 {
            assert_eq!(unset_count(most, true, || processors), (processors / 2).clamp(6, 8), "{processors}");
        }
        assert_eq!(unset_count(most, false, || unreachable!()), 8);
        assert_eq!([" 5", "8", "9 ", "10"].map(|text| asked_thread_count(text, MOST)), [5, 8, 9, 10].map(Some));
        for refused in ["4", "11", "12", "auto", ""] {
            assert_eq!(asked_thread_count(refused, MOST), None, "{refused}");
        }
    }

    #[test]
    fn a_texture_record_has_two_cells_of_its_own_for_every_added_thread() {
        let entry = 0x7EC0_4D00;
        let cells: std::collections::HashSet<usize> =
            (BUILT..MOST).flat_map(|slot| [0, 1].map(|kind| find_slot_cell(entry, slot, kind) as usize)).collect();
        assert_eq!(cells.len(), 2 * (MOST - BUILT));
        assert!(!cells.contains(&(find_slot_cell(entry + 0x100, BUILT, 0) as usize)));
        let held = |cell: &usize| unsafe { &*(*cell as *const AtomicU64) };
        cells.iter().for_each(|cell| held(cell).store(7, Ordering::Relaxed));
        clear_slot_cells(entry, 0);
        assert!(cells.iter().all(|cell| held(cell).load(Ordering::Relaxed) == 0));
    }

    #[test]
    fn every_added_thread_has_its_own_place_in_every_table() {
        let s = table();
        let highest = *s.added.iter().max().unwrap();
        assert_eq!(s.added.len(), side_tables::ADDED);
        for (i, t) in s.tables.iter().enumerate() {
            let size = relocated_size(t, highest);
            let mut places: Vec<(usize, u8, usize)> = Vec::new();
            for (r, &row) in t.rows.iter().enumerate() {
                for (k, &index) in s.added.iter().enumerate() {
                    places.push((row + entry_index(t.by, k, index) * t.stride, index, r));
                }
            }
            places.sort_unstable();
            for pair in places.windows(2) {
                assert!(pair[0].0 + t.stride <= pair[1].0, "table {i}: {pair:?}");
            }
            let last = places.last().unwrap();
            assert!(last.0 + t.stride <= size, "table {i}: {last:?} past {size:#x}");
            assert!(places[0].0 >= t.len, "table {i}: {:?} inside the title's {:#x}", places[0], t.len);
        }
    }

    #[test]
    fn an_object_that_grows_has_room_past_its_own_fields_for_every_added_thread() {
        const LAST_OF_RCX: [u8; 3] = [0x48, 0x8D, 0x8E];
        const LAST_OF_RDI: [u8; 3] = [0x48, 0x8D, 0xBE];
        let s = table();
        let highest = *s.added.iter().max().unwrap() as usize;
        let objects: [(usize, &[(usize, usize, [u8; 3], usize)]); 4] = [
            (0, &[(7, 0x5D4_48D0, LAST_OF_RCX, 0x2440)]),
            (2, &[(8, 0x32B_5CAA, LAST_OF_RCX, 0x2480)]),
            (4, &[(9, 0x1D1_8563, LAST_OF_RDI, 0x2470)]),
            (6, &[(10, 0x5C0_C661, LAST_OF_RCX, 0x2490), (11, 0x5C0_C69D, LAST_OF_RCX, 0x4880), (12, 0x5C0_C6D9, LAST_OF_RCX, 0x6C70)]),
        ];
        assert_eq!(s.grown.len(), 2 * objects.len());
        for (made, arrays) in objects {
            let sizes = [made, made + 1].map(|k| {
                let (site, size) = &s.grown[k];
                title_image::assert_holds(site.rva, site.old);
                (u32::from_le_bytes(site.old[1..].try_into().unwrap()) as usize, *size as usize)
            });
            assert_eq!(sizes[0], sizes[1], "object {made}: made and freed with one size");
            let (own, grown) = sizes[0];
            let mut places: Vec<usize> = Vec::new();
            for &(k, at, code, last) in arrays {
                let built = &s.built[k];
                title_image::assert_holds(at, &[&code[..], &(last as u32).to_le_bytes()[..]].concat());
                title_image::assert_holds(built.call.rva, &built.call.bytes);
                assert!(matches!(built.by, By::Worker) && built.rows == [0] && built.into.is_none());
                assert!(last + built.stride <= own);
                assert!(last + (highest - (BUILT - 1)) * built.stride + built.stride <= grown, "object {made}, array {k}");
                places.extend(s.added.iter().map(|&index| last + (index as usize - (BUILT - 1)) * built.stride));
            }
            places.sort_unstable();
            assert!(places[0] >= own, "object {made}: {:#x} is inside the title's {own:#x}", places[0]);
            assert!(places.windows(2).all(|p| p[0] + s.built[arrays[0].0].stride <= p[1]));
        }
    }

    #[test]
    fn particles_and_the_async_queue_hold_the_highest_index() {
        let s = table();
        let highest = *s.added.iter().max().unwrap() as usize;
        let (arrays, size) = layout_particle_arrays(s);
        for ((at, bytes, _), (_, stride, _)) in arrays.iter().zip(&s.particles.arrays) {
            assert!(*at >= s.particles.size && at + bytes <= size && *bytes >= (highest + 1) * stride);
        }
        assert!(s.async_queue.events_at + (highest + 2) * 8 <= measure_async_queue(s));
    }

    fn run_with(wrap: &[u8], stub: &[u8], after: &[u8]) -> usize {
        let mut code = wrap.to_vec();
        code.push(0xE8);
        code.extend((after.len() as i32).to_le_bytes());
        code.extend(after);
        code.extend(stub);
        title_image::runnable(&code)
    }

    #[test]
    fn ten_ranks_get_ten_index_bytes() {
        let s = table();
        title_image::assert_holds(s.index_store.rva, s.index_store.old);
        let at = run_with(&[0x56, 0x48, 0x89, 0xC8, 0x89, 0xD6], &build_index_store_stub(s), &[0x5E, 0xC3]);
        let store: extern "C" fn(*mut u8, u32) = unsafe { std::mem::transmute(at) };
        let got: Vec<u8> = (0..MOST as u32)
            .map(|rank| {
                let mut block = vec![0u8; s.index_at + 8];
                store(block.as_mut_ptr(), rank);
                assert_eq!(block[s.flag_at], 1);
                block[s.index_at]
            })
            .collect();
        let expected: Vec<u8> = (0..BUILT as u8).chain(s.added.iter().copied()).collect();
        assert_eq!(got, expected);
    }

    #[test]
    fn a_waiter_of_every_thread_has_a_tag_of_four_bits() {
        let s = table();
        title_image::assert_holds(s.tag_index.rva, s.tag_index.old);
        let at = run_with(&[0x48, 0x89, 0xC8], &build_tag_stub(s), &[0x44, 0x89, 0xD0, 0xC3]);
        let index_for_tag: extern "C" fn(*const u8) -> u32 = unsafe { std::mem::transmute(at) };
        let tags: Vec<u32> = (0..BUILT as u8)
            .chain(s.added.iter().copied())
            .map(|index| {
                let mut block = vec![0u8; s.index_at + 8];
                block[s.index_at] = index;
                index_for_tag(block.as_ptr()) + 1
            })
            .collect();
        assert_eq!(tags, (1..=MOST as u32).collect::<Vec<_>>());
        assert!(tags.iter().all(|&tag| tag < 16));
    }

    #[test]
    fn the_bounds_on_a_rank_let_the_tenth_thread_through() {
        let s = table();
        for bound in &s.rank_bounds {
            title_image::assert_holds(bound.rva, bound.old);
            assert_eq!(bound.old.last().copied(), Some(BUILT as u8 - 1));
        }
        assert!(BUILT + s.added.len() >= MOST);
    }
}
