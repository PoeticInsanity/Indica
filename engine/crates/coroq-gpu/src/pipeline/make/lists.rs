// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release, SeqCst};
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use coroq_shader::emit::emulated::shared::Reads;

use super::super::host::{HostPipeline, emulated};
use super::super::{Shader, blobs, content_cache, pressure};
use super::Pending;
use crate::device::object::This;
use crate::submission::draw;

pub(in crate::pipeline) mod kept;
mod notes;

const A_WHILE: Duration = Duration::from_millis(50);
const LEAST_DRAWS: u32 = 16;
const MOST_AHEAD: u32 = 512;
const THREADS_IN_PLAY: (usize, usize) = (6, 4);
const THREADS_BEFORE: (usize, usize) = (2, 12);
const IN_PLAY: &str = "COROQ_TRIANGLE_LISTS_IN_PLAY";
const MOST_BEFORE_THE_WORLD: Duration = Duration::from_secs(10);
const MOST_FOR_THOSE_BEGUN: Duration = Duration::from_secs(5);
const A_MOMENT: Duration = Duration::from_millis(10);
const STACK: usize = 64 << 20;

pub(crate) struct Twin {
    pub(crate) pipeline: HostPipeline,
    pub(crate) reads: Reads,
}

#[derive(Default)]
pub(super) struct Place {
    draws: AtomicU32,
    asked: AtomicBool,
    known: AtomicBool,
    made: OnceLock<Option<Box<Twin>>>,
}

impl Place {
    fn drawn_asks(&self) -> bool {
        let drawn = self.draws.fetch_add(1, SeqCst) + 1;
        drawn == LEAST_DRAWS || drawn == 1 && self.known.load(SeqCst)
    }

    fn known_after_a_draw(&self) -> bool {
        self.known.store(true, SeqCst);
        self.draws.load(SeqCst) > 0
    }
}

struct Job {
    pending: Arc<Pending>,
    shaders: Vec<Arc<Shader>>,
}

impl Job {
    fn draws(&self) -> u32 {
        self.pending.lists.draws.load(Relaxed)
    }
}

#[derive(Default)]
struct Jobs {
    waiting: Vec<Job>,
    closed: bool,
    world: bool,
    being_made: u32,
    made: u32,
    ahead: u32,
    in_play: u32,
    left: u32,
    noted: u32,
    refused: BTreeMap<String, u32>,
}

impl Jobs {
    fn take(&mut self, job: Job) -> bool {
        if self.closed {
            self.left += 1;
        } else {
            self.waiting.push(job);
        }
        !self.closed
    }

    fn close(&mut self) {
        self.closed = true;
        self.left += self.waiting.drain(..).count() as u32;
    }

    fn unfinished(&self) -> bool {
        self.being_made > 0 || !self.waiting.is_empty()
    }
}

static JOBS: LazyLock<Mutex<Jobs>> = LazyLock::new(Mutex::default);
static CLOSED: AtomicBool = AtomicBool::new(false);

fn jobs() -> MutexGuard<'static, Jobs> {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn asked_in_play(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn in_play() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked_in_play(std::env::var(IN_PLAY).ok().as_deref()))
}

fn close() {
    jobs().close();
    CLOSED.store(true, Release);
}

fn world() {
    static BEGUN: AtomicBool = AtomicBool::new(false);
    if !BEGUN.load(Relaxed) && !BEGUN.swap(true, Relaxed) {
        close();
        jobs().world = true;
    }
}

pub(crate) fn twin<'a>(this: This, p: &HostPipeline, at_once: bool) -> Option<&'a Twin> {
    let pending: &'a Arc<Pending> = &super::super::pipeline(this).host;
    if let Some(made) = pending.lists.made.get() {
        return made.as_deref();
    }
    if at_once {
        waited_for(pending, p);
        return pending.lists.made.get()?.as_deref();
    }
    let asks = pending.lists.drawn_asks();
    if in_play() {
        if asks {
            ask(pending, p);
        }
        return None;
    }
    world();
    if asks {
        for_the_next_start(pending, p);
    }
    None
}

fn for_the_next_start(pending: &Arc<Pending>, p: &HostPipeline) {
    if fits(pending, p) {
        let noted = notes::add(&pending.key);
        if pending.lists.made.set(None).is_ok() && noted {
            jobs().noted += 1;
        }
    }
}

fn known(pipeline: &str) -> bool {
    if in_play() { kept::known(pipeline) } else { notes::known(pipeline) }
}

pub(super) fn waits_for_its_parent(pipeline: &str) -> bool {
    !in_play() && !CLOSED.load(Acquire) && draw::lists::on() && notes::known(pipeline)
}

fn wait_for_those_asked(most: Duration, for_those_begun: Duration, passed_over: impl Fn() -> bool) {
    let began = Instant::now();
    let goes_on = |most| began.elapsed() < most && !super::STOPPING.load(Acquire) && !passed_over();
    let may_make = || !pressure::background_expired() && !super::ram_short();
    while jobs().unfinished() && goes_on(most) && may_make() {
        std::thread::sleep(A_MOMENT);
    }
    close();
    while jobs().being_made > 0 && goes_on(most + for_those_begun) {
        std::thread::sleep(A_MOMENT);
    }
    world();
}

pub(super) fn before_the_world(asked_first: usize, waited: Duration) {
    if in_play() || CLOSED.load(Acquire) || super::preparing() || !draw::lists::on() {
        return;
    }
    let began = Instant::now();
    wait_for_those_asked(MOST_BEFORE_THE_WORLD, MOST_FOR_THOSE_BEGUN, super::skip::asked);
    let jobs = jobs();
    tracing::info!(
        ms = began.elapsed().as_millis() as u64,
        mesh_pipelines_asked_first = asked_first,
        waited_for_every_pipeline_ms = waited.as_millis() as u64,
        drawn_in_earlier_runs = notes::earlier(),
        made = jobs.made,
        left_to_the_next_start = jobs.left,
        still_being_made = jobs.being_made,
        "triangle lists: the pipelines that draw from them are made before the world, those of earlier runs only, for {} \
         seconds at most; from here on none is made, and one drawn for the first time keeps its mesh program until the \
         next start ({IN_PLAY}=1: made during the game, as before)",
        MOST_BEFORE_THE_WORLD.as_secs()
    );
}

pub(super) fn ahead(pending: &Arc<Pending>) {
    static ASKED: AtomicU32 = AtomicU32::new(0);
    let draws = pending.graphics.is_some() && !super::preparing() && !super::super::prepare::recording_only();
    if draws
        && let Some(Some(p)) = pending.made.get()
        && p.mesh
        && draw::lists::on()
        && known(&pending.key)
    {
        if pending.lists.known_after_a_draw() || ASKED.fetch_add(1, Relaxed) < MOST_AHEAD {
            ask(pending, p);
        }
    }
}

fn ask(pending: &Arc<Pending>, p: &HostPipeline) {
    if !pending.lists.asked.swap(true, Relaxed)
        && let Some(job) = job(pending, p)
        && jobs().take(job)
    {
        begin();
    }
}

fn waited_for(pending: &Arc<Pending>, p: &HostPipeline) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    if pending.lists.made.get().is_none()
        && let Some(job) = job(pending, p)
    {
        let made_there = || {
            blobs::on_compiler_thread();
            make(job, false, || ())
        };
        std::thread::scope(|scope| drop(std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, made_there)));
    }
}

fn fits(pending: &Arc<Pending>, p: &HostPipeline) -> bool {
    let plain = p.mesh && !p.compute && !p.rects && !p.quad_stage && p.rr_strip.is_none() && p.emulated.is_none();
    let whole = p.stages.iter().all(|stage| !stage.quad) && !crate::host::mesh_order::waits(p);
    let fits = plain && whole && pending.graphics_state().is_some();
    if !fits {
        refused(pending, "it is of another kind".into());
    }
    fits
}

fn job(pending: &Arc<Pending>, p: &HostPipeline) -> Option<Job> {
    if !fits(pending, p) {
        return None;
    }
    let shaders = p.stages.iter().map(|stage| stage.shader.clone()).collect();
    Some(Job { pending: pending.clone(), shaders })
}

fn refused(pending: &Pending, why: String) {
    if pending.lists.made.set(None).is_ok() {
        *jobs().refused.entry(why).or_default() += 1;
    }
}

fn begin() {
    static BEGUN: AtomicBool = AtomicBool::new(false);
    if BEGUN.swap(true, Relaxed) {
        return;
    }
    let (processors, most) = if in_play() { THREADS_IN_PLAY } else { THREADS_BEFORE };
    for n in 0..(super::logical() / processors).clamp(1, most) {
        let spawned = std::thread::Builder::new().name(format!("coroq-lists-{n}")).stack_size(STACK).spawn(work);
        if let Err(error) = spawned {
            tracing::warn!(%error, "triangle lists: no thread to make the pipelines that draw from them");
        }
    }
}

fn first(draws: impl Iterator<Item = u32>) -> Option<(usize, u32)> {
    draws.enumerate().max_by_key(|&(at, drawn)| (drawn, Reverse(at)))
}

fn goes(drawn: u32, idle: bool, loading: bool, short: impl FnOnce() -> bool) -> bool {
    if drawn == 0 { (idle || loading) && !short() } else { idle }
}

fn next() -> Option<Job> {
    let nothing = jobs().waiting.is_empty();
    if nothing { None } else { next_of(super::waiting() == 0, super::bulk_building(), super::ram_short) }
}

fn next_of(idle: bool, loading: bool, short: impl FnOnce() -> bool) -> Option<Job> {
    let drawn = first(jobs().waiting.iter().map(Job::draws))?.1;
    if !goes(drawn, idle, loading, short) {
        return None;
    }
    let mut jobs = jobs();
    let (at, now) = first(jobs.waiting.iter().map(Job::draws))?;
    if !goes(now, idle, loading, || drawn != 0) {
        return None;
    }
    jobs.being_made += 1;
    Some(jobs.waiting.remove(at))
}

struct BeingMade;

impl Drop for BeingMade {
    fn drop(&mut self) {
        jobs().being_made -= 1;
    }
}

fn work() {
    use windows_sys::Win32::System::Threading::{THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_LOWEST};
    super::set_compile_priority(THREAD_PRIORITY_BELOW_NORMAL);
    blobs::on_compiler_thread();
    while !super::STOPPING.load(Acquire) && !CLOSED.load(Acquire) {
        let Some(job) = next() else {
            std::thread::sleep(if in_play() { A_WHILE } else { A_MOMENT });
            continue;
        };
        let _being_made = BeingMade;
        let ahead = job.draws() == 0;
        if ahead {
            super::set_compile_priority(THREAD_PRIORITY_LOWEST);
        }
        make(job, ahead, || _ = super::set_compile_priority(THREAD_PRIORITY_BELOW_NORMAL));
        super::set_compile_priority(THREAD_PRIORITY_BELOW_NORMAL);
    }
}

fn make(job: Job, ahead: bool, to_the_driver: impl FnOnce()) {
    let Some(graphics) = job.pending.graphics_state() else { return };
    if job.pending.lists.made.get().is_some() {
        return;
    }
    let taken = pressure::take(pressure::limit(), || Some(emulated::lists::twin(&job.shaders, graphics, to_the_driver)));
    let later = pressure::take_deferred();
    match taken {
        Ok(Some((Ok((pipeline, reads)), _permit))) => {
            if job.pending.lists.made.set(Some(Box::new(Twin { pipeline, reads }))).is_ok() {
                let mut jobs = jobs();
                jobs.made += 1;
                jobs.ahead += u32::from(ahead);
                jobs.in_play += u32::from(jobs.world || !ahead);
                drop(jobs);
                kept::note(&job.pending.key);
            }
        }
        Ok(Some((Err(why), _permit))) if !later => {
            tracing::debug!(mesh = %job.shaders[0].hash, %why, "triangle lists: a pipeline stays as it is");
            refused(&job.pending, why);
        }
        _ => {
            if jobs().take(job) {
                std::thread::sleep(A_WHILE);
            }
        }
    }
}

pub(crate) struct Told {
    pub(crate) made: u32,
    pub(crate) ahead: u32,
    pub(crate) from_the_disk: u32,
    pub(crate) waiting: usize,
    pub(crate) in_play: u32,
    pub(crate) left: u32,
    pub(crate) noted: u32,
    pub(crate) refused: BTreeMap<String, u32>,
}

pub(crate) fn told() -> Told {
    let jobs = jobs();
    Told {
        made: jobs.made,
        ahead: jobs.ahead,
        from_the_disk: kept::read_back(),
        waiting: jobs.waiting.len(),
        in_play: jobs.in_play,
        left: jobs.left,
        noted: jobs.noted,
        refused: jobs.refused.clone(),
    }
}

#[cfg(test)]
mod tests;
