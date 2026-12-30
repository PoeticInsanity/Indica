// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Indica integration: selective Candy v1.5.1 port of first-bind hitch timing (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, Once, OnceLock, TryLockError};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12PipelineState};
use windows::core::{GUID, Interface};

use coroq_base::binds;

use super::beside_present;
use crate::diag::turns::Turns;
use crate::host::vendor_profile;

const SWITCH: &str = "COROQ_PSO_FIRST_BIND_LOCK";
const STRIPES: usize = 64;
const SLOTS: usize = 1 << 16;
const SHADER_STRIPES: usize = 256;
const SHADERS: GUID = GUID::from_u128(0x3b1d_6e40_52c7_4a9d_a8f3_90c4_17de_6b25);

#[repr(align(64))]
struct Stripe(Mutex<()>);

static LOCKS: [Stripe; STRIPES] = [const { Stripe(Mutex::new(())) }; STRIPES];
static SHADER_LOCKS: [Stripe; SHADER_STRIPES] = [const { Stripe(Mutex::new(())) }; SHADER_STRIPES];
static BOUND: [AtomicUsize; SLOTS] = [const { AtomicUsize::new(0) }; SLOTS];
static WAITED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alone {
    Never,
    First,
    Sharing,
    Every,
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shaders([u64; SHADER_STRIPES / 64]);

impl Shaders {
    pub(crate) fn with(mut self, code: &[u8]) -> Self {
        let stripe = usize::from(blake3::hash(code).as_bytes()[0]);
        self.0[stripe / 64] |= 1 << (stripe % 64);
        self
    }

    fn stripes(self) -> impl Iterator<Item = usize> {
        (0..SHADER_STRIPES).filter(move |stripe| self.0[stripe / 64] >> (stripe % 64) & 1 != 0)
    }
}

fn parse(value: Option<&str>, nvidia: bool) -> Alone {
    let unasked = if nvidia { Alone::Sharing } else { Alone::First };
    let Some(value) = value.map(str::trim) else { return unasked };
    if ["", "0", "off", "false", "no"].iter().any(|off| value.eq_ignore_ascii_case(off)) {
        Alone::Never
    } else if value.eq_ignore_ascii_case("every") {
        Alone::Every
    } else if value.eq_ignore_ascii_case("pipeline") {
        Alone::First
    } else if value.eq_ignore_ascii_case("shaders") {
        Alone::Sharing
    } else {
        unasked
    }
}

fn asked() -> Alone {
    static ASKED: OnceLock<Alone> = OnceLock::new();
    *ASKED.get_or_init(|| {
        let asked = parse(std::env::var(SWITCH).ok().as_deref(), vendor_profile::vendor() == vendor_profile::NVIDIA);
        tracing::info!(
            on = asked != Alone::Never,
            "pipelines: {} ({SWITCH}: 0 off, pipeline for one pipeline's alone, shaders for those that share a shader too, \
             as on NVIDIA cards, every for each bind)",
            match asked {
                Alone::Never => "a pipeline's first bind may run on several threads at once",
                Alone::First => "a pipeline's first bind runs on one thread at a time, its later binds take no lock",
                Alone::Sharing => {
                    "the first binds of one pipeline, and of pipelines with a shader in common, run on one thread at a time, \
                     the later ones take no lock"
                }
                Alone::Every => "each bind of a pipeline runs on one thread at a time, the later ones too",
            }
        );
        asked
    })
}

fn now() -> Alone {
    static TURNS: Turns = Turns::of(SWITCH);
    match asked() {
        Alone::Every if !TURNS.on() => Alone::First,
        asked => asked,
    }
}

fn mixed(key: usize) -> u64 {
    (key as u64 >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn stripe(mixed: u64) -> usize {
    (mixed >> 58) as usize & (STRIPES - 1)
}

fn slot(mixed: u64) -> usize {
    (mixed >> 48) as usize & (SLOTS - 1)
}

#[inline]
pub(crate) fn set(list: &ID3D12GraphicsCommandList, pso: &ID3D12PipelineState) {
    static NOTED: Turns = Turns::of(binds::SWITCH);
    let (key, onto) = (pso.as_raw() as usize, list.as_raw() as usize);
    let bind = || beside_present::bind(key, || unsafe { list.SetPipelineState(pso) });
    if NOTED.on() {
        run_keyed(now(), key, || shaders_of(pso), || binds::around(key, onto, bind));
    } else {
        run_keyed(now(), key, || shaders_of(pso), bind);
    }
}

pub(crate) fn made_of(pso: &ID3D12PipelineState, shaders: impl FnOnce() -> Shaders) {
    if asked() == Alone::Sharing {
        let shaders = shaders();
        let _ = unsafe { pso.SetPrivateData(&SHADERS, size_of::<Shaders>() as u32, Some((&raw const shaders).cast())) };
    }
}

pub(crate) fn shaders_of(pso: &ID3D12PipelineState) -> Shaders {
    let (mut shaders, mut len) = (Shaders::default(), size_of::<Shaders>() as u32);
    let told = unsafe { pso.GetPrivateData(&SHADERS, &mut len, Some((&raw mut shaders).cast())) };
    if told.is_ok() { shaders } else { Shaders::default() }
}

pub(crate) fn born(pso: ID3D12PipelineState) -> ID3D12PipelineState {
    let key = pso.as_raw() as usize;
    beside_present::born(key);
    forget(key);
    pso
}

fn forget(key: usize) {
    let _ = BOUND[slot(mixed(key))].compare_exchange(key, 0, Ordering::AcqRel, Ordering::Relaxed);
}

#[inline]
fn run_keyed<R>(rule: Alone, key: usize, shaders: impl FnOnce() -> Shaders, bind: impl FnOnce() -> R) -> R {
    let mixed = mixed(key);
    match rule {
        Alone::Never => bind(),
        Alone::First | Alone::Sharing if BOUND[slot(mixed)].load(Ordering::Acquire) == key => bind(),
        Alone::First | Alone::Every => alone(key, mixed, Shaders::default(), bind),
        Alone::Sharing => alone(key, mixed, shaders(), bind),
    }
}

#[cold]
#[inline(never)]
fn alone<R>(key: usize, mixed: u64, shaders: Shaders, bind: impl FnOnce() -> R) -> R {
    use crate::diag::hitch::{self, Activity};

    let start = Instant::now();
    static SAID: Once = Once::new();
    let (_shared, waited): (Vec<_>, Vec<_>) = shaders.stripes().map(|stripe| hold(&SHADER_LOCKS[stripe].0)).unzip();
    if waited.contains(&true) && BOUND[slot(mixed)].load(Ordering::Acquire) != key {
        SAID.call_once(|| {
            tracing::info!("pipelines: a pipeline's first bind waited for that of another one with a shader in common (said once)");
        });
    }
    let held = hold(&LOCKS[stripe(mixed)].0).0;
    let acquired = Instant::now();
    let result = bind();
    let bound = acquired.elapsed();
    BOUND[slot(mixed)].store(key, Ordering::Release);
    drop(held);
    for (kind, time) in [(Activity::FirstBindLocks, acquired - start), (Activity::FirstBinds, bound)] {
        let us = time.as_micros() as u64;
        if us >= 10 {
            hitch::note_us(kind, us);
        }
    }
    result
}

fn hold(lock: &Mutex<()>) -> (MutexGuard<'_, ()>, bool) {
    match lock.try_lock() {
        Ok(held) => return (held, false),
        Err(TryLockError::Poisoned(e)) => return (e.into_inner(), false),
        Err(TryLockError::WouldBlock) => {}
    }
    let asked = Instant::now();
    let held = lock.lock().unwrap_or_else(|e| e.into_inner());
    WAITED[0].fetch_add(1, Ordering::Relaxed);
    WAITED[1].fetch_add(asked.elapsed().as_nanos() as u64, Ordering::Relaxed);
    (held, true)
}

pub(crate) fn waited() -> [u64; 2] {
    WAITED.each_ref().map(|n| n.swap(0, Ordering::Relaxed))
}

#[cfg(test)]
pub(crate) fn bound_for_test(pso: &ID3D12PipelineState) -> bool {
    let key = pso.as_raw() as usize;
    BOUND[slot(mixed(key))].load(Ordering::Acquire) == key
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering::SeqCst;
    use std::sync::mpsc::{RecvTimeoutError, channel};
    use std::time::Duration;

    #[test]
    fn the_first_binds_alone_take_turns_unless_told() {
        for value in [None, Some("1"), Some("on"), Some(" yes "), Some("TRUE"), Some("first")] {
            assert_eq!([true, false].map(|nvidia| parse(value, nvidia)), [Alone::Sharing, Alone::First], "{value:?}");
        }
        for (values, rule) in [
            (["", "0", " off\r", "FALSE", "No"], Alone::Never),
            (["pipeline", " pipeline ", "Pipeline", "PIPELINE", "pipeline\r"], Alone::First),
            (["shaders", " shaders ", "Shaders", "SHADERS", "shaders\r"], Alone::Sharing),
            (["every", " every ", "Every", "EVERY", "every\r"], Alone::Every),
        ] {
            for (value, nvidia) in values.iter().flat_map(|value| [(value, true), (value, false)]) {
                assert_eq!(parse(Some(value), nvidia), rule, "{value:?}");
            }
        }
    }

    #[test]
    fn stripes_and_slots_spread_aligned_addresses() {
        let keys = (0..256usize).map(|i| 0x1_2340_0000 + i * 0x100);
        let stripes: std::collections::HashSet<usize> = keys.clone().map(|k| stripe(mixed(k))).collect();
        let slots: std::collections::HashSet<usize> = keys.map(|k| slot(mixed(k))).collect();
        assert!(stripes.len() > STRIPES / 2, "{} stripes used", stripes.len());
        assert!(slots.len() > 250, "{} slots used", slots.len());
    }

    #[test]
    fn first_binds_of_one_pipeline_never_overlap_and_later_binds_skip_the_lock() {
        let inside = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        use crate::diag::hitch::{self, Activity};
        let before = hitch::counted(Activity::FirstBinds);
        let key = 0x7ff0_1234_5670;
        let bind = || {
            if BOUND[slot(mixed(key))].load(SeqCst) == key {
                return;
            }
            let now = inside.fetch_add(1, SeqCst) + 1;
            most.fetch_max(now, SeqCst);
            std::thread::sleep(Duration::from_millis(2));
            inside.fetch_sub(1, SeqCst);
        };
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    start.wait();
                    run_keyed(Alone::First, key, Shaders::default, bind);
                });
            }
        });
        let after = hitch::counted(Activity::FirstBinds);
        assert!(after[0] > before[0] && after[1] >= before[1] + 10);
        assert_eq!(most.load(SeqCst), 1, "first binds overlapped");
        goes_on(Alone::First, key, "a later bind");
    }

    fn bound_beside_another(rule: Alone, key: usize, patience: Duration) -> bool {
        let held = LOCKS[stripe(mixed(key))].0.lock().unwrap_or_else(|e| e.into_inner());
        let (done, bound) = channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                run_keyed(rule, key, Shaders::default, || ());
                let _ = done.send(());
            });
            let bound = bound.recv_timeout(patience) != Err(RecvTimeoutError::Timeout);
            drop(held);
            bound
        })
    }

    fn waits(rule: Alone, key: usize, what: &str) {
        assert!(!bound_beside_another(rule, key, Duration::from_millis(150)), "{what} does not wait for the other thread");
    }

    fn goes_on(rule: Alone, key: usize, what: &str) {
        assert!(bound_beside_another(rule, key, Duration::from_secs(20)), "{what} waits for the other thread");
    }

    #[test]
    fn a_pipeline_made_where_another_was_let_go_is_bound_alone_again() {
        let key = 0x7ff0_2345_6780;
        waits(Alone::First, key, "a pipeline's first bind");
        goes_on(Alone::First, key, "its second bind");
        forget(key);
        waits(Alone::First, key, "the first bind of the next pipeline there");
        forget(key ^ 0x10);
        goes_on(Alone::First, key, "its second bind, after another pipeline's birth");
    }

    #[test]
    fn each_bind_waits_for_the_others_when_asked() {
        let key = 0x7ff0_3456_7890;
        for bind in ["the first bind", "the second bind", "the third bind"] {
            waits(Alone::Every, key, bind);
        }
        goes_on(Alone::First, key, "a later bind, with first binds alone");
        goes_on(Alone::Never, key ^ 0x40, "a first bind, with the lock off");
    }

    #[test]
    fn the_shaders_of_a_pipeline_are_locked_in_one_order_and_each_once() {
        let codes: Vec<[u8; 4]> = (0..64u32).map(u32::to_le_bytes).collect();
        let of = |codes: &[[u8; 4]]| codes.iter().fold(Shaders::default(), |shaders, code| shaders.with(code));
        let mut turned = codes.clone();
        turned.reverse();
        assert_eq!(of(&codes), of(&turned));
        assert_eq!(of(&codes[..1]), of(&[codes[0], codes[0]]));
        assert_eq!(of(&codes[..1]).stripes().count(), 1);
        let stripes: Vec<usize> = of(&codes).stripes().collect();
        assert!(stripes.len() > 40 && stripes.is_sorted_by(|a, b| a < b), "{stripes:?}");
        assert_eq!(Shaders::default().stripes().next(), None);
    }

    #[test]
    fn first_binds_of_pipelines_with_a_shader_in_common_take_turns() {
        const FIRST_KEY: usize = 0x7ff0_4567_0000;
        let [one, other, pixel] = [b"one", b"two", b"pix"].map(|code| code.as_slice());
        let made_of = |i: usize| if i.is_multiple_of(2) { [one, pixel] } else { [pixel, other] };
        let (inside, most, start) = (AtomicUsize::new(0), AtomicUsize::new(0), std::sync::Barrier::new(8));
        std::thread::scope(|scope| {
            for i in 0..8 {
                let (inside, most, start) = (&inside, &most, &start);
                let shaders = made_of(i).into_iter().fold(Shaders::default(), Shaders::with);
                scope.spawn(move || {
                    start.wait();
                    run_keyed(Alone::Sharing, FIRST_KEY + i * 0x100, || shaders, || {
                        most.fetch_max(inside.fetch_add(1, SeqCst) + 1, SeqCst);
                        std::thread::sleep(Duration::from_millis(2));
                        inside.fetch_sub(1, SeqCst);
                    });
                });
            }
        });
        assert_eq!(most.load(SeqCst), 1, "first binds of pipelines that share a shader overlapped");
        for i in 0..8 {
            run_keyed(Alone::Sharing, FIRST_KEY + i * 0x100, || unreachable!("a later bind asks for no shader"), || ());
        }
    }

    #[test]
    fn a_first_bind_waits_for_another_pipeline_only_where_they_share_a_shader() {
        let shared = Shaders::default().with(b"a shader of two pipelines");
        let apart = (0..32u8).map(|n| Shaders::default().with(&[n])).find(|&shaders| shaders != shared).expect("another stripe");
        let stripe = shared.stripes().next().expect("its lock");
        let bound = |rule: Alone, key: usize, shaders: Shaders, patience: Duration| {
            let held = SHADER_LOCKS[stripe].0.lock().unwrap_or_else(|e| e.into_inner());
            let (done, bound) = channel();
            std::thread::scope(|scope| {
                scope.spawn(move || {
                    run_keyed(rule, key, || shaders, || ());
                    let _ = done.send(());
                });
                let bound = bound.recv_timeout(patience) != Err(RecvTimeoutError::Timeout);
                drop(held);
                bound
            })
        };
        let (short, long) = (Duration::from_millis(150), Duration::from_secs(20));
        assert!(!bound(Alone::Sharing, 0x7ff0_5678_9000, shared, short), "it did not wait");
        assert!(bound(Alone::Sharing, 0x7ff0_5678_9100, apart, long), "it waited for a pipeline it shares nothing with");
        assert!(bound(Alone::First, 0x7ff0_5678_9200, shared, long), "one pipeline's lock looked at the shaders");
        assert!(bound(Alone::Sharing, 0x7ff0_5678_9000, shared, long), "a later bind took the lock");
    }

    #[test]
    fn the_engines_own_shared_pipelines_are_bound_and_born_like_the_titles() {
        let sources = [
            ("submission/indirect.rs", include_str!("../../../submission/indirect.rs")),
            ("submission/draw/interior/pass.rs", include_str!("../../../submission/draw/interior/pass.rs")),
            ("raytracing/structures.rs", include_str!("../../../raytracing/structures.rs")),
            ("raytracing/absent/light.rs", include_str!("../../../raytracing/absent/light.rs")),
            ("raytracing/absent/records.rs", include_str!("../../../raytracing/absent/records.rs")),
            ("host/depth_twins.rs", include_str!("../../depth_twins.rs")),
            ("host/middle/carried.rs", include_str!("../../middle/carried.rs")),
        ];
        for (name, source) in sources {
            assert!(!source.contains(".SetPipelineState("), "{name} binds a pipeline past the lock");
            assert!(source.contains("first_bind::set("), "{name} binds none");
            assert!(source.contains("first_bind::born"), "{name} makes one at an address that may be marked");
        }
        assert!(include_str!("../../../pipeline/guard.rs").contains("first_bind::born("), "the title's");
        assert!(include_str!("../../mesh_park.rs").contains("first_bind::born("), "the park pipeline");
        let raw = include_str!("../../../presentation/upscale/raw_shadows.rs");
        assert!(raw.contains(".map(first_bind::born)"), "the raw shadows'");
    }
}
