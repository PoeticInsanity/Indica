use super::{
    ACCESS_COPY_DEST, ALL_SUBRESOURCES, DecodedCall, HostList, LAYOUT_COPY_DEST, LAYOUT_RENDER_TARGET, LAYOUT_UNDEFINED,
    LAYOUT_UNORDERED_ACCESS, SYNC_ALL, SYNC_COPY, SYNC_NONE, TextureBarrier, is_write_layout,
};
use crate::submission::keep_contents::FLAG_DISCARD;
use crate::textures::resource::HostTexture;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use windows::Win32::Graphics::Direct3D12::*;

const LAYOUT_DIRECT_UNORDERED_ACCESS: u32 = 20;
const LAYOUT_COMPUTE_UNORDERED_ACCESS: u32 = 26;

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("COROQ_ALIAS_DISCARD_ZERO").is_ok_and(|s| s.trim() == "0"))
}

fn read_keep() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = !matches!(
            std::env::var("COROQ_ALIAS_DISCARD_READ_KEEP").ok().as_deref().map(str::trim),
            Some("0" | "off" | "false")
        );
        tracing::info!(
            on,
            "alias pool: a texture of unordered access only that the title's shaders wrote, taken into use with discard \
             for reading, {} (COROQ_ALIAS_DISCARD_READ_KEEP)",
            if on { "keeps what it holds, as on the console" } else { "is given zeros as the other takes are" }
        );
        on
    })
}

#[derive(Default)]
struct Written {
    copies: HashMap<usize, Weak<HostTexture>>,
    swept_at: usize,
}

static WRITTEN: Mutex<Option<Written>> = Mutex::new(None);

pub(super) fn note_written(copy: &Arc<HostTexture>, layout: u32) {
    if !super::unordered_layout(layout)
        || !copy.shared()
        || copy.flags() & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0 as u32 == 0
        || !enabled()
        || !read_keep()
    {
        return;
    }
    let key = Arc::as_ptr(copy) as usize;
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    let written = written.get_or_insert_with(Written::default);
    if written.copies.contains_key(&key) {
        return;
    }
    if written.copies.len() >= written.swept_at {
        written.copies.retain(|_, copy| copy.strong_count() > 0);
        written.swept_at = (written.copies.len() * 2).max(1024);
    }
    written.copies.insert(key, Arc::downgrade(copy));
}

fn shader_written(copy: &Arc<HostTexture>) -> bool {
    let key = Arc::as_ptr(copy) as usize;
    WRITTEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|written| written.copies.contains_key(&key))
}

fn unordered_only(resource: crate::device::object::This, made: D3D12_RESOURCE_FLAGS) -> bool {
    const TARGET: u32 = 1;
    const DEPTH: u32 = 2;
    const UNORDERED: u32 = 4;
    let title = crate::textures::resource::texture_memory(resource).map_or(made.0 as u32, |(_, desc)| desc.flags());
    made.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) && title & (TARGET | DEPTH | UNORDERED) == UNORDERED
}

fn kept_for_read(
    copy: &Arc<HostTexture>,
    resource: crate::device::object::This,
    to: u32,
    made: D3D12_RESOURCE_FLAGS,
) -> bool {
    super::coalesce::read_only_layout(to) && unordered_only(resource, made) && read_keep() && shader_written(copy)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Taken {
    Cleared,
    Copied,
    Written,
    Kept,
    Samples,
    Other,
    Read,
}

#[derive(Clone, Copy)]
pub(super) enum Zeros {
    Clear(D3D12_RESOURCE_DESC),
    Copy(D3D12_RESOURCE_DESC),
}

#[derive(Clone, Copy)]
pub(super) enum Pick {
    Zeros(Zeros),
    Kept,
}

fn taken(layout: [u32; 2], flags: u32, made: D3D12_RESOURCE_FLAGS, format: u32, samples: u32) -> Option<Taken> {
    if layout[0] != LAYOUT_UNDEFINED || layout[1] == LAYOUT_UNDEFINED {
        return None;
    }
    let unordered =
        matches!(layout[1], LAYOUT_UNORDERED_ACCESS | LAYOUT_DIRECT_UNORDERED_ACCESS | LAYOUT_COMPUTE_UNORDERED_ACCESS);
    let target = made.contains(D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
    Some(if flags & FLAG_DISCARD == 0 {
        Taken::Kept
    } else if is_write_layout(layout[1]) && !unordered {
        Taken::Written
    } else if samples > 1 {
        Taken::Samples
    } else if zeroed_by_clear(target, format, samples) {
        Taken::Cleared
    } else if !target && made.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) {
        Taken::Copied
    } else {
        Taken::Other
    })
}

fn note_taken(taken: Taken) {
    const SAID_AT: u64 = 1 << 17;
    static SEEN: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
    static ALL: AtomicU64 = AtomicU64::new(0);
    if ALL.load(Relaxed) >= SAID_AT {
        return;
    }
    SEEN[taken as usize].fetch_add(1, Relaxed);
    if ALL.fetch_add(1, Relaxed) + 1 == SAID_AT {
        let n = |taken: Taken| SEEN[taken as usize].load(Relaxed);
        tracing::info!(
            "alias pool: of the first {SAID_AT} times the title took a texture that shares memory into use, {} were given \
             zeros by a clear and {} by a copy; left holding what shares their memory: {} discarded to be drawn, cleared or \
             copied into, {} with no discard, {} of several samples, {} depth textures, typeless targets and others; {} of \
             unordered access only kept for a read of what the title's shaders wrote (said once; \
             COROQ_ALIAS_DISCARD_ZERO=0 gives none, COROQ_ALIAS_DISCARD_READ_KEEP=0 zeros the reads too)",
            n(Taken::Cleared),
            n(Taken::Copied),
            n(Taken::Written),
            n(Taken::Kept),
            n(Taken::Samples),
            n(Taken::Other),
            n(Taken::Read),
        );
    }
}

fn typeless(format: u32) -> bool {
    matches!(format, 1 | 5 | 9 | 15 | 19 | 23 | 27 | 33 | 39 | 44 | 48 | 53 | 60 | 70 | 73 | 76 | 79 | 82 | 90 | 92 | 94 | 97)
}

pub(crate) fn zeroed_by_clear(target: bool, format: u32, samples: u32) -> bool {
    target && samples == 1 && !typeless(format)
}

pub(crate) fn clearable(flags: u32, format: u32, samples: u32) -> bool {
    clearable_with(flags, format, samples, renders_to)
}

fn clearable_with(flags: u32, format: u32, samples: u32, renders: impl Fn(u32) -> bool) -> bool {
    const TARGET: u32 = 1;
    const DEPTH: u32 = 2;
    const UNORDERED: u32 = 4;
    enabled()
        && flags & UNORDERED != 0
        && flags & (TARGET | DEPTH) == 0
        && zeroed_by_clear(true, format, samples)
        && renders(format)
}

fn renders_to(format: u32) -> bool {
    use std::sync::atomic::AtomicU8;
    const YES: u8 = 1;
    const NO: u8 = 2;
    static ANSWERS: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];
    let Some(answer) = ANSWERS.get(format as usize) else {
        return false;
    };
    match answer.load(Relaxed) {
        YES => return true,
        NO => return false,
        _ => {}
    }
    let Some(host) = crate::host::host() else {
        return false;
    };
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT {
        Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT(format as i32),
        ..Default::default()
    };
    let asked = unsafe {
        host.device.CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT,
            (&raw mut support).cast(),
            size_of_val(&support) as u32,
        )
    };
    let renders = asked.is_ok() && support.Support1.0 & D3D12_FORMAT_SUPPORT1_RENDER_TARGET.0 != 0;
    answer.store(if renders { YES } else { NO }, Relaxed);
    renders
}

pub(super) fn pick(
    copy: &Arc<HostTexture>,
    resource: crate::device::object::This,
    layout: [u32; 2],
    flags: u32,
) -> Option<Pick> {
    if layout[0] != LAYOUT_UNDEFINED || layout[1] == LAYOUT_UNDEFINED || !copy.shared() || !enabled() {
        return None;
    }
    let desc = crate::host::desc_of(&copy.texture);
    let textured = matches!(
        desc.Dimension,
        D3D12_RESOURCE_DIMENSION_TEXTURE1D | D3D12_RESOURCE_DIMENSION_TEXTURE2D | D3D12_RESOURCE_DIMENSION_TEXTURE3D
    );
    let taken = match taken(layout, flags, desc.Flags, desc.Format.0 as u32, desc.SampleDesc.Count)? {
        Taken::Cleared | Taken::Copied if !textured || copy.shape()[2] != 1 => Taken::Other,
        Taken::Cleared | Taken::Copied if kept_for_read(copy, resource, layout[1], desc.Flags) => Taken::Read,
        taken => taken,
    };
    note_taken(taken);
    match taken {
        Taken::Cleared => Some(Pick::Zeros(Zeros::Clear(desc))),
        Taken::Copied => Some(Pick::Zeros(Zeros::Copy(desc))),
        Taken::Read => Some(Pick::Kept),
        _ => None,
    }
}

fn ranges(mips: u32, slices: u32, sub: [u32; 6]) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    if sub[0] == ALL_SUBRESOURCES {
        (0..mips, 0..slices)
    } else if sub[1] == 0 {
        let (mip, slice) = (sub[0] % mips, (sub[0] / mips) % slices);
        (mip..mip + 1, slice..slice + 1)
    } else {
        (
            sub[0].min(mips)..sub[0].saturating_add(sub[1]).min(mips),
            sub[2].min(slices)..sub[2].saturating_add(sub[3].max(1)).min(slices),
        )
    }
}

fn ranges_of(desc: &D3D12_RESOURCE_DESC, sub: [u32; 6]) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    let mips = u32::from(desc.MipLevels).max(1);
    let slices =
        if desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(desc.DepthOrArraySize).max(1) };
    ranges(mips, slices, sub)
}

fn clear_view(desc: &D3D12_RESOURCE_DESC, mip: u32, slices: &std::ops::Range<u32>) -> D3D12_RENDER_TARGET_VIEW_DESC {
    let mut view = D3D12_RENDER_TARGET_VIEW_DESC {
        Format: desc.Format,
        ..Default::default()
    };
    let array = desc.DepthOrArraySize > 1;
    let count = slices.len() as u32;
    match desc.Dimension {
        D3D12_RESOURCE_DIMENSION_TEXTURE3D => {
            view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE3D;
            view.Anonymous.Texture3D = D3D12_TEX3D_RTV {
                MipSlice: mip,
                FirstWSlice: 0,
                WSize: (u32::from(desc.DepthOrArraySize) >> mip).max(1),
            };
        }
        D3D12_RESOURCE_DIMENSION_TEXTURE1D if array => {
            view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE1DARRAY;
            view.Anonymous.Texture1DArray = D3D12_TEX1D_ARRAY_RTV {
                MipSlice: mip,
                FirstArraySlice: slices.start,
                ArraySize: count,
            };
        }
        D3D12_RESOURCE_DIMENSION_TEXTURE1D => {
            view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE1D;
            view.Anonymous.Texture1D = D3D12_TEX1D_RTV { MipSlice: mip };
        }
        _ if array => {
            view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2DARRAY;
            view.Anonymous.Texture2DArray = D3D12_TEX2D_ARRAY_RTV {
                MipSlice: mip,
                FirstArraySlice: slices.start,
                ArraySize: count,
                PlaneSlice: 0,
            };
        }
        _ => {
            view.ViewDimension = D3D12_RTV_DIMENSION_TEXTURE2D;
            view.Anonymous.Texture2D = D3D12_TEX2D_RTV {
                MipSlice: mip,
                PlaneSlice: 0,
            };
        }
    }
    view
}

fn clear(list: &ID3D12GraphicsCommandList7, texture: &ID3D12Resource, desc: &D3D12_RESOURCE_DESC, sub: [u32; 6]) {
    let (mips, slices) = ranges_of(desc, sub);
    if mips.is_empty() || slices.is_empty() {
        return;
    }
    let Some(host) = crate::host::host() else {
        return;
    };
    for mip in mips {
        let view = clear_view(desc, mip, &slices);
        let handle = host.rtv(0, Some(texture), Some(&view));
        unsafe { list.ClearRenderTargetView(handle, &[0.0; 4], None) };
    }
}

const ZERO_TEXELS: u64 = 8 << 20;

fn zero_texels() -> Option<&'static ID3D12Resource> {
    static ZEROS: OnceLock<ID3D12Resource> = OnceLock::new();
    static FAILED_IN: AtomicU64 = AtomicU64::new(u64::MAX);
    static FAILURES: AtomicU64 = AtomicU64::new(0);
    static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if let Some(zeros) = ZEROS.get() {
        return Some(zeros);
    }
    let frame = crate::submission::frame::current();
    if FAILED_IN.load(Relaxed) == frame {
        return None;
    }
    let _making = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(zeros) = ZEROS.get() {
        return Some(zeros);
    }
    let made = crate::host::host().and_then(|host| {
        let buffer = host.uav_buffer(crate::memory::host_pools::Pool::AliasPool, ZERO_TEXELS)?;
        crate::memory::heaps::zeroed(&host.device, buffer, ZERO_TEXELS)
    });
    let Some(made) = made else {
        FAILED_IN.store(frame, Relaxed);
        if FAILURES.fetch_add(1, Relaxed) == 0 {
            tracing::warn!(frame, "alias pool: no buffer of zeros for its textures, tried again in a later frame (said once)");
        }
        return None;
    };
    crate::host::name(&made, || "zeros for the alias pool's textures".into());
    Some(ZEROS.get_or_init(|| made))
}

fn zero_boxes(height: u32, depth: u32, pitch: u32) -> impl Iterator<Item = [u32; 4]> {
    let slice = u64::from(height) * u64::from(pitch);
    let (rows, slices) = if slice <= ZERO_TEXELS {
        (height.max(1), (ZERO_TEXELS / slice.max(1)).clamp(1, u64::from(u32::MAX)) as u32)
    } else {
        (((ZERO_TEXELS / u64::from(pitch.max(1))) as u32).max(1), 1)
    };
    (0..depth)
        .step_by(slices as usize)
        .flat_map(move |z| {
            (0..height)
                .step_by(rows as usize)
                .map(move |y| [y, z, rows.min(height - y), slices.min(depth - z)])
        })
}

fn copy_zeros(
    list: &ID3D12GraphicsCommandList7,
    texture: &ID3D12Resource,
    desc: &D3D12_RESOURCE_DESC,
    sub: [u32; 6],
    zeros: &ID3D12Resource,
) {
    let Some(host) = crate::host::host() else {
        return;
    };
    let mips = u32::from(desc.MipLevels).max(1);
    let (mip_range, slice_range) = ranges_of(desc, sub);
    for index in slice_range.flat_map(|slice| mip_range.clone().map(move |mip| mip + slice * mips)) {
        let mut whole = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        unsafe { host.device.GetCopyableFootprints(desc, index, 1, 0, Some(&mut whole), None, None, None) };
        if whole.Footprint.RowPitch == 0 {
            continue;
        }
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: unsafe { std::mem::transmute_copy(texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: index },
        };
        for [y, z, height, depth] in zero_boxes(whole.Footprint.Height, whole.Footprint.Depth, whole.Footprint.RowPitch) {
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: unsafe { std::mem::transmute_copy(zeros) },
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Height: height,
                            Depth: depth,
                            ..whole.Footprint
                        },
                    },
                },
            };
            unsafe { list.CopyTextureRegion(&to, 0, y, z, &from, None) };
        }
    }
}

fn split(barrier: TextureBarrier) -> [TextureBarrier; 2] {
    let mut enter = barrier;
    let mut leave = barrier;
    enter.layout[1] = LAYOUT_RENDER_TARGET;
    enter.sync[1] = D3D12_BARRIER_SYNC_RENDER_TARGET.0 as u32;
    enter.access[1] = D3D12_BARRIER_ACCESS_RENDER_TARGET.0 as u32;
    leave.layout[0] = enter.layout[1];
    leave.sync[0] = enter.sync[1];
    leave.access[0] = enter.access[1];
    leave.flags = 0;
    [enter, leave]
}

fn around_copy(barrier: TextureBarrier) -> [TextureBarrier; 2] {
    let there = TextureBarrier {
        sync: [SYNC_ALL, SYNC_COPY],
        access: [barrier.access[1], ACCESS_COPY_DEST],
        layout: [barrier.layout[1], LAYOUT_COPY_DEST],
        flags: 0,
        ..barrier
    };
    let back = TextureBarrier {
        sync: [SYNC_COPY, barrier.sync[1]],
        access: [ACCESS_COPY_DEST, barrier.access[1]],
        layout: [LAYOUT_COPY_DEST, barrier.layout[1]],
        flags: 0,
        ..barrier
    };
    [there, back]
}

fn ranges_overlap(a: [u32; 6], b: [u32; 6]) -> bool {
    if a == b || a[0] == ALL_SUBRESOURCES || b[0] == ALL_SUBRESOURCES {
        return true;
    }
    match (a[1] == 0, b[1] == 0) {
        (true, true) => a[0] == b[0],
        (true, false) | (false, true) => true,
        (false, false) => {
            a[0] < b[0].saturating_add(b[1])
                && b[0] < a[0].saturating_add(a[1])
                && a[2] < b[2].saturating_add(b[3].max(1))
                && b[2] < a[2].saturating_add(a[3].max(1))
        }
    }
}

fn let_go_later(textures: &[TextureBarrier], index: usize) -> bool {
    let t = textures[index];
    textures[index + 1..]
        .iter()
        .any(|e| e.resource == t.resource && e.layout[1] == LAYOUT_UNDEFINED && ranges_overlap(e.sub, t.sub))
}

pub(super) fn record(list: &HostList, read: &mut DecodedCall) {
    enum Plan {
        Clear(D3D12_RESOURCE_DESC),
        Copy(D3D12_RESOURCE_DESC, &'static ID3D12Resource),
    }
    static SAID: std::sync::Once = std::sync::Once::new();
    let mut globals = read.kept.as_slice();
    let mut first = 0;
    for &(index, zeros) in &read.zeros {
        if let_go_later(&read.textures, index) {
            continue;
        }
        let zeros = match zeros {
            Zeros::Clear(desc) if !list.list.on_compute() => Plan::Clear(desc),
            Zeros::Clear(desc) | Zeros::Copy(desc) => match zero_texels() {
                Some(buffer) => Plan::Copy(desc, buffer),
                None => continue,
            },
        };
        let entry = &mut read.textures[index];
        if entry.sync[0] == SYNC_NONE {
            entry.sync[0] = SYNC_ALL;
        }
        let entry = *entry;
        list.list.require_direct();
        list.list.barriers(globals, &read.textures[first..index]);
        globals = &[];
        let texture = read.copies[read.says[index].0].texture.clone();
        let sub = entry.sub;
        match zeros {
            Plan::Clear(desc) => {
                let [enter, leave] = split(entry);
                list.list.barriers(&[], &[enter]);
                list.list.call(move |commands| clear(commands, &texture, &desc, sub));
                list.list.barriers(&[], &[leave]);
            }
            Plan::Copy(desc, buffer) => {
                let [there, back] = around_copy(entry);
                list.list.barriers(&[], &[entry]);
                list.list.barriers(&[], &[there]);
                list.list.call(move |commands| copy_zeros(commands, &texture, &desc, sub, buffer));
                list.list.barriers(&[], &[back]);
            }
        }
        SAID.call_once(|| {
            tracing::info!(
                "alias pool: a texture that shares memory, taken into use with discard for the title's shaders, is given \
                 zeros as the console's discard leaves it (said once; COROQ_ALIAS_DISCARD_ZERO=0 gives none)"
            );
        });
        first = index + 1;
    }
    list.list.barriers(globals, &read.textures[first..]);
}
