// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::{Cell, UnsafeCell};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use super::{
    LIGHT_PART_TIER, LIGHT_ROLE, P11_B, P11_LIST, P11_ROLE, PART_A2, PART_B, PART_C, ROLE_A, ROLE_A2, ROLE_B,
    ROLE_C, base, left, order, proof, sites, switches, sync, thread_block, waits,
};

const THREAD_CONTEXT: usize = 0x12A8;
const GLOBAL_CONSTANTS: usize = 0x5540;
const GLOBAL_CONSTANTS_END: usize = 0x70C0;
const GLOBAL_SLOTS: usize = (GLOBAL_CONSTANTS_END - GLOBAL_CONSTANTS) / 8;

pub(super) static RELEASE_PHASE: AtomicUsize = AtomicUsize::new(0);
pub(super) static A2_FLAG: AtomicBool = AtomicBool::new(false);

static MARKER_TARGET: AtomicUsize = AtomicUsize::new(0);
static SET_VIEWPORT_TARGET: AtomicUsize = AtomicUsize::new(0);
static DEPTH_VIEW_TARGET: AtomicUsize = AtomicUsize::new(0);
static LOCK_TARGETS_TARGET: AtomicUsize = AtomicUsize::new(0);
static RESUME_3F: AtomicUsize = AtomicUsize::new(0);
static RESUME_5120: AtomicUsize = AtomicUsize::new(0);
static RESUME_49: AtomicUsize = AtomicUsize::new(0);
static RESUME_63B4: AtomicUsize = AtomicUsize::new(0);
static RESUME_P11_58: AtomicUsize = AtomicUsize::new(0);
static RESUME_P11_6D: AtomicUsize = AtomicUsize::new(0);
static RESUME_P11_LIST: AtomicUsize = AtomicUsize::new(0);

static A2_CALLS: AtomicU64 = AtomicU64::new(0);
static B_CALLS: AtomicU64 = AtomicU64::new(0);
static C_CALLS: AtomicU64 = AtomicU64::new(0);
static P11_B_CALLS: AtomicU64 = AtomicU64::new(0);

pub(super) fn aim(base: usize) {
    let set = |cell: &AtomicUsize, at: usize| cell.store(base + at, Ordering::Release);
    set(&MARKER_TARGET, sites::MARKER);
    set(&SET_VIEWPORT_TARGET, sites::SET_VIEWPORT);
    set(&DEPTH_VIEW_TARGET, sites::BIND_DEPTH_VIEW);
    set(&LOCK_TARGETS_TARGET, sites::LOCK_TARGETS);
    set(&RESUME_3F, sites::LIGHT_3F.rva + 5);
    set(&RESUME_5120, sites::LIGHT_5120.rva + 5);
    set(&RESUME_49, sites::LIGHT_49.rva + 5);
    set(&RESUME_63B4, sites::LIGHT_63B4.rva + 5);
    set(&RESUME_P11_58, sites::P11_58.rva + 5);
    set(&RESUME_P11_6D, sites::P11_6D.rva + 5);
    set(&RESUME_P11_LIST, sites::P11_LIST_CLEARED);
}

fn light_role() -> u8 {
    LIGHT_ROLE.with(Cell::get)
}

fn run_body(at: usize, this: usize, argument: u32) -> u64 {
    let body: extern "system" fn(usize, u32) -> u64 = unsafe { std::mem::transmute(base() + at) };
    let result = body(this, argument);
    left::body_ended();
    result
}

#[inline(never)]
pub(super) extern "system" fn lighting_a2(this: usize, argument: u32) -> u64 {
    A2_CALLS.fetch_add(1, Ordering::Relaxed);
    run_body(sites::LIGHTING_BODY, this, argument)
}

#[inline(never)]
pub(super) extern "system" fn lighting_b(this: usize, argument: u32) -> u64 {
    B_CALLS.fetch_add(1, Ordering::Relaxed);
    run_body(sites::LIGHTING_BODY, this, argument)
}

#[inline(never)]
pub(super) extern "system" fn lighting_c(this: usize, argument: u32) -> u64 {
    C_CALLS.fetch_add(1, Ordering::Relaxed);
    run_body(sites::LIGHTING_BODY, this, argument)
}

#[inline(never)]
pub(super) extern "system" fn p11_b(this: usize, argument: u32) -> u64 {
    P11_B_CALLS.fetch_add(1, Ordering::Relaxed);
    run_body(sites::P11_BODY, this, argument)
}

pub(super) extern "system" fn release_phase(manager: usize, phase: usize) -> u64 {
    if [PART_A2.at(), PART_B.at(), PART_C.at(), P11_B.at()].contains(&phase) {
        unsafe { ((thread_block() + sites::THREAD_PHASE_SLOT) as *mut usize).write(0) };
        return 0;
    }
    let original: extern "system" fn(usize, usize) -> u64 =
        unsafe { std::mem::transmute(RELEASE_PHASE.load(Ordering::Acquire)) };
    original(manager, phase)
}

unsafe fn bind_static_constants(base: usize, context: usize, id_at: usize, constants_at: usize) {
    unsafe {
        let id = u32::from(((base + id_at) as *const u16).read());
        let slot = (id >> 2) as usize;
        if id == 0 || slot >= GLOBAL_SLOTS {
            return;
        }
        let constants = (base + constants_at) as u64;
        let cell = (context + GLOBAL_CONSTANTS + slot * 8) as *mut u64;
        if cell.read() != constants {
            cell.write(constants);
            let dirty = (context + 0x20) as *mut u64;
            dirty.write(dirty.read() | (0x1000u64 << (id & 3)));
            let notify: extern "system" fn(usize, u32, u32) = std::mem::transmute(base + sites::MIRROR_NOTIFY.rva);
            notify(context, id, 0);
            ((context + GLOBAL_CONSTANTS_END + slot * 2) as *mut u16).write(0);
        }
    }
}

unsafe fn bind_globals(base: usize, context: usize) {
    unsafe {
        let gbuffers: extern "system" fn(usize) = std::mem::transmute(base + sites::BIND_GBUFFERS);
        gbuffers(context);
        for (id_at, constants_at) in sites::STATIC_CONSTANTS {
            bind_static_constants(base, context, id_at, constants_at);
        }
    }
}

unsafe fn bind_lighting_inputs(base: usize) {
    unsafe {
        for at in [sites::BIND_DEPTH_VIEW, sites::BIND_CONSTANTS_1, sites::BIND_CONSTANTS_2, sites::BIND_GI_CONSTANTS] {
            let bind: extern "system" fn() = std::mem::transmute(base + at);
            bind();
        }
    }
}

unsafe fn set_thread_state(base: usize) {
    unsafe {
        let mode: extern "system" fn(u32) = std::mem::transmute(base + sites::SET_DRAW_MODE);
        mode(P11_DRAW_MODE);
        let scale: extern "system" fn(u32) = std::mem::transmute(base + sites::SET_SCALE_CONSTANTS);
        scale(0);
        for at in [sites::SET_LIGHT_CONSTANTS, sites::SET_SIZE_CONSTANTS] {
            let set: extern "system" fn() = std::mem::transmute(base + at);
            set();
        }
    }
}

const LIGHTING_DRAW_MODE: u32 = 3;
const SUN_SCALE: f32 = 1.0;

fn scale_at_start(role: u8) -> Option<u32> {
    (role == ROLE_B).then_some(1)
}

unsafe fn set_lighting_state(base: usize, role: u8) {
    unsafe {
        let mode: extern "system" fn(u32) = std::mem::transmute(base + sites::SET_DRAW_MODE);
        mode(LIGHTING_DRAW_MODE);
        let sun: extern "system" fn(f32) = std::mem::transmute(base + sites::SET_SUN_CONSTANTS);
        sun(SUN_SCALE);
        if let Some(scale) = scale_at_start(role) {
            let set: extern "system" fn(u32) = std::mem::transmute(base + sites::SET_SCALE_CONSTANTS);
            set(scale);
        }
        for at in [sites::SET_LIGHT_CONSTANTS, sites::SET_TIMED_CONSTANTS] {
            let set: extern "system" fn() = std::mem::transmute(base + at);
            set();
        }
    }
}

const P11_DRAW_MODE: u32 = 3;
const VIEWPORT_SIZE: usize = 0x730;

#[repr(align(64))]
struct Viewport(UnsafeCell<[u8; VIEWPORT_SIZE]>);

unsafe impl Sync for Viewport {}

static VIEWPORTS: [Viewport; 4] = [const { Viewport(UnsafeCell::new([0; VIEWPORT_SIZE])) }; 4];

extern "C" fn on_light_vp(original: usize) -> usize {
    let role = light_role();
    if original == 0 || !(ROLE_A..=ROLE_A2).contains(&role) {
        return 0;
    }
    let copy = VIEWPORTS[usize::from(role - 1)].0.get().cast::<u8>();
    unsafe { std::ptr::copy_nonoverlapping(original as *const u8, copy, VIEWPORT_SIZE) };
    copy as usize
}

pub(super) unsafe fn a2_flag(cell: *const usize) -> Option<bool> {
    unsafe {
        let p = cell.read_volatile();
        if p == 0 {
            return None;
        }
        Some(((p + 0x248) as *const u64).read_volatile() != 0 && ((p + 0x8) as *const u32).read_volatile() != 0)
    }
}

extern "C" fn on_light_at_3f(this: usize, rdi: *mut usize, body: usize) -> usize {
    let role = light_role();
    proof::body(body);
    waits::body(body);
    if role != ROLE_B && role != ROLE_C && role != ROLE_A2 {
        return 0;
    }
    let base = base();
    unsafe {
        let block = thread_block();
        let context = ((block + THREAD_CONTEXT) as *const usize).read();
        ((block + 0x973) as *mut u8).write(1);
        ((block + 0x974) as *mut u32).write(0);
        if role != ROLE_A2 {
            ((block + 0x9A0) as *mut u32).write(0);
            ((block + 0x9A4) as *mut u8).write(1);
            ((block + 0x9A5) as *mut u8).write(0);
        }
        if context != 0 {
            bind_globals(base, context);
        }
        if role != ROLE_A2 {
            bind_lighting_inputs(base);
        }
        if switches().part_constants {
            set_lighting_state(base, role);
        }
        rdi.write(if role == ROLE_A2 { usize::from(A2_FLAG.load(Ordering::Acquire)) } else { this });
    }
    left::own_code_starts(body);
    base + match role {
        ROLE_A2 => sites::LIGHTING_A2_START,
        ROLE_C => sites::LIGHTING_C_START,
        _ => sites::LIGHTING_B_START,
    }
}

extern "C" fn on_light_at_5120() -> usize {
    if LIGHT_PART_TIER.with(Cell::get) == 4 && light_role() == ROLE_A {
        left::own_code_ends();
        order::a1_leaves();
        base() + sites::LIGHTING_EPILOG
    } else {
        0
    }
}

extern "C" fn on_light_at_49() -> usize {
    let role = light_role();
    if role != ROLE_A && role != ROLE_A2 {
        return 0;
    }
    left::own_code_ends();
    sync::a_done();
    base() + sites::LIGHTING_EPILOG
}

extern "C" fn on_light_at_63b4() -> usize {
    let tier = LIGHT_PART_TIER.with(Cell::get);
    if tier < 3 {
        return 0;
    }
    match light_role() {
        ROLE_B => {
            left::own_code_ends();
            sync::b_done();
            base() + sites::LIGHTING_EPILOG
        }
        ROLE_C => {
            sync::wait_for_c();
            if sync::c_mirrors_ready() {
                let exact = mirror_weights_for_worker();
                if let Some(weights) = exact {
                    bind_mirror_weights(weights);
                }
                unsafe { rebind_mirror_state(base(), exact.map(|w| w.id)) };
            }
            0
        }
        _ => 0,
    }
}

type TrackScene = extern "system" fn(usize, u8, usize, *const u8, u16);

unsafe fn p11_track_scene(context: usize, view: usize, limit: u16, track: TrackScene) {
    if view == 0 {
        return;
    }
    unsafe {
        let texture = ((view + 8) as *const usize).read();
        if texture == 0 || ((texture + 0x12) as *const u16).read().wrapping_sub(1) >= limit {
            return;
        }
        let mut range = 0u64;
        let bytes = (&raw mut range).cast::<u8>();
        std::ptr::copy_nonoverlapping((view + 0x12) as *const u8, bytes, 6);
        ((context + 0x121A4) as *mut u8).write(1);
        track(context, 1, texture, bytes, 0x105);
    }
}

fn p11_waits(role: u8, asked: u8) -> u8 {
    if role == 2 { 0 } else { asked }
}

pub(super) extern "system" fn p11_enter(this: usize, id: u32, waits: u8) -> u64 {
    let enter: extern "system" fn(usize, u32, u8) -> u64 = unsafe { std::mem::transmute(base() + sites::ENTER_PHASE) };
    enter(this, id, p11_waits(P11_ROLE.with(Cell::get), waits))
}

static SKY_VALUE_BEFORE: AtomicU64 = AtomicU64::new(0);

const SKY_VALUE_KEPT: u64 = 1 << 32;

fn sky_value() -> f32 {
    let value: extern "system" fn() -> f32 = unsafe { std::mem::transmute(base() + sites::SKY_VALUE) };
    value()
}

fn sky_value_as_before(now: f32, before: u64) -> f32 {
    if before & SKY_VALUE_KEPT != 0 { f32::from_bits(before as u32) } else { now }
}

pub(super) extern "system" fn sky_value_read() -> f32 {
    let now = sky_value();
    sky_value_as_before(now, SKY_VALUE_BEFORE.load(Ordering::Acquire))
}

pub(super) fn release_sky_value() {
    SKY_VALUE_BEFORE.store(0, Ordering::Release);
}

pub(super) extern "system" fn p11_sky() {
    if P11_ROLE.with(Cell::get) == 2 {
        sync::wait_for_earlier();
        SKY_VALUE_BEFORE.store(SKY_VALUE_KEPT | u64::from(sky_value().to_bits()), Ordering::Release);
    }
    let sky: extern "system" fn() = unsafe { std::mem::transmute(base() + sites::SKY) };
    sky();
}

extern "C" fn on_p11_list_clear() {
    let base = base();
    let frame: extern "system" fn() -> u32 = unsafe { std::mem::transmute(base + sites::FRAME_INDEX) };
    let count = base + sites::FRAMES + frame() as usize * sites::FRAME_SIZE + sites::FRAME_LIST_COUNT;
    if P11_ROLE.with(Cell::get) == 2 {
        P11_LIST.put_off(count);
    } else {
        unsafe { (count as *mut u32).write(0) };
    }
}

extern "C" fn on_p11_at_58(this: usize, body: usize) -> usize {
    proof::body(body);
    waits::body(body);
    if P11_ROLE.with(Cell::get) != 2 {
        return 0;
    }
    let base = base();
    unsafe {
        let block = thread_block();
        let context = ((block + THREAD_CONTEXT) as *const usize).read();
        let worker = usize::from(((block + 0x1294) as *const u8).read());
        let set_viewport: extern "system" fn(usize) = std::mem::transmute(base + sites::SET_VIEWPORT);
        let bind_target: extern "system" fn(u32) = std::mem::transmute(base + sites::BIND_TARGET_GLOBAL);
        if context != 0 {
            bind_globals(base, context);
        }
        set_viewport(this + 0x7C0 + worker * VIEWPORT_SIZE);
        set_thread_state(base);
        bind_target(0);
        bind_lighting_inputs(base);
        if context != 0 {
            let scene: extern "system" fn() -> usize = std::mem::transmute(base + sites::SCENE_UAV);
            let track: TrackScene = std::mem::transmute(base + sites::TRACK_REQUEST);
            let limit = ((base + sites::TEXTURE_LIMIT) as *const u16).read();
            p11_track_scene(context, scene(), limit, track);
        }
    }
    left::own_code_starts(body);
    base + sites::P11_B_START
}

extern "C" fn on_p11_at_6d() -> usize {
    if P11_ROLE.with(Cell::get) != 1 {
        return 0;
    }
    left::own_code_ends();
    unsafe {
        let context = ((thread_block() + THREAD_CONTEXT) as *const usize).read();
        if context != 0 {
            let flag = (context + 0x1237C) as *mut u8;
            if flag.read() == 1 {
                flag.write(0);
            }
        }
    }
    base() + sites::P11_CLEANUP
}

const MIRROR_BYTES: usize = 48;
type UploadConstants = extern "system" fn(usize, u32, *const u8, usize) -> usize;
type NotifyConstants = extern "system" fn(usize, u32, usize);

#[derive(Clone, Copy)]
struct MirrorWeights {
    epoch: u64,
    id: u32,
    bytes: [u8; MIRROR_BYTES],
}

static MIRROR: Mutex<Option<MirrorWeights>> = Mutex::new(None);

impl MirrorWeights {
    fn capture(role: u8, epoch: u64, id: u32, data: &[u8]) -> Option<Self> {
        if !matches!(role, ROLE_A | ROLE_A2) || id == 0 || (id >> 2) as usize >= GLOBAL_SLOTS {
            return None;
        }
        Some(Self { epoch, id, bytes: data.try_into().ok()? })
    }

    fn for_epoch(snapshot: Option<Self>, epoch: u64) -> Option<Self> {
        snapshot.filter(|w| w.epoch == epoch)
    }

    unsafe fn bind(&self, context: usize, upload: UploadConstants, notify: NotifyConstants) {
        let slot = (self.id >> 2) as usize;
        let data = upload(context, self.id, self.bytes.as_ptr(), MIRROR_BYTES);
        notify(context, self.id, data);
        unsafe { ((context + GLOBAL_CONSTANTS_END + slot * 2) as *mut u16).write(0) };
    }
}

pub(super) extern "system" fn mirror_weights(context: usize, id: u32, source: *const u8, len: usize) -> usize {
    let upload: UploadConstants = unsafe { std::mem::transmute(base() + sites::MIRROR_UPLOAD.rva) };
    let role = light_role();
    if role != 0 && len == MIRROR_BYTES && !source.is_null() {
        let data = unsafe { std::slice::from_raw_parts(source, len) };
        if let Some(weights) = MirrorWeights::capture(role, sync::MY_EPOCH.with(Cell::get), id, data) {
            *MIRROR.lock().unwrap_or_else(|e| e.into_inner()) = Some(weights);
        }
    }
    upload(context, id, source, len)
}

fn mirror_weights_for_worker() -> Option<MirrorWeights> {
    match light_role() {
        ROLE_B => sync::wait_past_46(),
        ROLE_C => {}
        _ => return None,
    }
    MirrorWeights::for_epoch(*MIRROR.lock().unwrap_or_else(|e| e.into_inner()), sync::MY_EPOCH.with(Cell::get))
}

fn bind_mirror_weights(weights: MirrorWeights) {
    let base = base();
    unsafe {
        let context = ((thread_block() + THREAD_CONTEXT) as *const usize).read();
        if context != 0 {
            let upload: UploadConstants = std::mem::transmute(base + sites::MIRROR_UPLOAD.rva);
            let notify: NotifyConstants = std::mem::transmute(base + sites::MIRROR_NOTIFY.rva);
            weights.bind(context, upload, notify);
        }
    }
}

fn marker(context: usize, id: u32) -> u64 {
    let f: extern "system" fn(usize, u32) -> u64 = unsafe { std::mem::transmute(MARKER_TARGET.load(Ordering::Relaxed)) };
    f(context, id)
}

pub(super) extern "system" fn light_at_47(context: usize, id: u32) -> u64 {
    if matches!(light_role(), ROLE_A | ROLE_A2) {
        sync::past_46();
        order::written();
    }
    marker(context, id)
}

pub(super) extern "system" fn light_at_48(context: usize, id: u32) -> u64 {
    if matches!(light_role(), ROLE_A | ROLE_A2) {
        sync::past_47();
    }
    marker(context, id)
}

pub(super) extern "system" fn light_at_49b(a: usize, b: usize, c: usize, d: usize) -> u64 {
    let part_b = light_role() == ROLE_B;
    let exact = mirror_weights_for_worker();
    if let Some(weights) = exact {
        bind_mirror_weights(weights);
    }
    let f: extern "system" fn(usize, usize, usize, usize) -> u64 =
        unsafe { std::mem::transmute(base() + sites::RESOLVE_49B) };
    let result = f(a, b, c, d);
    if part_b {
        unsafe { rebind_mirror_state(base(), exact.map(|w| w.id)) };
    }
    result
}

pub(super) extern "system" fn light_at_62eb() -> u64 {
    if light_role() == ROLE_B {
        sync::wait_past_46();
    }
    let light: extern "system" fn() -> u64 = unsafe { std::mem::transmute(base() + sites::LIGHT_REFLECTIONS) };
    light()
}

#[repr(C, align(16))]
struct MirrorConstants<T>(T);

fn mirror_flags(value: u32) -> MirrorConstants<[u32; 4]> {
    MirrorConstants([value, 0, 0, 0])
}

fn mirror_blend(
    [s0, s1, s2, s3, s6]: [f32; 5],
    dt: f32,
    mut tau: impl FnMut() -> f32,
    expf: impl Fn(f32) -> f32,
) -> MirrorConstants<[f32; 12]> {
    let s4 = expf(-dt / tau());
    let s5 = expf(dt / (tau() * -0.5));
    MirrorConstants([s0, s1, s2, s3, s6, 0.0, 0.0, 0.0, s4, s5, 0.0, 0.0])
}

unsafe fn rebind_mirror_state(base: usize, exact: Option<u32>) {
    unsafe {
        let context = ((thread_block() + THREAD_CONTEXT) as *const usize).read();
        if context == 0 {
            return;
        }
        let bind_view: extern "system" fn(usize, u8) = std::mem::transmute(base + sites::MIRROR_VIEW_BIND);
        bind_view(context, 0);
        let upload: UploadConstants = std::mem::transmute(base + sites::MIRROR_UPLOAD.rva);
        let notify: NotifyConstants = std::mem::transmute(base + sites::MIRROR_NOTIFY.rva);
        let bind = |id: u16, data: *const u8, len: usize| {
            let at = upload(context, u32::from(id), data, len);
            notify(context, u32::from(id), at);
            ((context + GLOBAL_CONSTANTS_END + usize::from(id >> 2) * 2) as *mut u16).write(0);
        };
        let flags_id = ((base + sites::MIRROR_FLAGS_ID) as *const u16).read();
        if flags_id != 0 && usize::from(flags_id >> 2) < GLOBAL_SLOTS && exact != Some(u32::from(flags_id)) {
            let flags = mirror_flags(((base + sites::MIRROR_FLAGS) as *const u32).read());
            bind(flags_id, flags.0.as_ptr().cast(), size_of_val(&flags));
        }
        let blend_id = ((base + sites::MIRROR_BLEND_ID) as *const u16).read();
        if blend_id != 0 && usize::from(blend_id >> 2) < GLOBAL_SLOTS && exact != Some(u32::from(blend_id)) {
            let weights: extern "system" fn() -> *const f32 = std::mem::transmute(base + sites::MIRROR_WEIGHTS_OF);
            let tau: extern "system" fn() -> f32 = std::mem::transmute(base + sites::MIRROR_TAU_OF);
            let expf: extern "system" fn(f32) -> f32 = std::mem::transmute(base + sites::TITLE_EXPF);
            let taps = weights().cast::<[f32; 5]>().read_unaligned();
            let dt = ((base + sites::MIRROR_STEP) as *const f32).read();
            let blend = mirror_blend(taps, dt, || tau(), |x| expf(x));
            bind(blend_id, blend.0.as_ptr().cast(), size_of_val(&blend));
        }
    }
}

pub(super) extern "system" fn light_at_4e(context: usize, id: u32) -> u64 {
    if light_role() == ROLE_B {
        sync::wait_a_done();
    }
    marker(context, id)
}

unsafe extern "C" {
    pub(super) fn coroq_light_vp();
    pub(super) fn coroq_light_at_3f();
    pub(super) fn coroq_light_at_5120();
    pub(super) fn coroq_light_at_49();
    pub(super) fn coroq_light_at_63b4();
    pub(super) fn coroq_p11_at_58();
    pub(super) fn coroq_p11_at_6d();
    pub(super) fn coroq_p11_list_clear();
}

std::arch::global_asm!(
    "
    .globl coroq_light_vp
coroq_light_vp:
    push rcx
    sub rsp, 0x20
    call {on_vp}
    add rsp, 0x20
    pop rcx
    test rax, rax
    jz 1f
    mov rcx, rax
    mov [rsp + 0xa0], rax
1:
    jmp qword ptr [rip + {set_viewport}]
    ",
    on_vp = sym on_light_vp,
    set_viewport = sym SET_VIEWPORT_TARGET,
);

std::arch::global_asm!(
    "
    .globl coroq_light_at_3f
coroq_light_at_3f:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x70
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    mov rcx, rbx
    mov [rsp + 0x60], rdi
    lea rdx, [rsp + 0x60]
    lea r8, [rsp + 0x90]
    call {on_3f}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    mov r10, [rsp + 0x60]
    add rsp, 0x70
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {marker}]
    jmp qword ptr [rip + {resume_3f}]
1:
    mov rdi, r10
    jmp rax

    .globl coroq_light_at_5120
coroq_light_at_5120:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_5120}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {depth_view}]
    jmp qword ptr [rip + {resume_5120}]
1:
    jmp rax

    .globl coroq_light_at_49
coroq_light_at_49:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_49}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {marker}]
    jmp qword ptr [rip + {resume_49}]
1:
    jmp rax

    .globl coroq_light_at_63b4
coroq_light_at_63b4:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_63b4}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {lock_targets}]
    jmp qword ptr [rip + {resume_63b4}]
1:
    jmp rax

    .globl coroq_p11_at_58
coroq_p11_at_58:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    mov rcx, rdi
    lea rdx, [rsp + 0x80]
    call {on_p11_58}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {marker}]
    jmp qword ptr [rip + {resume_p11_58}]
1:
    jmp rax

    .globl coroq_p11_at_6d
coroq_p11_at_6d:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_p11_6d}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {marker}]
    jmp qword ptr [rip + {resume_p11_6d}]
1:
    jmp rax

    .globl coroq_p11_list_clear
coroq_p11_list_clear:
    call {on_p11_list_clear}
    jmp qword ptr [rip + {resume_p11_list}]
    ",
    on_3f = sym on_light_at_3f,
    on_5120 = sym on_light_at_5120,
    on_49 = sym on_light_at_49,
    on_63b4 = sym on_light_at_63b4,
    on_p11_58 = sym on_p11_at_58,
    on_p11_6d = sym on_p11_at_6d,
    on_p11_list_clear = sym on_p11_list_clear,
    marker = sym MARKER_TARGET,
    depth_view = sym DEPTH_VIEW_TARGET,
    lock_targets = sym LOCK_TARGETS_TARGET,
    resume_3f = sym RESUME_3F,
    resume_5120 = sym RESUME_5120,
    resume_49 = sym RESUME_49,
    resume_63b4 = sym RESUME_63B4,
    resume_p11_58 = sym RESUME_P11_58,
    resume_p11_6d = sym RESUME_P11_6D,
    resume_p11_list = sym RESUME_P11_LIST,
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::title_image;

    #[test]
    fn mirror_constants_keep_the_title_layout() {
        let flags = mirror_flags(0x1234_5678);
        assert_eq!(size_of_val(&flags), 16);
        assert_eq!(flags.0.as_ptr().align_offset(16), 0);
        assert_eq!(flags.0, [0x1234_5678, 0, 0, 0]);
        let mut asked = 0;
        let blend = mirror_blend([1.0, 2.0, 3.0, 4.0, 7.0], 2.0, || {
            asked += 1;
            4.0
        }, |x| x);
        assert_eq!(asked, 2);
        assert_eq!(size_of_val(&blend), 48);
        assert_eq!(blend.0, [1.0, 2.0, 3.0, 4.0, 7.0, 0.0, 0.0, 0.0, -0.5, -1.0, 0.0, 0.0]);
    }

    #[test]
    fn only_the_second_part_of_phase_11_enters_without_the_wait() {
        assert_eq!([0, 1, 2].map(|role| p11_waits(role, 1)), [1, 1, 0]);
        assert_eq!([0, 1, 2].map(|role| p11_waits(role, 0)), [0, 0, 0]);
    }

    #[test]
    fn the_list_clear_is_the_one_the_title_makes() {
        let code = sites::P11_LIST_CLEAR_REST;
        let word = |at: usize| i32::from_le_bytes(code.expected[at..at + 4].try_into().unwrap());
        assert_eq!(sites::P11_LIST_CLEAR.target(), sites::FRAME_INDEX);
        assert_eq!(sites::P11_LIST_CLEAR.rva + 5, code.rva);
        assert_eq!(code.rva + code.expected.len(), sites::P11_LIST_CLEARED);
        assert_eq!((code.rva + 9).wrapping_add_signed(word(5) as isize), sites::FRAMES);
        assert_eq!(word(12) as usize, sites::FRAME_SIZE);
        assert_eq!((word(19) as usize, word(23)), (sites::FRAME_LIST_COUNT, 0));
        assert_eq!(sites::P11_ENTER.target(), sites::ENTER_PHASE);
        assert_eq!(sites::P11_SKY.target(), sites::SKY);
        assert_eq!(sites::SKY_VALUE_READ.target(), sites::SKY_VALUE);
    }

    #[test]
    fn the_block_of_the_reflections_is_bound_first_in_part_a_then_in_part_b() {
        const BINDS_THE_BLOCK: usize = 0x052D_22B0;
        let first_bind = [
            (0x015B_5723, [0xE8, 0x78, 0x9E, 0xFD, 0x01], 0x0358_F5A0),
            (0x0358_F643, [0xE8, 0x68, 0x2C, 0xD4, 0x01], BINDS_THE_BLOCK),
        ];
        let next_binds = [
            (sites::LIGHT_62EB.rva, sites::LIGHT_62EB.bytes, sites::LIGHT_REFLECTIONS),
            (0x0359_A3EA, [0xE8, 0x81, 0xA6, 0xFF, 0xFF], 0x0359_4A70),
            (0x0359_519C, [0xE8, 0x0F, 0xD1, 0xD3, 0x01], BINDS_THE_BLOCK),
        ];
        for (rva, call, target) in first_bind.into_iter().chain(next_binds) {
            assert_eq!(title_image::aims_at(rva, &call, 1, 0), target, "title+{rva:#x}");
            title_image::assert_holds(rva, &call);
        }
        assert!((sites::LIGHTING_A2_START..sites::LIGHT_47.rva).contains(&first_bind[0].0));
        assert!((sites::LIGHTING_B_START..sites::LIGHTING_C_START).contains(&sites::LIGHT_62EB.rva));

        let (no_mirror, skips) = (0x015B_61F4, [0x0F, 0x84, 0xE2, 0x00, 0x00, 0x00]);
        title_image::assert_holds(no_mirror, &skips);
        let after = title_image::aims_at(no_mirror, &skips, 2, 0);
        assert!((sites::LIGHT_49B.rva + 5..=sites::LIGHT_62EB.rva).contains(&after), "the wait of the mirrors is not enough");

        title_image::assert_holds(BINDS_THE_BLOCK + 0xC, &[0xBA, 0x2F, 0x00, 0x00, 0x00]);
        title_image::assert_holds(sites::LIGHT_REFLECTIONS, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x31, 0xC9]);
        assert_eq!(title_image::BUILD, sites::RETAIL);
    }

    #[test]
    fn a_part_starts_with_the_draw_mode_and_the_constants_of_the_whole_phase() {
        let aims = |check: &sites::ByteCheck, at: usize| title_image::aims_at(check.rva, check.expected, at, 0);
        for check in sites::LIGHT_STATE_CHECKS {
            title_image::assert_holds(check.rva, check.expected);
        }
        let mode = &sites::LIGHTING_DRAW_MODE_SET;
        assert_eq!(u32::from_le_bytes(mode.expected[1..5].try_into().unwrap()), LIGHTING_DRAW_MODE);
        assert_eq!(aims(mode, 6), sites::SET_DRAW_MODE);
        let mirrors = (0x0329_C0BA, [0xB9, 0x04, 0x00, 0x00, 0x00, 0xE8, 0x7C, 0xBD, 0xC3, 0x01]);
        title_image::assert_holds(mirrors.0, &mirrors.1);
        assert_eq!(title_image::aims_at(mirrors.0, &mirrors.1, 6, 0), sites::SET_DRAW_MODE);
        assert_ne!(u32::from(mirrors.1[1]), LIGHTING_DRAW_MODE, "a thread that drew the mirrors' scene keeps its mode");

        let set = &sites::LIGHTING_CONSTANTS_SET;
        title_image::assert_holds(aims(set, 4), &SUN_SCALE.to_le_bytes());
        assert_eq!([aims(set, 9), aims(set, 14)], [sites::SET_SUN_CONSTANTS, sites::SET_LIGHT_CONSTANTS]);
        assert!((sites::LIGHT_3F.rva..sites::LIGHTING_A2_START).contains(&set.rva));

        let scale = &sites::LIGHTING_SCALE_SET;
        assert_eq!(aims(scale, 3), sites::SET_SCALE_CONSTANTS);
        assert_eq!(scale_at_start(ROLE_B), Some(u32::from(scale.expected[1])));
        assert_eq!([0, ROLE_A, ROLE_A2, ROLE_C].map(scale_at_start), [None; 4]);

        let (pass, timed) = (&sites::LIGHTING_FIRST_PASS, &sites::TIMED_CONSTANTS_SET);
        assert!((sites::LIGHT_3F.rva..sites::LIGHTING_A2_START).contains(&pass.rva));
        assert!((aims(pass, 1)..aims(pass, 1) + 0x300).contains(&timed.rva), "part A1 sets them, and no other part does");
        assert_eq!(aims(timed, 1), sites::SET_TIMED_CONSTANTS);
        assert_eq!(title_image::BUILD, sites::RETAIL);
    }

    #[test]
    fn a_kept_sky_value_hides_the_new_one() {
        assert_eq!(sky_value_as_before(2.0, 0), 2.0);
        for kept in [0.0f32, 1.5, -3.0] {
            assert_eq!(sky_value_as_before(2.0, SKY_VALUE_KEPT | u64::from(kept.to_bits())), kept);
        }
    }

    #[test]
    fn mirror_weights_are_shared_only_within_their_split() {
        for role in [ROLE_A, ROLE_A2] {
            let mut source = std::array::from_fn::<u8, MIRROR_BYTES, _>(|i| i as u8);
            let original = source;
            let snapshot = MirrorWeights::capture(role, 23, 9, &source);
            source.fill(0);
            let first = MirrorWeights::for_epoch(snapshot, 23).unwrap();
            assert_eq!((first.id, first.bytes), (9, original));
            let second = MirrorWeights::for_epoch(snapshot, 23).unwrap();
            assert_eq!((second.id, second.bytes), (9, original), "B and C both read the same copy");
            assert!(MirrorWeights::for_epoch(snapshot, 24).is_none());
        }
        let data = [0; MIRROR_BYTES];
        for role in [0, ROLE_B, ROLE_C] {
            assert!(MirrorWeights::capture(role, 23, 9, &data).is_none());
        }
        assert!(MirrorWeights::capture(ROLE_A, 23, 0, &data).is_none());
        assert!(MirrorWeights::capture(ROLE_A, 23, 9, &data[..47]).is_none());
    }
}
