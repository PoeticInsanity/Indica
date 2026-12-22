// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;

use super::choices::Tuning;
use super::pressure::on_unless_off;
use super::{CardFeature, Feature, Made, OUTPUT_REST, PROXY_FORMAT, Pass, STATE, Set};
use super::{arm_session, configure_creation, feature_creation_error, held, passes, room, runtime, texture, unlock};
use crate::diag::hitch;
use crate::host::Host;
use crate::memory::card_budget::features;
use crate::memory::commit;
use crate::memory::host_pools::{self, Place};
use crate::presentation::upscale::dlss::succeeded;

const CARD_WAIT: Duration = Duration::from_secs(20);

pub(super) fn apart() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_off(std::env::var("COROQ_DLSS_NR_THREAD").ok().as_deref());
        tracing::info!(
            on,
            "DLSS 5 neural rendering: {} (COROQ_DLSS_NR_THREAD: on unless 0)",
            if on {
                "its model is loaded on a thread of its own, the pictures go on meanwhile and it is used once it is whole"
            } else {
                "its model is loaded on the thread that shows the pictures, which wait for it"
            }
        );
        on
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    Set,
    Pass { nth: u32, asked: u32, ping: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Order {
    pub(super) made: Made,
    pub(super) tuning: Tuning,
    pub(super) part: Part,
    pub(super) shader: bool,
}

pub(super) enum Piece {
    Set(Set),
    Pass(Feature, Option<ID3D12Resource>),
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Took {
    pub(super) model: u64,
    pub(super) committed: u64,
    pub(super) made: Duration,
    pub(super) card: Duration,
}

pub(super) struct Done {
    pub(super) shader: Option<Pass>,
    pub(super) piece: Piece,
    pub(super) took: Took,
}

pub(super) type Making = Worker<Result<Done, String>>;

static GATE: Gate = Gate::new();

pub(super) fn start(order: Order) -> Making {
    Worker::start(apart(), move |apart| {
        let _inside = GATE.enter().ok_or("the game is closing")?;
        order.fill(apart)
    })
}

pub(super) fn stop(limit: Duration) -> (u64, u64) {
    GATE.close(limit)
}

struct Gate {
    inside: Mutex<(u64, bool)>,
    left: Condvar,
}

struct Inside<'a>(&'a Gate);

impl Gate {
    const fn new() -> Gate {
        Gate { inside: Mutex::new((0, false)), left: Condvar::new() }
    }

    fn enter(&self) -> Option<Inside<'_>> {
        let mut inside = held(&self.inside);
        if inside.1 {
            return None;
        }
        inside.0 += 1;
        Some(Inside(self))
    }

    fn close(&self, limit: Duration) -> (u64, u64) {
        let began = Instant::now();
        let mut inside = held(&self.inside);
        inside.1 = true;
        let (inside, _) = self
            .left
            .wait_timeout_while(inside, limit, |inside| inside.0 > 0)
            .unwrap_or_else(PoisonError::into_inner);
        (inside.0, began.elapsed().as_millis() as u64)
    }
}

impl Drop for Inside<'_> {
    fn drop(&mut self) {
        held(&self.0.inside).0 -= 1;
        self.0.left.notify_all();
    }
}

impl Order {
    fn fill(self, apart: bool) -> Result<Done, String> {
        let host = crate::host::host().ok_or("there is no device to load it on")?;
        let shader = self.shader.then(|| Pass::new(&host.device)).transpose()?;
        arm_session()?;
        let work = self.made.work;
        let (piece, took) = match self.part {
            Part::Set => {
                let mut set = Set::new(host, self.made)?;
                let (feature, took) = self.feature(host, 0, apart)?;
                set.features.push(feature);
                (Piece::Set(set), took)
            }
            Part::Pass { ping, .. } => {
                let uav = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
                let ping = ping.then(|| texture(host, work, PROXY_FORMAT, uav, OUTPUT_REST)).transpose()?;
                let surface = ping.as_ref().map_or(0, |_| passes::surface_bytes(work));
                let (feature, took) = self.feature(host, surface, apart)?;
                (Piece::Pass(feature, ping), took)
            }
        };
        Ok(Done { shader, piece, took })
    }

    fn feature(&self, host: &Host, surface: u64, apart: bool) -> Result<(Feature, Took), String> {
        let mut inner = runtime::Feature::prepare(|map| configure_creation(map, self.made.work, &self.tuning))?;
        host.log_video_memory("right before the DLSS 5 neural rendering feature is made");
        let settle = || {
            if apart {
                drop(held(&STATE));
            }
        };
        let (mut result, mut made) = (0, Duration::ZERO);
        let (before, own) = (commit::private_and_peak(), own_pools());
        let (ran, model) =
            features::grown_by(host, || on_a_list(host, |list| (result, made) = inner.create(list, settle)));
        let (model, own) = (passes::plausible(self.made.work, model), [own, own_pools()]);
        let committed = room::grown(before, commit::private_and_peak(), own);
        let committed = passes::plausible(self.made.work, committed).max(model);
        host.log_video_memory("right after the DLSS 5 neural rendering feature is made");
        hitch::note_us(hitch::Activity::DlssFeatures, made.as_micros() as u64);
        let card = match ran {
            Ran::Whole(card) => card,
            Ran::Not => return Err("the list that makes the feature did not run".to_owned()),
            Ran::Lost => {
                std::mem::forget(inner);
                return Err(format!("the list that makes the feature did not end on the card in {CARD_WAIT:?}"));
            }
        };
        if result == runtime::OUT_OF_DATE {
            return Err(runtime::UPDATE.into());
        }
        if !succeeded(result) || !inner.created() {
            return Err(unlock::not_taken().map_or_else(|| feature_creation_error(result), str::to_owned));
        }
        let memory = features::Held::new(CardFeature::Neural, model.saturating_add(surface));
        let feature = Feature { inner: Arc::new(inner), fresh: true, memory };
        Ok((feature, Took { model, committed, made, card }))
    }
}

fn own_pools() -> u64 {
    let pools = host_pools::now();
    pools.total(Place::Card).saturating_add(pools.total(Place::Pc))
}

enum Ran {
    Whole(Duration),
    Not,
    Lost,
}

fn on_a_list(host: &Host, record: impl FnOnce(&ID3D12GraphicsCommandList)) -> Ran {
    let own = unsafe {
        (|| -> windows::core::Result<_> {
            let kind = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(kind)?;
            let list: ID3D12GraphicsCommandList = host.device.CreateCommandList(0, kind, &allocator, None)?;
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            record(&list);
            list.Close()?;
            Ok((allocator, list, fence))
        })()
    };
    let own = match own {
        Ok(own) => own,
        Err(error) => {
            tracing::warn!(%error, "DLSS 5 neural rendering: the list that makes its model was not recorded");
            return Ran::Not;
        }
    };
    let (_, list, fence) = &own;
    if let Err(error) = host.run_own(list, fence, 1) {
        crate::host::fail_hr(error.code(), format_args!(
            "DLSS 5 neural rendering: the list that makes its model could not be tracked ({error})"
        ));
    }
    let began = Instant::now();
    while unsafe { fence.GetCompletedValue() } < 1 {
        if began.elapsed() > CARD_WAIT {
            std::mem::forget(own);
            return Ran::Lost;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ran::Whole(began.elapsed())
}

pub(super) enum Worker<T> {
    Apart(JoinHandle<T>),
    Here(T),
}

impl<T: Send + 'static> Worker<T> {
    fn start(apart: bool, run: impl Fn(bool) -> T + Copy + Send + 'static) -> Worker<T> {
        if apart {
            match std::thread::Builder::new().name("coroq-nr-make".into()).spawn(move || run(true)) {
                Ok(thread) => return Worker::Apart(thread),
                Err(e) => tracing::warn!("DLSS 5 neural rendering: its model is loaded on the presenting thread ({e})"),
            }
        }
        Worker::Here(run(false))
    }

    pub(super) fn ended(&self) -> bool {
        match self {
            Worker::Apart(thread) => thread.is_finished(),
            Worker::Here(_) => true,
        }
    }

    pub(super) fn take(self) -> Option<T> {
        match self {
            Worker::Apart(thread) => thread.join().ok(),
            Worker::Here(made) => Some(made),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    fn wait_for<T: Send + 'static>(worker: &Worker<T>) {
        while !worker.ended() {
            std::thread::yield_now();
        }
    }

    #[test]
    fn what_is_made_apart_is_taken_once_it_has_ended_and_not_before() {
        static GATE: Mutex<Option<Receiver<u32>>> = Mutex::new(None);
        let (open, gate) = channel();
        *GATE.lock().unwrap() = Some(gate);
        let here = std::thread::current().id();
        let worker = Worker::start(true, move |apart| {
            let gate = GATE.lock().unwrap().take().unwrap();
            (apart, std::thread::current().id() == here, gate.recv().unwrap())
        });
        for _ in 0..100 {
            assert!(!worker.ended());
        }
        open.send(7).unwrap();
        wait_for(&worker);
        assert_eq!(worker.take(), Some((true, false, 7)));
    }

    #[test]
    fn without_a_thread_of_its_own_it_is_made_in_place() {
        let here = std::thread::current().id();
        let worker = Worker::start(false, move |apart| (apart, std::thread::current().id() == here));
        assert!(worker.ended());
        assert_eq!(worker.take(), Some((false, true)));
    }

    #[test]
    fn the_end_of_the_game_waits_for_the_model_being_loaded_and_lets_no_other_begin() {
        let gate = Gate::new();
        std::thread::scope(|threads| {
            let inside = gate.enter().expect("the gate is open");
            assert_eq!(gate.close(Duration::from_millis(1)).0, 1, "it waits no longer than told");
            assert!(gate.enter().is_none());
            threads.spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                drop(inside);
            });
            assert_eq!(gate.close(Duration::from_secs(60)).0, 0);
        });
        let gate = Gate::new();
        let gone = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _inside = gate.enter();
            std::panic::resume_unwind(Box::new("the maker"));
        }));
        assert!(gone.is_err());
        assert_eq!(gate.close(Duration::ZERO).0, 0, "one that ended in an error of ours is not waited for");
    }

    #[test]
    fn a_making_that_ends_in_an_error_of_ours_is_told_and_takes_nothing_down() {
        let worker: Worker<u32> = Worker::start(true, |_| std::panic::resume_unwind(Box::new("the maker")));
        wait_for(&worker);
        assert_eq!(worker.take(), None);
    }
}
