use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use super::{ACCESS_COMMON, ACCESS_NO_ACCESS, GlobalBarrier, SYNC_ALL, SYNC_NONE, SYNC_SPLIT, TextureBarrier};

const INDEX_INPUT: u32 = 0x4;
const VERTEX_SHADING: u32 = 0x8;
const PIXEL_SHADING: u32 = 0x10;
const DEPTH_STENCIL: u32 = 0x20;
const RENDER_TARGET: u32 = 0x40;
const COMPUTE_SHADING: u32 = 0x80;
const RAYTRACING: u32 = 0x100;
const COPY: u32 = 0x200;
const RESOLVE: u32 = 0x400;
const EXECUTE_INDIRECT: u32 = 0x800;
const EMIT_POSTBUILD: u32 = 0x4000;
const CLEAR_UNORDERED: u32 = 0x8000;
const BUILD_STRUCTURE: u32 = 0x80_0000;
const COPY_STRUCTURE: u32 = 0x100_0000;

const DRAW: u32 = 0x2;
const ALL_SHADING: u32 = 0x1000;
const NON_PIXEL_SHADING: u32 = 0x2000;

pub(crate) const DRAWN: u32 = INDEX_INPUT | VERTEX_SHADING | PIXEL_SHADING | DEPTH_STENCIL | RENDER_TARGET;
pub(crate) const DISPATCHED: u32 = COMPUTE_SHADING;
pub(crate) const COPIED: u32 = COPY;
pub(crate) const INDIRECT: u32 = EXECUTE_INDIRECT;
pub(crate) const EVERY: u32 = DRAWN
    | COMPUTE_SHADING
    | RAYTRACING
    | COPY
    | RESOLVE
    | EXECUTE_INDIRECT
    | EMIT_POSTBUILD
    | CLEAR_UNORDERED
    | BUILD_STRUCTURE
    | COPY_STRUCTURE;

const SHADING: u32 = VERTEX_SHADING | PIXEL_SHADING | COMPUTE_SHADING | RAYTRACING;

const ACCESS_VERTEX_BUFFER: u32 = 0x1;
const ACCESS_CONSTANT_BUFFER: u32 = 0x2;
const ACCESS_INDEX_BUFFER: u32 = 0x4;
const ACCESS_RENDER_TARGET: u32 = 0x8;
const ACCESS_UNORDERED_ACCESS: u32 = 0x10;
const ACCESS_DEPTH_STENCIL_WRITE: u32 = 0x20;
const ACCESS_DEPTH_STENCIL_READ: u32 = 0x40;
const ACCESS_SHADER_RESOURCE: u32 = 0x80;
const ACCESS_STREAM_OUTPUT: u32 = 0x100;
const ACCESS_INDIRECT_ARGUMENT: u32 = 0x200;
const ACCESS_COPY_DEST: u32 = 0x400;
const ACCESS_COPY_SOURCE: u32 = 0x800;
const ACCESS_RESOLVE_DEST: u32 = 0x1000;
const ACCESS_RESOLVE_SOURCE: u32 = 0x2000;
const ACCESS_STRUCTURE_READ: u32 = 0x4000;
const ACCESS_STRUCTURE_WRITE: u32 = 0x8000;
const ACCESS_SHADING_RATE_SOURCE: u32 = 0x1_0000;

const WRITES: u32 = ACCESS_RENDER_TARGET
    | ACCESS_UNORDERED_ACCESS
    | ACCESS_DEPTH_STENCIL_WRITE
    | ACCESS_STREAM_OUTPUT
    | ACCESS_COPY_DEST
    | ACCESS_RESOLVE_DEST
    | ACCESS_STRUCTURE_WRITE;

const STAGES_OF_ACCESS: [(u32, u32); 16] = [
    (ACCESS_VERTEX_BUFFER, VERTEX_SHADING),
    (ACCESS_CONSTANT_BUFFER, SHADING),
    (ACCESS_INDEX_BUFFER, INDEX_INPUT),
    (ACCESS_RENDER_TARGET, RENDER_TARGET),
    (ACCESS_UNORDERED_ACCESS, SHADING | CLEAR_UNORDERED),
    (ACCESS_DEPTH_STENCIL_WRITE, DEPTH_STENCIL),
    (ACCESS_DEPTH_STENCIL_READ, DEPTH_STENCIL),
    (ACCESS_SHADER_RESOURCE, SHADING),
    (ACCESS_INDIRECT_ARGUMENT, EXECUTE_INDIRECT),
    (ACCESS_COPY_DEST, COPY),
    (ACCESS_COPY_SOURCE, COPY),
    (ACCESS_RESOLVE_DEST, RESOLVE),
    (ACCESS_RESOLVE_SOURCE, RESOLVE),
    (ACCESS_STRUCTURE_READ, COMPUTE_SHADING | RAYTRACING | BUILD_STRUCTURE | COPY_STRUCTURE | EMIT_POSTBUILD),
    (ACCESS_STRUCTURE_WRITE, BUILD_STRUCTURE | COPY_STRUCTURE),
    (ACCESS_SHADING_RATE_SOURCE, PIXEL_SHADING),
];

const LEAVES: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Behind {
    Nothing,
    Reads,
    Writes,
}

pub(super) fn behind(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> Behind {
    let entries = globals.iter().map(|g| (g.sync, g.access)).chain(textures.iter().map(|t| (t.sync, t.access)));
    entries
        .map(|(sync, access)| {
            if sync.contains(&SYNC_NONE) {
                Behind::Nothing
            } else if access[0] == ACCESS_COMMON || access[0] & WRITES != 0 {
                Behind::Writes
            } else {
                Behind::Reads
            }
        })
        .max()
        .unwrap_or(Behind::Nothing)
}

pub(super) fn waits(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
    globals.iter().map(|g| g.sync).chain(textures.iter().map(|t| t.sync)).any(|sync| !sync.contains(&SYNC_NONE))
}

pub(super) fn only_lets_go(globals: &[GlobalBarrier], textures: &[TextureBarrier]) -> bool {
    globals.is_empty() && !textures.is_empty() && textures.iter().all(|t| t.sync[1] == SYNC_NONE)
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = matches!(
            std::env::var("COROQ_BARRIER_STAGE_PRUNE").ok().as_deref().map(str::trim),
            Some("1" | "on" | "true")
        );
        tracing::info!(
            on,
            "title barriers: SyncBefore {} (COROQ_BARRIER_STAGE_PRUNE: off by default, 1 on)",
            if on {
                "leaves out the stages with no work in the list since a global barrier that waited for them and already \
                 orders the same later work and accesses"
            } else {
                "is passed as the title gives it"
            }
        );
        on
    })
}

fn wide(sync: u32) -> Option<u32> {
    if sync & SYNC_ALL != 0 {
        return Some(EVERY);
    }
    if sync & !(EVERY | DRAW | ALL_SHADING | NON_PIXEL_SHADING) != 0 {
        return None;
    }
    let mut leaves = sync & EVERY;
    if sync & DRAW != 0 {
        leaves |= DRAWN;
    }
    if sync & ALL_SHADING != 0 {
        leaves |= SHADING;
    }
    if sync & NON_PIXEL_SHADING != 0 {
        leaves |= VERTEX_SHADING | COMPUTE_SHADING | RAYTRACING;
    }
    Some(leaves)
}

fn narrow(sync: u32) -> u32 {
    if sync & SYNC_ALL != 0 {
        return EVERY;
    }
    let mut leaves = sync & EVERY;
    if sync & DRAW != 0 {
        leaves |= DRAWN;
    }
    if sync & ALL_SHADING != 0 {
        leaves |= VERTEX_SHADING | PIXEL_SHADING | COMPUTE_SHADING;
    }
    if sync & NON_PIXEL_SHADING != 0 {
        leaves |= VERTEX_SHADING | COMPUTE_SHADING;
    }
    leaves
}

fn sync_covers(earlier: u32, later: u32) -> bool {
    if earlier & SYNC_SPLIT != 0 || later & SYNC_SPLIT != 0 || earlier == SYNC_NONE {
        return false;
    }
    earlier & SYNC_ALL != 0
        || earlier & later == later
        || wide(later).is_some_and(|leaves| narrow(earlier) & leaves == leaves)
}

fn access_covers(earlier: u32, later: u32) -> bool {
    earlier == ACCESS_COMMON
        || (earlier != ACCESS_NO_ACCESS && later != ACCESS_COMMON && later != ACCESS_NO_ACCESS && earlier & later == later)
}

pub(crate) fn writes(access: u32) -> bool {
    access == ACCESS_COMMON || (access != ACCESS_NO_ACCESS && access & WRITES != 0)
}

fn stages_needed(access: u32) -> Option<[u32; 16]> {
    let mut needed = [0; 16];
    if access == ACCESS_COMMON {
        return Some(needed);
    }
    let mut left = access;
    for (slot, &(bit, stages)) in needed.iter_mut().zip(&STAGES_OF_ACCESS) {
        if access & bit != 0 {
            *slot = stages;
            left &= !bit;
        }
    }
    (left == 0).then_some(needed)
}

fn leaves_of(mask: u32) -> impl Iterator<Item = u32> {
    (0..LEAVES as u32).map(|at| 1u32 << at).filter(move |leaf| mask & leaf != 0)
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Drain {
    after: u32,
    access: [u32; 2],
}

impl Drain {
    fn of(barrier: &GlobalBarrier) -> Self {
        Self { after: barrier.sync[1], access: barrier.access }
    }

    fn orders(&self, after: u32, access: [u32; 2]) -> bool {
        sync_covers(self.after, after)
            && access_covers(self.access[1], access[1])
            && (!writes(access[0]) || access_covers(self.access[0], access[0]))
    }
}

pub(crate) fn pruned(sync: [u32; 2], access: [u32; 2], dirty: u32, drains: &[Drain; LEAVES]) -> u32 {
    let before = sync[0];
    if before == SYNC_NONE
        || before & (SYNC_ALL | SYNC_SPLIT) != 0
        || sync[1] & SYNC_SPLIT != 0
        || sync[1] == SYNC_NONE
        || access.contains(&ACCESS_NO_ACCESS)
    {
        return before;
    }
    let (Some(asked), Some(needed)) = (wide(before), stages_needed(access[0])) else {
        return before;
    };
    let mut kept = asked & dirty;
    for leaf in leaves_of(asked & !dirty) {
        if !drains[leaf.trailing_zeros() as usize].orders(sync[1], access) {
            kept |= leaf;
        }
    }
    for stages in needed.into_iter().filter(|&s| s != 0) {
        if kept & stages != 0 {
            continue;
        }
        let choice = asked & stages;
        if choice == 0 {
            return before;
        }
        kept |= choice & choice.wrapping_neg();
    }
    if kept == 0 || kept == asked {
        return before;
    }
    kept
}

fn prunable_texture(t: &TextureBarrier) -> bool {
    t.flags == 0 && t.layout[0] == t.layout[1] && t.layout[0] != super::LAYOUT_UNDEFINED
}

pub(crate) struct Tracker {
    dirty: AtomicU32,
    drains: Mutex<[Drain; LEAVES]>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self { dirty: AtomicU32::new(EVERY), drains: Mutex::new([Drain::default(); LEAVES]) }
    }
}

impl Tracker {
    #[inline]
    pub(crate) fn mark(&self, leaves: u32) {
        if self.dirty.load(Relaxed) & leaves != leaves {
            self.dirty.fetch_or(leaves, Relaxed);
        }
    }

    pub(crate) fn reset(&self) {
        self.dirty.store(EVERY, Relaxed);
    }

    pub(crate) fn prune(&self, globals: &mut [GlobalBarrier], textures: &mut [TextureBarrier]) -> u64 {
        let dirty = self.dirty.load(Relaxed);
        if dirty & EVERY == EVERY {
            return 0;
        }
        let drains = self.drains.lock().unwrap_or_else(|e| e.into_inner());
        let mut narrowed = 0;
        for g in globals.iter_mut() {
            let before = pruned(g.sync, g.access, dirty, &drains);
            narrowed += u64::from(before != g.sync[0]);
            g.sync[0] = before;
        }
        for t in textures.iter_mut().filter(|t| prunable_texture(t)) {
            let before = pruned(t.sync, t.access, dirty, &drains);
            narrowed += u64::from(before != t.sync[0]);
            t.sync[0] = before;
        }
        narrowed
    }

    pub(crate) fn drained(&self, globals: &[GlobalBarrier]) {
        let mut drains = self.drains.lock().unwrap_or_else(|e| e.into_inner());
        let mut clean = 0;
        for g in globals {
            if g.sync.iter().any(|&s| s & SYNC_SPLIT != 0) || g.sync[1] == SYNC_NONE || g.access.contains(&ACCESS_NO_ACCESS) {
                continue;
            }
            let leaves = narrow(g.sync[0]);
            for leaf in leaves_of(leaves) {
                drains[leaf.trailing_zeros() as usize] = Drain::of(g);
            }
            clean |= leaves;
        }
        if clean != 0 {
            self.dirty.fetch_and(!clean, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        ACCESS_COPY_DEST as COPY_DEST, ACCESS_SHADER_RESOURCE as SRV, ACCESS_UNORDERED_ACCESS as UAV, ORDER_ALL, SYNC_ALL_SHADING,
        SYNC_COMPUTE_SHADING, SYNC_COPY, SYNC_EXECUTE_INDIRECT,
    };
    use super::*;

    fn global(sync: [u32; 2], access: [u32; 2]) -> GlobalBarrier {
        GlobalBarrier { sync, access }
    }

    fn texture(sync: [u32; 2], access: [u32; 2], layout: [u32; 2]) -> TextureBarrier {
        TextureBarrier { sync, access, layout, resource: std::ptr::null_mut(), sub: super::super::WHOLE, flags: 0 }
    }

    fn drained_by(barriers: &[GlobalBarrier]) -> Tracker {
        let tracker = Tracker::default();
        tracker.drained(barriers);
        tracker
    }

    #[test]
    fn a_call_is_told_by_the_most_it_waits_for() {
        let reads = global([SYNC_ALL_SHADING; 2], [SRV, UAV]);
        let writes = global([SYNC_ALL_SHADING; 2], [UAV | SRV, SRV]);
        let any = global([SYNC_ALL, SYNC_COPY], [ACCESS_COMMON; 2]);
        let opened = texture([SYNC_NONE, SYNC_ALL_SHADING], [ACCESS_NO_ACCESS, UAV], [0, 3]);
        let ended = texture([SYNC_ALL_SHADING, SYNC_NONE], [UAV, ACCESS_NO_ACCESS], [3, 0]);
        assert_eq!(behind(&[], &[]), Behind::Nothing);
        assert_eq!(behind(&[], &[opened, ended]), Behind::Nothing);
        assert!(only_lets_go(&[], &[ended, ended]));
        assert!(!only_lets_go(&[], &[opened, ended]) && !only_lets_go(&[reads], &[ended]) && !only_lets_go(&[], &[]));
        assert!(!waits(&[], &[]) && !waits(&[], &[opened, ended]) && waits(&[reads], &[opened]));
        assert!(waits(&[], &[ended, TextureBarrier { sync: [SYNC_ALL, SYNC_ALL_SHADING], ..opened }]));
        assert_eq!(behind(&[reads], &[opened]), Behind::Reads);
        assert_eq!(behind(&[reads, writes], &[]), Behind::Writes);
        assert_eq!(behind(&[any], &[]), Behind::Writes);
        assert_eq!(behind(&[], &[texture([SYNC_COPY, SYNC_ALL_SHADING], [COPY_DEST, SRV], [1, 1])]), Behind::Writes);
    }

    #[test]
    fn aggregates_name_their_stages_wide_and_drain_narrow() {
        assert_eq!(wide(DRAW), Some(DRAWN));
        assert_eq!(narrow(DRAW), DRAWN);
        assert_eq!(wide(ALL_SHADING), Some(VERTEX_SHADING | PIXEL_SHADING | COMPUTE_SHADING | RAYTRACING));
        assert_eq!(narrow(ALL_SHADING), VERTEX_SHADING | PIXEL_SHADING | COMPUTE_SHADING);
        assert_eq!(wide(NON_PIXEL_SHADING), Some(VERTEX_SHADING | COMPUTE_SHADING | RAYTRACING));
        assert_eq!(narrow(NON_PIXEL_SHADING) & PIXEL_SHADING, 0);
        assert_eq!(wide(SYNC_ALL), Some(EVERY));
        assert_eq!(narrow(SYNC_ALL), EVERY);
        assert_eq!(wide(0x10_0000), None);
        assert_eq!(wide(SYNC_COPY | SYNC_COMPUTE_SHADING), Some(COPY | COMPUTE_SHADING));
    }

    #[test]
    fn work_of_each_kind_marks_its_stages() {
        assert_eq!(DRAWN & COMPUTE_SHADING, 0);
        assert_eq!(DISPATCHED, COMPUTE_SHADING);
        assert_eq!(COPIED, COPY);
        assert_eq!(INDIRECT, SYNC_EXECUTE_INDIRECT);
        for leaf in [DRAWN, DISPATCHED, COPIED, INDIRECT] {
            assert_eq!(EVERY & leaf, leaf);
        }
        let tracker = Tracker::default();
        assert_eq!(tracker.dirty.load(Relaxed), EVERY);
        tracker.drained(&[ORDER_ALL]);
        assert_eq!(tracker.dirty.load(Relaxed), 0);
        tracker.mark(DISPATCHED | INDIRECT);
        assert_eq!(tracker.dirty.load(Relaxed), COMPUTE_SHADING | EXECUTE_INDIRECT);
        tracker.reset();
        assert_eq!(tracker.dirty.load(Relaxed), EVERY);
    }

    #[test]
    fn idle_stages_drained_by_a_like_barrier_are_left_out() {
        let shading = global([SYNC_ALL_SHADING; 2], [UAV, UAV | SRV]);
        let tracker = drained_by(&[shading]);
        tracker.mark(DISPATCHED);
        let mut globals = [shading];
        assert_eq!(tracker.prune(&mut globals, &mut []), 1);
        assert_eq!(globals[0].sync, [COMPUTE_SHADING | RAYTRACING, SYNC_ALL_SHADING]);
        assert_eq!(globals[0].access, shading.access);
    }

    #[test]
    fn a_stage_with_work_since_is_always_kept() {
        let shading = global([SYNC_ALL_SHADING; 2], [UAV; 2]);
        let tracker = drained_by(&[shading]);
        tracker.mark(DRAWN | DISPATCHED);
        let mut globals = [shading];
        assert_eq!(tracker.prune(&mut globals, &mut []), 0);
        assert_eq!(globals[0], shading);
        let fresh = Tracker::default();
        let mut globals = [shading];
        assert_eq!(fresh.prune(&mut globals, &mut []), 0);
        assert_eq!(globals[0], shading);
    }

    #[test]
    fn a_drain_that_orders_less_later_work_or_fewer_accesses_prunes_nothing() {
        let narrow_after = global([SYNC_ALL_SHADING, SYNC_COMPUTE_SHADING], [UAV; 2]);
        let asked = global([SYNC_ALL_SHADING, SYNC_COPY | SYNC_COMPUTE_SHADING], [UAV, COPY_DEST]);
        let tracker = drained_by(&[narrow_after]);
        tracker.mark(DISPATCHED);
        let mut globals = [asked];
        assert_eq!(tracker.prune(&mut globals, &mut []), 0);
        let fewer = global([SYNC_ALL_SHADING; 2], [UAV, SRV]);
        let tracker = drained_by(&[fewer]);
        tracker.mark(DISPATCHED);
        let mut globals = [global([SYNC_ALL_SHADING; 2], [UAV, UAV | SRV])];
        assert_eq!(tracker.prune(&mut globals, &mut []), 0);
        let reads = global([SYNC_ALL_SHADING; 2], [SRV, SRV]);
        let tracker = drained_by(&[reads]);
        tracker.mark(DISPATCHED);
        let mut globals = [global([SYNC_ALL_SHADING; 2], [UAV, SRV])];
        assert_eq!(tracker.prune(&mut globals, &mut []), 0, "a drain without the writes does not flush them");
    }

    #[test]
    fn read_only_before_needs_no_flush_from_the_drain() {
        let tracker = drained_by(&[global([SYNC_ALL_SHADING; 2], [UAV, SRV])]);
        tracker.mark(DISPATCHED);
        let mut globals = [global([SYNC_ALL_SHADING; 2], [0x2 | SRV, SRV]), global([SYNC_ALL_SHADING; 2], [UAV | SRV, SRV])];
        assert_eq!(tracker.prune(&mut globals, &mut []), 1);
        assert_eq!(globals[0].sync[0], COMPUTE_SHADING | RAYTRACING);
        assert_eq!(globals[1].sync[0], SYNC_ALL_SHADING, "writes the drain did not name are flushed here");
    }

    #[test]
    fn sync_before_never_becomes_none_with_an_access() {
        let tracker = drained_by(&[ORDER_ALL]);
        let mut globals = [
            global([SYNC_ALL_SHADING; 2], [UAV; 2]),
            global([SYNC_COPY, SYNC_ALL_SHADING], [COPY_DEST, SRV]),
            global([SYNC_ALL_SHADING; 2], [ACCESS_COMMON; 2]),
        ];
        assert_eq!(tracker.prune(&mut globals, &mut []), 1);
        assert_eq!(globals[0].sync[0], VERTEX_SHADING, "one stage valid with the access stays");
        assert_eq!(globals[1].sync[0], SYNC_COPY);
        assert_eq!(globals[2].sync[0], SYNC_ALL_SHADING);
        for g in &globals {
            assert!(g.sync[0] != SYNC_NONE || g.access[0] == ACCESS_NO_ACCESS);
        }
    }

    #[test]
    fn each_access_before_keeps_a_stage_it_is_valid_with() {
        let drains = [Drain { after: SYNC_ALL, access: [ACCESS_COMMON; 2] }; LEAVES];
        let before = pruned([SYNC_ALL_SHADING | SYNC_COPY, SYNC_ALL_SHADING], [UAV | 0x800, SRV], COMPUTE_SHADING, &drains);
        assert_ne!(before & COMPUTE_SHADING, 0);
        assert_ne!(before & COPY, 0, "COPY_SOURCE keeps the copy stage");
        assert_eq!(before & (VERTEX_SHADING | PIXEL_SHADING), 0);
        let before = pruned([SYNC_ALL_SHADING | SYNC_COPY, SYNC_ALL_SHADING], [UAV, SRV], COPY, &drains);
        assert_eq!(before, COPY | VERTEX_SHADING, "UAV keeps one shading stage");
        for (bit, stages) in STAGES_OF_ACCESS {
            assert_ne!(stages, 0, "{bit:#x}");
            assert_eq!(EVERY & stages, stages, "{bit:#x}");
        }
        assert_eq!(stages_needed(0x2_0000), None);
        assert_eq!(pruned([SYNC_ALL_SHADING, SYNC_ALL_SHADING], [0x2_0000, SRV], 0, &drains), SYNC_ALL_SHADING);
    }

    #[test]
    fn no_access_split_all_and_unknown_scopes_are_left_whole() {
        let drains = [Drain { after: SYNC_ALL, access: [ACCESS_COMMON; 2] }; LEAVES];
        for (sync, access) in [
            ([SYNC_ALL, SYNC_COPY], [ACCESS_COMMON; 2]),
            ([SYNC_NONE, SYNC_COPY], [ACCESS_NO_ACCESS, COPY_DEST]),
            ([SYNC_ALL_SHADING, SYNC_COPY], [ACCESS_NO_ACCESS, COPY_DEST]),
            ([SYNC_ALL_SHADING, SYNC_SPLIT], [UAV, SRV]),
            ([SYNC_ALL_SHADING | SYNC_SPLIT, SYNC_COPY], [UAV, SRV]),
            ([SYNC_ALL_SHADING | 0x10_0000, SYNC_COPY], [UAV, SRV]),
            ([SYNC_ALL_SHADING, SYNC_NONE], [UAV, ACCESS_NO_ACCESS]),
        ] {
            assert_eq!(pruned(sync, access, 0, &drains), sync[0], "{sync:x?} {access:x?}");
        }
    }

    #[test]
    fn layout_transitions_and_discards_keep_their_scopes() {
        let tracker = drained_by(&[ORDER_ALL]);
        tracker.mark(DISPATCHED);
        let into = texture([SYNC_ALL_SHADING; 2], [UAV, SRV], [3, 6]);
        let discard = TextureBarrier { flags: 1, ..texture([SYNC_ALL_SHADING; 2], [UAV, UAV], [3, 3]) };
        let undefined = texture([SYNC_ALL_SHADING; 2], [UAV, UAV], [super::super::LAYOUT_UNDEFINED; 2]);
        let same = texture([SYNC_ALL_SHADING; 2], [UAV, UAV], [3, 3]);
        let mut textures = [into, discard, undefined, same];
        assert_eq!(tracker.prune(&mut [], &mut textures), 1);
        assert_eq!(textures[0].sync, into.sync);
        assert_eq!(textures[1].sync, discard.sync);
        assert_eq!(textures[2].sync, undefined.sync);
        assert_eq!(textures[3].sync[0], COMPUTE_SHADING);
    }

    #[test]
    fn split_globals_drain_nothing_and_a_drain_keeps_its_barrier() {
        let tracker = Tracker::default();
        tracker.drained(&[global([SYNC_ALL_SHADING, SYNC_SPLIT], [UAV, SRV])]);
        assert_eq!(tracker.dirty.load(Relaxed), EVERY);
        let indirect = global([SYNC_COMPUTE_SHADING, SYNC_EXECUTE_INDIRECT], [UAV, 0x200]);
        tracker.drained(&[indirect]);
        assert_eq!(tracker.dirty.load(Relaxed), EVERY & !COMPUTE_SHADING);
        let drains = tracker.drains.lock().unwrap();
        assert_eq!(drains[COMPUTE_SHADING.trailing_zeros() as usize], Drain::of(&indirect));
        assert_eq!(drains[VERTEX_SHADING.trailing_zeros() as usize], Drain::default());
    }

    #[test]
    fn a_full_wait_drains_every_stage_and_orders_anything_later() {
        let tracker = drained_by(&[ORDER_ALL]);
        tracker.mark(COPIED);
        let mut globals = [global([SYNC_ALL_SHADING | SYNC_COPY, SYNC_COPY], [UAV | COPY_DEST, COPY_DEST])];
        assert_eq!(tracker.prune(&mut globals, &mut []), 1);
        assert_eq!(globals[0].sync[0], COPY | VERTEX_SHADING);
    }
}
