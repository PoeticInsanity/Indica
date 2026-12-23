// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_D3D12_OPTIONS9, D3D12_FEATURE_DATA_D3D12_OPTIONS9, D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_READBACK, D3D12_QUERY_HEAP_DESC, D3D12_QUERY_HEAP_TYPE, D3D12_QUERY_HEAP_TYPE_OCCLUSION,
    D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS, D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS1, D3D12_QUERY_TYPE,
    D3D12_QUERY_TYPE_OCCLUSION, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, D3D12_QUERY_TYPE_PIPELINE_STATISTICS1,
    D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
    ID3D12Device, ID3D12GraphicsCommandList, ID3D12QueryHeap, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

use super::TimingMark;

const MOST: usize = 512;
const SHOWN: usize = 160;

fn one_frame_in() -> Option<u64> {
    static ONE_IN: OnceLock<Option<u64>> = OnceLock::new();
    *ONE_IN.get_or_init(|| std::env::var("COROQ_GPU_PROFILE_COUNTS").ok()?.trim().parse().ok().filter(|&n| n > 0))
}

static FRAME: AtomicU64 = AtomicU64::new(0);
static COUNTED: AtomicU64 = AtomicU64::new(0);

pub(super) fn next_frame() {
    if let Some(one_in) = one_frame_in()
        && (FRAME.fetch_add(1, Ordering::Relaxed) + 1).is_multiple_of(one_in)
    {
        COUNTED.fetch_add(1, Ordering::Relaxed);
    }
}

pub(super) fn now() -> bool {
    one_frame_in().is_some_and(|one_in| FRAME.load(Ordering::Relaxed).is_multiple_of(one_in))
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Made {
    pub(super) draws: u64,
    pub(super) vertices: u64,
    pub(super) triangles: u64,
    pub(super) left: u64,
    pub(super) pixels: u64,
    pub(super) kept: u64,
}

impl Made {
    fn add(&mut self, other: Made) {
        self.draws += other.draws;
        self.vertices += other.vertices;
        self.triangles += other.triangles;
        self.left += other.left;
        self.pixels += other.pixels;
        self.kept += other.kept;
    }

    fn text(&self, frames: f64) -> String {
        let each = |n: u64| n as f64 / frames;
        format!(
            "{:.1} draws, {:.0} vertices, {:.0} triangles, {:.0} left, {:.0} pixels run, {:.0} kept",
            each(self.draws),
            each(self.vertices),
            each(self.triangles),
            each(self.left),
            each(self.pixels),
            each(self.kept),
        )
    }
}

pub(super) struct Queries {
    made: ID3D12QueryHeap,
    kept: ID3D12QueryHeap,
    back: ID3D12Resource,
    at: *const u64,
    kind: D3D12_QUERY_TYPE,
    words: usize,
    marks: Vec<usize>,
    open: bool,
}

impl Queries {
    pub(super) fn new(device: &ID3D12Device) -> Option<Self> {
        let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS9::default();
        let size = size_of_val(&options) as u32;
        let told = unsafe { device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS9, (&raw mut options).cast(), size) };
        let (heap, kind, words) = if told.is_ok() && options.MeshShaderPipelineStatsSupported.as_bool() {
            (D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS1, D3D12_QUERY_TYPE_PIPELINE_STATISTICS1, 14)
        } else {
            (D3D12_QUERY_HEAP_TYPE_PIPELINE_STATISTICS, D3D12_QUERY_TYPE_PIPELINE_STATISTICS, 11)
        };
        let queries = |kind: D3D12_QUERY_HEAP_TYPE| {
            let mut heap: Option<ID3D12QueryHeap> = None;
            let desc = D3D12_QUERY_HEAP_DESC { Type: kind, Count: MOST as u32, NodeMask: 0 };
            unsafe { device.CreateQueryHeap(&desc, &mut heap) }.ok()?;
            heap
        };
        let readback = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: (MOST * (words + 1) * size_of::<u64>()) as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut back: Option<ID3D12Resource> = None;
        let mut at = std::ptr::null_mut();
        let state = D3D12_RESOURCE_STATE_COPY_DEST;
        unsafe {
            device.CreateCommittedResource(&readback, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut back).ok()?;
            back.as_ref()?.Map(0, None, Some(&mut at)).ok()?;
        }
        Some(Queries {
            made: queries(heap)?,
            kept: queries(D3D12_QUERY_HEAP_TYPE_OCCLUSION)?,
            back: back?,
            at: at.cast(),
            kind,
            words,
            marks: Vec::new(),
            open: false,
        })
    }

    pub(super) fn clear(&mut self) {
        self.marks.clear();
        self.open = false;
    }

    pub(super) fn turn(&mut self, list: &ID3D12GraphicsCommandList, to: Option<usize>) {
        if std::mem::take(&mut self.open) {
            let last = self.marks.len() as u32 - 1;
            unsafe {
                list.EndQuery(&self.kept, D3D12_QUERY_TYPE_OCCLUSION, last);
                list.EndQuery(&self.made, self.kind, last);
            }
        }
        if let Some(mark) = to.filter(|_| self.marks.len() < MOST) {
            let next = self.marks.len() as u32;
            unsafe {
                list.BeginQuery(&self.made, self.kind, next);
                list.BeginQuery(&self.kept, D3D12_QUERY_TYPE_OCCLUSION, next);
            }
            self.marks.push(mark);
            self.open = true;
        }
    }

    pub(super) fn resolve(&mut self, list: &ID3D12GraphicsCommandList) {
        self.turn(list, None);
        let count = self.marks.len() as u32;
        if count > 0 {
            let behind = (MOST * self.words * size_of::<u64>()) as u64;
            unsafe {
                list.ResolveQueryData(&self.made, self.kind, 0, count, &self.back, 0);
                list.ResolveQueryData(&self.kept, D3D12_QUERY_TYPE_OCCLUSION, 0, count, &self.back, behind);
            }
        }
    }

    pub(super) fn read(&self) -> impl Iterator<Item = (usize, Made)> {
        let all = unsafe { std::slice::from_raw_parts(self.at, MOST * (self.words + 1)) };
        let (made, kept) = all.split_at(MOST * self.words);
        self.marks.iter().zip(made.chunks_exact(self.words)).zip(kept).map(|((&mark, made), &kept)| {
            let mesh = |k: usize| made.get(k).copied().unwrap_or(0);
            let (vertices, triangles) = (made[2] + mesh(12), made[1] + mesh(13));
            (mark, Made { draws: 0, vertices, triangles, left: made[6], pixels: made[7], kept })
        })
    }
}

type Kind = (Option<&'static str>, &'static str);

static ALL: Mutex<Option<HashMap<Kind, Made>>> = Mutex::new(None);

pub(super) fn add(marks: &[TimingMark], queries: &Queries) {
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(Default::default);
    for (mark, made) in queries.read() {
        let mark = &marks[mark];
        let name = if let Cow::Borrowed(name) = mark.name { name } else { "draws" };
        all.entry((mark.scope, name)).or_default().add(Made { draws: u64::from(mark.calls), ..made });
    }
}

fn rows(mut all: Vec<(String, Made)>, frames: f64) -> String {
    all.sort_by(|a, b| b.1.pixels.cmp(&a.1.pixels).then_with(|| a.0.cmp(&b.0)));
    let shown: Vec<String> = all.iter().take(SHOWN).map(|(name, made)| format!("{}: {name}", made.text(frames))).collect();
    format!("{}; {} more", shown.join(" | "), all.len().saturating_sub(SHOWN))
}

fn text(all: HashMap<Kind, Made>, frames: f64) -> String {
    let mut sum = Made::default();
    let mut phases: HashMap<&'static str, Made> = HashMap::new();
    let mut kinds = Vec::new();
    for ((phase, name), made) in all {
        let phase = phase.unwrap_or("no phase named");
        sum.add(made);
        phases.entry(phase).or_default().add(made);
        kinds.push((format!("{name} in {phase}"), made));
    }
    let phases = phases.into_iter().map(|(phase, made)| (phase.to_owned(), made)).collect();
    format!("{} => by phase: {} => by kind: {}", sum.text(frames), rows(phases, frames), rows(kinds, frames))
}

pub(super) fn line() -> Option<String> {
    let one_in = one_frame_in()?;
    let frames = COUNTED.swap(0, Ordering::Relaxed).max(1);
    let all = ALL.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    Some(format!("per frame over {frames} frames counted, one in {one_in}: {}", text(all, frames as f64)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_gives_what_each_phase_and_each_kind_of_draws_makes_a_frame() {
        let made = |draws, pixels| Made { draws, vertices: 300, triangles: 100, left: 40, pixels, kept: 20 };
        let phase = Some("phase 1");
        let all = HashMap::from([((phase, "depth"), made(4, 90)), ((phase, "cut"), made(2, 10)), ((None, "lit"), made(2, 600))]);
        assert_eq!(
            text(all, 2.0),
            "4.0 draws, 450 vertices, 150 triangles, 60 left, 350 pixels run, 30 kept => by phase: 1.0 draws, 150 vertices, 50 \
             triangles, 20 left, 300 pixels run, 10 kept: no phase named | 3.0 draws, 300 vertices, 100 triangles, 40 left, 50 \
             pixels run, 20 kept: phase 1; 0 more => by kind: 1.0 draws, 150 vertices, 50 triangles, 20 left, 300 pixels run, 10 \
             kept: lit in no phase named | 2.0 draws, 150 vertices, 50 triangles, 20 left, 45 pixels run, 10 kept: depth in phase \
             1 | 1.0 draws, 150 vertices, 50 triangles, 20 left, 5 pixels run, 10 kept: cut in phase 1; 0 more"
        );
    }
}
