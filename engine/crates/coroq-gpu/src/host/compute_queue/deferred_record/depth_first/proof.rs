// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_QUERY_HEAP_TYPE_OCCLUSION, D3D12_QUERY_TYPE_OCCLUSION, D3D12_QUERY_TYPE_TIMESTAMP, ID3D12GraphicsCommandList,
};

use super::Twins;
use super::clock::{GONE_AFTER, READ_AFTER};
use crate::diag::card_time::{QueryHeap, queries, stamps};
use crate::submission::frame;

const DRAWS: usize = 64;
const OF_ONE_PAIR: usize = 8;
const ENOUGH: u64 = if cfg!(test) { 256 } else { 4096 };
const LOOKS: u32 = 2;
const SOON: u64 = 30;
const LONGEST: u32 = 20;
const LATER: u64 = 1800;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Form {
    Depth,
    Equal,
    Title,
}

pub(super) const FORMS: [Form; 3] = [Form::Depth, Form::Equal, Form::Title];

type Pixels = [u64; FORMS.len()];

const UNKNOWN: u8 = 0;
const SAME: u8 = 1;
const OTHER: u8 = 2;

#[derive(Default)]
pub(super) struct Proof {
    verdict: AtomicU8,
    pixels: AtomicU64,
    looks: AtomicU32,
    due: AtomicU64,
}

const _: () = assert!(UNKNOWN == 0);

impl Proof {
    pub(super) fn same(&self) -> bool {
        self.verdict.load(Relaxed) == SAME
    }

    pub(super) fn other(&self) -> bool {
        self.verdict.load(Relaxed) == OTHER
    }

    fn due(&self, now: u64) -> bool {
        self.due.load(Relaxed) <= now && !self.other()
    }

    fn told(&self, draws: &[Pixels], now: u64) -> Result<(), Pixels> {
        if let Some(other) = draws.iter().find(|[depth, equal, title]| depth != title || equal != title) {
            self.verdict.store(OTHER, Relaxed);
            return Err(*other);
        }
        let seen: u64 = draws.iter().map(|[.., title]| title).sum();
        let pixels = self.pixels.fetch_add(seen, Relaxed) + seen;
        let looks = self.looks.fetch_add(1, Relaxed) + 1;
        let same = pixels >= ENOUGH && looks >= LOOKS;
        if same {
            self.verdict.store(SAME, Relaxed);
        }
        self.due.store(now + if same { LATER } else { SOON * u64::from(looks.min(LONGEST)) }, Relaxed);
        Ok(())
    }
}

struct Look {
    draws: Vec<Arc<Twins>>,
    frame: u64,
    before: u64,
}

struct Proofs {
    pixels: QueryHeap,
    end: QueryHeap,
    look: Mutex<Option<Look>>,
}

unsafe impl Send for Proofs {}
unsafe impl Sync for Proofs {}

static WANTED: AtomicBool = AtomicBool::new(false);
static LOOKING: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);

fn proofs() -> Option<&'static Proofs> {
    static PROOFS: OnceLock<Option<Proofs>> = OnceLock::new();
    PROOFS
        .get_or_init(|| {
            let pixels = queries(D3D12_QUERY_HEAP_TYPE_OCCLUSION, (FORMS.len() * DRAWS) as u32);
            let made = pixels.zip(stamps(1)).map(|(pixels, end)| Proofs { pixels, end, look: Mutex::new(None) });
            if made.is_none() {
                tracing::warn!("depth first: the pixels cannot be counted, so no pipeline is proven and none goes twice");
            }
            made
        })
        .as_ref()
}

impl Proofs {
    fn look(&self) -> MutexGuard<'_, Option<Look>> {
        self.look.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ended(&self) -> u64 {
        unsafe { self.end.at.read_volatile() }
    }

    fn of(&self, draw: usize) -> Pixels {
        FORMS.map(|form| unsafe { self.pixels.at.add(FORMS.len() * draw + form as usize).read_volatile() })
    }

    fn free(&self, now: u64) -> bool {
        let mut held = self.look();
        let Some(Look { draws, frame, before }) = held.as_ref() else { return true };
        let ended = frame + READ_AFTER <= now && self.ended() != *before;
        if ended {
            self.tell(draws, now);
        }
        let free = ended || frame + GONE_AFTER <= now;
        if free {
            *held = None;
            LOOKING.store(false, Relaxed);
        }
        free
    }

    fn tell(&self, draws: &[Arc<Twins>], now: u64) {
        let of = |twins: &Arc<Twins>| -> Vec<Pixels> {
            draws.iter().enumerate().filter(|(_, other)| Arc::ptr_eq(twins, other)).map(|(at, _)| self.of(at)).collect()
        };
        for (at, twins) in draws.iter().enumerate() {
            if draws[..at].iter().any(|other| Arc::ptr_eq(twins, other)) {
                continue;
            }
            if let Err([depth, equal, title]) = twins.proof.told(&of(twins), now) {
                tracing::warn!(
                    pixel_program = %twins.name,
                    "depth first: on this card a pipeline does not draw the same twice, so it stays as the title draws it. Of \
                     one draw, {title} pixels are at the depth kept as the title draws, {equal} where the depth has to be \
                     equal, {depth} without the colours"
                );
            }
        }
    }
}

pub(crate) fn wants(twins: &Twins) {
    let now = frame::current();
    if twins.proof.due(now) && NEXT.load(Relaxed) <= now {
        WANTED.store(true, Relaxed);
    }
}

pub(crate) fn begins() -> bool {
    let now = frame::current();
    let asked = WANTED.load(Relaxed) || LOOKING.load(Relaxed);
    let free = asked && NEXT.load(Relaxed) <= now && proofs().is_some_and(|proofs| proofs.free(now));
    let begins = free && WANTED.swap(false, Relaxed);
    if begins {
        NEXT.store(now + READ_AFTER, Relaxed);
    }
    begins
}

pub(super) struct Looking {
    proofs: &'static Proofs,
    draws: Vec<usize>,
}

impl Looking {
    pub(super) fn at(drawn: impl Iterator<Item = Arc<Twins>>) -> Option<Looking> {
        static TURN: AtomicUsize = AtomicUsize::new(0);
        let (proofs, frame) = (proofs()?, frame::current());
        let mut look = proofs.look();
        if look.is_some() {
            return None;
        }
        let drawn: Vec<Arc<Twins>> = drawn.collect();
        let first = OF_ONE_PAIR * TURN.fetch_add(1, Relaxed);
        let (mut at, mut draws) = (Vec::new(), Vec::<Arc<Twins>>::new());
        for n in (0..drawn.len()).map(|n| (first + n) % drawn.len()) {
            let twins = &drawn[n];
            let known = draws.iter().filter(|other| Arc::ptr_eq(twins, other)).count();
            if draws.len() < DRAWS && known < OF_ONE_PAIR && twins.proof.due(frame) {
                at.push(n);
                draws.push(twins.clone());
            }
        }
        if draws.is_empty() {
            return None;
        }
        *look = Some(Look { draws, frame, before: proofs.ended() });
        LOOKING.store(true, Relaxed);
        Some(Looking { proofs, draws: at })
    }

    pub(super) fn counted(&self, draw: usize, form: Form, l: &ID3D12GraphicsCommandList, issue: impl FnOnce()) {
        let Some(at) = self.draws.iter().position(|&n| n == draw) else {
            if form == Form::Title {
                issue();
            }
            return;
        };
        let (heap, query) = (&self.proofs.pixels.heap, (FORMS.len() * at + form as usize) as u32);
        unsafe { l.BeginQuery(heap, D3D12_QUERY_TYPE_OCCLUSION, query) };
        issue();
        unsafe { l.EndQuery(heap, D3D12_QUERY_TYPE_OCCLUSION, query) };
    }

    pub(super) fn sent(self, l: &ID3D12GraphicsCommandList) {
        let Proofs { pixels, end, .. } = self.proofs;
        let count = (FORMS.len() * self.draws.len()) as u32;
        unsafe {
            l.ResolveQueryData(&pixels.heap, D3D12_QUERY_TYPE_OCCLUSION, 0, count, &pixels.back, 0);
            l.EndQuery(&end.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            l.ResolveQueryData(&end.heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 1, &end.back, 0);
        }
    }
}

#[cfg(test)]
pub(super) fn read() -> bool {
    frame::pass_for_test(READ_AFTER);
    let proofs = proofs().expect("the counts of pixels");
    let looked = proofs.look().is_some();
    assert!(proofs.free(frame::current()), "the card did not count");
    frame::pass_for_test(SOON * u64::from(LONGEST));
    looked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_is_the_same_once_enough_pixels_were_seen_in_two_looks() {
        let proof = Proof::default();
        assert!(proof.due(0) && !proof.same());
        assert_eq!(proof.told(&[[ENOUGH - 1; 3], [1; 3], [0; 3]], 100), Ok(()));
        assert!(!proof.same() && !proof.due(129) && proof.due(130), "one look is not enough");
        assert_eq!(proof.told(&[[1; 3]], 130), Ok(()));
        assert!(proof.same() && !proof.due(130 + LATER - 1) && proof.due(130 + LATER));
    }

    #[test]
    fn a_pair_that_shows_few_pixels_is_looked_at_less_and_less_often() {
        let (proof, few) = (Proof::default(), [[ENOUGH / 40; 3]]);
        let mut now = 0;
        for look in 1..=40 {
            assert_eq!(proof.told(&few, now), Ok(()));
            let wait = SOON * look.min(20);
            assert!(!proof.due(now + wait - 1) && proof.due(now + wait));
            now += wait;
        }
        assert!(!proof.same());
        while !proof.same() {
            assert_eq!(proof.told(&few, now), Ok(()));
        }
        assert_eq!(u64::from(proof.looks.load(Relaxed)), ENOUGH.div_ceil(ENOUGH / 40));
    }

    #[test]
    fn one_other_pixel_leaves_a_pair_as_the_title_draws_it_for_good() {
        for other in [[4999, 5000, 5000], [5000, 4999, 5000], [5000, 5000, 5001]] {
            let proof = Proof::default();
            assert_eq!(proof.told(&[[9000; 3]], 0), Ok(()));
            assert_eq!(proof.told(&[[9000; 3]], 30), Ok(()));
            assert!(proof.same());
            assert_eq!(proof.told(&[[9000; 3], other, [1; 3]], 2000), Err(other));
            assert!(proof.other() && !proof.same() && !proof.due(u64::MAX));
        }
    }
}
