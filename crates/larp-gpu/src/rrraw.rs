//! Raw reflection trace capture shared by the GI-Ultra hit-distance guide and
//! the raw reflection chain.
//!
//! At the drawn reflection trace draw this module copies the title's trace
//! distance, owner, and scene-depth textures into owned per-frame snapshot
//! textures. The copy is recorded on the same host list immediately after the
//! trace draw, so later title work cannot overwrite the inputs before the
//! guide pass reads them. A per-slot lease keeps a snapshot from being reused
//! until every list that recorded its copy has completed.

pub mod energy;
pub mod layers;
pub mod state;

pub use state::{ArmReport, TitleMode, arm, armed, frame_token, issue_token, requested, wanted};

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::barriers::record_textures;
use crate::descriptor::View;
use crate::host::HostList;
use crate::object::This;
use crate::resource::HostTexture;
use smallvec::SmallVec;

/// Drawn reflection trace pipeline stages (LMB v0.8.0 donor).
pub(crate) const TRACE_VERTEX: &str = "66d484832187660b";
pub(crate) const TRACE_PIXELS: [&str; 2] = ["b0b1393933688a5a", "791a92afb55bdaf6"];

/// Drawn trace bindings: distance, owners, view constants (graphics root table 1).
pub(crate) const DRAWN_DISTANCE: (usize, u64) = (1, 8);
pub(crate) const DRAWN_OWNERS: (usize, u64) = (1, 32);
pub(crate) const DRAWN_VIEW: (usize, u64) = (1, 96);
/// Scene depth SRV (graphics root table 0).
pub(crate) const TRACE_DEPTH: (usize, u64) = (0, 752);
// Scene constants table slot/dword (0, 1032); within the 0x194-byte constant
// buffer the raw frame word is at byte 0x180, as in LMB v0.8.0 `rrraw.rs`
// (GPL-3.0-or-later).
const FRAME: (usize, u64) = (0, 1032);
const FRAME_BYTES: usize = 0x194;
const FRAME_VALUE: usize = 0x180;

const TRACES_KEPT: usize = 8;
const SNAPSHOT_SLOTS: usize = 8;
/// The render-frame counter can advance by one or two pacing ticks between
/// the drawn reflection trace and the DLSS evaluation of the same frame.
/// Traces remain eligible for this many newer ticks; render size and canonical
/// depth still have to match exactly.
const TRACE_FRAME_LAG: u64 = 2;
const VIEW_BYTES: usize = 480;

const SNAP_REST: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const SNAP_COPY: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COPY_DEST;

/// The camera constants of the drawn trace CBV.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TraceCamera {
    pub(crate) world_to_view: [[f32; 4]; 4],
    pub(crate) view_to_world: [[f32; 4]; 4],
    pub(crate) projection: [[f32; 4]; 4],
    pub(crate) position: [f32; 3],
}

impl TraceCamera {
    pub(crate) fn of_bytes(bytes: &[u8; VIEW_BYTES]) -> Option<Self> {
        let word = |at: usize| {
            let i = at * 4;
            f32::from_bits(u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]))
        };
        let matrix = |at| std::array::from_fn(|r| std::array::from_fn(|c| word(at + r * 4 + c)));
        let world_to_view: [[f32; 4]; 4] = matrix(0);
        let projection: [[f32; 4]; 4] = matrix(16);
        let view_to_world: [[f32; 4]; 4] = matrix(32);
        // The trace CBV holds the world-origin offset. Its negation is the eye.
        let position = [word(48), word(49), word(50)].map(|offset| -offset);
        let rotation = (0..3).all(|r| {
            world_to_view[r][3] == 0.0
                && view_to_world[r][3] == 0.0
                && (0..3).all(|s| {
                    let dot = (0..3)
                        .map(|c| world_to_view[r][c] * world_to_view[s][c])
                        .sum::<f32>();
                    (dot - f32::from(u8::from(r == s))).abs() < 1e-3
                        && (world_to_view[r][s] - view_to_world[s][r]).abs() < 1e-4
                })
        });
        if !rotation
            || world_to_view[3] != [0.0, 0.0, 0.0, 1.0]
            || view_to_world[3] != [0.0, 0.0, 0.0, 1.0]
            || !position
                .iter()
                .chain(projection.iter().flatten())
                .all(|x| x.is_finite())
            || projection[0][0] <= 0.0
            || projection[1][1] <= 0.0
            || projection[2][3] != -1.0
            || projection[3][3] != 0.0
            || projection[3][2] <= 0.0
        {
            return None;
        }
        let mut projection = projection;
        projection[2][0] = 0.0;
        projection[2][1] = 0.0;
        Some(Self { world_to_view, view_to_world, projection, position })
    }

    /// The camera in the form the existing G-buffer guide conversion reads.
    pub(crate) fn guide_view(self) -> crate::rr::View {
        crate::rr::View {
            world_to_view: self.world_to_view,
            view_to_world: self.view_to_world,
            position: self.position,
            scale: [self.projection[0][0], self.projection[1][1]],
        }
    }
}

/// One captured drawn trace, alive until its frame's guide has been recorded.
/// The distance, owners, and depth resources are our own snapshots, not the
/// title's mutable textures.
pub(crate) struct TraceFrame {
    pub(crate) frame: u64,
    pub(crate) render: [u32; 2],
    pub(crate) grid: [u32; 2],
    pub(crate) depth_title: usize,
    pub(crate) distance: Option<ID3D12Resource>,
    pub(crate) owners: Option<ID3D12Resource>,
    pub(crate) depth: Option<ID3D12Resource>,
    pub(crate) camera: TraceCamera,
    /// Keeps the snapshot ring slot from being reused while this trace (and
    /// any consumer list holding a clone) is alive.
    pub(crate) lease: Arc<()>,
}

impl TraceFrame {
    pub(crate) fn guide_view(&self) -> crate::rr::View {
        self.camera.guide_view()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct SnapshotKey {
    distance_grid: [u32; 2],
    distance_format: u32,
    owners_format: u32,
    depth_size: [u32; 2],
    depth_format: u32,
}

struct TraceTextures {
    distance: ID3D12Resource,
    owners: ID3D12Resource,
    depth: ID3D12Resource,
}

struct RingEntry<T> {
    key: SnapshotKey,
    value: T,
    lease: Arc<()>,
}

/// A bounded slot ring keyed by snapshot layout. A slot is reusable only when
/// the ring itself is its last lease holder; producers and consumers each hold
/// a cloned lease on their host list until that list has completed.
struct SnapshotRing<T> {
    slots: Vec<RingEntry<T>>,
}

impl<T> SnapshotRing<T> {
    const fn new() -> Self {
        Self { slots: Vec::new() }
    }

    fn acquire(&mut self, key: SnapshotKey, make: impl FnOnce(SnapshotKey) -> Result<T, String>) -> Result<(usize, Arc<()>), String> {
        if let Some(index) = self.slots.iter().position(|s| s.key == key && Arc::strong_count(&s.lease) == 1) {
            return Ok((index, Arc::clone(&self.slots[index].lease)));
        }
        if let Some(index) = self.slots.iter().position(|s| Arc::strong_count(&s.lease) == 1) {
            self.slots.remove(index);
        } else if self.slots.len() >= SNAPSHOT_SLOTS {
            return Err("all trace snapshot slots are still in flight".to_owned());
        }
        let value = make(key)?;
        let lease = Arc::new(());
        self.slots.push(RingEntry { key, value, lease: Arc::clone(&lease) });
        Ok((self.slots.len() - 1, lease))
    }
}

// SAFETY: D3D12 resources and Arc tokens are free-threaded; reached under SNAPSHOTS.
unsafe impl Send for TraceTextures {}

static SNAPSHOTS: Mutex<SnapshotRing<TraceTextures>> = Mutex::new(SnapshotRing::new());
static TRACES: Mutex<Vec<TraceFrame>> = Mutex::new(Vec::new());

fn blocked_once(why: &'static str) {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.contains(&why) {
        seen.push(why);
        tracing::info!(why, "RR trace: drawn capture unavailable");
    }
}

/// Whether the current run needs the reflection trace at all: RR must be
/// selected/healthy and either the hit guide or camera guide must be enabled.
pub(crate) fn wants_capture() -> bool {
    // Raw frames need the trace snapshot even when the stock GI-Ultra hit
    // guide is disabled. Stock capture keeps its full-resolution gate.
    let raw = state::armed() && state::frame_token().raw;
    if raw {
        return true;
    }
    if !crate::rrhit::full_res_reflections() {
        return false;
    }
    crate::rr::trace_wanted()
}

/// Whether these pipeline stage hashes are the drawn form of the reflection trace.
pub(crate) fn trace_ring_state() -> String {
    let traces = TRACES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|t| format!("{}:{}x{}:{:#x}", t.frame, t.render[0], t.render[1], t.depth_title))
        .collect::<Vec<_>>()
        .join(",");
    let slots = SNAPSHOTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .slots
        .iter()
        .map(|s| {
            format!(
                "{}x{}:{}:{}",
                s.key.distance_grid[0],
                s.key.distance_grid[1],
                s.key.distance_format,
                Arc::strong_count(&s.lease)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("traces=[{traces}] slots=[{slots}]")
}

pub(crate) fn trace_stages<'a>(mut hashes: impl Iterator<Item = &'a str>) -> bool {
    let mut vertex = false;
    let mut pixel = false;
    for hash in &mut hashes {
        if hash == TRACE_VERTEX {
            vertex = true;
        } else if TRACE_PIXELS.contains(&hash) {
            pixel = true;
        }
    }
    vertex && pixel
}

fn texture(view: View) -> Option<(usize, Arc<HostTexture>)> {
    let resource = match view {
        View::Shader(resource, _) | View::Unordered(resource, ..) => resource,
        _ => return None,
    };
    let copy = crate::resource::host_copy(resource as This)?;
    Some((resource, copy))
}

fn constant_view(view: View) -> Option<(u64, u64)> {
    match view {
        View::Constant(address, size) => Some((address, u64::from(size))),
        view => crate::descriptor::host::buffer_range(&view),
    }
}

fn read_view_bytes<const N: usize>(view: View) -> Option<[u8; N]> {
    let (address, size) = constant_view(view)?;
    let address = usize::try_from(address).ok()?;
    address.checked_add(N)?;
    if address == 0 || size < N as u64 || crate::regions::touches_taken(address, N) {
        return None;
    }
    let mut bytes = [0u8; N];
    crate::host::read_into(address as *const u8, &mut bytes).then_some(bytes)
}

fn frame_value(lookup: &dyn Fn(usize, u64) -> Option<View>) -> Option<u32> {
    let view = lookup(FRAME.0, FRAME.1)?;
    let Some(bytes) = read_view_bytes::<FRAME_BYTES>(view.clone()) else {
        static UNREADABLE: AtomicU64 = AtomicU64::new(0);
        let n = UNREADABLE.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 8 || n % 300 == 0 {
            tracing::warn!(n, view = ?view, "LARP_RR_RAW_FRAME unreadable");
        }
        return None;
    };
    let at = FRAME_VALUE;
    Some(u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]))
}

/// The frame token observed in the shader constants, or the currently issued
/// token when the constants live in a GPU-owned ("taken") buffer whose CPU
/// copy is stale in VODKA's fed frame heap. VODKA's own constant path resolves
/// such a CBV through the shadow/card copy; the raw bind decision needs a CPU
/// value at recording time, so it uses the title's just-issued token instead.
fn lookup_frame(lookup: &dyn Fn(usize, u64) -> Option<View>) -> (Option<u32>, &'static str) {
    if let Some(value) = frame_value(lookup) {
        return (Some(value), "constant");
    }
    let token = state::frame_token();
    if !token.issued {
        return (None, "missing");
    }
    static FALLBACK: AtomicU64 = AtomicU64::new(0);
    let n = FALLBACK.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 8 || n % 600 == 0 {
        tracing::info!(n, frame = token.title_frame, raw = token.raw, "LARP_RR_RAW_FRAME current_fallback");
    }
    (Some(token.title_frame), "fallback")
}

fn frame_or_current(lookup: &dyn Fn(usize, u64) -> Option<View>) -> Option<u32> {
    lookup_frame(lookup).0
}

/// The token one of the five raw programs binds under, found from the frame
/// value in its constants. MATERIAL resolves through the same frame value;
/// it never guesses another frame's raw token.
pub(crate) fn bind_token(program: u64, lookup: &dyn Fn(usize, u64) -> Option<View>) -> state::Token {
    let value = frame_or_current(lookup);
    if program == state::MATERIAL {
        state::bind_dither(value)
    } else {
        state::bind(program, value)
    }
}

fn snapshot_texture(device: &ID3D12Device, width: u32, height: u32, format: DXGI_FORMAT) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(width),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain committed stable copy in a compute-readable state.
    unsafe {
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, SNAP_REST, None, &mut made)
            .map_err(|e| format!("trace snapshot texture {width}x{height} fmt={}: {e}", format.0))?;
    }
    let made = made.ok_or_else(|| "trace snapshot texture returned none".to_owned())?;
    crate::hostmem::committed(crate::hostmem::Pool::RayReconstruction, &heap, &made);
    Ok(made)
}

fn copy_box(width: u32, height: u32) -> D3D12_BOX {
    D3D12_BOX { left: 0, top: 0, front: 0, right: width, bottom: height, back: 1 }
}

fn snapshot_trace(
    list: &HostList,
    distance: &Arc<HostTexture>,
    owners: &Arc<HostTexture>,
    depth: &Arc<HostTexture>,
) -> Result<(ID3D12Resource, ID3D12Resource, ID3D12Resource, Arc<()>, SnapshotKey), String> {
    let device = crate::host::host().map(|h| h.device.clone()).ok_or_else(|| "host device unavailable".to_owned())?;
    let dd = unsafe { distance.texture.GetDesc() };
    let od = unsafe { owners.texture.GetDesc() };
    let pd = unsafe { depth.texture.GetDesc() };
    let key = SnapshotKey {
        distance_grid: [dd.Width as u32, dd.Height],
        distance_format: dd.Format.0 as u32,
        owners_format: od.Format.0 as u32,
        depth_size: [pd.Width as u32, pd.Height],
        depth_format: pd.Format.0 as u32,
    };
    // Validate every source layout and prepare all barriers before recording
    // anything. A failure here must leave the command list untouched.
    let sources = [distance, owners, depth];
    let sizes = [
        (key.distance_grid[0], key.distance_grid[1]),
        (key.distance_grid[0], key.distance_grid[1]),
        (key.depth_size[0], key.depth_size[1]),
    ];
    let mut enter: SmallVec<[crate::barriers::Texture; 3]> = SmallVec::new();
    let mut restore: SmallVec<[crate::barriers::Texture; 3]> = SmallVec::new();
    for source in sources {
        let Some(layout) = list.layout_of_now(source, 0) else {
            return Err("trace source layout is untracked".to_owned());
        };
        if layout == crate::barriers::LAYOUT_UNDEFINED {
            return Err("trace source layout is undefined".to_owned());
        }
        let [to, back] = crate::barriers::around(&source.texture, crate::barriers::WHOLE, layout, crate::barriers::ACCESS_COPY_SOURCE);
        enter.push(to);
        restore.push(back);
    }

    let (slot_distance, slot_owners, slot_depth, lease) = {
        let mut ring = SNAPSHOTS.lock().unwrap_or_else(|e| e.into_inner());
        let (index, lease) = ring.acquire(key, |key| {
            Ok(TraceTextures {
                distance: snapshot_texture(&device, key.distance_grid[0], key.distance_grid[1], dd.Format)?,
                owners: snapshot_texture(&device, key.distance_grid[0], key.distance_grid[1], od.Format)?,
                depth: snapshot_texture(&device, key.depth_size[0], key.depth_size[1], pd.Format)?,
            })
        })?;
        let textures = &ring.slots[index].value;
        (textures.distance.clone(), textures.owners.clone(), textures.depth.clone(), lease)
    };
    list.keep(&slot_distance);
    list.keep(&slot_owners);
    list.keep(&slot_depth);
    list.keep(&distance.texture);
    list.keep(&owners.texture);
    list.keep(&depth.texture);
    list.hold(Box::new(lease.clone()));

    list.flush_pending_barriers();
    record_textures(&list.list, &enter);
    // Source textures are now in COPY_SOURCE. Move all owned destinations to
    // COPY_DEST, perform the three copies, then restore every layout.
    for dest in [&slot_distance, &slot_owners, &slot_depth] {
        // SAFETY: open list; dest is one of our live snapshot textures in REST.
        unsafe { list.list.ResourceBarrier(&[crate::host::transition(dest, SNAP_REST, SNAP_COPY)]) };
    }
    for (i, (source, (width, height))) in sources.iter().zip(sizes).enumerate() {
        let dest = [&slot_distance, &slot_owners, &slot_depth][i];
        let region = copy_box(width, height);
        // SAFETY: an open list; both textures live and kept above; source has
        // already transitioned to COPY_SOURCE; dest is in COPY_DEST.
        unsafe {
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(dest),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&source.texture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, Some(&region));
        }
    }
    for dest in [&slot_distance, &slot_owners, &slot_depth] {
        // SAFETY: open list; dest returns to its compute-readable rest state.
        unsafe { list.list.ResourceBarrier(&[crate::host::transition(dest, SNAP_COPY, SNAP_REST)]) };
    }
    record_textures(&list.list, &restore);
    list.note_gpu_work();
    Ok((slot_distance, slot_owners, slot_depth, lease, key))
}

/// Captures the drawn reflection trace's inputs for the frame being recorded.
/// Called from the direct draw path once the draw has been prepared and run.
pub(crate) fn trace_draw(
    list: &HostList,
    viewport: Option<[f32; 4]>,
    lookup: impl Fn(usize, u64) -> Option<View>,
) {
    if !wants_capture() {
        return;
    }
    // Trace draw and DLSS gather both run on the title's recording thread, so
    // the render-frame counter is stable across them. `queue::presented()`
    // advances on the presenting thread and can move between the trace draw
    // and the evaluation of the same frame, splitting the snapshot key by one.
    let frame = crate::frame::current();
    // Release leases held by traces that can no longer be evaluated before
    // asking the snapshot ring for a slot.
    TRACES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|t| t.frame + TRACE_FRAME_LAG + 1 >= frame);
    let Some([x, y, w, h]) = viewport else {
        blocked_once("no viewport");
        return;
    };
    if x != 0.0 || y != 0.0 || !w.is_finite() || !h.is_finite() || w < 1.0 || h < 1.0 {
        return;
    }
    let render = [w.round() as u32, h.round() as u32];
    if render[0] == 0 || render[1] == 0 {
        return;
    }
    let Some(camera_view) = lookup(DRAWN_VIEW.0, DRAWN_VIEW.1) else {
        blocked_once("camera view not bound");
        return;
    };
    let Some(bytes) = read_view_bytes::<VIEW_BYTES>(camera_view) else {
        blocked_once("camera constants unreadable");
        return;
    };
    let Some(camera) = TraceCamera::of_bytes(&bytes) else {
        blocked_once("camera constants rejected");
        return;
    };

    let raw_token = state::armed() && state::frame_token().raw;
    let hit = raw_token || crate::rr::hit_guide_enabled();
    {
        static SEEN: AtomicU64 = AtomicU64::new(0);
        let n = SEEN.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 6 || n % 300 == 0 {
            tracing::info!(n, frame, presented = crate::queue::presented(),
                render = format_args!("{}x{}", render[0], render[1]), raw_token, hit,
                state = %trace_ring_state(), "LARP_RR_TRACE draw");
        }
    }
    let mut depth_title = 0usize;
    let mut trace_lease: Option<Arc<()>> = None;
    let (grid, distance, owners, depth) = if hit {
        let Some(distance_view) = lookup(DRAWN_DISTANCE.0, DRAWN_DISTANCE.1) else {
            blocked_once("distance view not bound");
            return;
        };
        let Some((_, distance)) = texture(distance_view) else {
            blocked_once("distance view is not a host texture");
            return;
        };
        let Some(owners_view) = lookup(DRAWN_OWNERS.0, DRAWN_OWNERS.1) else {
            blocked_once("owners view not bound");
            return;
        };
        let Some((_, owners)) = texture(owners_view) else {
            blocked_once("owners view is not a host texture");
            return;
        };
        let Some(depth_view) = lookup(TRACE_DEPTH.0, TRACE_DEPTH.1) else {
            blocked_once("depth view not bound");
            return;
        };
        let Some((depth_title_id, depth)) = texture(depth_view) else {
            blocked_once("depth view is not a host texture");
            return;
        };
        depth_title = crate::resource::canonical_texture(depth_title_id as This) as usize;
        let distance_desc = unsafe { distance.texture.GetDesc() };
        let owners_desc = unsafe { owners.texture.GetDesc() };
        let depth_desc = unsafe { depth.texture.GetDesc() };
        let single_2d = |d: &D3D12_RESOURCE_DESC| {
            d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
                && d.DepthOrArraySize == 1
                && d.SampleDesc.Count == 1
                && d.Width >= 1
                && d.Height >= 1
                && d.Width <= u64::from(u32::MAX)
        };
        if !single_2d(&distance_desc) || !single_2d(&owners_desc) || !single_2d(&depth_desc) {
            blocked_once("trace texture shape unsupported");
            return;
        }
        if distance_desc.Format != DXGI_FORMAT_R16G16_FLOAT || owners_desc.Format != DXGI_FORMAT_R32_UINT {
            blocked_once("trace texture format unsupported");
            return;
        }
        let grid = [distance_desc.Width as u32, distance_desc.Height];
        if [owners_desc.Width as u32, owners_desc.Height] != grid {
            blocked_once("owners extent differs from distance");
            return;
        }
        if !matches!(depth_desc.Format.0, 19 | 39 | 41) {
            blocked_once("depth texture format unsupported");
            return;
        }
        if grid != render && grid != [render[0].div_ceil(2), render[1].div_ceil(2)] {
            return;
        }
        let (snap_distance, snap_owners, snap_depth, lease, _key) = match snapshot_trace(list, &distance, &owners, &depth) {
            Ok(v) => v,
            Err(why) => {
                static FAILED: AtomicU64 = AtomicU64::new(0);
                let n = FAILED.fetch_add(1, Ordering::Relaxed) + 1;
                if n <= 8 || n % 120 == 0 {
                    tracing::info!(n, frame, %why, state = %trace_ring_state(), "RR trace: cannot snapshot drawn trace inputs");
                }
                return;
            }
        };
        {
            static CAPTURED: AtomicU64 = AtomicU64::new(0);
            let n = CAPTURED.fetch_add(1, Ordering::Relaxed) + 1;
            if n <= 8 || n % 300 == 0 {
                tracing::info!(n, frame, render = format_args!("{}x{}", render[0], render[1]),
                    grid = format_args!("{}x{}", grid[0], grid[1]), "LARP_RR_TRACE captured");
            }
        }
        trace_lease = Some(lease);
        (grid, Some(snap_distance), Some(snap_owners), Some(snap_depth))
    } else {
        ([0, 0], None, None, None)
    };
    let trace = TraceFrame {
        frame,
        render,
        grid,
        depth_title,
        distance,
        owners,
        depth,
        camera,
        lease: trace_lease.unwrap_or_else(|| Arc::new(())),
    };
    {
        let mut traces = TRACES.lock().unwrap_or_else(|e| e.into_inner());
        // Keep only the current and recent recording frames so stale traces
        // cannot retain snapshot leases and exhaust the ring.
        traces.retain(|t| t.frame + TRACE_FRAME_LAG + 1 >= frame);
        if let Some(existing) = traces.iter_mut().find(|t| t.frame == frame && t.render == render) {
            *existing = trace;
            return;
        }
        if traces.len() >= TRACES_KEPT {
            let remove = traces.len() - TRACES_KEPT + 1;
            traces.drain(..remove);
        }
        traces.push(trace);
    }
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tracing::info!(
            frame,
            render = format_args!("{}x{}", render[0], render[1]),
            grid = format_args!("{}x{}", grid[0], grid[1]),
            "RR trace: drawn reflection trace captured into owned snapshots"
        );
    }
}

/// Whether a captured trace's canonical depth identity belongs to the depth
/// resource being evaluated. Camera-only traces (`captured == 0`) and callers
/// without a depth identity only match on frame/render.
fn depth_matches(captured: usize, current: Option<usize>) -> bool {
    captured == 0 || current.is_none_or(|depth| depth == captured)
}

/// The captured trace for `frame` at `render`, if the drawn trace ran this
/// frame and, when a hit trace was captured, for the same canonical depth
/// resource as the G-buffer being evaluated.
pub(crate) fn for_frame(frame: u64, render: [u32; 2], depth_title: Option<usize>) -> Option<TraceFrame> {
    let mut traces = TRACES.lock().unwrap_or_else(|e| e.into_inner());
    // Anything older than the trace window is stale for evaluation too; its
    // snapshot lease must be released even if no newer trace draw pruned it.
    traces.retain(|t| t.frame + TRACE_FRAME_LAG + 1 >= frame);
    let min_frame = frame.saturating_sub(TRACE_FRAME_LAG);
    let mut rejected_depth = None;
    // Pick the newest matching snapshot the title recorded before this
    // evaluation, even if the pacing counter ticked one or two frames since
    // its draw was recorded.
    let found = traces.iter().rev().find(|t| {
        if t.frame > frame || t.frame < min_frame || t.render != render {
            return false;
        }
        if depth_matches(t.depth_title, depth_title) {
            true
        } else {
            rejected_depth = Some((t.depth_title, depth_title.unwrap_or(0)));
            false
        }
    });
    if found.is_none() {
        static MISSED: AtomicU64 = AtomicU64::new(0);
        let n = MISSED.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 8 || n % 300 == 0 {
            let available = traces
                .iter()
                .map(|t| format!("{}:{}x{}:{:#x}", t.frame, t.render[0], t.render[1], t.depth_title))
                .collect::<Vec<_>>()
                .join(",");
            tracing::info!(n, frame, presented = crate::queue::presented(),
                render = format_args!("{}x{}", render[0], render[1]),
                depth = format_args!("{:#x}", depth_title.unwrap_or(0)), available,
                rejected_depth = ?rejected_depth, "LARP_RR_TRACE for_frame miss");
        }
        if let Some((captured, current)) = rejected_depth {
            static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::info!(
                    frame,
                    captured_depth = format_args!("{captured:#x}"),
                    current_depth = format_args!("{current:#x}"),
                    "RR trace: rejected trace whose canonical depth identity differs from the evaluated depth"
                );
            }
        }
    }
    let trace = found?;
    {
        static MATCHED: AtomicU64 = AtomicU64::new(0);
        let n = MATCHED.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 8 || n % 300 == 0 {
            tracing::info!(n, frame, trace_frame = trace.frame, lag = frame.saturating_sub(trace.frame),
                render = format_args!("{}x{}", render[0], render[1]), "LARP_RR_TRACE for_frame matched");
        }
    }
    Some(TraceFrame {
        frame: trace.frame,
        render: trace.render,
        grid: trace.grid,
        depth_title: trace.depth_title,
        distance: trace.distance.clone(),
        owners: trace.owners.clone(),
        depth: trace.depth.clone(),
        camera: trace.camera,
        lease: Arc::clone(&trace.lease),
    })
}

pub(crate) fn clear() {
    TRACES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    RAYS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    EVAL_RAW.store(false, Ordering::Relaxed);
}

/// How a compute pass samples a title depth texture: its typeless formats map
/// to a depth-readable float view; non-depth formats pass through.
pub(crate) fn depth_srv_format(format: DXGI_FORMAT) -> Option<DXGI_FORMAT> {
    match format {
        DXGI_FORMAT_R32G8X24_TYPELESS => Some(DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS),
        DXGI_FORMAT_R32_FLOAT | DXGI_FORMAT_R32_TYPELESS => Some(DXGI_FORMAT_R32_FLOAT),
        _ => None,
    }
}


// ---------------------------------------------------------------------------
// Raw host passes and title compute-dispatch roles (C4/C5).
// Adapted from LMB v0.8.0 (larp-more-better) `rrraw.rs` / `rrraw/state.rs`
// (GPL-3.0-or-later; LMB credits Beer for raw reflection RR).
// ---------------------------------------------------------------------------

type Slot = (usize, u64);
type Lookup<'a> = &'a dyn Fn(usize, u64) -> Option<View>;

const SCALES: Slot = (0, 176);
const EXPOSURE: Slot = (0, 688);
const RAYS_SLOT: Slot = (1, 136);
const SAMPLES: Slot = (1, 48);
const MATERIAL: Slot = (1, 96);
const OUTPUTS: [Slot; 2] = [(1, 120), (1, 136)];
const LAYER_SAMPLES: Slot = (1, 72);
const LAYER_OWNERS: Slot = (1, 40);
const LAYER_OUTPUTS: [Slot; 2] = [(1, 80), (1, 88)];

static EVAL_RAW: AtomicBool = AtomicBool::new(false);
static ENERGY_RECORDED: AtomicU64 = AtomicU64::new(0);
static LAYER_RECORDED: AtomicU64 = AtomicU64::new(0);

const RAW_TRACE_EVENTS: usize = 256;
const RAW_TRACE_DUMPS: u64 = 3;
static RAW_TRACE: Mutex<Option<Vec<String>>> = Mutex::new(None);
static RAW_TRACE_DUMP_COUNT: AtomicU64 = AtomicU64::new(0);
static RAW_TRACE_MISSING: Mutex<Vec<(u16, std::time::Instant)>> = Mutex::new(Vec::new());
const RAW_TRACE_MISSING_KEPT: usize = 16;
const RAW_TRACE_AFTER_EVENTS: u32 = 96;
const RAW_TRACE_AFTER_REFUSALS: u32 = 3;
static RAW_TRACE_AFTER_LEFT: AtomicU64 = AtomicU64::new(0);
static RAW_TRACE_AFTER_REFUSALS_SEEN: AtomicU64 = AtomicU64::new(0);
static RAW_TRACE_AFTER_SINCE: Mutex<Option<(state::Token, std::time::Instant)>> = Mutex::new(None);

fn raw_trace_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("LARP_RR_RAW_TRACE").is_ok_and(|v| v == "1"))
}

/// Opt-in lightweight log of prepass waits only (`LARP_RR_RAW_WAIT_DIAG=1`),
/// without the per-hook ring snapshots of `LARP_RR_RAW_TRACE`.
fn raw_wait_diag_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("LARP_RR_RAW_WAIT_DIAG")
            .is_ok_and(|v| matches!(v.trim(), "1" | "on" | "true" | "yes"))
    })
}

fn raw_trace(event: impl FnOnce() -> String) {
    if !raw_trace_enabled() {
        return;
    }
    let event = format!("tid={:?} {}", std::thread::current().id(), event());
    {
        let mut slot = RAW_TRACE.lock().unwrap_or_else(|e| e.into_inner());
        let ring = slot.get_or_insert_with(|| Vec::with_capacity(RAW_TRACE_EVENTS));
        if ring.len() == RAW_TRACE_EVENTS {
            ring.remove(0);
        }
        ring.push(event.clone());
    }
    if RAW_TRACE_AFTER_LEFT
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |left| left.checked_sub(1))
        .is_ok()
    {
        let (token, elapsed) = RAW_TRACE_AFTER_SINCE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map(|(token, at)| (token_trace(token), at.elapsed().as_micros()))
            .unwrap_or_else(|| ("none".to_owned(), 0));
        let left = RAW_TRACE_AFTER_LEFT.load(Ordering::Relaxed);
        tracing::info!("LARP_RR_RAW_AFTER left={left} refused={token} us={elapsed} {event}");
    }
}

fn raw_trace_window(token: state::Token, events: u64) {
    if !raw_trace_enabled() {
        return;
    }
    *RAW_TRACE_AFTER_SINCE.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((token, std::time::Instant::now()));
    RAW_TRACE_AFTER_LEFT.store(events, Ordering::Release);
}

fn raw_trace_after_refusal(token: state::Token) {
    if !raw_trace_enabled() {
        return;
    }
    let n = RAW_TRACE_AFTER_REFUSALS_SEEN.fetch_add(1, Ordering::Relaxed) + 1;
    if n > u64::from(RAW_TRACE_AFTER_REFUSALS) {
        return;
    }
    raw_trace_window(token, u64::from(RAW_TRACE_AFTER_EVENTS));
}

/// Trace of a title-frame token issue (`LARP_RR_RAW_TRACE=1` only).
pub(super) fn trace_issue(token: state::Token, asked: bool, wanted: bool) {
    if !raw_trace_enabled() {
        return;
    }
    raw_trace(|| format!("issue token={} asked={asked} wanted={wanted}", token_trace(token)));
}

fn token_trace(token: state::Token) -> String {
    format!("{}:{}:{}", token.serial, token.title_frame, u8::from(token.raw))
}

fn rays_snapshot() -> String {
    if !raw_trace_enabled() {
        return String::new();
    }
    let rays = RAYS.lock().unwrap_or_else(|e| e.into_inner());
    rays.iter()
        .map(|e| format!("{}:{}:{}:{}", e.token.serial, e.token.title_frame, u8::from(e.token.raw), u8::from(e.resolved)))
        .collect::<Vec<_>>()
        .join(",")
}

fn raw_trace_missing(serial: u16) {
    if !raw_trace_enabled() {
        return;
    }
    let mut missing = RAW_TRACE_MISSING.lock().unwrap_or_else(|e| e.into_inner());
    if missing.len() >= RAW_TRACE_MISSING_KEPT {
        missing.remove(0);
    }
    missing.push((serial, std::time::Instant::now()));
}

fn raw_trace_take_late_seen(serial: u16) -> Option<u128> {
    if !raw_trace_enabled() {
        return None;
    }
    let mut missing = RAW_TRACE_MISSING.lock().unwrap_or_else(|e| e.into_inner());
    let index = missing.iter().position(|(pending, _)| *pending == serial)?;
    Some(missing.remove(index).1.elapsed().as_micros())
}

fn raw_trace_dump(reason: &str) {
    if !raw_trace_enabled() {
        return;
    }
    let dump = RAW_TRACE_DUMP_COUNT.fetch_add(1, Ordering::Relaxed);
    if dump >= RAW_TRACE_DUMPS {
        return;
    }
    let events = RAW_TRACE.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    tracing::info!("LARP_RR_RAW_TRACE_DUMP dump={} reason={reason} events={}", dump + 1, events.len());
    for (index, event) in events.iter().enumerate() {
        tracing::info!("LARP_RR_RAW_TRACE {index} {event}");
    }
}

#[derive(Clone)]
struct Bound {
    copy: Arc<HostTexture>,
    words: Option<[u32; 10]>,
    alias: bool,
}

impl Bound {
    fn resource(&self) -> &ID3D12Resource {
        &self.copy.texture
    }

    fn format(&self) -> DXGI_FORMAT {
        self.words
            .map(|words| DXGI_FORMAT(crate::resource::pc_format(words[0]) as i32))
            .filter(|&format| format != DXGI_FORMAT_UNKNOWN)
            .unwrap_or_else(|| unsafe { self.copy.texture.GetDesc() }.Format)
    }

    fn srv(&self) -> Option<D3D12_SHADER_RESOURCE_VIEW_DESC> {
        self.words.map(|mut words| {
            words[0] = crate::resource::pc_format(words[0]);
            unsafe {
                std::ptr::read_unaligned(
                    std::ptr::from_ref(&words).cast::<D3D12_SHADER_RESOURCE_VIEW_DESC>(),
                )
            }
        })
    }

    fn target(&self) -> energy::PackedTarget<'_> {
        energy::PackedTarget {
            resource: self.resource(),
            format: self.format(),
        }
    }

    fn read(&self) -> (&Arc<HostTexture>, bool) {
        (&self.copy, self.alias)
    }
}

fn bound(lookup: Lookup<'_>, slot: Slot) -> Option<Bound> {
    bound_texture(lookup(slot.0, slot.1)?)
}

fn bound_texture(view: View) -> Option<Bound> {
    let (resource, words) = match view {
        View::Shader(resource, words) => (resource, words),
        View::Unordered(resource, _, words) => (resource, words),
        _ => return None,
    };
    let title = resource as This;
    Some(Bound {
        copy: crate::resource::host_copy(title)?,
        words,
        alias: crate::resource::alias_of(title).is_some(),
    })
}

fn constant_range(view: &View) -> Option<(u64, u64)> {
    match view {
        View::Constant(address, size) => Some((*address, u64::from(*size))),
        view => crate::descriptor::host::buffer_range(view),
    }
}

fn read_constants<const N: usize>(address: u64, size: u64) -> Option<[u8; N]> {
    let address = usize::try_from(address).ok()?;
    address.checked_add(N)?;
    if address == 0 || size < N as u64 || crate::regions::touches_taken(address, N) {
        return None;
    }
    let mut bytes = [0u8; N];
    crate::host::read_into(address as *const u8, &mut bytes).then_some(bytes)
}

enum ConstantSlice<const N: usize> {
    Cpu([u8; N]),
    Gpu { buffer: ID3D12Resource, offset: u64 },
}

impl<const N: usize> ConstantSlice<N> {
    fn energy<const M: usize>(&self, offsets: [usize; M]) -> energy::Constants<'_, [f32; M]> {
        match self {
            Self::Cpu(bytes) => energy::Constants::Cpu(offsets.map(|at| {
                f32::from_bits(u32::from_le_bytes([
                    bytes[at],
                    bytes[at + 1],
                    bytes[at + 2],
                    bytes[at + 3],
                ]))
            })),
            Self::Gpu { buffer, offset } => energy::Constants::Gpu(energy::BufferSlice {
                resource: buffer,
                offset: *offset,
                size: N as u32,
            }),
        }
    }
}

fn resolve_gpu_constant_slice<const N: usize>(
    list: &HostList,
    view: Option<View>,
) -> Option<ConstantSlice<N>> {
    let view = view?;
    let (address, size) = constant_range(&view)?;
    let len = u64::from(u32::try_from(N).ok()?);
    if address == 0 || len == 0 || size < len || !len.is_multiple_of(4) {
        return None;
    }
    let end = address.checked_add(len)?;
    let taken = crate::regions::touches_taken(usize::try_from(address).ok()?, N);
    let card_written = crate::host::late() && crate::host::flights_write(address as usize, end as usize);
    if !taken && !card_written {
        if let Some(bytes) = read_constants(address, size) {
            return Some(ConstantSlice::Cpu(bytes));
        }
    }
    let shadow = crate::shadow::find(address, len)?;
    if !shadow.only_held() {
        shadow.refresh(list, address, len, crate::askwhy::Ask::sized(crate::askwhy::Who::TableCbv, len));
    }
    let (buffer, offset) = if !shadow.only_held() || card_written || taken {
        list.card_constants_at(&shadow, address, len)?
    } else {
        (shadow.buffer.clone(), shadow.offset_in(address)?)
    };
    list.keep(&buffer);
    list.keep(&shadow.buffer);
    Some(ConstantSlice::Gpu { buffer, offset })
}

fn pinned_token(lookup: Lookup<'_>) -> state::Token {
    let visible = match frame_or_current(lookup) {
        Some(value) => state::token_of(Some(value)),
        None => state::frame_token(),
    };
    pinned_frame_token(visible)
}

fn asked() -> bool {
    state::decision().0
}

fn live_render() -> Result<[u32; 2], &'static str> {
    crate::dlss::dispatch_sizes()
        .map(|[w, h, _, _]| [w, h])
        .filter(|[w, h]| *w > 0 && *h > 0)
        .ok_or("no live render size for raw reflection pass")
}

fn ray_grid(rays: &ID3D12Resource, extent: [u32; 2]) -> Result<[u32; 2], &'static str> {
    let desc = unsafe { rays.GetDesc() };
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.DepthOrArraySize != 1
        || desc.SampleDesc.Count != 1
    {
        return Err("raw reflection ray words are not a single-sampled 2D texture");
    }
    let grid = [desc.Width as u32, desc.Height];
    if grid == extent || grid == extent.map(|n| n.div_ceil(2)) {
        Ok(grid)
    } else {
        Err("raw reflection ray grid is neither full nor half size")
    }
}

fn output_view(list: &HostList, view: View, slot: Slot, transition: bool) -> Result<(Bound, u32), &'static str> {
    match &view {
        View::Unordered(0, _, _) => return Err("null UAV"),
        View::Unordered(_, counter, _) if *counter != 0 => return Err("UAV has a counter"),
        View::Unordered(_, _, _) => {}
        View::Placed(true, _, _) => return Err("placed UAV has no native texture binding"),
        View::Shader(..) | View::Placed(false, ..) => return Err("descriptor is an SRV"),
        _ => return Err("descriptor is not a texture UAV"),
    }
    let words = match &view {
        View::Unordered(_, _, words) => *words,
        _ => None,
    };
    let target = bound_texture(view).ok_or("UAV has no host texture")?;
    if target.alias {
        return Err("UAV resolves to a separate alias copy");
    }
    let desc = unsafe { target.resource().GetDesc() };
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D
        || desc.DepthOrArraySize != 1
        || desc.SampleDesc.Count != 1
    {
        return Err("UAV is not a single-sampled non-array 2D texture");
    }
    if !desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) {
        return Err("host texture lacks ALLOW_UNORDERED_ACCESS");
    }
    if let Some(words) = words.as_ref() {
        let uav = unsafe {
            std::ptr::read_unaligned(std::ptr::from_ref(words).cast::<D3D12_UNORDERED_ACCESS_VIEW_DESC>())
        };
        if uav.ViewDimension != D3D12_UAV_DIMENSION_TEXTURE2D {
            return Err("UAV dimension is not Texture2D");
        }
        let part = unsafe { uav.Anonymous.Texture2D };
        if part.MipSlice != 0 || part.PlaneSlice != 0 {
            return Err("UAV does not select mip and plane zero");
        }
    }
    let layout = list
        .guide_layout_of_now(&target.copy, 0)
        .ok_or("UAV layout is untracked")?;
    if layout == crate::barriers::LAYOUT_UNDEFINED {
        return Err("UAV layout is UNDEFINED");
    }
    if !transition && !crate::barriers::holds(layout, crate::barriers::ACCESS_UNORDERED_ACCESS) {
        static FAILURES: AtomicU64 = AtomicU64::new(0);
        let n = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 4 || n % 300 == 0 {
            tracing::warn!(?slot, layout, local = ?list.layout_of_now(&target.copy, 0),
                recorded = target.copy.recorded_layout0(), "LARP_RR_RAW_OUTPUT layout_not_uav");
        }
        return Err("UAV layout does not allow unordered access");
    }
    Ok((target, layout))
}

fn output(list: &HostList, lookup: Lookup<'_>, slot: Slot, transition: bool) -> Result<(Bound, u32), &'static str> {
    let view = lookup(slot.0, slot.1).ok_or("descriptor missing")?;
    output_view(list, view, slot, transition)
}

/// Adapted from LMB v0.8.0 (b72e757) `rrraw::guides::surfaces::bracket`:
/// enter `before` -> UNORDERED_ACCESS for a raw layer pass and restore the
/// title's layout afterwards. Only the labels differ from the donor helper.
fn uav_bracket(texture: &ID3D12Resource, before: u32) -> [crate::barriers::Texture; 2] {
    let [mut enter, mut leave] = crate::barriers::around(
        texture,
        [0; 6],
        before,
        crate::barriers::ACCESS_SHADER_RESOURCE,
    );
    enter.layout[1] = crate::barriers::LAYOUT_UNORDERED_ACCESS;
    enter.access[1] = crate::barriers::ACCESS_UNORDERED_ACCESS;
    leave.layout[0] = crate::barriers::LAYOUT_UNORDERED_ACCESS;
    leave.access[0] = crate::barriers::ACCESS_UNORDERED_ACCESS;
    [enter, leave]
}

struct Readable<'a> {
    list: &'a HostList,
    back: Vec<crate::barriers::Texture>,
}

impl Drop for Readable<'_> {
    fn drop(&mut self) {
        if !self.back.is_empty() {
            crate::barriers::record_textures(&self.list.list, &self.back);
            self.list.note_gpu_work();
        }
    }
}

fn readable<'a>(
    list: &'a HostList,
    reads: &[(&Arc<HostTexture>, bool)],
) -> Result<Readable<'a>, &'static str> {
    list.flush_pending_barriers();
    let mut done: Vec<*const HostTexture> = Vec::with_capacity(reads.len());
    let (mut to, mut back) = (Vec::new(), Vec::new());
    for (copy, alias) in reads {
        if *alias || done.contains(&Arc::as_ptr(copy)) {
            continue;
        }
        done.push(Arc::as_ptr(copy));
        match list.guide_layout_of_now(copy, 0) {
            None => {}
            Some(crate::barriers::LAYOUT_UNDEFINED) => {
                return Err("a raw reflection input has no defined layout");
            }
            Some(layout) if crate::barriers::holds(layout, crate::barriers::ACCESS_SHADER_RESOURCE) => {}
            Some(layout) => {
                let [enter, leave] = crate::barriers::around(
                    &copy.texture,
                    crate::barriers::WHOLE,
                    layout,
                    crate::barriers::ACCESS_SHADER_RESOURCE,
                );
                to.push(enter);
                back.push(leave);
            }
        }
    }
    if !to.is_empty() {
        list.note_gpu_work();
        crate::barriers::record_textures(&list.list, &to);
    }
    Ok(Readable { list, back })
}

struct Opaque {
    samples: Bound,
    rays: Arc<HostTexture>,
    material: Bound,
    exposure: Bound,
    outputs: [Bound; 2],
    scales: ConstantSlice<8>,
    frame: ConstantSlice<FRAME_BYTES>,
    extent: [u32; 2],
}

fn opaque(
    list: &HostList,
    lookup: Lookup<'_>,
    rays: Option<Arc<HostTexture>>,
) -> Result<Opaque, &'static str> {
    let scales = resolve_gpu_constant_slice(list, lookup(SCALES.0, SCALES.1))
        .ok_or("the energy scale constants have no usable backing")?;
    let frame = resolve_gpu_constant_slice(list, lookup(FRAME.0, FRAME.1))
        .ok_or("the frame constants have no usable backing")?;
    let extent = live_render()?;
    let rays = rays.ok_or("the ray words of this frame were not seen")?;
    Ok(Opaque {
        samples: bound(lookup, SAMPLES).ok_or("the opaque samples are not bound")?,
        rays,
        material: bound(lookup, MATERIAL).ok_or("the material guide is not bound")?,
        exposure: bound(lookup, EXPOSURE).ok_or("the exposure is not bound")?,
        outputs: [
            output(list, lookup, OUTPUTS[0], false)?.0,
            output(list, lookup, OUTPUTS[1], false)?.0,
        ],
        scales,
        frame,
        extent,
    })
}

fn record_energy(
    list: &HostList,
    token: state::Token,
    opaque: &Opaque,
) -> Result<(), &'static str> {
    let grid = ray_grid(&opaque.rays.texture, opaque.extent)?;
    let plan = energy::plan(
        energy::Inputs {
            samples: opaque.samples.resource(),
            rays: &opaque.rays.texture,
            ray_grid: grid,
            material: opaque.material.resource(),
            material_srv: opaque.material.srv(),
            exposure: opaque.exposure.resource(),
            exposure_srv: opaque.exposure.srv(),
        },
        [opaque.outputs[0].target(), opaque.outputs[1].target()],
        opaque.extent,
        energy::Params {
            scales: opaque.scales.energy([0, 4]),
            frame: opaque.frame.energy([0x190, 0x90, 0x74]),
            keep_mask: token.knobs.keep,
            force_unit_factor: 0.0,
            tint: 1.0,
        },
    )?;
    let _readable = readable(
        list,
        &[
            (&opaque.rays, false),
            opaque.samples.read(),
            opaque.material.read(),
            opaque.exposure.read(),
        ],
    )?;
    plan.record(list);
    ENERGY_RECORDED.fetch_add(1, Ordering::Relaxed);
    state::note_energy();
    Ok(())
}

struct RaysEntry<T = Arc<HostTexture>> {
    token: state::Token,
    rays: T,
    resolved: bool,
}

struct PrepassPick<T> {
    token: state::Token,
    rays: T,
    lag: u16,
}

struct WaitedPrepass<T> {
    picked: Option<PrepassPick<T>>,
    waited: Option<Duration>,
    timed_out: bool,
}

static RAYS: Mutex<Vec<RaysEntry>> = Mutex::new(Vec::new());
static LAST_RESOLVED: Mutex<Option<state::Token>> = Mutex::new(None);
/// Signalled whenever a prepass ray observation is recorded, so a resolve hook
/// whose OPAQUE dispatch is still being translated on another recording thread
/// can wait for it instead of refusing the frame.
static PREPASS_SIGNAL: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
static PREPASS_WAIT_ARMED: AtomicBool = AtomicBool::new(true);
/// Bounded wait for the producer hook of the same frame. A wait that times out
/// disarms further waits until a prepass is seen again, so a genuinely missing
/// prepass keeps its immediate stock fallback on later frames.
const PREPASS_WAIT: Duration = Duration::from_millis(20);
/// Maximum issued-token lag between an OPAQUE prepass and the resolve/layer
/// passes of the same recorded frame. RING is 4, so three tokens behind the
/// current token are still present in the state ring.
const FRAME_TOKEN_LAG: u16 = 3;

fn prepass_lag(visible: u16, candidate: u16) -> Option<u16> {
    let lag = visible.wrapping_sub(candidate);
    (lag <= FRAME_TOKEN_LAG).then_some(lag)
}

fn matching_unresolved<T>(entry: &RaysEntry<T>, visible_serial: u16) -> Option<u16> {
    (!entry.resolved && entry.token.issued)
        .then(|| prepass_lag(visible_serial, entry.token.serial))
        .flatten()
}

/// The oldest unresolved prepass entry eligible for `visible`. Blocked tokens
/// (whose resolve already failed) are retired and skipped so a late prepass
/// cannot be paired with a later frame's resolve.
fn pick_locked<T>(
    entries: &mut [RaysEntry<T>],
    visible: state::Token,
    blocked: &dyn Fn(state::Token) -> bool,
) -> Option<(usize, u16)> {
    if !visible.issued {
        return None;
    }
    loop {
        let index = entries
            .iter()
            .position(|e| matching_unresolved(e, visible.serial).is_some())?;
        let token = entries[index].token;
        let lag = matching_unresolved(&entries[index], visible.serial).unwrap_or(0);
        entries[index].resolved = true;
        if blocked(token) {
            continue;
        }
        return Some((index, lag));
    }
}

fn pick_from<T: Clone>(
    table: &Mutex<Vec<RaysEntry<T>>>,
    visible: state::Token,
    blocked: &dyn Fn(state::Token) -> bool,
) -> Option<PrepassPick<T>> {
    let mut entries = table.lock().unwrap_or_else(|e| e.into_inner());
    let (index, lag) = pick_locked(&mut entries, visible, blocked)?;
    Some(PrepassPick {
        token: entries[index].token,
        rays: entries[index].rays.clone(),
        lag,
    })
}

fn table_has_serial<T>(table: &Mutex<Vec<RaysEntry<T>>>, serial: u16) -> bool {
    table
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|e| e.token.serial == serial)
}

fn signal_prepass(signal: &(Mutex<u64>, Condvar), armed: &AtomicBool) {
    let mut seq = signal.0.lock().unwrap_or_else(|e| e.into_inner());
    *seq = seq.wrapping_add(1);
    signal.1.notify_all();
    armed.store(true, Ordering::Relaxed);
}

/// Oldest unresolved prepass token still inside the state ring.
fn pending_prepass(visible: state::Token) -> Option<state::Token> {
    if !visible.issued {
        return None;
    }
    let rays = RAYS.lock().unwrap_or_else(|e| e.into_inner());
    rays.iter()
        .find(|e| matching_unresolved(e, visible.serial).is_some() && !state::blocked(e.token))
        .map(|e| e.token)
}

/// Waits for a concurrent prepass when a resolve of a raw/asked token has no
/// eligible pending entry yet. The queue and its signal are local parameters
/// so the exact production selection can be exercised with deterministic
/// entries. A wait that times out disarms further waits until a prepass is
/// recorded again, keeping genuinely missing prepasses on immediate fallback.
fn wait_for_prepass<T: Clone>(
    table: &Mutex<Vec<RaysEntry<T>>>,
    signal: &(Mutex<u64>, Condvar),
    armed: &AtomicBool,
    wait: Duration,
    visible: state::Token,
    blocked: &dyn Fn(state::Token) -> bool,
    waitable: &dyn Fn() -> bool,
    on_wait: &dyn Fn(),
) -> WaitedPrepass<T> {
    if !visible.issued {
        return WaitedPrepass { picked: None, waited: None, timed_out: false };
    }
    let mut picked = pick_from(table, visible, blocked);
    if picked.is_some() || !waitable() || !armed.load(Ordering::Relaxed) || blocked(visible) {
        return WaitedPrepass { picked, waited: None, timed_out: false };
    }
    // Sample the notification sequence before re-checking the queue so a
    // prepass recorded on another thread cannot slip in before the wait.
    let mut seq = *signal.0.lock().unwrap_or_else(|e| e.into_inner());
    picked = pick_from(table, visible, blocked);
    if picked.is_none() && !table_has_serial(table, visible.serial) {
        let started = Instant::now();
        let deadline = started + wait;
        on_wait();
        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            {
                let guard = signal.0.lock().unwrap_or_else(|e| e.into_inner());
                if *guard == seq {
                    let (guard, _) = signal.1
                        .wait_timeout(guard, deadline - now)
                        .unwrap_or_else(|e| e.into_inner());
                    seq = *guard;
                } else {
                    seq = *guard;
                }
            }
            picked = pick_from(table, visible, blocked);
            if picked.is_some() {
                break;
            }
        }
        let waited = started.elapsed();
        if picked.is_none() {
            armed.store(false, Ordering::Relaxed);
        }
        return WaitedPrepass { timed_out: picked.is_none(), picked, waited: Some(waited) };
    }
    WaitedPrepass { picked, waited: None, timed_out: false }
}

/// Consume the oldest unresolved prepass for a resolve pass. A newer frame's
/// prepass may already have been recorded while the worker lags; FIFO order
/// keeps each resolve paired with its own OPAQUE pass so no prepass is left
/// without a resolve when its ring slot is reused. When translation threads
/// race and the resolve of a raw/asked frame is recorded first, wait briefly
/// for its prepass instead of refusing; a prepass that never arrives still
/// falls back to stock through the caller.
fn take_prepass_for_resolve(visible: state::Token, list_id: u64) -> Option<PrepassPick<Arc<HostTexture>>> {
    let outcome = wait_for_prepass(
        &RAYS,
        &PREPASS_SIGNAL,
        &PREPASS_WAIT_ARMED,
        PREPASS_WAIT,
        visible,
        &state::blocked,
        &|| visible.raw || asked(),
        &|| {
            let trace = raw_trace_enabled();
            if trace || raw_wait_diag_enabled() {
                let visible_text = token_trace(visible);
                let current_text = token_trace(state::frame_token());
                if trace {
                    raw_trace(|| {
                        format!(
                            "resolve_wait list={list_id} visible={visible_text} current={current_text} queue=[{}]",
                            rays_snapshot()
                        )
                    });
                    // Log the events during this wait immediately so a successful
                    // wait/repair is visible without needing a later refusal dump.
                    raw_trace_window(visible, 16);
                }
                tracing::info!(list = list_id, visible = %visible_text, current = %current_text, "LARP_RR_RAW_WAIT start");
            }
        },
    );
    if let Some(waited) = outcome.waited
        && (raw_trace_enabled() || raw_wait_diag_enabled())
    {
        let trace = raw_trace_enabled();
        let visible_text = token_trace(visible);
        let current_text = token_trace(state::frame_token());
        let got = outcome
            .picked
            .as_ref()
            .map_or("none".to_owned(), |p| token_trace(p.token));
        tracing::info!(
            list = list_id,
            visible = %visible_text,
            waited_us = waited.as_micros() as u64,
            picked = %got,
            timed_out = outcome.timed_out,
            "LARP_RR_RAW_WAIT end"
        );
        if trace {
            raw_trace(|| {
                format!(
                    "resolve_wait_end list={list_id} visible={visible_text} waited_us={} picked={got} timed_out={} current={current_text} queue=[{}]",
                    waited.as_micros(),
                    outcome.timed_out,
                    rays_snapshot()
                )
            });
        }
    }
    let Some(picked) = outcome.picked else {
        if raw_trace_enabled() {
            raw_trace(|| {
                format!(
                    "no_pick list={list_id} visible={} current={} queue=[{}]",
                    token_trace(visible),
                    token_trace(state::frame_token()),
                    rays_snapshot()
                )
            });
        }
        return None;
    };
    *LAST_RESOLVED.lock().unwrap_or_else(|e| e.into_inner()) = Some(picked.token);
    if raw_trace_enabled() {
        raw_trace(|| {
            format!(
                "pick list={list_id} visible={} chosen={} lag={} queue=[{}]",
                token_trace(visible),
                token_trace(picked.token),
                picked.lag,
                rays_snapshot()
            )
        });
    }
    static FALLBACK: AtomicU64 = AtomicU64::new(0);
    let n = FALLBACK.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 8 || n % 300 == 0 {
        tracing::info!(n, visible = visible.serial, visible_frame = visible.title_frame,
            chosen = picked.token.serial, chosen_frame = picked.token.title_frame, lag = picked.lag,
            visible_raw = visible.raw, chosen_raw = picked.token.raw,
            "LARP_RR_RAW_PREPASS resolve_pick");
    }
    Some(picked)
}

/// The frame token for water/alpha and other non-prepass sightings: follow the
/// oldest pending prepass if one exists, else the frame just resolved. This
/// keeps all sightings of a worker-recorded frame on its own token even when
/// issue_token has advanced by one or two frames.
fn pinned_frame_token(visible: state::Token) -> state::Token {
    if !visible.issued {
        return visible;
    }
    if let Some(token) = pending_prepass(visible) {
        return token;
    }
    if let Some(token) = *LAST_RESOLVED.lock().unwrap_or_else(|e| e.into_inner()) {
        if token.issued && prepass_lag(visible.serial, token.serial).is_some() {
            return token;
        }
    }
    visible
}

fn rays_seen(list: &HostList, lookup: Lookup<'_>) {
    let list_id = list.id();
    let (observed, source) = lookup_frame(lookup);
    let token = match observed {
        Some(value) => state::token_of(Some(value)),
        None => crate::rrraw::frame_token(),
    };
    if !token.issued || !(token.raw || asked()) {
        if raw_trace_enabled() {
            raw_trace(|| {
                format!(
                    "seen_skip list={list_id} token={} current={} obs={observed:?} src={source} queue=[{}]",
                    token_trace(token),
                    token_trace(state::frame_token()),
                    rays_snapshot()
                )
            });
        }
        return;
    }
    let Some(rays) = bound(lookup, RAYS_SLOT) else {
        if raw_trace_enabled() {
            raw_trace(|| {
                format!(
                    "seen_skip list={list_id} token={} current={} obs={observed:?} src={source} reason=no_rays_view queue=[{}]",
                    token_trace(token),
                    token_trace(state::frame_token()),
                    rays_snapshot()
                )
            });
        }
        return;
    };
    if state::blocked(token) {
        // A prepass recorded after this token's resolve already failed must
        // not resurrect it for a later frame's resolve to consume.
        if raw_trace_enabled() {
            let late = raw_trace_take_late_seen(token.serial);
            raw_trace(|| {
                format!(
                    "seen blocked list={list_id} token={} current={} obs={observed:?} src={source} late_us={late:?} queue=[{}]",
                    token_trace(token),
                    token_trace(state::frame_token()),
                    rays_snapshot()
                )
            });
        }
        return;
    }
    let mut kept = RAYS.lock().unwrap_or_else(|e| e.into_inner());
    let action = if let Some(entry) = kept.iter_mut().find(|e| e.token.serial == token.serial) {
        let was = entry.resolved;
        entry.token = token;
        entry.rays = rays.copy;
        was.then_some("update_resolved").unwrap_or("update_pending")
    } else {
        kept.push(RaysEntry { token, rays: rays.copy, resolved: false });
        "new"
    };
    if kept.len() > 16 {
        let drop = kept.len() - 16;
        kept.drain(..drop);
    }
    drop(kept);
    signal_prepass(&PREPASS_SIGNAL, &PREPASS_WAIT_ARMED);
    if raw_trace_enabled() {
        let late = raw_trace_take_late_seen(token.serial);
        raw_trace(|| {
            format!(
                "seen {action} list={list_id} token={} current={} obs={observed:?} src={source} late_us={late:?} queue=[{}]",
                token_trace(token),
                token_trace(state::frame_token()),
                rays_snapshot()
            )
        });
    }
}

fn resolved(list: &HostList, lookup: Lookup<'_>) -> bool {
    let list_id = list.id();
    let (observed, source) = lookup_frame(lookup);
    let Some(observed) = observed else {
        if raw_trace_enabled() {
            raw_trace(|| format!("resolve_missing_value list={list_id} current={} queue=[{}]", token_trace(state::frame_token()), rays_snapshot()));
        }
        static MISSING: AtomicU64 = AtomicU64::new(0);
        let n = MISSING.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 8 || n % 300 == 0 {
            tracing::warn!(n, "LARP_RR_RAW_RESOLVE frame_value_missing");
        }
        state::forget_resolve();
        state::note_sight(None, state::Sight::Blocked);
        return false;
    };
    let visible = state::token_of(Some(observed));
    if raw_trace_enabled() {
        raw_trace(|| {
            format!(
                "resolve_enter list={list_id} obs={observed} src={source} visible={} current={} queue=[{}]",
                token_trace(visible),
                token_trace(state::frame_token()),
                rays_snapshot()
            )
        });
    }
    let picked = take_prepass_for_resolve(visible, list_id);
    let token = picked.as_ref().map_or(visible, |picked| picked.token);
    let value = if token.issued { token.title_frame } else { observed };
    if !token.issued || !(token.raw || asked()) {
        state::resolved(value, true);
        if raw_trace_enabled() {
            raw_trace(|| format!("resolve_stock list={list_id} value={value} token={} current={}", token_trace(token), token_trace(state::frame_token())));
        }
        return false;
    }
    let rays = picked.map(|picked| picked.rays);
    let result = opaque(list, lookup, rays).and_then(|bindings| {
        if token.raw {
            record_energy(list, token, &bindings)?;
        }
        Ok(())
    });
    match result {
        Ok(()) => {
            if raw_trace_enabled() {
                raw_trace(|| {
                    format!(
                        "resolve_ok list={list_id} value={value} token={} current={} queue=[{}]",
                        token_trace(token),
                        token_trace(state::frame_token()),
                        rays_snapshot()
                    )
                });
            }
            static OK: AtomicU64 = AtomicU64::new(0);
            let n = OK.fetch_add(1, Ordering::Relaxed) + 1;
            if n <= 8 || n % 300 == 0 {
                tracing::info!(n, value, raw = token.raw, "LARP_RR_RAW_RESOLVE ok");
            }
            state::resolved(value, true);
            token.raw
        }
        Err(why) => {
            if raw_trace_enabled() {
                raw_trace(|| {
                    format!(
                        "resolve_refused list={list_id} value={value} token={} current={} why=\"{why}\" queue=[{}]",
                        token_trace(token),
                        token_trace(state::frame_token()),
                        rays_snapshot()
                    )
                });
                if token.raw {
                    raw_trace_missing(token.serial);
                    raw_trace_dump(why);
                    raw_trace_after_refusal(token);
                }
            }
            {
                let mut last = LAST_RESOLVED.lock().unwrap_or_else(|e| e.into_inner());
                if *last == Some(token) {
                    *last = None;
                }
            }
            static REFUSED: AtomicU64 = AtomicU64::new(0);
            let n = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
            if token.raw || n <= 8 || n % 300 == 0 {
                tracing::warn!(n, value, raw = token.raw, why, "LARP_RR_RAW_RESOLVE refused");
            }
            state::resolved(value, false);
            false
        }
    }
}

struct Layered {
    samples: Bound,
    owners: Bound,
    outputs: [(Bound, u32); 2],
    extent: [u32; 2],
}

/// LMB v0.8.0 (b72e757) `layer_outputs`: one usable output is mirrored into
/// the unused second binding; two failures remain an error.
fn merge_layer_outputs<T: Clone>(results: [Result<T, &'static str>; 2]) -> Result<[T; 2], &'static str> {
    match results {
        [Ok(first), Ok(second)] => Ok([first, second]),
        [Ok(only), Err(_)] | [Err(_), Ok(only)] => Ok([only.clone(), only]),
        [Err(first), Err(_)] => Err(first),
    }
}

/// Whether the raw layer pass must bracket output `i` with an enter/restore
/// UAV transition. LMB `record_layer` skips the alias copy when both layer
/// outputs are the same resource.
fn layer_uav_transitions(layouts: [u32; 2], aliased: bool) -> [bool; 2] {
    [0, 1].map(|i| {
        !(i == 1 && aliased)
            && !crate::barriers::holds(layouts[i], crate::barriers::ACCESS_UNORDERED_ACCESS)
    })
}

fn layer_bindings(list: &HostList, lookup: Lookup<'_>) -> Result<Layered, &'static str> {
    list.flush_pending_barriers();
    // LMB v0.8.0 (b72e757) layer outputs: the title may leave them in a read
    // layout before binding them as a UAV. Accept that tracked layout and
    // bracket the raw layer pass with UAV transitions instead of refusing it.
    // LMB v0.8.1 (82a3657) also falls back to the tracked layout for outputs.
    let outputs = merge_layer_outputs([
        output(list, lookup, LAYER_OUTPUTS[0], true),
        output(list, lookup, LAYER_OUTPUTS[1], true),
    ])?;
    Ok(Layered {
        samples: bound(lookup, LAYER_SAMPLES).ok_or("the layer samples are not bound")?,
        owners: bound(lookup, LAYER_OWNERS).ok_or("the layer owners are not bound")?,
        outputs,
        extent: live_render()?,
    })
}

fn record_layer(
    list: &HostList,
    layer: layers::Layer,
    token: state::Token,
    layered: &Layered,
) -> Result<(), &'static str> {
    let [(first, first_layout), (second, second_layout)] = &layered.outputs;
    if [first, second].iter().any(|output| {
        output.resource() == layered.samples.resource() || output.resource() == layered.owners.resource()
    }) {
        return Err("a layer output aliases a layer input");
    }
    let plan = layers::plan(
        layer,
        layers::Inputs {
            samples: layered.samples.resource(),
            sample_format: layered.samples.format(),
            sample_srv: layered.samples.srv(),
            owners: layered.owners.resource(),
            owner_srv: layered.owners.srv(),
        },
        [first.target(), second.target()],
        layered.extent,
        token.knobs.keep,
        1.0,
    )?;
    let _readable = readable(list, &[layered.samples.read(), layered.owners.read()])?;
    let aliased = first.resource() == second.resource();
    let transitions = layer_uav_transitions([*first_layout, *second_layout], aliased);
    let (to, back): (Vec<_>, Vec<_>) = layered
        .outputs
        .iter()
        .enumerate()
        .filter_map(|(i, (target, layout))| {
            transitions[i].then(|| uav_bracket(target.resource(), *layout))
        })
        .map(|[enter, leave]| (enter, leave))
        .unzip();
    if !to.is_empty() {
        list.note_gpu_work();
        crate::barriers::record_textures(&list.list, &to);
    }
    plan.record(list);
    if !back.is_empty() {
        crate::barriers::record_textures(&list.list, &back);
    }
    LAYER_RECORDED.fetch_add(1, Ordering::Relaxed);
    state::note_layer(matches!(layer, layers::Layer::Water));
    Ok(())
}

fn layered(list: &HostList, layer: layers::Layer, lookup: Lookup<'_>) -> bool {
    let token = pinned_token(lookup);
    let value = token.issued.then_some(token.title_frame);
    let token = state::note_sight(value, state::Sight::Sibling);
    if !token.issued || !(token.raw || asked()) {
        return false;
    }
    let bindings = match layer_bindings(list, lookup) {
        Ok(bindings) => bindings,
        Err(why) => {
            if token.raw {
                state::taint(state::Taint::Refused(why));
            } else {
                blocked_once(why);
            }
            return false;
        }
    };
    if !token.raw {
        return false;
    }
    match record_layer(list, layer, token, &bindings) {
        Ok(()) => true,
        Err(why) => {
            state::taint(state::Taint::Refused(why));
            false
        }
    }
}

/// Runs what the raw chain owes after a title compute dispatch of `program`;
/// true when a host pass was recorded and the title's bind state must be set
/// again.
pub(crate) fn dispatched(list: &HostList, program: u64, lookup: Lookup<'_>) -> bool {
    let Some(role) = state::role_of(program) else {
        return false;
    };
    match role {
        state::Role::Sibling => false,
        state::Role::Prepass => {
            rays_seen(list, lookup);
            false
        }
        state::Role::Resolve => resolved(list, lookup),
        state::Role::Water => layered(list, layers::Layer::Water, lookup),
        state::Role::Alpha => layered(list, layers::Layer::Alpha, lookup),
        state::Role::StockOnly => {
            let token = pinned_token(lookup);
            state::note_sight(token.issued.then_some(token.title_frame), state::Sight::StockOnly);
            false
        }
        state::Role::SsrVariant => {
            let token = pinned_token(lookup);
            state::note_sight(token.issued.then_some(token.title_frame), state::Sight::SsrVariant);
            false
        }
        state::Role::ComputeForm | state::Role::ComputeTrace => {
            let token = pinned_token(lookup);
            state::note_sight(token.issued.then_some(token.title_frame), state::Sight::ComputeForm);
            false
        }
    }
}

static PREPARED: OnceLock<()> = OnceLock::new();

/// Builds the raw host compute passes once, on a boot that asked for raw and
/// whose arm was not refused. Called from title compute binds and presents so
/// raw tokens wait for the host pipelines before engaging.
pub(crate) fn prepare() {
    if !state::preparing() || PREPARED.get().is_some() {
        return;
    }
    if PREPARED.set(()).is_err() {
        return;
    }
    let made = |pass: state::HostPass, result: Result<(), &'static str>| {
        if let Err(why) = result {
            tracing::warn!(pass = pass.name(), why, "LARP_RR_RAW_HOST_PASS refused");
        }
        state::note_host_pso(pass, result.is_ok());
    };
    made(state::HostPass::Energy, energy::prepare());
    made(state::HostPass::Water, layers::prepare());
    made(state::HostPass::Alpha, layers::prepare());
    made(state::HostPass::Distance, crate::rr::prepare_trace_hit().map_err(|_| "trace hit guide failed"));
}

/// Arranges what the raw chain needs at this present.
pub(crate) fn present(_list: &HostList) {
    if state::armed() {
        prepare();
    }
}

/// The evaluate begun last runs raw reflection; raw guides replace the stock
/// hit-distance snapshot.
pub(crate) fn replaces_hit() -> bool {
    state::armed() && EVAL_RAW.load(Ordering::Relaxed)
}

/// The token an upscaler evaluate runs under: the one the opaque resolve of
/// this frame ran under.
pub(crate) fn begin_eval(reconstruction_capable: bool) -> state::Eval {
    let eval = state::begin_eval(reconstruction_capable);
    EVAL_RAW.store(eval.raw, Ordering::Relaxed);
    eval
}

/// Reports how the evaluate begun last ended.
pub(crate) fn evaluated(reconstructed: Option<bool>) -> bool {
    let continues = state::evaluated(reconstructed);
    if reconstructed != Some(true) {
        EVAL_RAW.store(false, Ordering::Relaxed);
    }
    continues
}

pub(crate) fn energy_recorded() -> u64 {
    ENERGY_RECORDED.load(Ordering::Relaxed)
}

pub(crate) fn layer_recorded() -> u64 {
    LAYER_RECORDED.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_outputs_tolerate_one_binding_and_transitions_skip_aliases() {
        use crate::barriers::{LAYOUT_GENERIC_READ, LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS};
        assert_eq!(merge_layer_outputs([Ok(1), Ok(2)]).unwrap(), [1, 2]);
        assert_eq!(merge_layer_outputs([Ok(1), Err("missing")]).unwrap(), [1, 1]);
        assert_eq!(merge_layer_outputs([Err("missing"), Ok(2)]).unwrap(), [2, 2]);
        assert_eq!(merge_layer_outputs::<u8>([Err("first"), Err("second")]), Err("first"));
        assert_eq!(
            layer_uav_transitions([LAYOUT_GENERIC_READ, LAYOUT_GENERIC_READ], false),
            [true, true],
            "a title read layout needs a UAV transition for the raw layer pass"
        );
        assert_eq!(
            layer_uav_transitions([LAYOUT_UNORDERED_ACCESS, LAYOUT_UNORDERED_ACCESS], false),
            [false, false],
            "already-UAV outputs need no transition"
        );
        let _ = LAYOUT_UNDEFINED;
        assert_eq!(
            layer_uav_transitions([LAYOUT_GENERIC_READ, LAYOUT_GENERIC_READ], true),
            [true, false],
            "aliased second output reuses the first output's transition"
        );
    }

    #[test]
    fn prepass_lag_stays_within_the_state_ring() {
        assert_eq!(prepass_lag(10, 10), Some(0));
        assert_eq!(prepass_lag(10, 9), Some(1));
        assert_eq!(prepass_lag(10, 7), Some(3));
        assert_eq!(prepass_lag(10, 6), None);
        assert_eq!(prepass_lag(1, u16::MAX), Some(2));
        assert_eq!(prepass_lag(2, u16::MAX), Some(3));
        assert_eq!(prepass_lag(3, u16::MAX), None);
    }

    #[test]
    fn trace_stages_needs_vertex_and_pixel() {
        assert!(trace_stages([TRACE_VERTEX, TRACE_PIXELS[0]].into_iter()));
        assert!(trace_stages([TRACE_PIXELS[1], TRACE_VERTEX].into_iter()));
        assert!(!trace_stages([TRACE_VERTEX].into_iter()));
        assert!(!trace_stages([TRACE_PIXELS[0]].into_iter()));
        assert!(!trace_stages(["71883e40620a567a", TRACE_VERTEX].into_iter()));
    }

    #[test]
    fn camera_parse_rejects_zeroed_bytes() {
        assert!(TraceCamera::of_bytes(&[0u8; VIEW_BYTES]).is_none());
    }

    #[test]
    fn depth_identity_accepts_matches_and_rejects_mismatches() {
        assert!(depth_matches(0, Some(0x1234)));
        assert!(depth_matches(0, None));
        assert!(depth_matches(0x1234, Some(0x1234)));
        assert!(depth_matches(0x1234, None));
        assert!(!depth_matches(0x1234, Some(0x5678)));
        assert!(!depth_matches(0x1234, Some(0)));
    }

    fn key(n: u32) -> SnapshotKey {
        SnapshotKey {
            distance_grid: [n, n],
            distance_format: 34,
            owners_format: 42,
            depth_size: [n, n],
            depth_format: 41,
        }
    }

    #[test]
    fn snapshot_ring_never_reuses_a_slot_held_by_a_consumer_after_producer_drops() {
        let mut ring: SnapshotRing<u32> = SnapshotRing::new();
        let (i, producer) = ring.acquire(key(1), |_| Ok(1)).unwrap();
        let consumer = Arc::clone(&ring.slots[i].lease);
        drop(producer);
        // Producer finished, but the consumer list still reads the snapshot: ring + consumer.
        assert_eq!(Arc::strong_count(&ring.slots[i].lease), 2);
        let (k, other) = ring.acquire(key(2), |_| Ok(2)).unwrap();
        assert_ne!(k, i, "busy slot must not be recycled for a new snapshot");
        drop(other);
        drop(consumer);
        assert_eq!(Arc::strong_count(&ring.slots[i].lease), 1);
        // Now a differing key may recycle it; the caller's lease is fresh.
        let (m, next) = ring.acquire(key(3), |_| Ok(3)).unwrap();
        assert_eq!(ring.slots[m].value, 3);
        assert_eq!(Arc::strong_count(&ring.slots[m].lease), 2, "ring holds one lease, caller one");
        drop(next);
    }

    #[test]
    fn snapshot_ring_caps_in_flight_leases_and_recovers_after_drop() {
        let mut ring: SnapshotRing<u32> = SnapshotRing::new();
        let mut leases = Vec::new();
        for n in 0..SNAPSHOT_SLOTS as u32 {
            let (_, lease) = ring.acquire(key(n), |_| Ok(n)).unwrap();
            leases.push((n, lease));
        }
        assert!(ring.acquire(key(99), |_| Ok(99)).is_err());
        // Dropping one consumer lease frees a slot even though the other three
        // remain in flight.
        leases.remove(1);
        let (_, fresh) = ring.acquire(key(99), |_| Ok(99)).unwrap();
        assert_eq!(ring.slots.len(), SNAPSHOT_SLOTS);
        drop(fresh);
        drop(leases);
    }

    fn prepass_token(serial: u16, frame: u32, raw: bool) -> state::Token {
        state::Token {
            title_frame: frame,
            serial,
            raw,
            issued: true,
            knobs: state::Knobs::BOOT,
        }
    }

    fn prepass_entry(serial: u16, frame: u32, raw: bool, rays: u32) -> RaysEntry<u32> {
        RaysEntry {
            token: prepass_token(serial, frame, raw),
            rays,
            resolved: false,
        }
    }

    #[test]
    fn resolve_wait_picks_a_prepass_recorded_after_the_resolve_started() {
        use std::sync::atomic::Ordering;
        let table = Arc::new(Mutex::new(Vec::new()));
        let signal = Arc::new((Mutex::new(0u64), Condvar::new()));
        let armed = Arc::new(AtomicBool::new(true));
        let visible = prepass_token(42, 13, true);
        let (producer_table, producer_signal, producer_armed) =
            (table.clone(), signal.clone(), armed.clone());
        let producer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(12));
            producer_table
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(prepass_entry(42, 13, true, 7));
            signal_prepass(&producer_signal, &producer_armed);
        });
        let started = Instant::now();
        let outcome = wait_for_prepass(
            &table,
            &signal,
            &armed,
            Duration::from_millis(500),
            visible,
            &|_| false,
            &|| true,
            &|| {},
        );
        producer.join().unwrap();
        let picked = outcome.picked.expect("the late prepass of the same token is paired");
        assert_eq!(picked.token, visible);
        assert_eq!(picked.rays, 7);
        assert_eq!(picked.lag, 0);
        assert!(!outcome.timed_out);
        assert!(outcome.waited.is_some(), "the queue was empty before the producer ran");
        assert!(started.elapsed() >= Duration::from_millis(5));
        assert!(armed.load(Ordering::Relaxed));
        assert!(table.lock().unwrap()[0].resolved, "the picked prepass is consumed once");
    }

    #[test]
    fn resolve_wait_timeout_refuses_and_disarms_until_a_prepass_is_recorded() {
        use std::sync::atomic::Ordering;
        let table = Mutex::new(Vec::new());
        let signal = (Mutex::new(0u64), Condvar::new());
        let armed = AtomicBool::new(true);
        let visible = prepass_token(100, 7, true);
        let started = Instant::now();
        let timed = wait_for_prepass(
            &table,
            &signal,
            &armed,
            Duration::from_millis(15),
            visible,
            &|_| false,
            &|| true,
            &|| {},
        );
        assert!(timed.picked.is_none());
        assert!(timed.timed_out);
        assert!(timed.waited.is_some());
        assert!(started.elapsed() >= Duration::from_millis(10));
        assert!(!armed.load(Ordering::Relaxed));
        let again = Instant::now();
        let skipped = wait_for_prepass(
            &table,
            &signal,
            &armed,
            Duration::from_millis(200),
            visible,
            &|_| false,
            &|| true,
            &|| {},
        );
        assert!(skipped.picked.is_none());
        assert!(skipped.waited.is_none(), "a disarmed wait must not stall again");
        assert!(again.elapsed() < Duration::from_millis(100));
        table.lock().unwrap().push(prepass_entry(100, 7, true, 9));
        signal_prepass(&signal, &armed);
        assert!(armed.load(Ordering::Relaxed));
        let after = wait_for_prepass(
            &table,
            &signal,
            &armed,
            Duration::from_millis(200),
            visible,
            &|_| false,
            &|| true,
            &|| {},
        );
        let picked = after.picked.expect("a recorded prepass re-arms the wait");
        assert_eq!(picked.rays, 9);
        assert!(after.waited.is_none());
    }

    #[test]
    fn blocked_prepass_is_retired_and_never_paired_with_a_later_frame() {
        let table = Mutex::new(vec![
            prepass_entry(50, 5, true, 1),
            prepass_entry(51, 6, true, 2),
        ]);
        let signal = (Mutex::new(0u64), Condvar::new());
        let armed = AtomicBool::new(true);
        let visible = prepass_token(51, 6, true);
        let outcome = wait_for_prepass(
            &table,
            &signal,
            &armed,
            Duration::from_millis(200),
            visible,
            &|token| token.serial == 50,
            &|| true,
            &|| {},
        );
        let picked = outcome.picked.expect("the live frame's prepass is selected");
        assert_eq!(picked.token.serial, 51);
        assert_eq!(picked.rays, 2);
        assert_eq!(picked.lag, 0);
        let entries = table.lock().unwrap();
        assert!(entries[0].resolved, "the blocked entry is retired without being returned");
        assert!(entries[1].resolved);
    }

    #[test]
    fn fifo_pairs_oldest_unresolved_prepass_and_resolved_entries_are_not_reused() {
        let mut entries = vec![
            prepass_entry(60, 60, true, 3),
            prepass_entry(61, 61, true, 4),
        ];
        assert_eq!(pick_locked(&mut entries, prepass_token(61, 61, true), &|_| false), Some((0, 1)));
        assert!(entries[0].resolved);
        assert!(!entries[1].resolved, "the newer prepass stays pending for its own resolve");
        assert_eq!(pick_locked(&mut entries, prepass_token(61, 61, true), &|_| false), Some((1, 0)));
        let table = Mutex::new(entries);
        let signal = (Mutex::new(0u64), Condvar::new());
        let armed = AtomicBool::new(true);
        let again = wait_for_prepass(
            &table,
            &signal,
            &armed,
            Duration::from_millis(200),
            prepass_token(61, 61, true),
            &|_| false,
            &|| true,
            &|| {},
        );
        assert!(again.picked.is_none(), "a consumed prepass is refused, not reused");
        assert!(again.waited.is_none(), "an existing consumed entry does not park the resolve");
        let mut far = vec![prepass_entry(70, 70, true, 5)];
        assert!(pick_locked(&mut far, prepass_token(74, 74, true), &|_| false).is_none());
    }

}
