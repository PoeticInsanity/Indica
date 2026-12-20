// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_PREBUILD_MEMO").ok().as_deref());
        tracing::info!(
            on,
            shapes = MEMO_MOST,
            "host ray tracing: prebuild sizes {} (COROQ_RT_PREBUILD_MEMO)",
            if on {
                "kept by the shape of their inputs, the driver asked once a shape; an empty answer or one from a removed \
                 device is not kept, and two answers for one shape end the keeping"
            } else {
                "asked of the driver every time"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

pub(super) fn prebuild(
    device: &ID3D12Device5,
    inputs: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS,
    geometries: &[D3D12_RAYTRACING_GEOMETRY_DESC],
) -> D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO {
    let ask = || {
        let mut info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        unsafe { device.GetRaytracingAccelerationStructurePrebuildInfo(inputs, &mut info) };
        info
    };
    if !on() || GIVEN_UP.load(Ordering::Relaxed) {
        return ask();
    }
    KEY.with(|k| {
        let Ok(mut k) = k.try_borrow_mut() else { return ask() };
        if !key_into(&mut k, inputs, geometries) {
            return ask();
        }
        let known = memo().as_mut().and_then(|m| m.get(&k));
        if let Some(known) = known {
            COUNTS[ANSWERED].fetch_add(1, Ordering::Relaxed);
            if !check_hit() {
                return words_info(known);
            }
            let info = ask();
            if info_words(&info) != known {
                give_up(known, &info);
            }
            return info;
        }
        let info = ask();
        COUNTS[ASKED].fetch_add(1, Ordering::Relaxed);
        if info.ResultDataMaxSizeInBytes == 0 || unsafe { device.GetDeviceRemovedReason() }.is_err() {
            return info;
        }
        let mut guard = memo();
        let m = guard.get_or_insert_with(|| Memo::new(MEMO_MOST));
        if let Some(raced) = m.get(&k).filter(|&raced| raced != info_words(&info)) {
            drop(guard);
            give_up(raced, &info);
            return info;
        }
        let evicted = m.put(&k, info_words(&info));
        drop(guard);
        if evicted && COUNTS[EVICTED].fetch_add(1, Ordering::Relaxed) == 0 {
            tracing::info!(
                shapes = MEMO_MOST,
                "host ray tracing: the prebuild sizes kept are full; the shapes not asked for since the clock hand \
                 last passed make room"
            );
        }
        info
    })
}

#[cfg(feature = "diagnostics")]
pub(super) fn taken() -> [u64; 3] {
    COUNTS.each_ref().map(|c| c.swap(0, Ordering::Relaxed))
}

static GIVEN_UP: AtomicBool = AtomicBool::new(false);

fn give_up(known: [u64; 3], info: &D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO) {
    if GIVEN_UP.swap(true, Ordering::Relaxed) {
        return;
    }
    let kept = memo().take();
    drop(kept);
    tracing::error!(
        ?known,
        asked = ?info_words(info),
        "host ray tracing: the driver gave two sizes for one shape of inputs; the prebuild sizes kept are let go and \
         the driver is asked every time from now on"
    );
}

#[cfg(feature = "diagnostics")]
fn check_hit() -> bool {
    static HITS: AtomicU64 = AtomicU64::new(0);
    HITS.fetch_add(1, Ordering::Relaxed) % CHECK_EVERY == CHECK_EVERY - 1
}

#[cfg(feature = "diagnostics")]
const CHECK_EVERY: u64 = 1024;

#[cfg(not(feature = "diagnostics"))]
fn check_hit() -> bool {
    false
}

const ANSWERED: usize = 0;
const ASKED: usize = 1;
const EVICTED: usize = 2;
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

const MEMO_MOST: usize = 1 << 17;

static MEMO: Mutex<Option<Memo>> = Mutex::new(None);

fn memo() -> std::sync::MutexGuard<'static, Option<Memo>> {
    MEMO.lock().unwrap_or_else(|e| e.into_inner())
}

thread_local! {
    static KEY: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

fn key_into(
    k: &mut Vec<u64>,
    inputs: &D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS,
    geometries: &[D3D12_RAYTRACING_GEOMETRY_DESC],
) -> bool {
    k.clear();
    if inputs.DescsLayout != D3D12_ELEMENTS_LAYOUT_ARRAY {
        return false;
    }
    let present = |a: u64| u64::from(a != 0);
    let head = (u64::from(inputs.Type.0 as u32) << 32) | u64::from(inputs.Flags.0 as u32);
    if inputs.Type == D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL {
        let instances = unsafe { inputs.Anonymous.InstanceDescs };
        k.extend([head, (u64::from(inputs.NumDescs) << 1) | present(instances)]);
        return true;
    }
    if geometries.len() != inputs.NumDescs as usize {
        return false;
    }
    k.reserve(2 + 4 * geometries.len());
    k.push(head);
    k.push(u64::from(inputs.NumDescs) << 1);
    for g in geometries {
        if g.Type != D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES {
            k.clear();
            return false;
        }
        let t = unsafe { g.Anonymous.Triangles };
        k.push(
            (u64::from(g.Flags.0 as u32) << 32)
                | (present(t.Transform3x4) << 2)
                | (present(t.IndexBuffer) << 1)
                | present(t.VertexBuffer.StartAddress),
        );
        k.push((u64::from(t.IndexFormat.0 as u32) << 32) | u64::from(t.VertexFormat.0 as u32));
        k.push((u64::from(t.IndexCount) << 32) | u64::from(t.VertexCount));
        k.push(t.VertexBuffer.StrideInBytes);
    }
    true
}

#[derive(Default)]
struct Words(u64);

impl Hasher for Words {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut w = [0u8; 8];
            w[..c.len()].copy_from_slice(c);
            self.write_u64(u64::from_le_bytes(w));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

struct Slot {
    key: Arc<[u64]>,
    answer: [u64; 3],
    asked: bool,
}

struct Memo {
    index: HashMap<Arc<[u64]>, usize, BuildHasherDefault<Words>>,
    slots: Vec<Slot>,
    hand: usize,
    most: usize,
}

impl Memo {
    fn new(most: usize) -> Memo {
        Memo { index: HashMap::default(), slots: Vec::new(), hand: 0, most: most.max(1) }
    }

    fn get(&mut self, key: &[u64]) -> Option<[u64; 3]> {
        let &i = self.index.get(key)?;
        let slot = &mut self.slots[i];
        slot.asked = true;
        Some(slot.answer)
    }

    fn put(&mut self, key: &[u64], answer: [u64; 3]) -> bool {
        if let Some(&i) = self.index.get(key) {
            self.slots[i].answer = answer;
            return false;
        }
        let key: Arc<[u64]> = Arc::from(key);
        if self.slots.len() < self.most {
            self.index.insert(key.clone(), self.slots.len());
            self.slots.push(Slot { key, answer, asked: false });
            return false;
        }
        while self.slots[self.hand].asked {
            self.slots[self.hand].asked = false;
            self.hand = (self.hand + 1) % self.slots.len();
        }
        let i = self.hand;
        self.hand = (i + 1) % self.slots.len();
        let old = std::mem::replace(&mut self.slots[i], Slot { key: key.clone(), answer, asked: false });
        self.index.remove(&old.key);
        self.index.insert(key, i);
        true
    }
}

fn info_words(info: &D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO) -> [u64; 3] {
    [info.ResultDataMaxSizeInBytes, info.ScratchDataSizeInBytes, info.UpdateScratchDataSizeInBytes]
}

fn words_info(w: [u64; 3]) -> D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO {
    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO {
        ResultDataMaxSizeInBytes: w[0],
        ScratchDataSizeInBytes: w[1],
        UpdateScratchDataSizeInBytes: w[2],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R16_UINT, DXGI_FORMAT_R32G32B32_FLOAT};

    fn triangles(vb: u64, ib: u64, tf: u64, vertices: u32, indices: u32) -> D3D12_RAYTRACING_GEOMETRY_DESC {
        D3D12_RAYTRACING_GEOMETRY_DESC {
            Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
            Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
            Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                    Transform3x4: tf,
                    IndexFormat: DXGI_FORMAT_R16_UINT,
                    VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                    IndexCount: indices,
                    VertexCount: vertices,
                    IndexBuffer: ib,
                    VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE { StartAddress: vb, StrideInBytes: 12 },
                },
            },
        }
    }

    fn bottom(g: &[D3D12_RAYTRACING_GEOMETRY_DESC], flags: i32) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
            Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAGS(flags),
            NumDescs: g.len() as u32,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: g.as_ptr() },
        }
    }

    fn top(count: u32, instances: u64, flags: i32) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
            Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAGS(flags),
            NumDescs: count,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { InstanceDescs: instances },
        }
    }

    #[test]
    fn the_key_ignores_addresses_and_keeps_the_shape() {
        let (mut ka, mut kb, mut kc, mut kd) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let a = [triangles(0x1000, 0x2000, 0, 30, 90)];
        let b = [triangles(0x9000_0000, 0x7000, 0, 30, 90)];
        let c = [triangles(0x1000, 0, 0, 30, 90)];
        let d = [triangles(0x1000, 0x2000, 0, 30, 93)];
        assert!(key_into(&mut ka, &bottom(&a, 2), &a));
        assert!(key_into(&mut kb, &bottom(&b, 2), &b));
        assert!(key_into(&mut kc, &bottom(&c, 2), &c));
        assert!(key_into(&mut kd, &bottom(&d, 2), &d));
        assert_eq!(ka, kb);
        assert_ne!(ka, kc);
        assert_ne!(ka, kd);
        let mut ke = Vec::new();
        assert!(key_into(&mut ke, &bottom(&a, 4), &a));
        assert_ne!(ka, ke);
        let (mut t1, mut t2, mut t3) = (Vec::new(), Vec::new(), Vec::new());
        assert!(key_into(&mut t1, &top(8, 0x4000, 4), &[]));
        assert!(key_into(&mut t2, &top(8, 0x8000, 4), &[]));
        assert!(key_into(&mut t3, &top(9, 0x8000, 4), &[]));
        assert_eq!(t1, t2);
        assert_ne!(t1, t3);
        assert!(!key_into(&mut t1, &bottom(&a, 2), &[]));
    }

    #[test]
    fn the_memo_lets_unasked_shapes_go_first_and_keeps_its_index_whole() {
        let mut m = Memo::new(3);
        assert!(!m.put(&[1], [10, 11, 12]));
        assert!(!m.put(&[2], [20, 21, 22]));
        assert!(!m.put(&[3], [30, 31, 32]));
        assert!(!m.put(&[2], [25, 26, 27]));
        assert_eq!(m.get(&[2]), Some([25, 26, 27]));
        assert_eq!(m.get(&[1]), Some([10, 11, 12]));
        assert!(m.put(&[4], [40, 41, 42]));
        assert_eq!(m.get(&[3]), None);
        assert_eq!(m.get(&[1]), Some([10, 11, 12]));
        assert_eq!(m.get(&[2]), Some([25, 26, 27]));
        assert_eq!(m.get(&[4]), Some([40, 41, 42]));
        for n in 5..200u64 {
            m.put(&[n, n], [n; 3]);
            assert_eq!(m.get(&[n, n]), Some([n; 3]));
            assert_eq!(m.slots.len(), 3);
            assert_eq!(m.index.len(), 3);
            for (i, slot) in m.slots.iter().enumerate() {
                assert_eq!(m.index.get(&slot.key[..]), Some(&i));
            }
        }
    }

    #[test]
    fn the_sizes_round_trip() {
        let info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO {
            ResultDataMaxSizeInBytes: 1,
            ScratchDataSizeInBytes: 2,
            UpdateScratchDataSizeInBytes: 3,
        };
        let back = words_info(info_words(&info));
        assert_eq!(info_words(&back), [1, 2, 3]);
        assert!(wanted(None) && !wanted(Some(" OFF ")));
    }
}
