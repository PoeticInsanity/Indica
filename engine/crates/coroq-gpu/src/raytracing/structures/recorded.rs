// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;

use super::*;
use crate::memory::host_pools::Pool;
use crate::tape::{self, Hook, Run};

const POSITIONS: u32 = 32;

const BUILD_BYTES: usize = 80;
const REHYDRATE_BYTES: usize = 48;
const GEOMETRY_BYTES: usize = 56;
const TRANSFORM_BYTES: usize = 48;
const REQUEST_BYTES: usize = 16;
const INSTANCE_BYTES: usize = 64;
const INSTANCE_WORDS: usize = INSTANCE_BYTES / 8;

pub(super) enum Shape {
    Bottom { flags: Vec<u32>, triangles: u64 },
    Top { instances: Vec<u8> },
}

pub(super) fn top(at: u64, count: u32) -> Option<Arc<Shape>> {
    tape::telling().then(|| {
        let mut instances = vec![0; count as usize * INSTANCE_BYTES];
        if !fast_read::read_into(at, &mut instances) {
            instances.clear();
        }
        Arc::new(Shape::Top { instances })
    })
}

struct Made {
    shape: Arc<Shape>,
    flags: u32,
    title: bool,
    range: Option<Arc<Range>>,
    sent: top_visibility::Pending,
}

impl Made {
    fn stands(&self) -> bool {
        top_visibility::submitted(Some(&self.sent))
    }
}

const NOT_SENT_AT_MOST: usize = 16;

#[derive(Clone)]
pub(super) struct Told(Vec<Arc<Made>>);

impl Told {
    pub(super) fn built(
        l: &HostList,
        job: &BuildPlan,
        flags: u32,
        records: &BTreeMap<u64, StructureRecord>,
        lease: Option<&Arc<SlabRange>>,
        range: Option<&Arc<Range>>,
    ) -> Option<Told> {
        tape::telling().then(|| {
            let shape = job.told.clone().unwrap_or_else(|| {
                let flags = job.geometries.iter().map(|g| g.Flags.0 as u32).collect();
                Arc::new(Shape::Bottom { flags, triangles: size_position_copy(&job.geometries).1 })
            });
            let flags = update_inputs::Inputs::of(flags, job.layout).flags;
            Told::on(l, shape, flags, records.get(&job.dest), lease, range)
        })
    }

    pub(super) fn copied(
        &self,
        l: &HostList,
        before: Option<&StructureRecord>,
        lease: Option<&Arc<SlabRange>>,
        range: Option<&Arc<Range>>,
    ) -> Option<Told> {
        self.0.last().map(|from| Told::on(l, from.shape.clone(), from.flags, before, lease, range))
    }

    fn on(
        l: &HostList,
        shape: Arc<Shape>,
        flags: u32,
        before: Option<&StructureRecord>,
        lease: Option<&Arc<SlabRange>>,
        range: Option<&Arc<Range>>,
    ) -> Told {
        let sent = top_visibility::Pending::on_list(l.id());
        sent.submit_with(l);
        let made = Made { shape, flags, title: lease.is_none_or(|lease| lease.title), range: range.cloned(), sent };
        Told::after(before.and_then(|record| record.told.as_ref()), made)
    }

    fn after(before: Option<&Told>, made: Made) -> Told {
        let mut all = before.map_or(Vec::new(), |told| told.0[told.latest().unwrap_or(0)..].to_vec());
        if all.len() > NOT_SENT_AT_MOST {
            all.remove(1);
        }
        all.push(Arc::new(made));
        Told(all)
    }

    fn latest(&self) -> Option<usize> {
        self.0.iter().rposition(|made| made.stands())
    }

    fn standing(&self) -> Option<&Made> {
        self.latest().map(|n| &*self.0[n])
    }
}

#[derive(Default)]
struct Gathered {
    bytes: Vec<u8>,
    links: Vec<[u32; 2]>,
}

impl Gathered {
    fn add(&mut self, at: u64, len: usize) -> Option<usize> {
        let start = self.bytes.len();
        self.bytes.resize((start + len).next_multiple_of(8), 0);
        fast_read::read_into(at, &mut self.bytes[start..start + len]).then_some(start)
    }

    fn word(&self, at: usize) -> u64 {
        self.bytes.get(at..at + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    fn half(&self, at: usize) -> u32 {
        self.bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    fn linked(&mut self, place: usize, len: usize) -> Option<usize> {
        let target = self.word(place);
        let start = (target != 0 && len != 0).then(|| self.add(target, len)).flatten()?;
        self.links.push([place as u32, start as u32]);
        Some(start)
    }

    fn all(count: u32, descs: u64, each: usize) -> Option<Gathered> {
        let mut gathered = Gathered::default();
        let count = count.min(4096) as usize;
        let first = gathered.add(descs, count * each)?;
        for desc in (0..count).map(|n| first + n * each) {
            let (top, geometries) = (gathered.half(desc + 8) == 0, gathered.half(desc + 16).min(BLAS_GEOMETRY_CAP) as usize);
            if !top && let Some(shapes) = gathered.linked(desc + 24, geometries * GEOMETRY_BYTES) {
                for geometry in (0..geometries).map(|n| shapes + n * GEOMETRY_BYTES) {
                    gathered.linked(geometry + 8, TRANSFORM_BYTES);
                }
            }
            if each == BUILD_BYTES {
                let requests = gathered.half(desc + 48).min(16) as usize;
                gathered.linked(desc + 56, requests * REQUEST_BYTES);
            }
        }
        Some(gathered)
    }

    fn written(&self) -> Vec<u8> {
        let mut out = (self.links.len() as u64).to_le_bytes().to_vec();
        out.extend(self.links.as_flattened().iter().flat_map(|n| n.to_le_bytes()));
        out.extend_from_slice(&self.bytes);
        out
    }
}

fn put_back(bytes: &[u8]) -> Option<Vec<u64>> {
    let (words, rest) = bytes.as_chunks::<8>();
    let (&links, words) = words.split_first()?;
    let (links, words) = words.split_at_checked(links_len(links, rest)?)?;
    let mut room: Vec<u64> = words.iter().map(|w| u64::from_le_bytes(*w)).collect();
    let base = room.as_ptr() as u64;
    for link in links {
        let link = u64::from_le_bytes(*link);
        *room.get_mut((link as u32 / 8) as usize)? = base + (link >> 32);
    }
    Some(room)
}

fn links_len(links: [u8; 8], rest: &[u8]) -> Option<usize> {
    rest.is_empty().then_some(u64::from_le_bytes(links) as usize)
}

pub(super) fn builds_noted(list: usize, rehydrate: bool, count: u32, descs: u64) {
    if !tape::taking() {
        return;
    }
    let each = if rehydrate { REHYDRATE_BYTES } else { BUILD_BYTES };
    let bytes = Gathered::all(count, descs, each).map(|gathered| gathered.written()).unwrap_or_default();
    tape::note(Hook::StructuresBuilt, &[list as u64, u64::from(rehydrate), u64::from(count)], &[(0, &bytes)]);
}

pub(crate) fn built_again(list: usize, rehydrate: bool, count: u32, bytes: &[u8]) -> bool {
    let Some(room) = put_back(bytes) else { return false };
    let descs = room.as_ptr().cast::<u8>();
    if rehydrate {
        rehydrate_structures(list, count, descs, std::ptr::null());
    } else {
        build_structures(list, count, descs);
    }
    true
}

pub(super) fn ended_noted(at: u64, len: u64) {
    tape::note(Hook::StructuresEnded, &[at, len], &[]);
}

fn end(names: impl IntoIterator<Item = u64>) {
    for name in names {
        let gone = lock_records().as_mut().and_then(|m| remove_record(m, name));
        forget_structure(name, gone);
    }
}

pub(crate) fn ended_again(at: u64, len: u64) {
    let names: Vec<u64> = lock_records().iter().flat_map(|m| m.range(at..at + len.max(1))).map(|(&name, _)| name).collect();
    end(names);
    forget_instance_arrays(at, len);
}

const TOP: u64 = 1;
const TITLE: u64 = 1 << 1;
const HELD: u64 = 1 << 2;
const LOST: u64 = 1 << 3;

fn row(name: u64, made: &Made) -> ([u64; 4], Vec<u64>) {
    let title = if made.title { TITLE } else { 0 };
    match &*made.shape {
        Shape::Bottom { flags, triangles } => {
            let held = match (&made.range, triangles) {
                (Some(_), _) => HELD,
                (None, 0) => 0,
                (None, _) => LOST,
            };
            let packed = flags.chunks(2).map(|pair| u64::from(pair[0]) | u64::from(*pair.get(1).unwrap_or(&0)) << 32);
            ([name, title | held, u64::from(made.flags), flags.len() as u64], packed.collect())
        }
        Shape::Top { instances } => {
            let words = instances.as_chunks::<8>().0.iter().map(|w| u64::from_le_bytes(*w)).collect();
            ([name, TOP | title, u64::from(made.flags), (instances.len() / INSTANCE_BYTES) as u64], words)
        }
    }
}

pub(crate) fn rows(whole: bool) -> (Vec<u64>, Vec<Run>) {
    let (mut words, mut runs) = (Vec::new(), Vec::new());
    let Some(ready) = peek_rt_state() else { return (words, runs) };
    let mut owner = 0;
    for (&name, record) in lock_records().iter().flatten() {
        let Some(made) = record.told.as_ref().and_then(Told::standing) else { continue };
        let (head, mut rest) = row(name, made);
        if !whole {
            rest.clear();
        }
        owner += 1;
        words.extend(head);
        words.push(rest.len() as u64);
        words.extend(rest);
        if let Some(range) = made.range.as_ref().filter(|_| whole && head[1] & HELD != 0) {
            runs.push(Run {
                owner,
                class: POSITIONS,
                flags: 0,
                at: name,
                len: range.len,
                buffer: ready.copies._pool.clone(),
                offset: range.at,
                unlike: false,
                kept: range.clone(),
            });
        }
    }
    (words, runs)
}

pub(crate) fn without_triangles() -> usize {
    Row::all(&rows(false).0).unwrap_or_default().iter().filter(|row| row.lost()).count()
}

pub(crate) struct Row {
    name: u64,
    what: u64,
    flags: u32,
    count: u32,
    rest: Vec<u64>,
}

impl Row {
    fn inactive(name: u64) -> (Row, Vec<u8>) {
        let row = Row { name, what: HELD, flags: 0, count: 1, rest: vec![0] };
        let triangle = [[0x7fc0_0000u32; 3]; 3];
        (row, [&[1, 0, 1], triangle.as_flattened()].concat().iter().flat_map(|word| word.to_le_bytes()).collect())
    }

    fn named(&self) -> impl Iterator<Item = u64> {
        let instances = self.rest.as_chunks::<INSTANCE_WORDS>().0;
        instances.iter().map(|instance| instance[INSTANCE_WORDS - 1]).filter(|&name| name != 0)
    }

    pub(crate) fn all(mut words: &[u64]) -> Option<Vec<Row>> {
        let mut rows = Vec::new();
        while let Some((&[name, what, flags, count, len], after)) = words.split_first_chunk::<5>() {
            let (rest, after) = after.split_at_checked(len as usize)?;
            rows.push(Row { name, what, flags: flags as u32, count: count as u32, rest: rest.to_vec() });
            words = after;
        }
        words.is_empty().then_some(rows)
    }

    pub(crate) fn told(&self) -> [u64; 4] {
        [self.name, self.what & TOP, u64::from(self.flags), u64::from(self.count)]
    }

    pub(crate) fn one_of(&self, names: &BTreeSet<u64>) -> bool {
        names.contains(&self.name)
    }

    fn lost(&self) -> bool {
        self.what & LOST != 0
    }

    pub(crate) fn is_top(&self) -> bool {
        self.what & TOP != 0
    }

    fn flag(&self, geometry: usize) -> i32 {
        (self.rest.get(geometry / 2).copied().unwrap_or(0) >> (geometry % 2 * 32)) as u32 as i32
    }

    fn bottom(&self, positions: &[u8], gpu: u64) -> Option<BuildPlan> {
        let head = |n: usize| positions.get(n * 4..n * 4 + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap_or_default()));
        let count = self.count as usize;
        let held = self.what & HELD != 0;
        if held && head(0)? != self.count {
            return None;
        }
        let mut job = BuildPlan::new(self.name, false, self.flags, self.count);
        for n in 0..count {
            let [first, after] = if held { [head(1 + n)?, head(2 + n)?] } else { [0; 2] };
            let vertices = after.checked_sub(first)?.checked_mul(3)?;
            let at = 4 * (count as u64 + 2) + 36 * u64::from(first);
            if held && at + 12 * u64::from(vertices) > positions.len() as u64 {
                return None;
            }
            job.geometries.push(D3D12_RAYTRACING_GEOMETRY_DESC {
                Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
                Flags: D3D12_RAYTRACING_GEOMETRY_FLAGS(self.flag(n)),
                Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                    Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                        VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                        VertexCount: vertices,
                        VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE {
                            StartAddress: if vertices == 0 { 0 } else { gpu + at },
                            StrideInBytes: 12,
                        },
                        ..Default::default()
                    },
                },
            });
        }
        Some(job)
    }

    fn top(&self, gpu: u64) -> BuildPlan {
        let mut job = BuildPlan::new(self.name, true, self.flags, self.count);
        job.layout = update_inputs::layout(true, self.count, &[], |_| false);
        job.instances = (self.count != 0).then_some((gpu, 0));
        job.told = Some(Arc::new(Shape::Top { instances: self.rest.iter().flat_map(|w| w.to_le_bytes()).collect() }));
        job
    }
}

fn sound(positions: &mut [u8], from: usize) {
    for vertex in positions.get_mut(from..).unwrap_or_default().as_chunks_mut::<4>().0.as_chunks_mut::<3>().0 {
        if !vertex.iter().all(|word| safe_inputs::sound(u32::from_le_bytes(*word))) {
            *vertex = [0x7fc0_0000u32.to_le_bytes(); 3];
        }
    }
}

fn sent(kept: &ID3D12Resource, record: impl FnOnce(&HostList)) -> bool {
    let Some(host) = host() else { return false };
    let Ok(list) = host.new_list() else { return false };
    list.keep(kept);
    {
        let _native = if structure_chain::on() { list.list.structure_section() } else { list.list.native_section() };
        record(&list);
    }
    list.close();
    host.execute(&[&list]);
    crate::host::idle()
}

const TOGETHER: usize = 64 << 20;
const COMPACTED_TOGETHER: usize = 1024;
const COMPACTIONS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Built {
    pub(crate) bottoms: usize,
    pub(crate) tops: usize,
    pub(crate) refused: usize,
    pub(crate) without_triangles: usize,
    pub(crate) named_but_gone: usize,
    pub(crate) bytes: u64,
}

fn gone(tops: &[Row]) -> BTreeSet<u64> {
    let records = lock_records();
    let there = |name: &u64| records.as_ref().is_some_and(|m| m.contains_key(name));
    tops.iter().flat_map(Row::named).filter(|name| !there(name)).collect()
}

pub(crate) struct Building {
    rows: BTreeMap<u32, Row>,
    of: u32,
    positions: Vec<u8>,
    waiting: Vec<(Row, Vec<u8>)>,
    bytes: usize,
    built: Built,
}

impl Building {
    pub(crate) fn new(rows: Vec<Row>, wanted: impl Fn(&Row) -> bool) -> Building {
        let rows: BTreeMap<u32, Row> = (1..).zip(rows).filter(|(_, row)| wanted(row)).collect();
        let built = Built { without_triangles: rows.values().filter(|row| row.lost()).count(), ..Default::default() };
        Building { rows, of: 0, positions: Vec::new(), waiting: Vec::new(), bytes: 0, built }
    }

    pub(crate) fn of_these(&self, owner: u32) -> bool {
        self.rows.contains_key(&owner)
    }

    pub(crate) fn part(&mut self, owner: u32, bytes: &[u8]) {
        if owner != self.of {
            self.give();
            self.of = owner;
        }
        self.positions.extend_from_slice(bytes);
    }

    fn give(&mut self) {
        let positions = std::mem::take(&mut self.positions);
        if let Some(row) = self.rows.remove(&self.of) {
            self.bytes += positions.len();
            self.waiting.push((row, positions));
            if self.bytes >= TOGETHER {
                self.bottoms();
            }
        }
    }

    pub(crate) fn finished(mut self) -> Built {
        self.give();
        let (tops, empty): (Vec<Row>, Vec<Row>) = std::mem::take(&mut self.rows).into_values().partition(Row::is_top);
        self.waiting.extend(empty.into_iter().map(|row| (row, Vec::new())));
        self.bottoms();
        let (gone, built) = (gone(&tops), self.built);
        if !gone.is_empty() {
            self.waiting.extend(gone.iter().copied().map(Row::inactive));
            self.bottoms();
            self.built = Built { named_but_gone: gone.len(), ..built };
        }
        compacted();
        self.tops(&tops);
        end(gone);
        self.built
    }

    fn bottoms(&mut self) {
        let mut rows = std::mem::take(&mut self.waiting);
        self.bytes = 0;
        let size: usize = rows.iter().map(|(_, positions)| positions.len().next_multiple_of(16)).sum();
        let made = host().and_then(|host| host.upload_buffer(Pool::RayTracing, size.max(256) as u64));
        let (Some((buffer, to)), Some(ready)) = (made, ensure_rt_state()) else {
            self.built.refused += rows.len();
            return;
        };
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        let mut jobs: [Vec<BuildPlan>; 2] = Default::default();
        let mut at = 0;
        for (row, positions) in &mut rows {
            sound(positions, 4 * (row.count as usize + 2));
            unsafe { to.add(at).copy_from_nonoverlapping(positions.as_ptr(), positions.len()) };
            match row.bottom(positions, gpu + at as u64) {
                Some(job) => jobs[usize::from(row.what & TITLE != 0)].push(job),
                None => self.built.refused += 1,
            }
            at += positions.len().next_multiple_of(16);
        }
        self.built.bytes += size as u64;
        self.built.bottoms += jobs.iter().map(Vec::len).sum::<usize>();
        sent(&buffer, |list| {
            for (rehydrated, mut jobs) in [true, false].into_iter().zip(jobs) {
                for job in &mut jobs {
                    job.rehydrated = rehydrated;
                    size_build_plan(ready, job);
                }
                if !jobs.is_empty() {
                    record_builds(ready, list, jobs, &[]);
                }
            }
        });
    }

    fn tops(&mut self, rows: &[Row]) {
        let size: usize = rows.iter().map(|row| row.rest.len() * 8).sum();
        let made = host().and_then(|host| host.upload_buffer(Pool::RayTracing, size.max(256) as u64));
        let (Some((buffer, to)), Some(ready)) = (made, ensure_rt_state()) else {
            self.built.refused += rows.len();
            return;
        };
        let gpu = unsafe { buffer.GetGPUVirtualAddress() };
        let mut at = 0;
        let mut jobs = Vec::with_capacity(rows.len());
        for row in rows {
            unsafe { to.add(at).cast::<u64>().copy_from_nonoverlapping(row.rest.as_ptr(), row.rest.len()) };
            let mut job = row.top(gpu + at as u64);
            size_build_plan(ready, &mut job);
            jobs.push(job);
            at += row.rest.len() * 8;
        }
        self.built.tops += jobs.len();
        if !jobs.is_empty() {
            sent(&buffer, |list| {
                record_builds(ready, list, jobs, &[]);
            });
        }
    }
}

fn compacted() {
    if !compaction::prebuilt_on() {
        return;
    }
    let mut left = u64::MAX;
    for _ in 0..COMPACTIONS {
        let mut found = prebuilt_candidates(usize::MAX, false, u64::MAX);
        found.truncate(COMPACTED_TOGETHER);
        let now = UNCOMPACTED.load(Ordering::Relaxed);
        let going = !found.is_empty() && std::mem::replace(&mut left, now) != now;
        let Some(ready) = peek_rt_state().filter(|_| going) else { return };
        sent(&ready.empty, |list| {
            if let Ok(native) = list.list.cast::<ID3D12GraphicsCommandList4>() {
                compact(list, &native, found, u64::MAX);
            }
        });
    }
}

static STOOD: Mutex<BTreeMap<u64, u64>> = Mutex::new(BTreeMap::new());

fn builds() -> BTreeMap<u64, u64> {
    lock_records().iter().flatten().map(|(&name, s)| (name, s.build)).collect()
}

pub(crate) fn stood() {
    *STOOD.lock().unwrap_or_else(|e| e.into_inner()) = builds();
}

pub(crate) fn changed() -> BTreeSet<u64> {
    let (now, then) = (builds(), STOOD.lock().unwrap_or_else(|e| e.into_inner()).clone());
    end(now.keys().filter(|name| !then.contains_key(name)).copied());
    then.into_iter().filter(|(name, build)| now.get(name) != Some(build)).map(|(name, _)| name).collect()
}

pub(crate) fn ready() -> bool {
    ensure_rt_state().is_some()
}

#[cfg(test)]
pub(crate) fn place_of(name: u64) -> Option<u64> {
    lock_records().as_ref()?.get(&name).map(|s| s.gpu)
}

#[cfg(test)]
pub(crate) fn bottoms_of(top: u64) -> Option<impl Fn() -> bool> {
    let held = Arc::downgrade(lock_records().as_ref()?.get(&top)?.holds.as_ref()?);
    Some(move || held.strong_count() != 0)
}

#[cfg(test)]
pub(crate) fn shown_at(slot: u64) -> Option<u64> {
    lock_heap_slots().as_ref()?.by_handle.get(&slot)?.1.as_ref().map(|shown| shown.gpu)
}

#[cfg(test)]
pub(crate) fn copies_of(top: u64) -> Option<(ID3D12Resource, u64)> {
    let at = lock_records().as_ref()?.get(&top)?.range.as_ref()?.at;
    Some((ensure_rt_state()?.copies._pool.clone(), at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told_of(bytes: &[u8], at: usize) -> u64 {
        u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
    }

    #[test]
    fn descriptions_come_back_with_their_own_addresses() {
        let transform = [7u32; 12];
        let mut geometries = [[0u32; 14]; 2];
        geometries[1][2..4].copy_from_slice(&halves(transform.as_ptr() as u64));
        geometries[1][13] = 99;
        let requests = [[5u32, 6, 0, 0]];
        let mut builds = [[0u32; 20]; 2];
        for (n, build) in builds.iter_mut().enumerate() {
            build[0] = 0x1000 + n as u32;
            build[2] = n as u32;
            build[4] = 2;
            build[6..8].copy_from_slice(&halves(geometries.as_ptr() as u64));
        }
        builds[0][12] = 1;
        builds[0][14..16].copy_from_slice(&halves(requests.as_ptr() as u64));
        let written = Gathered::all(2, builds.as_ptr() as u64, BUILD_BYTES).expect("readable").written();
        assert_eq!(told_of(&written, 0), 3, "a bottom level's geometries and transform, and a request");
        let room = put_back(&written).expect("whole");
        let base = room.as_ptr() as u64;
        let again = |at: u64| (at - base) as usize / 8;
        assert_eq!(room[3], geometries.as_ptr() as u64, "a top level's instances stay in the title's memory");
        assert_eq!([room[0], room[10]], [0x1000, 0x1001]);
        let shapes = again(room[10 + 3]);
        assert_eq!(room[shapes + 13] >> 32, 99);
        let transform = again(room[shapes + 7 + 1]);
        assert_eq!(room[transform..transform + 6], [7u64 | 7 << 32; 6]);
        assert_eq!(room[again(room[7])], 5 | 6 << 32);
        assert!(put_back(&written[..written.len() - 1]).is_none());
    }

    fn halves(at: u64) -> [u32; 2] {
        [at as u32, (at >> 32) as u32]
    }

    #[test]
    fn the_structure_that_stands_is_the_last_one_sent() {
        let made = |flags: u32| {
            let shape = Arc::new(Shape::Bottom { flags: vec![0], triangles: 0 });
            Made { shape, flags, title: true, range: None, sent: top_visibility::Pending::on_list(7) }
        };
        let standing = |told: &Told| told.standing().map(|made| made.flags);
        let sent = |told: &Told, n: usize| told.0[n].sent.sent();
        let first = Told::after(None, made(1));
        let second = Told::after(Some(&first), made(2));
        assert_eq!([standing(&first), standing(&second)], [None; 2], "neither list is sent");
        sent(&second, 0);
        assert_eq!([standing(&first), standing(&second)], [Some(1); 2], "the list of the second one waits");
        let third = Told::after(Some(&second), made(3));
        sent(&third, 1);
        assert_eq!((standing(&third), third.0.len()), (Some(2), 3));
        let fourth = Told::after(Some(&third), made(4));
        assert_eq!((standing(&fourth), fourth.0.len()), (Some(2), 3), "nothing older than what stands is held");
        let never_sent = (5..100).fold(fourth, |told, flags| Told::after(Some(&told), made(flags)));
        assert_eq!((standing(&never_sent), never_sent.0.len()), (Some(2), NOT_SENT_AT_MOST + 1));
        sent(&never_sent, NOT_SENT_AT_MOST);
        assert_eq!(standing(&never_sent), Some(99));
    }

    #[test]
    fn rows_come_back_as_they_were_written() {
        let words = [[1, HELD | TITLE, 4, 3, 2, 5 | 6 << 32, 7].to_vec(), [2, TOP, 0, 0, 0].to_vec()].concat();
        let rows = Row::all(&words).expect("whole");
        assert_eq!(rows.iter().map(Row::told).collect::<Vec<_>>(), [[1, 0, 4, 3], [2, 1, 0, 0]]);
        assert_eq!((0..3).map(|n| rows[0].flag(n)).collect::<Vec<_>>(), [5, 6, 7]);
        assert!(rows[1].is_top() && !rows[1].lost());
        assert!(Row::all(&words[..words.len() - 1]).is_none() && Row::all(&words[..6]).is_none());
    }

    #[test]
    fn a_bottom_level_is_made_again_from_its_triangles() {
        let mut positions: Vec<u8> = [2u32, 0, 1, 3].iter().flat_map(|w| w.to_le_bytes()).collect();
        positions.extend((0..27).flat_map(|n| (n as f32).to_le_bytes()));
        let row = |words: &[u64]| Row::all(words).unwrap().remove(0);
        let job = row(&[1, HELD, 0, 2, 1, 1 | 2 << 32]).bottom(&positions, 0x1000).expect("whole");
        let read = |n: usize| {
            let triangles = unsafe { job.geometries[n].Anonymous.Triangles };
            (job.geometries[n].Flags.0, triangles.VertexCount, triangles.VertexBuffer.StartAddress)
        };
        assert_eq!([read(0), read(1)], [(1, 3, 0x1010), (2, 6, 0x1010 + 36)]);
        assert!(row(&[1, HELD, 0, 3, 2, 0, 0]).bottom(&positions, 0x1000).is_none(), "of another number of geometries");
        assert!(row(&[1, HELD, 0, 2, 1, 0]).bottom(&positions[..100], 0x1000).is_none(), "cut short");
        assert_eq!(row(&[1, 0, 0, 2, 1, 0]).bottom(&[], 0).expect("empty").geometries.len(), 2);
    }

    #[test]
    fn what_stands_for_a_bottom_level_gone_has_one_triangle_no_ray_meets() {
        let (row, positions) = Row::inactive(7);
        let job = row.bottom(&positions, 0x1000).expect("whole");
        let triangles = unsafe { job.geometries[0].Anonymous.Triangles };
        assert_eq!((job.geometries.len(), triangles.VertexCount, triangles.VertexBuffer.StartAddress), (1, 3, 0x100c));
        assert!(positions[12..].as_chunks::<4>().0.iter().all(|b| f32::from_le_bytes(*b).is_nan()) && positions.len() == 48);
        let instance = |at: u64| [0, 0, 0, 0, 0, 0, 1, at];
        let top = [&[2, TOP, 0, 3, 24][..], &instance(7), &instance(0), &instance(9)].concat();
        assert_eq!(Row::all(&top).expect("whole")[0].named().collect::<Vec<_>>(), [7, 9]);
    }

    #[test]
    fn positions_a_card_cannot_take_are_made_inactive() {
        let vertices = [[1.0f32, 2.0, 3.0], [f32::INFINITY, 0.0, 0.0], [0.0, f32::NAN, 0.0], [1e10, -1e10, 0.0]];
        let mut bytes: Vec<u8> = [[9.0f32; 3].as_slice(), vertices.as_flattened()].concat().iter().flat_map(|v| v.to_le_bytes()).collect();
        bytes[..4].copy_from_slice(&f32::INFINITY.to_le_bytes());
        sound(&mut bytes, 12);
        let read: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        assert!(read[0].is_infinite(), "what comes before the triangles is left");
        assert_eq!([&read[3..6], &read[12..]], [&[1.0, 2.0, 3.0], &[1e10, -1e10, 0.0]]);
        assert!(read[6..12].iter().all(|v| v.is_nan()));
    }
}
