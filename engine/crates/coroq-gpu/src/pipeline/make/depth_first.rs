// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering::Acquire;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::{ID3D12PipelineState, ID3D12RootSignature};
use windows::core::Interface;

use super::super::host::{HostPipeline, Stage};
use super::super::{Shader, created, pressure};
use crate::device::object::This;
use crate::host::compute_queue::depth_first::Twins;
use crate::submission::draw::depth_first;

mod programs;
mod state;

const A_WHILE: Duration = Duration::from_millis(50);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct States {
    kept: HashSet<Arc<[u8]>>,
    of: HashMap<String, Result<Arc<[u8]>, &'static str>>,
}

static STATES: LazyLock<Mutex<States>> = LazyLock::new(Mutex::default);

impl States {
    fn described(&mut self, key: &str, state: &[u8]) {
        if self.of.contains_key(key) {
            return;
        }
        let kept = state::twinned(state).map(|_| {
            self.kept.get(state).cloned().unwrap_or_else(|| {
                let state: Arc<[u8]> = state.into();
                self.kept.insert(state.clone());
                state
            })
        });
        self.of.insert(key.to_owned(), kept);
    }
}

pub(in crate::pipeline) fn described(key: &str, state: &[u8]) {
    if depth_first::on() {
        held(&STATES).described(key, state);
    }
}

fn state_of(key: &str) -> Result<Arc<[u8]>, &'static str> {
    held(&STATES).of.get(key).cloned().unwrap_or(Err("the title did not describe it"))
}

enum Made {
    Waiting,
    Ready(Arc<Twins>),
    Refused(&'static str),
}

struct Entry {
    _title: ID3D12PipelineState,
    made: Made,
}

unsafe impl Send for Entry {}
unsafe impl Sync for Entry {}

static TWINS: LazyLock<RwLock<HashMap<usize, Entry>>> = LazyLock::new(RwLock::default);

struct Form {
    root: ID3D12RootSignature,
    mesh: bool,
    slots: u32,
    samples: [u32; 2],
    zero_word: Option<u32>,
    stages: Vec<(Arc<Shader>, bool, bool)>,
}

impl Form {
    fn of(p: &HostPipeline) -> Form {
        Form {
            root: p.root.clone(),
            mesh: p.mesh,
            slots: p.slots,
            samples: [p.samples, p.sample_mask],
            zero_word: p.zero_word,
            stages: p.stages.iter().map(|stage| (stage.shader.clone(), stage.quad, stage.lean)).collect(),
        }
    }

    fn is_that_of(&self, twin: &HostPipeline) -> bool {
        let same = |((shader, quad, lean), of): (&(Arc<Shader>, bool, bool), &Stage)| {
            Arc::ptr_eq(shader, &of.shader) && (*quad, *lean) == (of.quad, of.lean)
        };
        self.root.as_raw() == twin.root.as_raw()
            && (self.mesh, self.slots, self.samples) == (twin.mesh, twin.slots, [twin.samples, twin.sample_mask])
            && self.zero_word == twin.zero_word
            && !twin.rects
            && !twin.quad_stage
            && self.stages.len() == twin.stages.len()
            && self.stages.iter().zip(&twin.stages).all(same)
    }
}

struct Job {
    title: ID3D12PipelineState,
    form: Form,
    state: Arc<[u8]>,
}

unsafe impl Send for Job {}

enum Not {
    Now,
    Ever(&'static str),
}

impl Job {
    fn of(this: This, p: &HostPipeline) -> Result<Job, &'static str> {
        if p.stages.len() != 2 {
            return Err("it has no pixel program");
        }
        if p.compute || p.rects || p.quad_stage || p.rr_strip.is_some() || p.emulated.is_some() {
            return Err("it is of another kind");
        }
        if crate::host::mesh_order::waits(p) {
            return Err("on this card its draws wait for one another");
        }
        let state = state_of(super::super::pipeline(this).host.key())?;
        Ok(Job { title: p.bound_pso().clone(), form: Form::of(p), state })
    }

    fn at(&self) -> usize {
        self.title.as_raw() as usize
    }

    fn twin(&self, state: &[u8]) -> Result<HostPipeline, Not> {
        let shaders: Vec<Arc<Shader>> = self.form.stages.iter().map(|(shader, ..)| shader.clone()).collect();
        let quad = self.form.stages.iter().any(|(_, quad, _)| *quad);
        let made = HostPipeline::with_replacements(&shaders, Some(&created::read_state(state)), quad);
        if pressure::take_deferred() {
            return Err(Not::Now);
        }
        let twin = made.map_err(|_| Not::Ever("the card's driver refused a twin"))?;
        if self.form.is_that_of(&twin) { Ok(twin) } else { Err(Not::Ever("made again, it is not the same")) }
    }

    fn make(&self) -> Result<Twins, Not> {
        let state::Twinned { depth, equal, equal_depth, writes } = state::twinned(&self.state).map_err(Not::Ever)?;
        let depth = self.twin(&depth)?;
        let [first, pixel] = depth.stages.as_slice() else {
            return Err(Not::Ever("it has no pixel program"));
        };
        let writes = writes & programs::writes([first, pixel]).map_err(Not::Ever)?;
        if writes == 0 {
            return Err(Not::Ever("it writes no colour"));
        }
        let made = [depth.pso.clone(), self.twin(&equal)?.pso, self.twin(&equal_depth)?.pso];
        Ok(Twins::new(&self.title, made, writes, &pixel.shader.hash))
    }
}

fn stopping() -> bool {
    super::STOPPING.load(Acquire)
}

fn made(job: &Job) -> Option<Made> {
    while !stopping() {
        if super::waiting() == 0
            && let Ok(Some((made, _permit))) = pressure::take(pressure::limit(), || Some(job.make()))
        {
            match made {
                Ok(twins) => return Some(Made::Ready(Arc::new(twins))),
                Err(Not::Ever(why)) => return Some(Made::Refused(why)),
                Err(Not::Now) => {}
            }
        }
        std::thread::sleep(A_WHILE);
    }
    None
}

fn work(jobs: &Receiver<Job>) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    while let Ok(job) = jobs.recv() {
        let Some(made) = made(&job) else { return };
        if let Some(entry) = TWINS.write().unwrap_or_else(PoisonError::into_inner).get_mut(&job.at()) {
            entry.made = made;
        }
    }
}

fn maker() -> Option<Sender<Job>> {
    static MAKER: LazyLock<Option<Mutex<Sender<Job>>>> = LazyLock::new(|| {
        let (ask, asked) = channel();
        let spawned = std::thread::Builder::new().name("coroq-depth-first".into()).spawn(move || work(&asked));
        match spawned {
            Ok(_) => Some(Mutex::new(ask)),
            Err(error) => {
                tracing::warn!(%error, "depth first: no thread to make the twins, every draw stays as the title's");
                None
            }
        }
    });
    MAKER.as_ref().map(|maker| held(maker).clone())
}

pub(crate) fn twins(this: This, p: &HostPipeline) -> Option<Arc<Twins>> {
    let title = p.bound_pso();
    let at = title.as_raw() as usize;
    if let Some(entry) = TWINS.read().unwrap_or_else(PoisonError::into_inner).get(&at) {
        return match &entry.made {
            Made::Ready(twins) => Some(twins.clone()),
            Made::Waiting | Made::Refused(_) => None,
        };
    }
    let asked = Job::of(this, p);
    let made = asked.as_ref().map_or_else(|why| Made::Refused(why), |_| Made::Waiting);
    let mut twins = TWINS.write().unwrap_or_else(PoisonError::into_inner);
    if twins.contains_key(&at) {
        return None;
    }
    twins.insert(at, Entry { _title: title.clone(), made });
    drop(twins);
    if let Ok(job) = asked
        && let Some(maker) = maker()
    {
        let _ = maker.send(job);
    }
    None
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Told {
    pub(crate) ready: usize,
    pub(crate) proven: usize,
    pub(crate) differ: usize,
    pub(crate) waiting: usize,
    pub(crate) refused: Vec<(&'static str, usize)>,
}

pub(crate) fn told() -> Told {
    let mut told = Told::default();
    for entry in TWINS.read().unwrap_or_else(PoisonError::into_inner).values() {
        match entry.made {
            Made::Ready(ref twins) => {
                told.ready += 1;
                told.proven += usize::from(twins.proven());
                told.differ += usize::from(twins.differ());
            }
            Made::Waiting => told.waiting += 1,
            Made::Refused(why) => match told.refused.iter_mut().find(|(known, _)| *known == why) {
                Some((_, times)) => *times += 1,
                None => told.refused.push((why, 1)),
            },
        }
    }
    told
}
