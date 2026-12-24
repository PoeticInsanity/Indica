use std::collections::BTreeMap;
use std::sync::atomic::AtomicU64;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};

use crate::host::vendor_profile::{self, Lever, Setting};

static INHERIT: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("COROQ_RT_KEEP_COMPACTION").map_or(true, |s| s.trim() != "0")
});

pub(super) fn after_build(requested: bool, updating: bool, source_allows: bool) -> bool {
    requested || (*INHERIT && updating && source_allows)
}

const ALLOW_UPDATE: u32 = 0x1;
const ALLOW_COMPACTION: u32 = 0x2;
const PERFORM_UPDATE: u32 = 0x20;

pub(super) fn prebuilt_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let switch = Lever::RtCompactPrebuilt.switch();
        let value = std::env::var(switch).ok();
        let card = vendor_profile::card();
        let small = small_card(crate::host::dedicated_memory(), crate::host::gpu_upload::shares_memory());
        let on = prebuilt_for(value.as_deref(), card, crate::platform::compat::active(), small);
        if on && vendor_profile::chip_of(card.0, card.1) == Some(vendor_profile::Chip::Rdna4) {
            tracing::warn!("host ray tracing: {switch}=1 can make an RDNA 4 card lose its device");
        }
        tracing::info!(
            on,
            most = compact_most(false),
            most_past_target = compact_most(true),
            frame_mb = FRAME_BYTES >> 20,
            frame_past_target_mb = FRAME_BYTES_PRESSED >> 20,
            "host ray tracing: rehydrated bottom levels {} ({switch}: 1 on, 0 off; by default under Windows, on NVIDIA \
             cards but the RTX 50 and on RX 6000 cards of 8 GB or less; COROQ_RT_COMPACT_MOST: copies a frame at most, \
             shared by every call, COROQ_RT_COMPACT_PER_FRAME=0: a call)",
            if on {
                "built with ALLOW_COMPACTION and compacted once their build has run, with no wait; a title build waits \
                 8 frames, the sources copied a frame are bounded by their bytes, and past the card's target the \
                 largest savings and the structures with a slab of their own go first"
            } else {
                "kept at their full size"
            }
        );
        on
    })
}

const BELOW: u64 = 9 << 30;

fn small_card(dedicated: u64, shares_memory: bool) -> bool {
    !shares_memory && dedicated != 0 && dedicated < BELOW
}

fn prebuilt_for(value: Option<&str>, card: (u32, u32), wine: bool, small: bool) -> bool {
    let by_default = || match vendor_profile::default_on(Lever::RtCompactPrebuilt, card) {
        Setting::On => true,
        Setting::Off => false,
        Setting::Auto => small,
    };
    vendor_profile::asked(value).unwrap_or_else(|| !wine && by_default())
}

pub(super) fn rehydrate_flags(flags: u32, top: bool, on: bool) -> u32 {
    let flags = flags & !PERFORM_UPDATE;
    if on && !top && flags & ALLOW_UPDATE == 0 { flags | ALLOW_COMPACTION } else { flags }
}

pub(super) fn worthwhile(size: u64, len: u64) -> bool {
    size != 0 && size.checked_next_multiple_of(256).is_some_and(|n| n <= len - len.div_ceil(10))
}

pub(super) fn compact_most(pressure: bool) -> usize {
    static ASKED: OnceLock<Option<usize>> = OnceLock::new();
    ASKED
        .get_or_init(|| std::env::var("COROQ_RT_COMPACT_MOST").ok()?.trim().parse().ok())
        .unwrap_or(if pressure { 256 } else { 64 })
}

pub(super) fn pressure(figures: Option<crate::memory::card_budget::Figures>) -> bool {
    figures.is_some_and(|f| f.budget != 0 && f.used > f.optional_target())
}

const YOUNG_FRAMES: u64 = 8;

pub(super) fn young(built: Option<u64>, frame: u64) -> bool {
    built.is_some_and(|built| frame.saturating_sub(built) < YOUNG_FRAMES)
}

pub(super) const LARGEST_FIRST_SCAN: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Candidate {
    pub(super) name: u64,
    pub(super) build: u64,
    pub(super) old_len: u64,
    pub(super) size: u64,
    pub(super) title: bool,
}

impl Candidate {
    fn priority(&self, regular: u64) -> std::cmp::Reverse<(bool, u64, u64)> {
        let saved = self.old_len.saturating_sub(self.size.next_multiple_of(256));
        std::cmp::Reverse((self.old_len > regular / 2, saved, self.name))
    }
}

pub(super) fn prioritize(found: &mut Vec<Candidate>, most: usize, regular: u64) {
    let priority = |c: &Candidate| c.priority(regular);
    if found.len() > most {
        found.select_nth_unstable_by_key(most, priority);
        found.truncate(most);
    }
    found.sort_unstable_by_key(priority);
}

pub(super) static SPILL_QUERIES: AtomicU64 = AtomicU64::new(0);

pub(super) fn spill_query(unread: bool, keep_query: bool, enabled: bool, top: bool, updatable: bool) -> bool {
    enabled && unread && !keep_query && !top && !updatable
}

const FRAME_BYTES: u64 = 64 << 20;

const FRAME_BYTES_PRESSED: u64 = 128 << 20;

pub(super) struct Budget {
    frame: u64,
    bytes: u64,
    copies: usize,
}

pub(super) fn per_frame() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_RT_COMPACT_PER_FRAME").map_or(true, |s| s.trim() != "0"))
}

impl Budget {
    pub(super) const fn new() -> Budget {
        Budget { frame: 0, bytes: 0, copies: 0 }
    }

    fn turn(&mut self, frame: u64) {
        if self.frame < frame {
            self.frame = frame;
            self.bytes = 0;
            self.copies = 0;
        }
    }

    pub(super) fn copies_left(&mut self, frame: u64, pressure: bool, most: usize) -> usize {
        self.turn(frame);
        let limit = if pressure { FRAME_BYTES_PRESSED } else { FRAME_BYTES };
        if self.bytes >= limit { 0 } else { most.saturating_sub(self.copies) }
    }

    pub(super) fn reserve(&mut self, frame: u64, pressure: bool, found: &mut Vec<Candidate>) -> Option<u64> {
        self.turn(frame);
        let limit = if pressure { FRAME_BYTES_PRESSED } else { FRAME_BYTES };
        let mut cut = None;
        for (i, c) in found.iter().enumerate() {
            if self.bytes != 0 && self.bytes.saturating_add(c.old_len) > limit {
                cut = Some(c.name);
                found.truncate(i);
                break;
            }
            self.bytes += c.old_len;
        }
        self.copies += found.len();
        cut
    }
}

#[derive(Default)]
pub(super) struct Access {
    writers: u32,
    readers: u32,
    compacting: u32,
}

impl Access {
    fn can_land(&self) -> bool {
        self.writers == 0 && self.readers == 0
    }

    fn idle(&self) -> bool {
        self.can_land() && self.compacting == 0
    }
}

static ACCESS: Mutex<BTreeMap<u64, Access>> = Mutex::new(BTreeMap::new());

pub(super) fn access() -> MutexGuard<'static, BTreeMap<u64, Access>> {
    ACCESS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn free(access: &BTreeMap<u64, Access>, name: u64) -> bool {
    access.get(&name).is_none_or(Access::idle)
}

pub(super) fn unwritten(access: &BTreeMap<u64, Access>, name: u64) -> bool {
    access.get(&name).is_none_or(|a| a.writers == 0)
}

pub(super) fn landable(access: &BTreeMap<u64, Access>, name: u64) -> bool {
    access.get(&name).is_none_or(Access::can_land)
}

pub(super) fn readers_pinned() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_RT_COMPACT_READERS").map_or(true, |s| s.trim() != "0");
        tracing::info!(
            on,
            "host ray tracing: {} (COROQ_RT_COMPACT_READERS=0: a title copy does not hold its source)",
            if on {
                "a title copy recorded from a bottom level holds it until its list is reset: the level is not \
                 compacted meanwhile and a compaction already under way does not land; the level a compaction \
                 replaces is let go behind the submissions in flight"
            } else {
                "a compaction lands whatever title copies read its source, and the level it replaces is let go at once"
            }
        );
        on
    })
}

#[derive(Clone, Copy)]
enum Claim {
    Write,
    Read,
    Compaction,
}

#[derive(Default)]
pub(super) struct Claims {
    writes: Vec<u64>,
    reads: Vec<u64>,
    compactions: Vec<u64>,
}

impl Claims {
    pub(super) fn write(&mut self, name: u64) -> bool {
        let mut access = access();
        let a = access.entry(name).or_default();
        a.writers += 1;
        self.writes.push(name);
        a.compacting == 0
    }

    pub(super) fn read(&mut self, name: u64) {
        let mut access = access();
        access.entry(name).or_default().readers += 1;
        self.reads.push(name);
    }

    pub(super) fn compact(&mut self, access: &mut BTreeMap<u64, Access>, name: u64) -> bool {
        let a = access.entry(name).or_default();
        if !a.idle() {
            return false;
        }
        a.compacting += 1;
        self.compactions.push(name);
        true
    }

    pub(super) fn is_empty(&self) -> bool {
        self.writes.is_empty() && self.reads.is_empty() && self.compactions.is_empty()
    }
}

impl Drop for Claims {
    fn drop(&mut self) {
        if self.is_empty() {
            return;
        }
        let mut access = access();
        let writes = self.writes.iter().map(|&n| (n, Claim::Write));
        let reads = self.reads.iter().map(|&n| (n, Claim::Read));
        let compactions = self.compactions.iter().map(|&n| (n, Claim::Compaction));
        for (name, claim) in writes.chain(reads).chain(compactions) {
            let Some(a) = access.get_mut(&name) else { continue };
            let count = match claim {
                Claim::Write => &mut a.writers,
                Claim::Read => &mut a.readers,
                Claim::Compaction => &mut a.compacting,
            };
            *count = count.saturating_sub(1);
            if a.idle() {
                access.remove(&name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: u64 = 0x7A5E_CA00_0000;

    #[test]
    fn only_static_rehydrated_bottom_levels_are_compacted() {
        assert_eq!(rehydrate_flags(0x20 | 0x4, false, true), 0x4 | ALLOW_COMPACTION);
        assert_eq!(rehydrate_flags(ALLOW_UPDATE, false, true), ALLOW_UPDATE);
        assert_eq!(rehydrate_flags(0x4, true, true), 0x4);
        assert_eq!(rehydrate_flags(0x24, false, false), 0x4);
    }

    #[test]
    fn a_copy_must_give_back_a_tenth() {
        assert!(!worthwhile(0, 4096));
        assert!(worthwhile(256, 4096));
        assert!(worthwhile(3584, 4096));
        assert!(!worthwhile(3700, 4096));
        assert!(!worthwhile(4096, 4096));
        assert!(!worthwhile(u64::MAX, 4096));
    }

    #[test]
    fn only_use_past_the_target_is_pressure() {
        use crate::memory::card_budget::Figures;
        let mut f = Figures { budget: 0, system: 0, used: 1, shared: 0 };
        assert!(!pressure(None));
        assert!(!pressure(Some(f)));
        f.budget = 8 << 30;
        f.used = f.target();
        assert!(!pressure(Some(f)));
        f.used += 1;
        assert!(pressure(Some(f)));
    }

    #[test]
    fn an_unread_clone_of_a_written_source_asks_its_own_size_only_when_eligible() {
        assert!(spill_query(true, false, true, false, false));
        assert!(!spill_query(true, true, true, false, false));
        assert!(!spill_query(true, false, false, false, false));
        assert!(!spill_query(false, false, true, false, false));
        assert!(!spill_query(true, false, true, true, false));
        assert!(!spill_query(true, false, true, false, true));
    }

    #[test]
    fn a_title_build_waits_eight_frames_and_a_copy_does_not() {
        assert!(!young(None, 0));
        assert!(young(Some(100), 99));
        assert!(young(Some(100), 107));
        assert!(!young(Some(100), 108));
    }

    #[test]
    fn under_pressure_own_slabs_and_the_largest_savings_go_first_within_the_frame_bytes() {
        let mib = 1 << 20;
        let candidate = |old_len, size| Candidate { name: old_len, build: 0, old_len, size, title: false };
        let mut found = vec![
            candidate(mib, mib / 4),
            candidate(32 << 10, 16 << 10),
            candidate(2 * mib, 7 * mib / 4),
            candidate(3 * mib, 5 * mib / 2),
            candidate(125 * mib, 60 * mib),
        ];
        let lengths = |v: &[Candidate]| v.iter().map(|c| c.old_len).collect::<Vec<_>>();
        let mut small = found.clone();
        prioritize(&mut small, 4, 2 << 20);
        assert_eq!(lengths(&small), [125 * mib, 3 * mib, 2 * mib, mib]);
        prioritize(&mut found, 4, 4 << 20);
        assert_eq!(lengths(&found), [125 * mib, 3 * mib, mib, 2 * mib]);
        let mut budget = Budget::new();
        budget.reserve(1, true, &mut found);
        assert_eq!(lengths(&found), [125 * mib, 3 * mib]);
        let mut again = vec![candidate(mib, 512)];
        budget.reserve(1, true, &mut again);
        assert!(again.is_empty());
        budget.reserve(2, false, &mut found);
        assert_eq!(lengths(&found), [125 * mib]);
        let mut calm = vec![candidate(64 * mib, 256), candidate(mib, 512)];
        assert_eq!(budget.reserve(3, false, &mut calm), Some(mib));
        assert_eq!(lengths(&calm), [64 * mib]);
    }

    #[test]
    fn the_copies_and_bytes_of_a_frame_are_shared_by_every_call() {
        let mib = 1 << 20;
        let candidate = |name, old_len| Candidate { name, build: 0, old_len, size: 256, title: false };
        let mut budget = Budget::new();
        assert_eq!(budget.copies_left(5, false, 64), 64);
        let mut first: Vec<Candidate> = (0..60).map(|n| candidate(n, mib / 2)).collect();
        assert_eq!(budget.reserve(5, false, &mut first), None);
        assert_eq!(budget.copies_left(5, false, 64), 4);
        let mut second: Vec<Candidate> = (100..140).map(|n| candidate(n, mib)).collect();
        assert_eq!(budget.reserve(5, false, &mut second), Some(134));
        assert_eq!(second.len(), 34);
        assert_eq!(budget.copies_left(5, false, 64), 0);
        assert_eq!(budget.copies_left(6, false, 64), 64);
    }

    #[test]
    fn a_small_card_has_8_gb_of_its_own_at_most() {
        let small = |mb: u64, shares_memory| small_card(mb << 20, shares_memory);
        assert!(small(4080, false) && small(8176, false));
        assert!(!small(10224, false) && !small(12272, false));
        assert!(!small(0, false) && !small(2021, true));
    }

    #[test]
    fn the_default_follows_the_maker_and_a_switch_wins() {
        use vendor_profile::{AMD, INTEL, NVIDIA};
        const ADA: u32 = 0x2684;
        const RTX_5070: u32 = 0x2f04;
        const RX_6600: u32 = 0x73ff;
        const RX_9070: u32 = 0x7550;
        for small in [false, true] {
            assert!(prebuilt_for(None, (NVIDIA, ADA), false, small));
            assert!(!prebuilt_for(None, (NVIDIA, ADA), true, small));
            assert!(!prebuilt_for(None, (NVIDIA, RTX_5070), false, small));
            assert!(!prebuilt_for(None, (AMD, RX_9070), false, small));
            assert!(!prebuilt_for(None, (INTEL, 0xe20b), false, small));
            assert_eq!(prebuilt_for(None, (AMD, RX_6600), false, small), small);
            assert!(!prebuilt_for(None, (AMD, RX_6600), true, small));
            assert!(!prebuilt_for(Some("0"), (AMD, RX_6600), false, small));
            assert!(prebuilt_for(Some("1"), (AMD, RX_6600), false, small));
            assert!(prebuilt_for(Some("1"), (AMD, RX_9070), false, small));
            assert!(prebuilt_for(Some(" 1 "), (NVIDIA, RTX_5070), false, small));
            assert!(prebuilt_for(Some("on"), (NVIDIA, ADA), true, small));
            assert!(!prebuilt_for(Some("0"), (NVIDIA, ADA), false, small));
            assert!(!prebuilt_for(Some("unknown"), (NVIDIA, RTX_5070), false, small));
            assert!(prebuilt_for(Some("unknown"), (NVIDIA, ADA), false, small));
        }
    }

    #[test]
    fn a_title_reader_keeps_a_compaction_from_starting_and_from_landing() {
        let name = NAME + 3;
        let mut reader = Claims::default();
        let mut copy = Claims::default();
        reader.read(name);
        assert!(!free(&access(), name));
        assert!(!landable(&access(), name));
        assert!(unwritten(&access(), name));
        assert!(!copy.compact(&mut access(), name));
        drop(reader);
        assert!(landable(&access(), name));
        assert!(copy.compact(&mut access(), name));
        let mut late = Claims::default();
        late.read(name);
        assert!(!landable(&access(), name));
        drop(late);
        assert!(landable(&access(), name) && !free(&access(), name));
        drop(copy);
        assert!(!access().contains_key(&name));
    }

    #[test]
    fn a_write_claim_keeps_a_compaction_from_starting() {
        let name = NAME + 1;
        let mut writer = Claims::default();
        let mut copy = Claims::default();
        assert!(writer.write(name));
        assert!(!copy.compact(&mut access(), name));
        drop(writer);
        assert!(copy.compact(&mut access(), name));
        assert!(!copy.compact(&mut access(), name));
        drop(copy);
        assert!(free(&access(), name));
    }

    #[test]
    fn a_compaction_claim_lets_a_write_in_but_not_in_place() {
        let name = NAME + 2;
        let mut copy = Claims::default();
        let mut writer = Claims::default();
        assert!(copy.compact(&mut access(), name));
        assert!(!writer.write(name));
        assert!(!unwritten(&access(), name));
        drop(writer);
        assert!(unwritten(&access(), name) && !free(&access(), name));
        drop(copy);
        assert!(!access().contains_key(&name));
    }

    #[test]
    fn racing_claims_choose_one_of_compaction_and_reuse_in_place() {
        for lap in 0..500u64 {
            let name = NAME + 0x1000 + lap;
            let barrier = std::sync::Barrier::new(2);
            let (reused, compacted) = std::thread::scope(|s| {
                let w = s.spawn(|| {
                    let mut c = Claims::default();
                    barrier.wait();
                    let reuse = c.write(name);
                    barrier.wait();
                    reuse
                });
                let k = s.spawn(|| {
                    let mut c = Claims::default();
                    barrier.wait();
                    let won = c.compact(&mut access(), name);
                    barrier.wait();
                    won
                });
                (w.join().unwrap(), k.join().unwrap())
            });
            assert!(reused != compacted, "lap {lap}: reuse {reused}, compaction {compacted}");
            assert!(!access().contains_key(&name));
        }
    }
}
