// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{Shader, pressure};
use super::host::{GraphicsState, HostPipeline};
use crate::submission::draw::sheet::Sheet;
use crate::submission::indirect::unwritten;
use admission::{Admission, Change, Rule};

pub(super) mod slow;

pub(super) mod retention;

mod busy;

pub(in crate::pipeline) mod by_hand;

pub(crate) mod depth_first;

pub(crate) mod lists;

mod preload_card;

pub(super) mod retry;

mod workers;

mod headroom;

mod admission;

mod take;

mod in_play;

mod placement;
pub(crate) mod zones;

pub(super) mod stalls;

pub(super) mod recent;

mod first_drawn;

mod listed_ahead;

mod world_load;

pub(super) mod needed;

mod phases_leave;

mod known_first;

mod undispatched;

#[cfg(test)]
pub(super) mod for_test;

pub(super) mod quad_prewarm;

#[cfg(test)]
mod cards;
#[cfg(test)]
mod dispatched_tests;
#[cfg(test)]
mod named_tests;
#[cfg(test)]
mod this_pc;
#[cfg(test)]
mod twins;

pub(crate) struct Pending {
    shaders: Vec<Arc<Shader>>,
    pub(crate) graphics: Option<Arc<GraphicsState>>,
    queue_state: AtomicU8,
    made: OnceLock<Option<HostPipeline>>,
    zones: OnceLock<Box<zones::Track>>,
    retried: OnceLock<Box<HostPipeline>>,
    sheet: OnceLock<Option<Sheet>>,
    other_sheet: OnceLock<Option<Sheet>>,
    titles: OnceLock<Option<Box<HostPipeline>>>,
    key: String,
    asked: AtomicU64,
    warmed: AtomicBool,
    kept_drawn: AtomicBool,
    world: AtomicBool,
    noted_recent: AtomicBool,
    goes_without: OnceLock<bool>,
    went_without: AtomicBool,
    dropped_once: AtomicBool,
    #[cfg(feature = "diagnostics")]
    dropped: Mutex<Option<(u64, u64, u64)>>,
    base: Option<Arc<Pending>>,
    family: u64,
    ahead: AtomicBool,
    maker: AtomicU32,
    waiters: AtomicU32,
    owner: AtomicU64,
    culls: OnceLock<bool>,
    shadow: OnceLock<bool>,
    casts: OnceLock<bool>,
    bakes: OnceLock<bool>,
    expired: AtomicBool,
    slow: AtomicBool,
    later: AtomicU64,
    live: bool,
    lists: lists::Place,
}

unsafe impl Send for Pending {}
unsafe impl Sync for Pending {}

impl Pending {
    pub(crate) fn new(shaders: Vec<Arc<Shader>>, graphics: Option<Arc<GraphicsState>>) -> Pending {
        let described = graphics.as_ref().map(super::shared_state::described);
        let key = key_with(shaders.iter().map(|s| (s.stage, s.hash.as_str())), described.as_deref().unwrap_or_default());
        Pending::keyed(key, shaders, graphics)
    }

    pub(super) fn of_list(
        listed: &super::created::Listed,
        key: String,
        shaders: Vec<Arc<Shader>>,
        graphics: Option<Arc<GraphicsState>>,
    ) -> Pending {
        if listed.shaders.iter().map(|(stage, _)| *stage).eq(shaders.iter().map(|shader| shader.stage)) {
            Pending::keyed(key, shaders, graphics)
        } else {
            Pending::new(shaders, graphics)
        }
    }

    fn keyed(key: String, shaders: Vec<Arc<Shader>>, graphics: Option<Arc<GraphicsState>>) -> Pending {
        let family = if ahead::on() { family_of(shaders.iter().map(|s| (s.stage, s.hash.as_str()))) } else { 0 };
        Pending {
            shaders,
            graphics,
            queue_state: AtomicU8::new(NOT_QUEUED),
            made: OnceLock::new(),
            zones: OnceLock::new(),
            retried: OnceLock::new(),
            sheet: OnceLock::new(),
            other_sheet: OnceLock::new(),
            titles: OnceLock::new(),
            key,
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            kept_drawn: AtomicBool::new(false),
            world: AtomicBool::new(false),
            noted_recent: AtomicBool::new(false),
            goes_without: OnceLock::new(),
            went_without: AtomicBool::new(false),
            dropped_once: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: None,
            family,
            ahead: AtomicBool::new(false),
            maker: AtomicU32::new(0),
            waiters: AtomicU32::new(0),
            owner: AtomicU64::new(0),
            culls: OnceLock::new(),
            shadow: OnceLock::new(),
            casts: OnceLock::new(),
            bakes: OnceLock::new(),
            expired: AtomicBool::new(false),
            slow: AtomicBool::new(false),
            later: needed::not_later(),
            live: false,
            lists: lists::Place::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn holding(made: HostPipeline) -> Pending {
        Pending { made: OnceLock::from(Some(made)), ..Pending::new(Vec::new(), None) }
    }

    pub(crate) fn quad_of(base: &Arc<Pending>) -> Pending {
        Pending {
            shaders: base.shaders.clone(),
            graphics: None,
            queue_state: AtomicU8::new(NOT_QUEUED),
            made: OnceLock::new(),
            zones: OnceLock::new(),
            retried: OnceLock::new(),
            sheet: OnceLock::new(),
            other_sheet: OnceLock::new(),
            titles: OnceLock::new(),
            key: quad_key(&base.key),
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            kept_drawn: AtomicBool::new(false),
            world: AtomicBool::new(false),
            noted_recent: AtomicBool::new(false),
            goes_without: OnceLock::new(),
            went_without: AtomicBool::new(false),
            dropped_once: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: Some(base.clone()),
            family: base.family,
            ahead: AtomicBool::new(false),
            maker: AtomicU32::new(0),
            waiters: AtomicU32::new(0),
            owner: AtomicU64::new(0),
            culls: OnceLock::new(),
            shadow: OnceLock::new(),
            casts: OnceLock::new(),
            bakes: OnceLock::new(),
            expired: AtomicBool::new(false),
            slow: AtomicBool::new(false),
            later: needed::not_later(),
            live: base.live,
            lists: lists::Place::default(),
        }
    }

    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    #[inline]
    fn sheet(&self, program: &HostPipeline) -> Option<&Sheet> {
        fn of<'a>(sheet: &'a OnceLock<Option<Sheet>>, program: &HostPipeline) -> Option<&'a Sheet> {
            sheet.get_or_init(|| Sheet::of(program)).as_ref().filter(|sheet| sheet.is_of(program))
        }
        let other = || if HostPipeline::in_two_forms() { of(&self.other_sheet, program) } else { None };
        of(&self.sheet, program).or_else(other)
    }

    pub(super) fn available(&self) -> bool {
        matches!(self.made.get(), Some(Some(_))) || self.retried.get().is_some() || self.resident()
    }

    pub(super) fn refused(&self) -> bool {
        self.refused_unless(retry::holds)
    }

    fn refused_unless(&self, made_again_later: impl FnOnce(&str) -> bool) -> bool {
        matches!(self.made.get(), Some(None)) && !self.available() && !made_again_later(&self.key)
    }

    fn make(&self) -> bool {
        self.catch_make(|| self.make_inner())
    }

    fn note_refused(&self) {
        if self.feeds_calls() {
            unwritten::refused(&self.named());
        }
    }

    fn catch_make(&self, make: impl FnOnce() -> bool) -> bool {
        if let Ok(done) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make)) {
            return done;
        }
        let (lock, done) = &DONE;
        let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
        let unavailable = match self.made.get() {
            Some(made) => made.is_none(),
            None => {
                self.note_refused();
                self.made.set(None).is_ok()
            }
        };
        done.notify_all();
        tracing::error!(pipeline = %self.key, unavailable, "pipeline: making panicked, it is left out");
        true
    }

    fn make_inner(&self) -> bool {
        if self.finished() {
            return true;
        }
        let host = || {
            let began = slow::began();
            let before = crate::memory::census::made::before();
            let made = match &self.base {
                None => HostPipeline::with_replacements(&self.shaders, self.graphics.as_deref(), false).ok(),
                Some(base) => {
                    let made = HostPipeline::with_replacements(&self.shaders, base.graphics.as_deref(), true).ok();
                    if let Some(p) = &made {
                        tracing::debug!(shaders = ?self.shaders, pixel_stage_added = p.quad_stage, "quad mask variant: made");
                        #[cfg(feature = "diagnostics")]
                        crate::submission::draw::quad_variant_made(p.quad_stage);
                    }
                    made
                }
            };
            before.made(|| self.sort());
            if !self.live {
                slow::after(
                    began,
                    slow::place(),
                    &self.key,
                    self.base.as_ref().map(|b| b.key.as_str()),
                    self.shaders.iter().map(|s| (s.stage, s.hash.as_str())),
                    made.is_some(),
                    self.computes()
                        || self.asked.load(Ordering::Relaxed) != u64::MAX
                        || self.ahead.load(Ordering::Relaxed),
                );
            }
            made
        };
        let warming = !self.live
            && !self.computes()
            && !self.ahead.load(Ordering::Relaxed)
            && self.asked.load(Ordering::Relaxed) == u64::MAX
            && super::offline::warm(&self.key);
        let noted = self.warmed.load(Ordering::Relaxed);
        let injection = retry::Injection::begin(
            self.asked.load(Ordering::Relaxed) != u64::MAX
                || self.kept_drawn.load(Ordering::Relaxed),
        );
        let making = Instant::now();
        let (mut made, passed) = super::blobs::unless_on_disk(warming, host);
        let took = making.elapsed();
        let mut blob = super::blobs::named();
        if passed {
            let released = {
                let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                let asked = self.asked.load(Ordering::Relaxed) != u64::MAX;
                if !asked {
                    self.warmed.store(true, Ordering::Relaxed);
                    self.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
                }
                !asked
            };
            if released {
                let (lock, done) = &DONE;
                let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
                done.notify_all();
                return true;
            }
            made = host();
            blob = super::blobs::named();
        }
        if let Some(made) = &made {
            by_hand::was_made(self, made, took);
        }
        if pressure::take_deferred() {
            if made.is_some() {
                self.let_go(made);
            }
            return false;
        }
        if made.is_some() && !self.computes() && !noted && !self.live {
            warm_skip::note(&self.key, blob.as_deref());
        }
        let refused = made.is_none();
        if refused {
            self.note_refused();
        }
        let refusal = retry::refusal();
        let injected = injection.on();
        drop(injection);
        let compute = made.is_some() && self.computes();
        if compute && noted {
            undispatched::made_again(self, took);
        }
        let may_go = compute && !noted && undispatched::may_go(self, took);
        let over_ceiling = made.is_some()
            && !compute
            && self.kept_drawn.load(Ordering::Relaxed)
            && self.asked.load(Ordering::Relaxed) == 0
            && preload_card::reached();
        let world_dropped = made.is_some()
            && !compute
            && self.world.load(Ordering::Relaxed)
            && self.asked.load(Ordering::Relaxed) == 0
            && world_load::commit_low();
        let keep = made.is_none() || (compute && !may_go) || self.kept_once_made(may_go, over_ceiling, world_dropped);
        if keep {
            if made.is_some() && self.world.load(Ordering::Relaxed) {
                world_load::kept();
            }
            let kept = if compute { &KEPT_COMPUTE } else { &KEPT_FOR_DRAWS };
            kept.fetch_add(u64::from(made.is_some()), Ordering::Relaxed);
            self.publish(made);
        } else {
            RELEASED.fetch_add(1, Ordering::Relaxed);
            self.let_go(made);
        }
        if refused {
            retry::after_refusal(self, refusal, injected);
        }
        {
            let (lock, done) = &DONE;
            let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
            done.notify_all();
        }
        #[cfg(feature = "diagnostics")]
        if let Some((count, first, last)) = self.dropped.lock().unwrap_or_else(|e| e.into_inner()).take() {
            tracing::debug!(
                count,
                first,
                last,
                shaders = %self.named(),
                "pipeline: made after draws or dispatches with it were dropped while it was being made"
            );
        }
        true
    }

    fn let_go(&self, made: Option<HostPipeline>) {
        let before = crate::memory::census::made::before();
        super::shader_gate::release(&self.shaders, made);
        before.let_go(|| self.sort());
    }

    fn kept_once_made(&self, may_go: bool, over_ceiling: bool, world_dropped: bool) -> bool {
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        if over_ceiling {
            self.no_longer_ahead(&self.kept_drawn);
        }
        if world_dropped {
            self.no_longer_ahead(&self.world);
        }
        let asked = self.asked.load(Ordering::SeqCst) != u64::MAX || (self.ahead.load(Ordering::Relaxed) && !may_go);
        if !asked {
            self.warmed.store(true, Ordering::Relaxed);
            self.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
        }
        asked
    }

    fn met_by_a_draw(&self, frame: u64) -> [bool; 2] {
        let first = !self.noted_recent.load(Ordering::Relaxed) && !self.noted_recent.swap(true, Ordering::SeqCst);
        let asked = self.asked.load(Ordering::SeqCst) == u64::MAX
            && self.asked.compare_exchange(u64::MAX, frame, Ordering::SeqCst, Ordering::SeqCst).is_ok();
        [first, asked]
    }

    fn no_longer_ahead(&self, mark: &AtomicBool) {
        if self.wanted_now() || self.asked.compare_exchange(0, u64::MAX, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return;
        }
        if self.wanted_now() {
            let _ = self.asked.compare_exchange(u64::MAX, 0, Ordering::SeqCst, Ordering::SeqCst);
        } else {
            mark.store(false, Ordering::Relaxed);
        }
    }

    fn wanted_now(&self) -> bool {
        self.noted_recent.load(Ordering::SeqCst) || self.waiters.load(Ordering::SeqCst) != 0
    }

    fn computes(&self) -> bool {
        matches!(self.shaders.as_slice(), [only] if only.stage == "compute")
    }

    fn sort(&self) -> crate::memory::census::made::Sort {
        use crate::memory::census::made::Sort;
        match self.computes() {
            false => Sort::Draws,
            true if deferred::leaves_compute(self) => Sort::NeverDispatched,
            true => Sort::Dispatched,
        }
    }

    fn unmet(&self) -> bool {
        self.asked.load(Ordering::SeqCst) == 0 && !self.wanted_now()
    }

    fn goes_with_the_title(&self, requested: bool, behind_the_load: bool) -> bool {
        requested && !(behind_the_load && self.unmet())
    }

    fn kept_unseen(&self) -> bool {
        self.unmet() && !self.slow.load(Ordering::Relaxed)
    }

    fn feeds_calls(&self) -> bool {
        self.computes() && !self.shaders.iter().any(|s| unwritten::writes_none(&s.hash))
    }

    fn shades_hits(&self) -> bool {
        self.computes() && self.shaders.iter().any(|s| crate::raytracing::absent::shades_a_hit(&s.hash))
    }

    fn lasting(&self) -> bool {
        self.computes() || self.bakes() || (self.base.is_none() && shadow_wait() && self.draws_shadows())
    }

    fn draws_shadows(&self) -> bool {
        *self.shadow.get_or_init(|| self.shaders.iter().any(|s| shadow_named(&s.container)))
    }

    fn casts_shadows(&self) -> bool {
        *self.casts.get_or_init(|| self.shaders.iter().any(|s| super::cull_first::shadow_caster(&s.container)))
    }

    fn waits_at_first_draw(&self) -> bool {
        self.culls() || (self.base.is_none() && super::cull_first::shadow_first() && self.casts_shadows())
    }

    fn bakes(&self) -> bool {
        *self.bakes.get_or_init(|| {
            self.shaders.iter().any(|s| {
                crate::submission::draw::BAKE_PIXEL_SHADERS.contains(&s.hash.as_str())
                    || (s.stage == "pixel" && decoration_wait() && decoration_named(&s.container))
            })
        })
    }

    fn made_for(&self) -> pressure::For {
        if self.bakes() { pressure::For::Bake } else { pressure::For::Draw }
    }

    fn culls(&self) -> bool {
        *self.culls.get_or_init(|| {
            super::cull_first::on()
                && self.shaders.iter().any(|s| {
                    super::cull_first::of_container(s.stage, &s.container) || super::cull_first::window_draw(&s.hash)
                })
        })
    }

    fn graphics_state(&self) -> Option<&GraphicsState> {
        self.graphics.as_deref().or_else(|| self.base.as_deref().and_then(|b| b.graphics.as_deref()))
    }

    fn may_go_without(&self) -> bool {
        *self.goes_without.get_or_init(|| {
            !self.lasting() && !self.waits_at_first_draw() && self.graphics_state().is_some_and(depth_tested)
        })
    }

    fn named(&self) -> String {
        let named: Vec<String> = self
            .shaders
            .iter()
            .map(|s| format!("{} {} {}", s.stage, s.hash, entry_name(&s.container).unwrap_or("?")))
            .collect();
        named.join(", ")
    }
}

pub(crate) fn key_of<'a>(shaders: impl Iterator<Item = (&'a str, &'a str)>, graphics: Option<&GraphicsState>) -> String {
    key_with(shaders, &graphics.map(|g| g.describe()).unwrap_or_default())
}

pub(super) fn key_with<'a>(shaders: impl Iterator<Item = (&'a str, &'a str)>, described: &str) -> String {
    let mut key = blake3::Hasher::new();
    for (stage, hash) in shaders {
        key.update(stage.as_bytes());
        key.update(hash.as_bytes());
    }
    key.update(described.as_bytes());
    key.finalize().to_hex()[..32].to_owned()
}

fn family_of<'a>(shaders: impl Iterator<Item = (&'a str, &'a str)>) -> u64 {
    let mut family = blake3::Hasher::new();
    for (stage, hash) in shaders {
        family.update(stage.as_bytes());
        family.update(hash.as_bytes());
    }
    let bytes: [u8; 8] = family.finalize().as_bytes()[..8].try_into().unwrap_or_default();
    u64::from_le_bytes(bytes)
}

fn shadow_named(container: &[u8]) -> bool {
    entry_name(container).is_some_and(|n| n.contains("Shadow"))
}

fn shadow_wait() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_SHADOW_WAIT").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "pipelines: a shadow draw waits for its pipeline instead of being skipped while it is made \
             (COROQ_SHADOW_WAIT=0: skipped, as before)"
        );
        on
    })
}

fn decoration_named(container: &[u8]) -> bool {
    entry_name(container).is_some_and(|n| n.contains("PS_BakeDecorations") || n.contains("PS_DecorationBlend"))
}

fn decoration_wait() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("COROQ_DECORATION_WAIT").ok().is_none_or(|v| v.trim() != "0");
        tracing::info!(
            on,
            "pipelines: every program that draws a character's decorations once is waited for, known by its name \
             (COROQ_DECORATION_WAIT=0: only the six forms seen in Series X, as before)"
        );
        on
    })
}

fn worker_stack(value: Option<&str>) -> Option<usize> {
    match value.map(str::trim).filter(|v| !v.is_empty()).map(str::parse::<usize>) {
        Some(Ok(0)) => None,
        Some(Ok(mb)) => Some(mb.min(1024) << 20),
        _ => Some(8 << 20),
    }
}

fn entry_name(container: &[u8]) -> Option<&str> {
    const END: &[u8] = b"_Wrapped";
    let end = container.windows(END.len()).position(|w| w == END)? + END.len();
    let start = container[..end]
        .iter()
        .rposition(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
        .map_or(0, |i| i + 1);
    std::str::from_utf8(&container[start..end]).ok()
}

#[cfg(feature = "diagnostics")]
pub(crate) fn note_dropped(p: &Pending) {
    let frame = crate::submission::frame::current();
    let mut dropped = p.dropped.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((count, _, last)) = dropped.as_mut() {
        *count += 1;
        *last = frame;
        return;
    }
    *dropped = Some((1, frame, frame));
    drop(dropped);
    tracing::debug!(
        frame,
        lasting = p.lasting(),
        shaders = %p.named(),
        "pipeline: a draw or dispatch dropped while it is being made (the first with this pipeline)"
    );
}

#[cfg(feature = "diagnostics")]
pub(crate) fn missing(p: &Pending) -> Option<String> {
    if p.resident() {
        return None;
    }
    match p.made.get() {
        Some(Some(_)) => None,
        Some(None) if p.retried.get().is_some() => None,
        None => Some("being made".into()),
        Some(None) => {
            let failed: Vec<String> = p
                .shaders
                .iter()
                .filter(|s| matches!(s.translated.get(), Some(None)))
                .map(|s| format!("{} {}", s.stage, s.hash))
                .collect();
            Some(if failed.is_empty() {
                format!("refused {:?}", p.shaders)
            } else {
                failed.join(" + ")
            })
        }
    }
}

static KEPT_FOR_DRAWS: AtomicU64 = AtomicU64::new(0);
static KEPT_COMPUTE: AtomicU64 = AtomicU64::new(0);
static RELEASED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn kept_counts() -> [u64; 3] {
    [KEPT_FOR_DRAWS.load(Ordering::Relaxed), KEPT_COMPUTE.load(Ordering::Relaxed), RELEASED.load(Ordering::Relaxed)]
}

static DONE: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

const WAIT_BUDGET: Duration = Duration::from_millis(500);

static WAITING: AtomicU64 = AtomicU64::new(0);

pub(crate) fn waiting() -> u64 {
    WAITING.load(Ordering::Relaxed)
}

fn goes_without(p: &Pending) {
    crate::tape::went_without_its_program();
    if p.feeds_calls() {
        unwritten::left_out(|| p.named());
    }
}

pub(crate) fn ready(p: &Arc<Pending>) -> Option<&HostPipeline> {
    let frame = crate::submission::frame::current();
    let [first_met, first_asked] = p.met_by_a_draw(frame);
    if first_met && !p.live {
        recent::noted(p);
        if p.computes() {
            dispatched::note(p);
            super::manifest::session::asked(&p.key, None);
        }
        if p.world.load(Ordering::Relaxed) {
            drawn::note(p);
            super::manifest::session::asked(&p.key, None);
            world_load::drawn(p.finished());
        }
        if let Some(base) = &p.base
            && super::created::note_quad_at_first_draw()
        {
            super::created::note_quad(&base.key);
        }
    }
    if first_asked {
        if !p.live {
            drawn::note(p);
            super::manifest::session::asked(&p.key, p.base.as_ref().map(|b| b.key.as_str()));
            if let Some(base) = &p.base {
                super::created::note_quad(&base.key);
            }
            ahead::first_ask(p);
        }
        placement::lift(p);
    }
    if !p.finished() && needed::does_without(p) {
        crate::tape::went_without_its_program();
        return None;
    }
    let _waited = (!p.finished() && p.feeds_calls()).then(unwritten::Hold::begun);
    if !p.finished() {
        if super::prepare::recording_only() && !p.computes() {
            return None;
        }
        start(p, REQUESTED);
        if pressure::expired() && !p.finished() {
            goes_without(p);
            return None;
        }
        if waits_for_all() {
            if p.expired.load(Ordering::Relaxed) {
                wait(p, frame);
            } else if !(geometry_goes_on() && p.may_go_without()) {
                wait_for(p, frame);
            } else if !p.finished() {
                drawn::went_without(!p.went_without.swap(true, Ordering::Relaxed), p.kept_drawn.load(Ordering::Relaxed));
            }
        } else {
            let lost_before = p.dropped_once.load(Ordering::Relaxed);
            wait(p, frame);
            if !p.finished() && ((p.lasting() && p.asked.load(Ordering::Relaxed) == frame) || lost_before) {
                wait_lasting(p, frame);
            }
            if !p.finished() && !p.lasting() {
                p.dropped_once.store(true, Ordering::Relaxed);
            }
        }
    }
    let made = p.made.get().and_then(|made| made.as_ref().or_else(|| retry::made_again(p)));
    if made.is_none() {
        goes_without(p);
    }
    made.map(|made| by_hand::of_this_turn(p, made).of_this_turn())
}

fn waits_for_all() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = HEARTBEAT.load(Ordering::Relaxed) != 0;
        tracing::info!(
            on,
            "pipelines: draws and dispatches wait for every pipeline being made, however long (where the title's \
             watchdog is fed)"
        );
        on
    })
}

fn geometry_goes_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_PIPELINE_GEOMETRY_AHEAD").is_some_and(|v| v == "1");
        if on {
            tracing::info!(
                "pipelines: draws of depth-tested geometry go without their pipeline while it is made \
                 (COROQ_PIPELINE_GEOMETRY_AHEAD=1)"
            );
        }
        on
    })
}

fn depth_tested(g: &GraphicsState) -> bool {
    g.target_set().rsplit(' ').next().is_some_and(|f| f != "0") && depth_test_on(&g.describe())
}

fn depth_test_on(description: &str) -> bool {
    const FIELD: &str = "DepthEnable: BOOL(";
    description
        .find(FIELD)
        .map(|at| &description[at + FIELD.len()..])
        .and_then(|rest| rest[..rest.find(')')?].parse::<i32>().ok())
        .is_some_and(|v| v != 0)
}

static HEARTBEAT: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn title_watchdog_known() -> bool {
    HEARTBEAT.load(Ordering::Relaxed) != 0
}

pub(crate) fn feed_watchdog_at(at: usize) {
    HEARTBEAT.store(at, Ordering::Relaxed);
    feeder();
}

fn feeds_always() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var_os("COROQ_D3D12_DEBUG").is_some()
            && std::env::var_os("COROQ_D3D12_GBV").is_some()
    })
}

static IN_WAIT: AtomicU64 = AtomicU64::new(0);

struct Episode {
    began: Instant,
    frame: u64,
    made: u64,
    here: u64,
    waits: u64,
    longest: Duration,
    ended: Option<Instant>,
    told: Option<Instant>,
}

static EPISODE: Mutex<Option<Episode>> = Mutex::new(None);

fn made_so_far() -> u64 {
    super::blobs::MADE.load(Ordering::Relaxed) + super::blobs::LOADED.load(Ordering::Relaxed)
}

static SHORT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn wait_for(p: &Arc<Pending>, frame: u64) {
    let _zone = coroq_telemetry::zone!("pipeline: wait until made");
    feeder();
    if IN_WAIT.fetch_add(1, Ordering::Relaxed) == 0 {
        let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
        match episode.as_mut() {
            Some(e) => e.ended = None,
            None => {
                *episode = Some(Episode {
                    began: Instant::now(),
                    frame,
                    made: made_so_far(),
                    here: MADE_HERE.load(Ordering::Relaxed),
                    waits: 0,
                    longest: Duration::ZERO,
                    ended: None,
                    told: None,
                })
            }
        }
    }
    let started = Instant::now();
    let may_claim =
        !background::phases_were_built() || !super::driver_cache::adaptive() || super::driver_cache::warm_mapped();
    let made_here = may_claim && claim(p).is_some_and(|_permit| {
        let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::PipelineMake, frame);
        make_here(p)
    });
    if !made_here {
        let _noted = crate::diag::stall::doing(crate::diag::stall::Doing::PipelineWait, frame);
        let _waiting = boost::Waiting::begin(p);
        let limit = world_wait_limit(p, !background::phases_were_built());
        let (lock, done) = &DONE;
        let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut said = Duration::from_secs(60);
        while !p.finished()
            && p.queue_state.load(Ordering::Relaxed) != NOT_QUEUED
            && !pressure::expired()
        {
            drop(held);
            boost_pipeline_owner(p);
            held = lock.lock().unwrap_or_else(|e| e.into_inner());
            if p.finished() {
                break;
            }
            held = done.wait_timeout(held, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
            if started.elapsed() >= Duration::from_secs(1) {
                super::driver_cache::long_wait();
            }
            if limit.is_some_and(|most| started.elapsed() >= most) {
                if !p.finished() && !p.expired.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        key = %p.key,
                        frame,
                        s = started.elapsed().as_secs(),
                        lasting = p.lasting(),
                        "pipeline: world wait expired, dropping work until ready; hair or lighting may stay incorrect \
                         (COROQ_PIPELINE_WORLD_WAIT_S)"
                    );
                }
                break;
            }
            if started.elapsed() >= said {
                said *= 2;
                tracing::warn!(
                    s = started.elapsed().as_secs(),
                    mapped_mb = super::driver_cache::last_mapped_mb(),
                    being_made = waiting(),
                    shaders = ?p.shaders,
                    "pipeline: a draw or dispatch is still waiting for it"
                );
            }
        }
    }
    let waited = started.elapsed();
    if waited >= SLOW_WAIT {
        slow_wait(p, waited, made_here, frame);
    }
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = episode.as_mut() {
        e.waits += 1;
        e.longest = e.longest.max(waited);
        if IN_WAIT.fetch_sub(1, Ordering::Relaxed) == 1 {
            e.ended = Some(Instant::now());
        }
    } else {
        IN_WAIT.fetch_sub(1, Ordering::Relaxed);
    }
}

const SLOW_WAIT: Duration = Duration::from_millis(50);

fn wait_kind(p: &Pending) -> &'static str {
    if p.computes() {
        "compute"
    } else if p.lasting() {
        "bake"
    } else if p.graphics_state().is_some_and(depth_tested) {
        "depth-tested geometry"
    } else {
        "other graphics"
    }
}

fn slow_wait(p: &Pending, waited: Duration, made_here: bool, frame: u64) {
    if !p.live {
        stalls::note(p, waited, frame);
    }
    tracing::info!(
        ms = waited.as_millis() as u64,
        kind = wait_kind(p),
        targets = p.graphics_state().map_or(0, |g| g.targets.NumRenderTargets),
        made_here,
        frame,
        being_made = waiting(),
        first_shader = p.shaders.first().map_or("", |s| s.hash.as_str()),
        key = %p.key,
        background = p.ahead.load(Ordering::Relaxed),
        noted_ms = slow::noted_ms(&p.key).unwrap_or(0),
        "pipeline: a draw or dispatch waited for its pipeline"
    );
}

fn end_episode() {
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = episode.as_ref() else { return };
    let Some(ended) = e.ended else { return };
    if IN_WAIT.load(Ordering::Relaxed) != 0 || ended.elapsed() < Duration::from_secs(1) {
        return;
    }
    let took = ended.duration_since(e.began);
    if took >= Duration::from_secs(1) {
        tracing::debug!(
            frames_begun_meanwhile = crate::submission::frame::current().saturating_sub(e.frame),
            first_frame = e.frame,
            s = format_args!("{:.1}", took.as_secs_f64()),
            pipelines_made_meanwhile = made_so_far().saturating_sub(e.made),
            made_by_title_threads = MADE_HERE.load(Ordering::Relaxed).saturating_sub(e.here),
            waits = e.waits,
            longest_s = format_args!("{:.1}", e.longest.as_secs_f64()),
            still_being_made = waiting(),
            "pipelines: title threads waited for pipelines being made"
        );
    } else {
        SHORT[0].fetch_add(1, Ordering::Relaxed);
        SHORT[1].fetch_add(took.as_millis() as u64, Ordering::Relaxed);
    }
    *episode = None;
}

fn tell_episode() {
    const EVERY: Duration = Duration::from_secs(30);
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = episode.as_mut() else { return };
    if e.told.unwrap_or(e.began).elapsed() < EVERY {
        return;
    }
    e.told = Some(Instant::now());
    let workers = WORKERS.load(Ordering::Relaxed);
    let busy = BUSY.load(Ordering::Relaxed);
    tracing::debug!(
        s = e.began.elapsed().as_secs(),
        first_frame = e.frame,
        frames_begun_meanwhile = crate::submission::frame::current().saturating_sub(e.frame),
        pipelines_made_meanwhile = made_so_far().saturating_sub(e.made),
        made_by_title_threads = MADE_HERE.load(Ordering::Relaxed).saturating_sub(e.here),
        waits_ended = e.waits,
        title_threads_waiting = IN_WAIT.load(Ordering::Relaxed),
        title_threads_making = HERE_NOW.load(Ordering::Relaxed),
        workers_making = busy,
        workers_idle = workers.saturating_sub(busy),
        being_made = waiting(),
        "pipelines: title threads are waiting for pipelines being made (every 30 s while it lasts)"
    );
}

fn feeder() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("coroq-watchdog-feed".into()).spawn(|| {
            let mut fed = false;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if !recovering_preloads() && HERE_STARTS.has_long_compile(Instant::now()) {
                    super::driver_cache::long_wait();
                }
                let at = HEARTBEAT.load(Ordering::Relaxed);
                let pipelines = WAITING.load(Ordering::Relaxed) != 0
                    || IN_WAIT.load(Ordering::Relaxed) != 0
                    || AT_PHASES.load(Ordering::Relaxed)
                    || super::driver_cache::is_probing()
                    || feeds_always();
                if at != 0 && (pipelines || crate::diag::stall::feeds_title_watchdog()) {
                    unsafe { (*(at as *const AtomicU64)).fetch_add(1, Ordering::Relaxed) };
                    FEEDS.fetch_add(1, Ordering::Relaxed);
                    if pipelines && !fed {
                        fed = true;
                        if feeds_always() {
                            tracing::info!("title's watchdog: fed for the whole run (GPU-based validation is on)");
                        } else {
                            tracing::info!("title's watchdog: fed while pipelines are being made");
                        }
                    }
                }
                end_episode();
                tell_episode();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "title's watchdog: no thread to feed it");
        }
    });
}

static FEEDS: AtomicU64 = AtomicU64::new(0);

const LASTING_BANK: Duration = Duration::from_secs(8);

fn bump(p: &Arc<Pending>) {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(p.queue_state.load(Ordering::Relaxed), NOTED_SLOW | REQUESTED) {
        p.queue_state.store(REQUESTED, Ordering::Relaxed);
        queue.requested.push_front(p.clone());
    }
}

fn claim(p: &Pending) -> Option<pressure::Permit<'static>> {
    let asked = p.made_for();
    let limit = pressure::limit_for(asked);
    let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let state = p.queue_state.load(Ordering::Relaxed);
    if p.scheduled() || !(QUEUED..=REQUESTED).contains(&state) {
        return None;
    }
    let (_, permit) = pressure::take_for(asked, limit, || {
        p.queue_state.store(MAKING, Ordering::Relaxed);
        Some(())
    })
    .ok()??;
    Some(permit)
}

#[derive(Default)]
struct CompileStarts(Mutex<Vec<Instant>>);

impl CompileStarts {
    fn begin(&self, start: Instant) -> impl Drop + '_ {
        struct Active<'a> {
            starts: &'a Mutex<Vec<Instant>>,
            start: Instant,
        }
        impl Drop for Active<'_> {
            fn drop(&mut self) {
                let mut starts = self.starts.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(index) = starts.iter().position(|&start| start == self.start) {
                    starts.swap_remove(index);
                }
            }
        }
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(start);
        Active { starts: &self.0, start }
    }

    fn has_long_compile(&self, now: Instant) -> bool {
        self.0.try_lock().is_ok_and(|starts| {
            starts.iter().any(|&start| now.saturating_duration_since(start) >= Duration::from_secs(1))
        })
    }
}

static HERE_STARTS: CompileStarts = CompileStarts(Mutex::new(Vec::new()));

pub(super) fn recovering_preloads() -> bool {
    !background::phases_were_built()
}

pub(super) fn under_memory_floor() -> bool {
    let seen = recovering().then(memory_now);
    memory_floor(seen) || (small_pc() && seen.is_some_and(|s| s.available_mb < workers::FLOOR_LOW_MB))
}

static PREPARING: AtomicBool = AtomicBool::new(false);

pub(super) fn for_preparation() {
    PREPARING.store(true, Ordering::Relaxed);
}

pub(super) fn preparing() -> bool {
    PREPARING.load(Ordering::Relaxed)
}

fn small_pc() -> bool {
    static SMALL: OnceLock<bool> = OnceLock::new();
    !preparing()
        && *SMALL.get_or_init(|| (1..=SMALL_PC_MB).contains(&workers_total_mb()) && workers::small_pc_on())
}

pub(super) fn ram_weight() -> u64 {
    workers::ram_weight(small_pc())
}

fn worker_budget(caps: &crate::memory::commit::Caps, kept_mb: u64, available_mb: u64) -> (usize, u64) {
    caps.worker_bound_over(kept_mb, workers::least_budget_mb(small_pc(), recovering_preloads(), available_mb))
}

static HEADROOM: headroom::Headroom = headroom::Headroom::new();

fn memory_now() -> headroom::Sample {
    HEADROOM.sample(Instant::now(), ram_weight(), || {
        let margin_mb = crate::memory::commit::room_now().margin_mb;
        (workers_available_mb().unwrap_or(u64::MAX >> 20), margin_mb)
    })
}

pub(super) fn recovery_on() -> bool {
    workers::recovery_on()
}

fn recovering() -> bool {
    recovery_on() && recovering_preloads()
}

pub(super) fn memory_freed() {
    if recovering() {
        HEADROOM.freed();
    }
}

pub(super) fn ram_short() -> bool {
    let seen = memory_now();
    seen.ram_is_tighter() && seen.available_mb < workers::FLOOR_RESUME_MB
}

const WORLD_WAIT_S: u64 = 4;

fn world_wait_limit(p: &Pending, startup: bool) -> Option<Duration> {
    static SECONDS: OnceLock<u64> = OnceLock::new();
    let seconds = *SECONDS.get_or_init(|| {
        let n = std::env::var("COROQ_PIPELINE_WORLD_WAIT_S").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(WORLD_WAIT_S);
        tracing::info!(
            s = n,
            "pipelines: world waits for pipelines outside the culling chain bounded to s seconds, 0: no bound \
             (COROQ_PIPELINE_WORLD_WAIT_S)"
        );
        n
    });
    if seconds == 0 || startup || p.waits_at_first_draw() {
        return None;
    }
    Some(if p.lasting() { Duration::from_secs(seconds) * 5 / 2 } else { Duration::from_secs(seconds) })
}

const BAKE_WAIT: Duration = Duration::from_secs(3);
const BAKE_RESPITE: Duration = Duration::from_secs(30);

static BAKES_MADE_UNDER_PRESSURE: AtomicU64 = AtomicU64::new(0);
static BAKE_WAIT_RAN_OUT: Mutex<Option<Instant>> = Mutex::new(None);

#[cold]
#[inline(never)]
fn bake_under_pressure(p: &Arc<Pending>) {
    if p.bakes() && pressure::expired() {
        bake_now(p);
    }
}

#[cold]
#[inline(never)]
fn bake_now(p: &Arc<Pending>) {
    let began = Instant::now();
    let waits = BAKE_WAIT_RAN_OUT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_none_or(|at| at.elapsed() >= BAKE_RESPITE);
    let wait = if waits { BAKE_WAIT } else { Duration::ZERO };
    loop {
        if p.finished() || !pressure::bake_room() {
            return;
        }
        if claim(p).is_some_and(|_permit| make_here(p)) {
            let n = BAKES_MADE_UNDER_PRESSURE.fetch_add(1, Ordering::Relaxed) + 1;
            if n <= 8 || n.is_power_of_two() {
                tracing::info!(
                    n,
                    ms = began.elapsed().as_millis() as u64,
                    shaders = ?p.shaders,
                    "pipeline: a one-time bake made while the compiles wait for memory (its draw would have been let go)"
                );
            }
            return;
        }
        if began.elapsed() >= wait {
            if waits {
                *BAKE_WAIT_RAN_OUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                tracing::info!(
                    shaders = ?p.shaders,
                    "pipeline: a one-time bake found no compile free for {} s while the compiles wait for memory; its \
                     draw is let go, and the next {} s try bakes once without waiting",
                    BAKE_WAIT.as_secs(),
                    BAKE_RESPITE.as_secs()
                );
            }
            return;
        }
        let (lock, done) = &DONE;
        let held = lock.lock().unwrap_or_else(|e| e.into_inner());
        drop(done.wait_timeout(held, Duration::from_millis(50)).unwrap_or_else(|e| e.into_inner()));
    }
}

fn make_here(p: &Arc<Pending>) -> bool {
    let _made_for = pressure::MadeFor::begin(p.made_for());
    HERE_NOW.fetch_add(1, Ordering::Relaxed);
    let began = Instant::now();
    let active = super::driver_cache::adaptive().then(|| HERE_STARTS.begin(began));
    let made = p.make();
    drop(active);
    HERE_NOW.fetch_sub(1, Ordering::Relaxed);
    if !made {
        put_back(p, false);
        return false;
    }
    zones::made_here(began.elapsed());
    drawn::made_here(p, began.elapsed());
    MADE_HERE.fetch_add(1, Ordering::Relaxed);
    start_made(p, began.elapsed());
    finished();
    true
}

static MADE_HERE: AtomicU64 = AtomicU64::new(0);
static HERE_NOW: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicU64 = AtomicU64::new(0);
static WORKERS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn making_now() -> u64 {
    BUSY.load(Ordering::Relaxed) + HERE_NOW.load(Ordering::Relaxed)
}

pub(crate) fn waited_for() -> u64 {
    busy::waited_for(WAITING.load(Ordering::Relaxed), IN_WAIT.load(Ordering::Relaxed))
}

static CLASS_NS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static CLASS_N: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn busy_line() {
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let since = *said.get_or_insert_with(Instant::now);
    let over = since.elapsed();
    if over < Duration::from_secs(30) || CLASS_N.iter().all(|n| n.load(Ordering::Relaxed) == 0) {
        return;
    }
    *said = Some(Instant::now());
    drop(said);
    let by_class = std::array::from_fn(|i| {
        (Duration::from_nanos(CLASS_NS[i].swap(0, Ordering::Relaxed)), CLASS_N[i].swap(0, Ordering::Relaxed))
    });
    let background_left = {
        let queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let others = queue.ahead.iter().filter(|p| p.queue_state.load(Ordering::Relaxed) == AHEAD).count();
        let slow = queue.ahead_slow.values().filter(|p| p.queue_state.load(Ordering::Relaxed) == AHEAD).count();
        let behind = queue.behind.iter().filter(|p| p.queue_state.load(Ordering::Relaxed) == AHEAD).count();
        (others + slow + behind + queue.left_later()) as u64
    };
    let report = busy::Report {
        over,
        workers: WORKERS.load(Ordering::Relaxed),
        by_class,
        waited_for: WAITING.load(Ordering::Relaxed),
        background_left,
        title_waits: IN_WAIT.load(Ordering::Relaxed),
    };
    tracing::info!("{}{}", busy::text(&report), placement::said());
}

static STOPPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn stop_making(limit: Duration) -> (u64, u64) {
    STOPPING.store(true, Ordering::Release);
    {
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        AVAILABLE.notify_all();
    }
    let began = Instant::now();
    while making_now() > 0 && began.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(10));
    }
    (making_now(), began.elapsed().as_millis() as u64)
}

const LASTING_FRAME: Duration = Duration::from_secs(4);

fn wait_lasting(p: &Arc<Pending>, frame: u64) {
    let _zone = coroq_telemetry::zone!("pipeline: wait past the frame's budget");
    struct Spent {
        frame: u64,
        frame_spent: Duration,
        bank: Option<(Duration, Instant)>,
    }
    static SPENT: Mutex<Spent> = Mutex::new(Spent {
        frame: u64::MAX,
        frame_spent: Duration::ZERO,
        bank: None,
    });
    let left = {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.frame != frame {
            (spent.frame, spent.frame_spent) = (frame, Duration::ZERO);
        }
        let now = Instant::now();
        let (banked, at) = spent.bank.unwrap_or((LASTING_BANK, now));
        let room = (banked + now.duration_since(at) / 4).min(LASTING_BANK);
        spent.bank = Some((room, now));
        let left = LASTING_FRAME.saturating_sub(spent.frame_spent).min(room);
        spent.frame_spent += left;
        if let Some((banked, _)) = spent.bank.as_mut() {
            *banked = banked.saturating_sub(left);
        }
        left
    };
    if left.is_zero() {
        return;
    }
    let started = Instant::now();
    if p.computes() || !claim(p).is_some_and(|_permit| make_here(p)) {
        bump(p);
        until_made(p, left);
    }
    let waited = started.elapsed().min(left);
    {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.frame == frame {
            spent.frame_spent = spent.frame_spent.saturating_sub(left - waited);
        }
        if let Some((banked, _)) = spent.bank.as_mut() {
            *banked = (*banked + (left - waited)).min(LASTING_BANK);
        }
    }
    let kept = p.finished();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        tracing::debug!(
            frame,
            ms = waited.as_millis() as u64,
            kept,
            "pipeline: a draw or dispatch whose loss would last waited for it past the frame's budget (the first)"
        );
    });
    KEPT[usize::from(!kept)].fetch_add(1, Ordering::Relaxed);
    KEPT_MS.fetch_add(waited.as_millis() as u64, Ordering::Relaxed);
}

static KEPT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static KEPT_MS: AtomicU64 = AtomicU64::new(0);

fn until_made(p: &Pending, left: Duration) {
    let started = Instant::now();
    let _waiting = boost::Waiting::begin(p);
    let (lock, done) = &DONE;
    let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
    while !p.finished() {
        let rest = left.saturating_sub(started.elapsed());
        if rest.is_zero() {
            break;
        }
        drop(held);
        boost_pipeline_owner(p);
        held = lock.lock().unwrap_or_else(|e| e.into_inner());
        if p.finished() {
            break;
        }
        held = done.wait_timeout(held, rest.min(Duration::from_secs(1))).unwrap_or_else(|e| e.into_inner()).0;
    }
}

pub(super) fn quad_key(key: &str) -> String {
    blake3::hash(format!("{key} quad mask").as_bytes()).to_hex()[..32].to_owned()
}

static SHARED: Mutex<Option<HashMap<String, Arc<Pending>>>> = Mutex::new(None);

pub(crate) fn shared_count() -> Option<usize> {
    Some(SHARED.try_lock().ok()?.as_ref().map_or(0, HashMap::len))
}

static LIVE: Mutex<Option<HashMap<String, Arc<Pending>>>> = Mutex::new(None);

pub(crate) fn shared(p: Pending) -> Arc<Pending> {
    share_pending(p).0
}

fn share_pending(p: Pending) -> (Arc<Pending>, bool) {
    let live = p.live;
    let map = if live { &LIVE } else { &SHARED };
    let mut shared = map.lock().unwrap_or_else(|e| e.into_inner());
    let mut new = None;
    let p = shared
        .get_or_insert_with(HashMap::new)
        .entry(p.key.clone())
        .or_insert_with(|| {
            let p = Arc::new(p);
            new = Some(p.clone());
            p
        })
        .clone();
    drop(shared);
    let inserted = new.is_some();
    if inserted {
        coroq_base::binds::named_by(tell_name);
    }
    if let Some(new) = new
        && !live
    {
        ahead::note(&new);
    }
    (p, inserted)
}

fn tell_name(pipeline: usize, out: &mut dyn std::fmt::Write) -> std::fmt::Result {
    use windows::core::Interface;

    let of = |made: &HostPipeline| made.pso.as_raw() as usize == pipeline;
    for map in [&SHARED, &LIVE] {
        let held = match map.try_lock() {
            Ok(held) => held,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return out.write_str("not named: the list of pipelines is in use"),
        };
        for pending in held.iter().flat_map(HashMap::values) {
            let made = pending.made.get().and_then(Option::as_ref);
            let retried = pending.retried.get().map(|made| &**made);
            let title_s = pending.titles.get().and_then(Option::as_deref);
            if let Some(made) = [made, retried, title_s].into_iter().flatten().find(|&made| of(made)) {
                return write!(out, "the game's {}, {}", pending.key, made.name);
            }
        }
    }
    out.write_str("none of the game's as it made them: another form of one, or one of the engine's own")
}

pub(super) fn live_form(base: &Pending, shaders: Vec<Arc<Shader>>, out: u8) -> Arc<Pending> {
    let mut p = Pending::new(shaders, base.graphics.clone());
    p.key = blake3::hash(format!("{} screen effects {out:x}", base.key).as_bytes()).to_hex()[..32]
        .to_owned();
    p.family = 0;
    p.live = true;
    shared(p)
}

fn queue(p: &Arc<Pending>) {
    if p.warmed.load(Ordering::Relaxed) && !p.world.load(Ordering::Relaxed) {
        return;
    }
    if super::skipped_shader(&p.shaders).is_none() && !p.shaders.is_empty() && !needed::later(p) {
        start(p, QUEUED);
    }
}

pub(crate) fn created(p: Pending) -> Arc<Pending> {
    if super::prepare::recording_only() {
        CREATED[usize::from(p.computes())].fetch_add(1, Ordering::Relaxed);
        return shared(p);
    }
    static LISTED: std::sync::Once = std::sync::Once::new();
    LISTED.call_once(|| {
        if std::env::var_os("COROQ_PIPELINE_PRECOMPILE").is_some_and(|v| v == "0") {
            tracing::info!("pipelines: menu warm-up disabled by COROQ_PIPELINE_PRECOMPILE");
            LISTED_QUEUED.store(true, Ordering::Relaxed);
            drawn::queue_after_hold();
            progress();
        } else {
            listed();
        }
    });
    CREATED[usize::from(p.computes())].fetch_add(1, Ordering::Relaxed);
    let p = shared(p);
    if zones::route(&p) {
        return p;
    }
    needed::created(&p);
    if p.computes() || !zones::trained() {
        slow::first(&p);
    }
    if drawn::claim_for_later(&p) {
        return p;
    }
    let world = !p.computes()
        && p.base.is_none()
        && p.asked.load(Ordering::Relaxed) == u64::MAX
        && world_load::admits(|| super::offline::warm(&p.key))
        && p.asked.compare_exchange(u64::MAX, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok();
    if world {
        p.world.store(true, Ordering::Relaxed);
        if !(world_load::behind() && background::takes_behind(&p)) {
            queue(&p);
        }
        return p;
    }
    if !p.warmed.load(Ordering::Relaxed) && (!launcher_ready() || !warm_skip::skips(&p)) {
        if deferred::leaves(&p) {
            return p;
        }
        queue(&p);
    }
    if background::phases_were_built() && quad_prewarm::for_created(&p) {
        let quad = shared(Pending::quad_of(&p));
        if !launcher_ready() || !warm_skip::skips(&quad) {
            queue(&quad);
        }
    }
    p
}

pub(super) fn drawn_here(key: &str) -> bool {
    drawn::drawn_here(key)
}

mod dispatched {
    use std::collections::HashSet;
    use std::sync::Mutex;

    use super::Pending;

    struct Noted {
        keys: HashSet<String>,
        file: super::first_drawn::Lines,
    }

    static NOTED: Mutex<Option<Noted>> = Mutex::new(None);

    pub(super) fn earlier() -> &'static HashSet<String> {
        static EARLIER: std::sync::OnceLock<HashSet<String>> = std::sync::OnceLock::new();
        EARLIER.get_or_init(|| {
            let mut keys = HashSet::new();
            let Some(dir) = super::super::blobs::dir() else { return keys };
            let mut folders = vec![dir.to_path_buf()];
            if let Some(Ok(entries)) = dir.parent().map(std::fs::read_dir) {
                folders.extend(entries.flatten().map(|e| e.path()).filter(|p| p != dir));
            }
            for folder in folders {
                if let Ok(text) = crate::pipeline::read_key_file(folder.join("dispatched-keys.txt")) {
                    keys.extend(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned));
                }
            }
            keys
        })
    }

    pub(super) fn note(p: &Pending) {
        if !p.computes() {
            return;
        }
        let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
        let noted = noted.get_or_insert_with(|| {
            let path = super::super::blobs::dir().map(|d| d.join("dispatched-keys.txt"));
            let keys = path
                .as_ref()
                .and_then(|p| crate::pipeline::read_key_file(p).ok())
                .map(|text| text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect())
                .unwrap_or_default();
            Noted { keys, file: super::first_drawn::Lines::of(path) }
        });
        if noted.keys.insert(p.key.clone()) {
            noted.file.add(&p.key);
        }
    }
}

mod deferred {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, OnceLock};

    use super::Pending;

    fn on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| {
            let on = std::env::var_os("COROQ_PIPELINE_MANIFEST_HOLD").is_none_or(|v| v != "0");
            tracing::info!(
                on,
                "pipelines: the graphics pipelines the manifest does not mark, and the compute ones no run dispatched \
                 when it says which, are left to the launcher's preparation after the game: the menu's hold and the \
                 render phases wait for the marked ones (COROQ_PIPELINE_MANIFEST_HOLD, =0 off)"
            );
            on
        })
    }

    static LEFT: AtomicU64 = AtomicU64::new(0);

    pub(super) fn leaves_compute(p: &Pending) -> bool {
        if !on() || !p.computes() || super::zones::opening_compute(p) {
            return false;
        }
        let Some(known) = super::super::manifest::play::in_play() else { return false };
        known.dispatch_known && !known.drawn_set.contains(&p.key) && !super::dispatched::earlier().contains(&p.key)
    }

    pub(super) fn leaves(p: &Arc<Pending>) -> bool {
        if !on() || p.base.is_some() {
            return false;
        }
        if p.queue_state.load(Ordering::Relaxed) != super::NOT_QUEUED {
            return true;
        }
        let Some(known) = super::super::manifest::play::in_play() else { return false };
        if p.computes() {
            if !leaves_compute(p) {
                return false;
            }
            if p.warmed.load(Ordering::Relaxed) || super::background::takes(p) {
                return true;
            }
        } else if known.drawn_set.contains(&p.key) || known.quads.contains(&p.key) {
            return false;
        }
        let n = LEFT.fetch_add(1, Ordering::Relaxed) + 1;
        if n == 1 || n.is_multiple_of(10_000) {
            tracing::info!(left = n, "pipelines: graphics pipelines the manifest does not mark, left to the launcher's preparation");
        }
        true
    }
}

fn start_set(p: &Pending) -> bool {
    if p.computes() {
        return !deferred::leaves_compute(p);
    }
    static QUADS: OnceLock<HashSet<String>> = OnceLock::new();
    let key = p.base.as_ref().map_or(&p.key, |b| &b.key);
    drawn::knows(key) || QUADS.get_or_init(quads_known).contains(key)
}

mod background {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    use super::{AVAILABLE, Pending, QUEUE};

    static QUEUED: AtomicU64 = AtomicU64::new(0);
    static QUEUED_SLOW: AtomicU64 = AtomicU64::new(0);

    pub(super) fn takes(p: &Arc<Pending>) -> bool {
        if !super::workers() || p.shaders.is_empty() || super::super::skipped_shader(&p.shaders).is_some() {
            return false;
        }
        if super::needed::later(p) {
            return true;
        }
        let noted = super::slow::noted_ms(&p.key);
        let queued = {
            let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            match noted {
                Some(ms) => queue.push_ahead_slow(p, ms),
                None => queue.push_ahead(p),
            }
        };
        if queued {
            AVAILABLE.notify_one();
            let (count, what) = if noted.is_some() {
                (&QUEUED_SLOW, "slow, at the head of the background")
            } else {
                (&QUEUED, "made in the background")
            };
            let n = count.fetch_add(1, Ordering::Relaxed) + 1;
            if n == 1 || n.is_multiple_of(500) {
                tracing::info!(queued = n, "pipelines: compute pipelines no run dispatched, {what}");
            }
        }
        true
    }

    pub(super) fn takes_behind(p: &Arc<Pending>) -> bool {
        if p.shaders.is_empty() || super::super::skipped_shader(&p.shaders).is_some() || !super::workers() {
            return false;
        }
        if QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push_behind(p) {
            AVAILABLE.notify_one();
        }
        true
    }

    const FEW_PROCESSORS: usize = 12;

    pub(super) fn behind_at_once() -> usize {
        if super::drawn::in_hold() {
            return in_hold_limit(super::allowed_workers());
        }
        behind_limit(
            super::ahead::at_once(),
            super::logical() <= FEW_PROCESSORS,
            crate::diag::capture::world_shown(),
            crate::platform::compat::active(),
        )
    }

    pub(super) fn in_hold_limit(workers: usize) -> usize {
        (workers * 3 / 4).max(1)
    }

    pub(super) fn behind_limit(quarter: usize, few_processors: bool, world_shown: bool, compat: bool) -> usize {
        if few_processors && !world_shown {
            0
        } else if compat {
            quarter.min(2)
        } else {
            quarter
        }
    }

    static PHASES_BUILT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    pub(super) fn phases_built() {
        PHASES_BUILT.store(true, Ordering::Relaxed);
        AVAILABLE.notify_all();
    }

    pub(super) fn phases_were_built() -> bool {
        PHASES_BUILT.load(Ordering::Relaxed)
    }

    pub(super) fn at_once() -> usize {
        let quarter = super::ahead::at_once();
        limit(
            quarter,
            phases_were_built(),
            crate::platform::compat::active(),
            || {
                let workers = super::allowed_workers();
                let free_gb = usize::try_from(available_mb() / 1024).unwrap_or(0);
                free_gb
                    .saturating_sub(4)
                    .clamp(1, workers.max(1))
                    .max(quarter)
            },
        )
    }

    fn limit(
        quarter: usize,
        in_world: bool,
        compat: bool,
        by_memory: impl FnOnce() -> usize,
    ) -> usize {
        if !in_world {
            quarter
        } else if compat {
            quarter.min(2)
        } else {
            by_memory()
        }
    }

    fn available_mb() -> u64 {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return 0;
        }
        m.ullAvailPhys >> 20
    }
}

pub(super) fn undispatched_hold_ms() -> u64 {
    slow::undispatched_hold_ms()
}

fn quads_known() -> HashSet<String> {
    let mut quads = super::created::quads();
    if let Some(shipped) = super::manifest::play::in_play() {
        quads.extend(shipped.quads.iter().cloned());
    }
    quads
}

fn launcher_ready() -> bool {
    static READY: OnceLock<bool> = OnceLock::new();
    *READY.get_or_init(super::offline::complete)
}

fn listed() {
    if !launcher_ready() {
        skip::ready();
        HOLD.store(true, Ordering::Relaxed);
        HELD.store(true, Ordering::Relaxed);
        crate::presentation::splash::open();
        warm_skip::hold_began();
    }
    let spawned = std::thread::Builder::new().name("coroq-pipelines-listed".into()).spawn(|| {
        let began = Instant::now();
        let list = super::created::list();
        let containers = super::created::containers();
        let quads = quads_known();
        let (keys, target_sets) = super::created::keys_and_variant_targets(&list, &quads);
        quad_prewarm::set_targets(&target_sets);
        let [mut queued, mut variants, mut without_shader, mut skipped, mut left] = [0u64; 5];
        let mut resolution = super::created::Resolution::default();
        let mut pending = [0u64; 2];
        let mut register = |p| {
            let (p, inserted) = share_pending(p);
            pending[usize::from(inserted)] += 1;
            p
        };
        let compiled = super::blobs::MADE.load(Ordering::Relaxed);
        let loaded = super::blobs::LOADED.load(Ordering::Relaxed);
        let walk = Instant::now();
        for (listed, key) in list.iter().zip(keys) {
            let Some(shaders) = listed.shaders(&containers, &mut resolution) else {
                without_shader += 1;
                continue;
            };
            let graphics = listed.graphics();
            let variant = quads.contains(&key)
                && graphics.as_ref().is_some_and(|g| target_sets.contains(&g.target_set()));
            let p = register(Pending::of_list(listed, key, shaders, graphics));
            if zones::route(&p) {
                continue;
            }
            if p.computes() || !zones::trained() {
                slow::first(&p);
            }
            if drawn::claim_for_later(&p) {
                continue;
            }
            if warm_skip::skips(&p) {
                skipped += 1;
            } else if deferred::leaves(&p) {
                left += 1;
                continue;
            } else {
                queue(&p);
                queued += 1;
            }
            if variant {
                let quad = register(Pending::quad_of(&p));
                if !warm_skip::skips(&quad) { queue(&quad); }
                variants += 1;
            }
        }
        let walked = walk.elapsed();
        let elapsed = began.elapsed();
        tracing::info!(
            listed = list.len(),
            queued,
            quad_mask_variants = variants,
            their_target_sets = target_sets.len(),
            without_a_stored_shader = without_shader,
            graphics_with_a_blob_not_queued = skipped,
            left_to_the_preparation = left,
            pending_created = pending[1],
            pending_reused = pending[0],
            compiled_during_walk = super::blobs::MADE.load(Ordering::Relaxed) - compiled,
            loaded_during_walk = super::blobs::LOADED.load(Ordering::Relaxed) - loaded,
            ms = elapsed.as_millis() as u64,
            "pipelines: those of the title's creations in earlier runs are queued (the graphics ones whose blob serves this host and translation are made at their first draw)"
        );
        resolution.report("listed", walked);
        let _ = LISTING.set([list.len() as u64, queued, variants, skipped, left, without_shader]);
        let held = HOLD.load(Ordering::SeqCst);
        LISTED_QUEUED.store(true, Ordering::SeqCst);
        if !held {
            drawn::queue_after_hold();
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pipelines: no thread to queue the listed ones");
        LISTED_QUEUED.store(true, Ordering::Relaxed);
    }
    progress();
}

static LISTED_QUEUED: AtomicBool = AtomicBool::new(false);

static HOLD: AtomicBool = AtomicBool::new(false);

static HELD: AtomicBool = AtomicBool::new(false);

pub(crate) fn held_once() -> bool {
    HELD.load(Ordering::Relaxed)
}

pub(crate) fn launch_prepared() -> bool {
    LISTED_QUEUED.load(Ordering::Relaxed)
        && !HOLD.load(Ordering::Relaxed)
        && drawn::queued()
        && WAITING.load(Ordering::Relaxed) == 0
}

pub(super) mod menu;

pub fn holding_input() -> bool {
    menu::blocked(false)
}

const HOLD_EMPTY: Duration = Duration::from_secs(3);

static AT_PHASES: AtomicBool = AtomicBool::new(false);

static PHASES_HOOKED: AtomicBool = AtomicBool::new(false);

pub(crate) fn render_phases_ready() -> bool {
    !PHASES_HOOKED.load(Ordering::Relaxed) || background::phases_were_built()
}

static WARM: std::sync::Once = std::sync::Once::new();

pub(crate) fn driver_cache_step() -> super::driver_cache::WarmStep {
    use super::driver_cache::{WarmStep, is_probing, may_open_slowly};
    if WARM.is_completed() || !PHASES_HOOKED.load(Ordering::Relaxed) || !may_open_slowly() {
        WarmStep::Over
    } else if is_probing() {
        WarmStep::Running
    } else {
        WarmStep::Due
    }
}

pub fn wait_until_all_made() {
    let began = Instant::now();
    listed_ahead::feed();
    let waiting = WAITING.load(Ordering::Relaxed);
    feeder();
    AT_PHASES.store(true, Ordering::Relaxed);
    let of_the_lists = drawn::keep_now(lists::waits_for_its_parent);
    let within = phases_leave::within_s();
    let mut pace = phases_leave::Pace::new();
    let mut left_to_the_load = 0;
    let mut known = known_first::Wait::begin();
    while (known.for_the_list()
        || WAITING.load(Ordering::Relaxed) > 0
        || listed_ahead::feeding()
        || drawn::still_made())
        && !pressure::background_expired()
        && !needed::leave_the_rest()
    {
        if let Some(within) = within {
            let left = WAITING.load(Ordering::Relaxed);
            let must_wait = listed_ahead::feeding() || drawn::still_made() || one_must_be_waited_for();
            if pace.may_end(must_wait, began.elapsed(), FINISHED.load(Ordering::Relaxed), left, within) {
                left_to_the_load = left;
                break;
            }
        }
        if known.may_leave_the_known() {
            left_to_the_load = WAITING.load(Ordering::Relaxed);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if left_to_the_load > 0 {
        phases_leave::left_to_the_load(left_to_the_load);
        if WAITING.load(Ordering::Relaxed) == 0 {
            phases_leave::all_made();
        }
    }
    known.ended(left_to_the_load);
    if super::driver_cache::adaptive() {
        WARM.call_once(|| super::driver_cache::warm_at_startup(crate::submission::indirect::warm_clamp));
    }
    let _ = crate::submission::indirect::warm_clamp();
    crate::submission::indirect::bins::warm();
    lists::before_the_world(of_the_lists, began.elapsed());
    AT_PHASES.store(false, Ordering::Relaxed);
    background::phases_built();
    world_load::phases_built();
    tracing::info!(
        queued_at_its_start = waiting,
        ms = began.elapsed().as_millis() as u64,
        remaining = WAITING.load(Ordering::Relaxed),
        left_to_the_load,
        "pipelines: render phase wait ended"
    );
}

static SLOW_NOW: AtomicU64 = AtomicU64::new(0);

fn one_must_be_waited_for() -> bool {
    SLOW_NOW.load(Ordering::Relaxed) != 0 || QUEUE.lock().unwrap_or_else(|e| e.into_inner()).holds_one_asked_or_slow()
}

static FINISHED: AtomicU64 = AtomicU64::new(0);

static LISTING: OnceLock<[u64; 6]> = OnceLock::new();

pub(super) fn bench_fields() -> String {
    let b = super::blobs::bench_counts();
    let w = boost::waits_since_start();
    let mut text = format!(
        "\"made\":{},\"made_by_title_threads\":{},\"queued\":{},\"making\":{},\"loaded\":{:?},\"compiled\":{:?},\"no_blob\":{},\"damaged\":{},\"title_waits\":{},\"title_wait_us\":{},\"title_wait_max_us\":{}",
        FINISHED.load(Ordering::Relaxed),
        MADE_HERE.load(Ordering::Relaxed),
        WAITING.load(Ordering::Relaxed),
        making_now(),
        b.loaded,
        b.compiled,
        b.absent,
        b.damaged,
        w[0],
        w[1],
        w[2]
    );
    if let Some([listed, queued, variants, with_blob, left, without_shader]) = LISTING.get().copied() {
        text.push_str(&format!(
            ",\"cache_listed\":{listed},\"cache_queued\":{queued},\"cache_quad_variants\":{variants},\"cache_with_blob\":{with_blob},\"cache_left_to_preparation\":{left},\"cache_without_shader\":{without_shader}"
        ));
    }
    text
}

static FIRST_QUEUED: OnceLock<Instant> = OnceLock::new();

static START_SEEN: Mutex<super::time_left::TimeLeft> = Mutex::new(super::time_left::TimeLeft::new());

fn start_made(p: &Pending, took: Duration) {
    let cost = slow::noted_ms(&p.key).map_or(0, |ms| u32::try_from(ms).unwrap_or(u32::MAX));
    let ms = u64::try_from(took.as_millis()).unwrap_or(u64::MAX);
    START_SEEN.lock().unwrap_or_else(|e| e.into_inner()).made(cost, ms);
}

pub(crate) fn start_time_left() -> Option<Duration> {
    static LAST: Mutex<Option<(Instant, Option<Duration>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, left)) = *last
        && at.elapsed() < Duration::from_secs(1)
    {
        return left;
    }
    let Some(began) = FIRST_QUEUED.get() else {
        *last = Some((Instant::now(), None));
        return None;
    };
    let (costed_ms, costed) = {
        let queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        queue
            .slow
            .iter()
            .filter(|(_, p)| matches!(p.queue_state.load(Ordering::Relaxed), NOTED_SLOW | REQUESTED))
            .fold((0u64, 0usize), |(ms, n), ((std::cmp::Reverse(cost), _), _)| (ms + cost, n + 1))
    };
    let waiting = usize::try_from(WAITING.load(Ordering::Relaxed)).unwrap_or(usize::MAX);
    let work = super::time_left::Work { costed_ms, costed, others: waiting.saturating_sub(costed) };
    let left = START_SEEN.lock().unwrap_or_else(|e| e.into_inner()).left(began.elapsed().as_secs_f64(), work, allowed_workers());
    *last = Some((Instant::now(), left));
    left
}

pub(super) fn splash_counts() -> (u64, u64) {
    let made = FINISHED.load(Ordering::Relaxed);
    (made, made + WAITING.load(Ordering::Relaxed))
}

fn finished() {
    FINISHED.fetch_add(1, Ordering::Relaxed);
    if WAITING.fetch_sub(1, Ordering::Relaxed) == 1 {
        phases_leave::all_made();
        say_drained();
    }
}

fn progress() {
    let spawned = std::thread::Builder::new().name("coroq-pipelines-progress".into()).spawn(|| {
        let mut batch_from = FINISHED.load(Ordering::Relaxed);
        let mut empty_since: Option<Instant> = None;
        let mut monitor = zones::Monitor::default();
        loop {
            if zones::observing() {
                for _ in 0..5 {
                    std::thread::sleep(Duration::from_millis(50));
                    monitor.tick();
                }
            } else {
                std::thread::sleep(Duration::from_millis(250));
            }
            if HOLD.load(Ordering::Relaxed)
                && (skip::asked() || (WAITING.load(Ordering::Relaxed) != 0 && pressure::background_expired()))
                && HOLD.swap(false, Ordering::SeqCst)
            {
                let made = FINISHED.load(Ordering::Relaxed).saturating_sub(batch_from);
                tracing::info!(
                    made,
                    left = WAITING.load(Ordering::Relaxed),
                    memory = pressure::background_expired(),
                    "pipelines: input resumed with work still queued"
                );
                warm_skip::hold_ended(made);
                drawn::queue_after_hold();
            }
            if WAITING.load(Ordering::Relaxed) != 0 {
                empty_since = None;
                continue;
            }
            let since = *empty_since.get_or_insert_with(Instant::now);
            if HOLD.load(Ordering::Relaxed) && LISTED_QUEUED.load(Ordering::Relaxed) {
                if since.elapsed() >= HOLD_EMPTY {
                    if HOLD.swap(false, Ordering::SeqCst) {
                        let made = FINISHED.load(Ordering::Relaxed).saturating_sub(batch_from);
                        tracing::info!(made, "pipelines: every queued one is made, the title gets its input");
                        warm_skip::hold_ended(made);
                        drawn::queue_after_hold();
                    }
                } else {
                    drawn::start_in_hold();
                }
            }
            if !HOLD.load(Ordering::Relaxed) {
                batch_from = FINISHED.load(Ordering::Relaxed);
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pipelines: no thread for their progress, the title is not held at its menu");
        HOLD.store(false, Ordering::Relaxed);
    }
}

static CREATED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(super) fn created_counts() -> (u64, u64) {
    (CREATED[0].load(Ordering::Relaxed), CREATED[1].load(Ordering::Relaxed))
}

fn wait(p: &Arc<Pending>, frame: u64) {
    let _zone = coroq_telemetry::zone!("pipeline: wait in the frame's budget");
    static SPENT: Mutex<Budget> = Mutex::new(Budget::NONE);
    let (charged, left) = SPENT.lock().unwrap_or_else(|e| e.into_inner()).take(frame, one_budget());
    if left.is_zero() {
        return;
    }
    let started = Instant::now();
    if p.computes() || p.expired.load(Ordering::Relaxed) || !claim(p).is_some_and(|_permit| make_here(p)) {
        until_made(p, left);
    }
    let elapsed = started.elapsed();
    let waited = elapsed.min(left);
    SPENT.lock().unwrap_or_else(|e| e.into_inner()).give_back(charged, left - waited);
    #[cfg(feature = "diagnostics")]
    crate::diag::copy_counts::add(crate::diag::copy_counts::C::PipelineWaitUs, elapsed.as_micros() as u64);
}

struct Budget {
    frame: Option<u64>,
    spent: Duration,
}

impl Budget {
    const NONE: Budget = Budget { frame: None, spent: Duration::ZERO };

    fn take(&mut self, frame: u64, one_budget: bool) -> (u64, Duration) {
        let newer = self.frame.is_none_or(|newest| frame > newest);
        if newer || (!one_budget && self.frame != Some(frame)) {
            (self.frame, self.spent) = (Some(frame), Duration::ZERO);
        }
        let left = WAIT_BUDGET.saturating_sub(self.spent);
        self.spent += left;
        (self.frame.unwrap_or(frame), left)
    }

    fn give_back(&mut self, charged: u64, unused: Duration) {
        if self.frame == Some(charged) {
            self.spent = self.spent.saturating_sub(unused);
        }
    }
}

fn one_budget() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_PIPELINE_WAIT_ONE_BUDGET").is_none_or(|v| v.to_str().map(str::trim) != Some("0"));
        tracing::info!(
            on,
            "pipelines: a wait of an older frame takes from the newest frame's budget, never starts it over \
             (COROQ_PIPELINE_WAIT_ONE_BUDGET=0: it starts one of its own, as before)"
        );
        on
    })
}

const NOT_QUEUED: u8 = 0;
const AHEAD: u8 = 1;
const QUEUED: u8 = 2;
const NOTED_SLOW: u8 = 3;
const REQUESTED: u8 = 4;
const MAKING: u8 = 5;

struct Queue {
    queued: VecDeque<Arc<Pending>>,
    requested: VecDeque<Arc<Pending>>,
    slow: std::collections::BTreeMap<(std::cmp::Reverse<u64>, u64), Arc<Pending>>,
    slow_seq: u64,
    ahead: VecDeque<Arc<Pending>>,
    nearby: VecDeque<Arc<Pending>>,
    behind: VecDeque<Arc<Pending>>,
    later: std::collections::BTreeMap<(u64, u64), Arc<Pending>>,
    ahead_now: usize,
    ahead_slow: std::collections::BTreeMap<(std::cmp::Reverse<u64>, u64), Arc<Pending>>,
    translating: std::collections::BTreeMap<usize, u32>,
}

const LOOK_PAST: usize = 256;

fn new_shaders(p: &Pending) -> impl Iterator<Item = usize> + '_ {
    p.shaders.iter().filter(|s| s.translated.get().is_none()).map(|s| Arc::as_ptr(s) as usize)
}

fn shader_spread() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_PIPELINE_SHADER_SPREAD").is_none_or(|v| v.to_str().map(str::trim) != Some("0"));
        tracing::info!(
            on,
            "pipelines: a worker passes over a queued pipeline whose new shader another worker translates, for one of \
             the next {LOOK_PAST} that needs none (COROQ_PIPELINE_SHADER_SPREAD=0: taken in their order, as before)"
        );
        on
    })
}

struct Translating(Vec<usize>);

impl Drop for Translating {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            QUEUE.lock().unwrap_or_else(|e| e.into_inner()).done_making(&self.0);
        }
    }
}

impl Queue {
    const fn new() -> Self {
        Self {
            queued: VecDeque::new(),
            requested: VecDeque::new(),
            slow: std::collections::BTreeMap::new(),
            slow_seq: 0,
            ahead: VecDeque::new(),
            nearby: VecDeque::new(),
            behind: VecDeque::new(),
            later: std::collections::BTreeMap::new(),
            ahead_now: 0,
            ahead_slow: std::collections::BTreeMap::new(),
            translating: std::collections::BTreeMap::new(),
        }
    }

    fn take_queued(&mut self) -> Option<Arc<Pending>> {
        while self.queued.front().is_some_and(|p| p.queue_state.load(Ordering::Relaxed) != QUEUED) {
            self.queued.pop_front();
        }
        if !self.translating.is_empty() && shader_spread() {
            let free = self.queued.iter().take(LOOK_PAST).position(|p| {
                p.queue_state.load(Ordering::Relaxed) == QUEUED
                    && !new_shaders(p).any(|s| self.translating.contains_key(&s))
            });
            if let Some(at) = free {
                return self.queued.remove(at);
            }
        }
        self.queued.pop_front()
    }

    fn note_making(&mut self, p: &Pending) -> Translating {
        if !shader_spread() {
            return Translating(Vec::new());
        }
        let new: Vec<usize> = new_shaders(p).collect();
        for &s in &new {
            *self.translating.entry(s).or_insert(0) += 1;
        }
        Translating(new)
    }

    fn done_making(&mut self, shaders: &[usize]) {
        for s in shaders {
            if let Some(n) = self.translating.get_mut(s) {
                *n -= 1;
                if *n == 0 {
                    self.translating.remove(s);
                }
            }
        }
    }

    fn push(&mut self, p: &Arc<Pending>, priority: u8) -> Option<bool> {
        let prev = p.queue_state.load(Ordering::Relaxed);
        if prev >= priority || (prev == NOTED_SLOW && !slow::asked_first()) {
            return None;
        }
        p.queue_state.store(priority, Ordering::Relaxed);
        if priority == REQUESTED {
            self.requested.push_back(p.clone());
        } else {
            self.queued.push_back(p.clone());
        }
        Some(prev == NOT_QUEUED || prev == AHEAD)
    }

    fn push_slow(&mut self, p: &Arc<Pending>, ms: u64) -> Option<bool> {
        let prev = p.queue_state.load(Ordering::Relaxed);
        if prev >= NOTED_SLOW {
            return None;
        }
        p.queue_state.store(NOTED_SLOW, Ordering::Relaxed);
        self.slow_seq += 1;
        self.slow.insert((std::cmp::Reverse(ms), self.slow_seq), p.clone());
        Some(prev == NOT_QUEUED || prev == AHEAD)
    }

    fn push_ahead_slow(&mut self, p: &Arc<Pending>, ms: u64) -> bool {
        if p.queue_state.load(Ordering::Relaxed) != NOT_QUEUED || p.finished() {
            return false;
        }
        p.ahead.store(true, Ordering::Relaxed);
        p.queue_state.store(AHEAD, Ordering::Relaxed);
        self.slow_seq += 1;
        self.ahead_slow.insert((std::cmp::Reverse(ms), self.slow_seq), p.clone());
        true
    }

    fn push_ahead(&mut self, p: &Arc<Pending>) -> bool {
        Self::push_background(&mut self.ahead, p)
    }

    fn push_background(jobs: &mut VecDeque<Arc<Pending>>, p: &Arc<Pending>) -> bool {
        if p.queue_state.load(Ordering::Relaxed) != NOT_QUEUED || p.finished() {
            return false;
        }
        p.ahead.store(true, Ordering::Relaxed);
        p.queue_state.store(AHEAD, Ordering::Relaxed);
        jobs.push_back(p.clone());
        true
    }

    fn push_behind(&mut self, p: &Arc<Pending>) -> bool {
        if p.queue_state.load(Ordering::Relaxed) != NOT_QUEUED || p.finished() {
            return false;
        }
        p.queue_state.store(AHEAD, Ordering::Relaxed);
        self.behind.push_back(p.clone());
        true
    }

    fn push_later(&mut self, p: &Arc<Pending>, at: u64) -> bool {
        if p.queue_state.load(Ordering::Relaxed) != NOT_QUEUED || p.finished() {
            return false;
        }
        p.queue_state.store(AHEAD, Ordering::Relaxed);
        self.place_later(p, at);
        true
    }

    fn place_later(&mut self, p: &Arc<Pending>, at: u64) {
        p.later.store(at, Ordering::Relaxed);
        self.slow_seq += 1;
        self.later.insert((at, self.slow_seq), p.clone());
    }

    fn bring_forward(&mut self, p: &Arc<Pending>, at: u64) {
        if p.queue_state.load(Ordering::Relaxed) == AHEAD {
            self.place_later(p, at);
        }
    }

    fn waited_for(&self) -> Vec<Arc<Pending>> {
        let waits = |p: &&Arc<Pending>| matches!(p.queue_state.load(Ordering::Relaxed), QUEUED | NOTED_SLOW);
        self.queued.iter().chain(self.slow.values()).filter(waits).cloned().collect()
    }

    fn leave(&mut self, p: &Arc<Pending>, at: u64) -> bool {
        if !matches!(p.queue_state.load(Ordering::Relaxed), QUEUED | NOTED_SLOW) || p.finished() {
            return false;
        }
        p.queue_state.store(AHEAD, Ordering::Relaxed);
        p.slow.store(false, Ordering::Relaxed);
        self.place_later(p, at);
        true
    }

    fn left_later(&self) -> usize {
        self.later
            .iter()
            .filter(|((at, _), p)| {
                p.queue_state.load(Ordering::Relaxed) == AHEAD && p.later.load(Ordering::Relaxed) == *at
            })
            .count()
    }

    fn take_later(&mut self, at_once: impl FnOnce(u64) -> usize) -> Option<(Arc<Pending>, bool)> {
        while self.later.first_key_value().is_some_and(|(_, p)| p.queue_state.load(Ordering::Relaxed) != AHEAD) {
            self.later.pop_first();
        }
        let (&(first, _), _) = self.later.first_key_value()?;
        if self.ahead_now >= at_once(first) {
            return None;
        }
        let (_, p) = self.later.pop_first()?;
        p.queue_state.store(MAKING, Ordering::Relaxed);
        self.ahead_now += 1;
        Some((p, true))
    }

    fn has_work(&self) -> bool {
        !(self.requested.is_empty()
            && self.slow.is_empty()
            && self.queued.is_empty()
            && self.nearby.is_empty()
            && self.ahead.is_empty()
            && self.ahead_slow.is_empty()
            && self.behind.is_empty()
            && self.later.is_empty())
    }

    fn none_behind(&self) -> bool {
        let waits = |p: &Arc<Pending>| p.queue_state.load(Ordering::Relaxed) == AHEAD;
        !(self.ahead_now > 0
            || self.ahead.iter().any(waits)
            || self.nearby.iter().any(waits)
            || self.behind.iter().any(waits)
            || self.ahead_slow.values().any(waits)
            || self.later.values().any(waits))
    }

    fn holds_one_asked_or_slow(&self) -> bool {
        let waits = |p: &Arc<Pending>, state: u8| p.queue_state.load(Ordering::Relaxed) == state;
        self.requested.iter().any(|p| waits(p, REQUESTED)) || self.slow.values().any(|p| waits(p, NOTED_SLOW))
    }

    fn pop(&mut self) -> Option<(Arc<Pending>, bool)> {
        self.pop_within(background::at_once, background::behind_at_once).or_else(|| self.take_later(needed::at_once))
    }

    fn pop_within(
        &mut self,
        background: impl FnOnce() -> usize,
        behind: impl FnOnce() -> usize,
    ) -> Option<(Arc<Pending>, bool)> {
        if let Some(p) = self.take_requested().or_else(|| self.take_queued()) {
            p.queue_state.store(MAKING, Ordering::Relaxed);
            return Some((p, false));
        }
        let p = if self.ahead_now < background() { self.pop_background(in_play::most()) } else { None };
        let p = p.or_else(|| self.pop_behind(behind))?;
        p.queue_state.store(MAKING, Ordering::Relaxed);
        self.ahead_now += 1;
        Some((p, true))
    }

    fn pop_background(&mut self, undispatched: usize) -> Option<Arc<Pending>> {
        let nearby = std::iter::from_fn(|| self.nearby.pop_front()).find(|p| p.queue_state.load(Ordering::Relaxed) == AHEAD);
        if self.ahead_now >= undispatched {
            return nearby;
        }
        nearby
            .or_else(|| {
                std::iter::from_fn(|| self.ahead_slow.pop_first().map(|(_, p)| p))
                    .find(|p| p.queue_state.load(Ordering::Relaxed) == AHEAD)
            })
            .or_else(|| {
                std::iter::from_fn(|| self.ahead.pop_front()).find(|p| p.queue_state.load(Ordering::Relaxed) == AHEAD)
            })
    }

    fn pop_behind(&mut self, at_once: impl FnOnce() -> usize) -> Option<Arc<Pending>> {
        while self.behind.front().is_some_and(|p| p.queue_state.load(Ordering::Relaxed) != AHEAD) {
            self.behind.pop_front();
        }
        if self.behind.is_empty() || self.ahead_now >= at_once() {
            return None;
        }
        self.behind.pop_front()
    }

    fn pop_requested(&mut self) -> Option<Arc<Pending>> {
        let p = self.take_requested()?;
        p.queue_state.store(MAKING, Ordering::Relaxed);
        Some(p)
    }

    fn take_requested(&mut self) -> Option<Arc<Pending>> {
        std::iter::from_fn(|| self.requested.pop_front())
            .find(|p| p.queue_state.load(Ordering::Relaxed) == REQUESTED)
            .or_else(|| {
                std::iter::from_fn(|| self.slow.pop_first().map(|(_, p)| p))
                    .find(|p| p.queue_state.load(Ordering::Relaxed) == NOTED_SLOW)
            })
    }
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
static AVAILABLE: Condvar = Condvar::new();

fn put_back(p: &Arc<Pending>, ahead: bool) {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if queue.restore(p, ahead) {
        PEAK.fetch_max(
            WAITING.fetch_add(1, Ordering::Relaxed) + 1,
            Ordering::Relaxed,
        );
    }
    AVAILABLE.notify_one();
}

impl Queue {
    fn restore(&mut self, p: &Arc<Pending>, ahead: bool) -> bool {
        if ahead {
            self.ahead_now -= 1;
        }
        let asked = p.asked.load(Ordering::Relaxed) != u64::MAX;
        if ahead && needed::is_later(p) && !p.wanted_now() {
            p.queue_state.store(AHEAD, Ordering::Relaxed);
            self.place_later(p, p.later.load(Ordering::Relaxed));
            return false;
        }
        if ahead && p.kept_unseen() && (p.world.load(Ordering::Relaxed) || drawn::in_hold()) {
            p.queue_state.store(AHEAD, Ordering::Relaxed);
            self.behind.push_back(p.clone());
            return false;
        }
        if ahead && !asked {
            p.queue_state.store(AHEAD, Ordering::Relaxed);
            self.ahead.push_back(p.clone());
        } else if asked || p.slow.load(Ordering::Relaxed) {
            p.queue_state.store(REQUESTED, Ordering::Relaxed);
            self.requested.push_back(p.clone());
        } else {
            p.queue_state.store(QUEUED, Ordering::Relaxed);
            self.queued.push_back(p.clone());
        }
        ahead && asked
    }
}

fn without_workers(p: &Pending) {
    let Ok(Some(((), _permit))) = pressure::take(pressure::limit(), || {
        p.queue_state
            .compare_exchange(NOT_QUEUED, MAKING, Ordering::Relaxed, Ordering::Relaxed)
            .ok()
            .map(|_| ())
    }) else {
        return;
    };
    if !p.make() {
        p.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
        DONE.1.notify_all();
    }
}

fn start(p: &Arc<Pending>, priority: u8) {
    if priority != REQUESTED && p.queue_state.load(Ordering::Relaxed) >= priority {
        return;
    }
    if !workers() {
        without_workers(p);
        return;
    }
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(new) = queue.push(p, priority) {
        if new {
            PEAK.fetch_max(WAITING.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
            FIRST_QUEUED.get_or_init(Instant::now);
        }
        AVAILABLE.notify_one();
    }
    drop(queue);
    if priority == REQUESTED {
        bake_under_pressure(p);
    }
}

pub(super) fn start_slow(p: &Arc<Pending>, ms: u64) {
    if !workers() {
        without_workers(p);
        return;
    }
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(new) = queue.push_slow(p, ms) {
        if new {
            PEAK.fetch_max(WAITING.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
            FIRST_QUEUED.get_or_init(Instant::now);
        }
        AVAILABLE.notify_one();
    }
}

static ALLOWED_NOW: AtomicUsize = AtomicUsize::new(usize::MAX);

enum Next {
    Take(Arc<Pending>, bool, Translating, pressure::Permit<'static>),
    Gate,
    Again,
    End,
}

fn next(worker: usize) -> Next {
    let turn = take::Turn { queue: &QUEUE, available: &AVAILABLE, allowed: &ALLOWED_NOW, poll: GATE_POLL };
    let ended = || {
        if STOPPING.load(Ordering::Acquire) {
            Some(take::Look::Stop)
        } else if leaving(worker) {
            Some(take::Look::End)
        } else {
            None
        }
    };
    let limit = pressure::limit();
    let for_draws = if limit == 0 { pressure::limit_for(pressure::For::Draw) } else { 0 };
    let pop = |queue: &mut Queue| {
        if !queue.has_work() {
            return None;
        }
        if for_draws > 0 {
            return Some(
                pressure::take_for(pressure::For::Draw, for_draws, || {
                    let p = queue.pop_requested()?;
                    pressure::set_made_for(p.made_for());
                    let translating = queue.note_making(&p);
                    Some((p, false, translating))
                })
                .and_then(|taken| taken.ok_or(pressure::Blocked::Full)),
            );
        }
        pressure::take(limit, || {
            let (p, made_ahead) = queue.pop()?;
            pressure::set_made_for(pressure::For::Background);
            let translating = queue.note_making(&p);
            Some((p, made_ahead, translating))
        })
        .transpose()
    };
    match turn.look(worker, workers::take_recheck_on() || zones::active(), ended, pop, Queue::has_work) {
        take::Look::Take(Ok(((p, ahead, shaders), permit))) => Next::Take(p, ahead, shaders, permit),
        take::Look::Take(Err(pressure::Blocked::Refresh)) => Next::Again,
        take::Look::Take(Err(pressure::Blocked::Full)) => Next::Gate,
        take::Look::Gate => Next::Gate,
        take::Look::Again => Next::Again,
        take::Look::End => Next::End,
        take::Look::Stop => loop {
            std::thread::park();
        },
    }
}

fn leaving(worker: usize) -> bool {
    worker >= staying(worker_plan())
}

fn staying(plan: Workers) -> usize {
    plan.staying(
        logical(),
        background::phases_were_built(),
        workers::world_exit_on,
        crate::diag::capture::world_shown,
    )
}

fn memory_floor(seen: Option<headroom::Sample>) -> bool {
    if !workers::floor_on() {
        return false;
    }
    static FLOOR: Mutex<(bool, Option<Instant>)> = Mutex::new((false, None));
    static SAID: AtomicU64 = AtomicU64::new(0);
    let mut floor = FLOOR.lock().unwrap_or_else(|e| e.into_inner());
    if seen.is_none() && floor.1.is_some_and(|at| at.elapsed() < FLOOR_EVERY) {
        return floor.0;
    }
    let available = seen.map_or_else(|| workers_available_mb().unwrap_or(u64::MAX >> 20), |s| s.available_mb);
    let margin = seen.map_or_else(|| crate::memory::commit::room().margin_mb, |s| s.margin_mb);
    let held = workers::floor_holds(floor.0, available.saturating_mul(ram_weight()), margin);
    if held && !floor.0 && small_pc() && seen.is_some_and(|s| s.ram_is_tighter()) {
        super::driver_cache::pressure_now();
    }
    if held != floor.0 && SAID.fetch_add(1, Ordering::Relaxed) < 32 {
        if held {
            tracing::warn!(
                available_mb = available,
                commit_margin_mb = margin,
                "host pipeline workers: memory low; those past the least wait before taking a pipeline \
                 (COROQ_PIPELINE_MEMORY_FLOOR)"
            );
        } else {
            tracing::info!(
                available_mb = available,
                commit_margin_mb = margin,
                "host pipeline workers: memory back; the workers at work grow again by the free memory"
            );
        }
    }
    *floor = (held, Some(Instant::now()));
    held
}

const FLOOR_EVERY: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Workers {
    pub most: usize,
    pub start: usize,
    pub forced: bool,
    pub in_play: usize,
}

impl Workers {
    fn staying(
        self,
        logical: usize,
        phases_built: bool,
        world_exit: impl FnOnce() -> bool,
        world_shown: impl FnOnce() -> bool,
    ) -> usize {
        if self.forced {
            return self.most;
        }
        let steady = if phases_built && world_exit() { workers::steady(logical, self.most) } else { self.most };
        if self.in_play > 0 && (phases_built || world_shown()) { steady.min(self.in_play) } else { steady }
    }
}

pub(super) fn worker_plan() -> Workers {
    *PLAN.get_or_init(|| {
        let logical = crate::platform::processors::usable();
        let asked = std::env::var("COROQ_PIPELINE_WORKERS").ok();
        if let Some(n) = forced_workers(asked.as_deref()) {
            let card_workers = super::guard::workers_for_card(n);
            let workers = pressure::workers(card_workers);
            let card = super::guard::card_cap();
            tracing::info!(
                workers,
                asked = n,
                logical,
                bound = if workers < card_workers { "memory" } else if workers < n { "card_cap" } else { "forced" },
                card_cap = card.map_or(0, |c| c.cap),
                card_vendor = card.map_or("none", |c| c.rule.vendor),
                card_arch = card.map_or("none", |c| c.arch),
                card_cap_reason = card.map_or("none", |c| c.reason()),
                "host pipeline workers: forced (COROQ_PIPELINE_WORKERS), whatever the free memory"
            );
            return Workers { most: workers, start: workers, forced: true, in_play: 0 };
        }
        let available = workers_available_mb();
        let kept = workers_kept_mb();
        let by_memory = workers_within(logical, available, kept);
        let caps = crate::memory::commit::caps();
        let budget = caps.map(|c| worker_budget(&c, kept, available.unwrap_or(u64::MAX >> 20)));
        let most = pressure::workers(workers_of(logical, None));
        let automatic = Workers {
            most,
            start: within_commit(by_memory, commit_bound(IN_GAME, budget)).min(most),
            forced: false,
            in_play: 0,
        };
        let ceiling = if env_workers(asked.as_deref()).is_some() { 0 } else { WORKER_SETTING.load(Ordering::Relaxed) };
        let plan = capped(automatic, ceiling, workers::setting_in_play());
        if plan != automatic {
            tracing::info!(
                ceiling,
                automatic_most = automatic.most,
                automatic_start = automatic.start,
                from_the_start = plan.in_play == 0,
                "host pipeline workers: held to graphics.json's pipeline_workers (the in-game shader compilers) once \
                 the world runs; its loading has them all (COROQ_PIPELINE_SETTING_IN_PLAY, =0 from the start)"
            );
        }
        let card = super::guard::card_cap();
        tracing::info!(
            workers = plan.start,
            most = plan.most,
            logical,
            available_mb = available.unwrap_or(0),
            kept_mb = kept,
            emulated_mb = emulated_mb().unwrap_or(0),
            bound = bound_with_commit(
                plan.start,
                by_memory,
                plan.most,
                card.map(|c| c.cap),
                uncapped_most(logical),
                caps.zip(budget).is_some_and(|(c, (_, mb))| mb < c.room.margin_mb),
            ),
            card_cap = card.map_or(0, |c| c.cap),
            card_vendor = card.map_or("none", |c| c.rule.vendor),
            card_arch = card.map_or("none", |c| c.arch),
            card_cap_reason = card.map_or("none", |c| c.reason()),
            commit_margin_mb = caps.map_or(0, |c| c.room.margin_mb),
            commit_cap = budget.map_or(0, |b| b.0),
            worker_budget_mb = budget.map_or(0, |b| b.1),
            "host pipeline workers: the logical processors less two, no more than the free memory allows \
             ({MB_PER_WORKER} MB each beside the part kept free) nor the worker budget (one per {} MB, one at least; \
             commit_cap 0: no such bound), measured again every 2 s",
            crate::memory::commit::MB_PER_WORKER
        );
        plan
    })
}

fn workers_bound(allowed: usize, most: usize, card_cap: Option<usize>, uncapped: usize) -> &'static str {
    if allowed < most {
        "memory"
    } else if card_cap.is_some_and(|cap| most == cap && uncapped > cap) {
        "card_cap"
    } else {
        "cores"
    }
}

fn within_commit(by_memory: usize, by_commit: Option<usize>) -> usize {
    by_commit.map_or(by_memory, |c| by_memory.min(c.max(1)))
}

pub(super) const IN_GAME: usize = 0;
pub(super) const PREPARATION: usize = 1;
static COMMIT_HELD: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

pub(super) fn commit_bound(who: usize, caps: Option<(usize, u64)>) -> Option<usize> {
    let (plain, budget_mb) = caps?;
    if !workers::take_recheck_on() {
        return Some(plain);
    }
    let held = &COMMIT_HELD[who];
    let bound = workers::commit_bound(
        held.load(Ordering::Relaxed),
        plain,
        budget_mb,
        crate::memory::commit::MB_PER_WORKER,
    );
    held.store(bound, Ordering::Relaxed);
    Some(bound)
}

fn bound_with_commit(
    allowed: usize,
    by_memory: usize,
    most: usize,
    card_cap: Option<usize>,
    uncapped: usize,
    ram_binds: bool,
) -> &'static str {
    if allowed < by_memory && !ram_binds {
        "commit"
    } else {
        workers_bound(allowed, most, card_cap, uncapped)
    }
}

fn uncapped_most(logical: usize) -> usize {
    logical.saturating_sub(2).clamp(2, 32)
}

fn logical() -> usize {
    crate::platform::processors::usable()
}

pub(super) fn worker_count() -> usize {
    worker_plan().start
}

fn forced_workers(value: Option<&str>) -> Option<usize> {
    env_workers(value).filter(|&n| n > 0)
}

fn env_workers(value: Option<&str>) -> Option<usize> {
    value?.trim().parse::<usize>().ok().map(|n| n.min(32))
}

static PLAN: OnceLock<Workers> = OnceLock::new();

static WORKER_SETTING: AtomicUsize = AtomicUsize::new(0);

pub fn set_worker_setting(n: usize) {
    WORKER_SETTING.store(n, Ordering::Relaxed);
    if let Some(plan) = PLAN.get()
        && !plan.forced
        && capped(*plan, n, workers::setting_in_play()) != *plan
    {
        tracing::info!(asked = n, most = plan.most, "host pipeline workers: started already; pipeline_workers waits for the next start");
    }
}

pub fn workers_forced() -> Option<usize> {
    env_workers(std::env::var("COROQ_PIPELINE_WORKERS").ok().as_deref())
}

fn capped(plan: Workers, ceiling: usize, in_play: bool) -> Workers {
    if ceiling == 0 || plan.forced {
        return plan;
    }
    if in_play {
        return Workers { in_play: ceiling, ..plan };
    }
    Workers { most: plan.most.min(ceiling), start: plan.start.min(ceiling), ..plan }
}

pub(super) fn workers_of(logical: usize, available: Option<u64>) -> usize {
    workers_within(logical, available, MB_KEPT_FREE)
}

fn workers_within(logical: usize, available: Option<u64>, kept: u64) -> usize {
    let by_memory = available.map_or(usize::MAX, |mb| (mb.saturating_sub(kept) / MB_PER_WORKER) as usize);
    let by_cpu = cpu_compiler_cap(crate::platform::thread_policy::cpu_vendor());
    super::guard::workers_for_card(logical.saturating_sub(2).min(by_memory).min(by_cpu).clamp(2, 32))
}

const INTEL_COMPILER_CAP: usize = 16;

fn cpu_compiler_cap(vendor: crate::platform::thread_policy::CpuVendor) -> usize {
    if vendor == crate::platform::thread_policy::CpuVendor::Intel { INTEL_COMPILER_CAP } else { usize::MAX }
}

pub(super) fn allowed_workers() -> usize {
    let allowed = zones::worker_limit(measure_allowed_workers());
    ALLOWED_NOW.store(allowed, Ordering::Release);
    allowed
}

fn measure_allowed_workers() -> usize {
    let plan = worker_plan();
    static NOW: Mutex<Option<Admission>> = Mutex::new(None);
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    let admission = now.get_or_insert_with(|| Admission::new(plan.start, Instant::now()));
    let seen = recovering().then(memory_now);
    let floor = memory_floor(seen);
    if admission.turns_critical(seen)
        && let Some(seen) = seen
    {
        memory_critical(seen);
    }
    if plan.forced {
        return admission.forced(plan.most, floor);
    }
    let world = staying(plan);
    let before = admission.allowed();
    let free = || seen.map_or_else(|| workers_available_mb().unwrap_or(u64::MAX >> 20), |s| s.available_mb);
    let held = |allowed| {
        let mut held = workers::held_at_work(small_pc(), allowed, plan.most);
        if held > 1
            && crate::memory::commit::physical_budgets_on()
            && let Some(c) = crate::memory::commit::caps()
        {
            held = held.min(worker_budget(&c, workers_kept_mb(), free()).0);
        }
        held
    };
    let mut measured = None;
    let change = admission.measure(Instant::now(), seen, floor, held, || {
        let free_mb = free();
        let kept_mb = workers_kept_mb();
        let caps = crate::memory::commit::caps();
        let budget = caps.map(|c| worker_budget(&c, kept_mb, free_mb));
        let least = workers::least_at_work(small_pc(), recovering_preloads());
        let rule = Rule { free_mb, kept_mb, least, most: plan.most, bound: commit_bound(IN_GAME, budget) };
        measured = Some((rule, caps, budget));
        rule
    });
    let allowed = admission.allowed();
    if let (Some(change), Some((rule, caps, budget))) = (change, measured) {
        let margin_mb = caps.map_or(0, |c| c.room.margin_mb);
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if change == Change::Freed {
            tracing::info!(
                workers = allowed,
                before,
                most = plan.most,
                free_mb = rule.free_mb,
                commit_margin_mb = margin_mb,
                "host pipeline workers: a trim of the driver's shader cache gave memory back, those it has room for \
                 work again (COROQ_PIPELINE_RECOVERY)"
            );
        } else if said.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
            *said = Some(Instant::now());
            let bound = bound_with_commit(
                allowed,
                rule.by_memory(before),
                plan.most,
                super::guard::card_cap().map(|c| c.cap),
                uncapped_most(logical()),
                caps.zip(budget)
                    .is_some_and(|(c, (_, mb))| mb < c.room.margin_mb),
            );
            tracing::info!(
                workers = allowed,
                before,
                most = plan.most,
                free_mb = rule.free_mb,
                commit_margin_mb = margin_mb,
                commit_cap = budget.map_or(0, |b| b.0),
                worker_budget_mb = budget.map_or(0, |b| b.1),
                bound,
                "host pipeline workers: the memory budget changed the workers at work (one per {} MB at most, \
                 COROQ_COMMIT_MARGIN_CAPS; commit_cap 0: off)",
                crate::memory::commit::MB_PER_WORKER
            );
        }
    }
    allowed.min(world)
}

fn memory_critical(seen: headroom::Sample) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    let trim_asked = seen.ram_is_tighter() && super::driver_cache::pressure_now();
    if SAID.fetch_add(1, Ordering::Relaxed) < 32 {
        tracing::warn!(
            available_mb = seen.available_mb,
            commit_margin_mb = seen.margin_mb,
            trim_asked,
            "host pipeline workers: memory critical, one works until {} MB of RAM and {} MB of commit are free again \
             (COROQ_PIPELINE_RECOVERY)",
            workers::FLOOR_LOW_MB / seen.ram_weight,
            workers::FLOOR_LOW_MB
        );
    }
}

fn wait_at_gate(generation: u64) {
    if recovering() {
        HEADROOM.wait(generation, GATE_POLL);
    } else {
        std::thread::sleep(GATE_POLL);
    }
}

const MEMORY_EVERY: Duration = Duration::from_secs(2);
const GATE_POLL: Duration = Duration::from_millis(200);

fn next_workers(allowed: usize, free_mb: u64, kept_mb: u64, per_mb: u64, least: usize, most: usize) -> usize {
    let least = least.min(most.max(1));
    let most = most.max(least);
    if free_mb < kept_mb {
        allowed.saturating_sub(1).clamp(least, most)
    } else if free_mb >= kept_mb + per_mb {
        (allowed + 1).clamp(least, most)
    } else {
        allowed.clamp(least, most)
    }
}

const MB_PER_WORKER: u64 = 256;
const MB_KEPT_FREE: u64 = 4096;
const MB_KEPT_FREE_SMALL: u64 = 3072;
pub(super) const SMALL_PC_MB: u64 = 16 * 1024 + 512;

fn kept_free(total_mb: u64) -> u64 {
    if total_mb > 0 && total_mb <= SMALL_PC_MB { MB_KEPT_FREE_SMALL } else { MB_KEPT_FREE }
}

pub(super) use crate::platform::ram::emulated_mb;

fn workers_available_mb() -> Option<u64> {
    let real = available_mb();
    match crate::platform::ram::emulated() {
        Some(pc) => Some(pc.free_mb(real.unwrap_or(u64::MAX >> 20), working_set_mb())),
        None => real,
    }
}

fn workers_kept_mb() -> u64 {
    static KEPT: OnceLock<Option<u64>> = OnceLock::new();
    let set = *KEPT.get_or_init(|| kept_override(std::env::var("COROQ_MENU_KEPT_MB").ok().as_deref()));
    set.unwrap_or_else(|| kept_free(workers_total_mb()))
}

fn kept_override(value: Option<&str>) -> Option<u64> {
    let n = value?.trim().parse::<u64>().ok()?;
    (n > 0).then(|| n.clamp(512, 16 * 1024))
}

fn workers_total_mb() -> u64 {
    emulated_mb().unwrap_or_else(total_mb)
}

fn working_set_mb() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    c.WorkingSetSize as u64 >> 20
}

pub(super) fn total_mb() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 { m.ullTotalPhys >> 20 } else { 0 }
}

fn available_mb() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.ullAvailPhys >> 20)
}

fn workers() -> bool {
    static RUNNING: OnceLock<bool> = OnceLock::new();
    *RUNNING.get_or_init(|| {
        let mut running = false;
        let workers = worker_plan().most;
        super::driver_cache::start();
        super::shader_code::start();
        tracing::info!(workers, at_work = worker_count(), "host pipeline workers: started");
        let slots = PIPELINE_WORKER_SLOTS.get_or_init(|| (0..workers).map(|_| WorkerSlot::new()).collect());
        let stack = worker_stack(std::env::var("COROQ_WORKER_STACK_MB").ok().as_deref());
        tracing::info!(
            stack_mb = stack.map_or(0, |bytes| bytes >> 20),
            "host pipeline workers: stack reserved per worker (COROQ_WORKER_STACK_MB, 0: the system's 2 MiB)"
        );
        for i in 0..workers {
            let builder = std::thread::Builder::new().name(format!("coroq-pipelines-{i}"));
            let builder = match stack {
                Some(bytes) => builder.stack_size(bytes),
                None => builder,
            };
            let spawned = builder
                .spawn(move || {
                    super::blobs::on_compiler_thread();
                    let _registration = slots[i].register_current_thread();
                    let mut current_bulk = None;
                    sync_worker_priority(at_the_loads_priority(), &mut current_bulk);
                    let mut asked = None;
                    loop {
                        sync_worker_priority(at_the_loads_priority(), &mut current_bulk);
                        if leaving(i) {
                            worker_ends(i);
                            return;
                        }
                        let generation = HEADROOM.generation();
                        if i >= allowed_workers() {
                            wait_at_gate(generation);
                            continue;
                        }
                        let since = *asked.get_or_insert_with(Instant::now);
                        let (p, made_ahead, translating, permit) = match next(i) {
                            Next::Take(p, made_ahead, translating, permit) => (p, made_ahead, translating, permit),
                            Next::Gate => {
                                wait_at_gate(generation);
                                continue;
                            }
                            Next::Again => continue,
                            Next::End => {
                                worker_ends(i);
                                return;
                            }
                        };
                        asked = None;
                        let began = Instant::now();
                        let asked_for =
                            p.kept_drawn.load(Ordering::Relaxed) || p.asked.load(Ordering::Relaxed) != u64::MAX;
                        let slow = p.slow.load(Ordering::Relaxed);
                        let class = busy::class_of(made_ahead, slow, asked_for) as usize;
                        BUSY.fetch_add(1, Ordering::Relaxed);
                        let waited_for = u64::from(slow && !made_ahead);
                        SLOW_NOW.fetch_add(waited_for, Ordering::Relaxed);
                        let requested = !made_ahead && p.asked.load(Ordering::Relaxed) != u64::MAX;
                        let behind = behind_the_load();
                        let with_the_title = p.goes_with_the_title(requested, behind);
                        let bulk = bulk_building() && !behind && !(made_ahead && drawn::in_hold());
                        let mut owner =
                            PipelineOwnerGuard::begin(p.clone(), &slots[i], i, with_the_title, bulk, &mut current_bulk);
                        owner.prepare();
                        placement::worker_takes(&p, asked_for && !(made_ahead && p.kept_unseen()));
                        DEMAND_WORKER.set(requested);
                        let made = p.make();
                        DEMAND_WORKER.set(false);
                        drop(translating);
                        placement::worker_leaves(&p);
                        drop(owner);
                        SLOW_NOW.fetch_sub(waited_for, Ordering::Relaxed);
                        BUSY.fetch_sub(1, Ordering::Relaxed);
                        drop(permit);
                        if !made {
                            put_back(&p, made_ahead);
                            std::thread::sleep(GATE_POLL);
                            continue;
                        }
                        let ns = |d: Duration| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
                        WORKER_NS[0].fetch_add(ns(began - since), Ordering::Relaxed);
                        WORKER_NS[1].fetch_add(ns(began.elapsed()), Ordering::Relaxed);
                        CLASS_NS[class].fetch_add(ns(began.elapsed()), Ordering::Relaxed);
                        CLASS_N[class].fetch_add(1, Ordering::Relaxed);
                        crate::diag::hitch::note_us(crate::diag::hitch::Activity::WorkerMakings, began.elapsed().as_micros() as u64);
                        lists::ahead(&p);
                        if made_ahead {
                            needed::made(&p, began.elapsed());
                            ahead::made();
                            let none_left = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).none_behind();
                            in_play::made(began.elapsed(), none_left);
                        } else {
                            start_made(&p, began.elapsed());
                            finished();
                        }
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "host pipeline workers: one not started");
            } else {
                WORKERS.fetch_add(1, Ordering::Relaxed);
                running = true;
            }
        }
        running
    })
}

fn worker_ends(index: usize) {
    let left = WORKERS.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!(
            index,
            staying = staying(worker_plan()),
            started = worker_plan().most,
            left_now = left,
            "host pipeline workers: the world runs; those past three quarters of the logical processors \
             (COROQ_PIPELINE_WORLD_EXIT), or past graphics.json's pipeline_workers, end"
        );
    }
}

static WORKER_NS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

static PEAK: AtomicU64 = AtomicU64::new(0);

fn say_drained() {
    use super::blobs::{LOADED, MADE};
    if PEAK.swap(0, Ordering::Relaxed) >= 10 {
        tracing::debug!(
            made = MADE.load(Ordering::Relaxed),
            loaded = LOADED.load(Ordering::Relaxed),
            made_by_title_threads = MADE_HERE.load(Ordering::Relaxed),
            kept_for_draws = KEPT_FOR_DRAWS.load(Ordering::Relaxed),
            kept_compute = KEPT_COMPUTE.load(Ordering::Relaxed),
            released_unasked = RELEASED.load(Ordering::Relaxed),
            not_made_blob_on_disk = super::blobs::PASSED_OVER.load(Ordering::Relaxed),
            lasting_waits_kept = KEPT[0].load(Ordering::Relaxed),
            lasting_waits_lost = KEPT[1].load(Ordering::Relaxed),
            lasting_wait_ms = KEPT_MS.load(Ordering::Relaxed),
            created_graphics = CREATED[0].load(Ordering::Relaxed),
            created_compute = CREATED[1].load(Ordering::Relaxed),
            short_wait_episodes = SHORT[0].load(Ordering::Relaxed),
            short_wait_episode_ms = SHORT[1].load(Ordering::Relaxed),
            watchdog_feeds = FEEDS.load(Ordering::Relaxed),
            resident_gb = format_args!("{:.1}", crate::host::private_resident() as f64 / 1e9),
            workers_waiting_s = WORKER_NS[0].load(Ordering::Relaxed) / 1_000_000_000,
            workers_making_s = WORKER_NS[1].load(Ordering::Relaxed) / 1_000_000_000,
            translating_s = super::TRANSLATION_NS[0].load(Ordering::Relaxed) / 1_000_000_000,
            waiting_for_translations_s =
                super::TRANSLATION_NS[1].load(Ordering::Relaxed) / 1_000_000_000,
            "host pipelines: all made"
        );
    }
}

pub mod skip {
    use std::sync::OnceLock;

    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject};
    use windows::core::PCWSTR;

    const BEFORE_THE_START: &str = "COROQ_SKIP_SHADERS";

    pub fn event_name(pid: u32) -> String {
        format!("Local\\Coroq-SkipShaders-{pid}")
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn event() -> Option<HANDLE> {
        static EVENT: OnceLock<Option<usize>> = OnceLock::new();
        EVENT
            .get_or_init(|| {
                let name = wide(&event_name(std::process::id()));
                unsafe { CreateEventW(None, true, false, PCWSTR(name.as_ptr())) }.ok().map(|h| h.0 as usize)
            })
            .map(|h| HANDLE(h as *mut _))
    }

    pub(crate) fn ready() {
        let _ = event();
    }

    pub(crate) fn asked() -> bool {
        asked_before_the_start() || event().is_some_and(|h| unsafe { WaitForSingleObject(h, 0) } == WAIT_OBJECT_0)
    }

    pub(super) fn passed_over(needed_first: bool, said: Option<&str>) -> bool {
        needed_first && said.is_some_and(|v| v.trim() == "1")
    }

    fn asked_before_the_start() -> bool {
        static ASKED: OnceLock<bool> = OnceLock::new();
        *ASKED.get_or_init(|| {
            let asked = passed_over(super::needed::on(), std::env::var(BEFORE_THE_START).ok().as_deref());
            if asked {
                tracing::info!("pipelines: the player passed over the preparation, nothing it left is waited for ({BEFORE_THE_START}=1)");
            }
            asked
        })
    }

    pub fn signal(pid: u32) -> std::io::Result<bool> {
        let name = wide(&event_name(pid));
        unsafe {
            let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) else {
                return Ok(false);
            };
            let set = SetEvent(h);
            let _ = CloseHandle(h);
            set.map(|()| true).map_err(|e| std::io::Error::other(e.to_string()))
        }
    }
}

pub(super) mod warm_skip {
    mod journals;
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::Instant;

    use super::Pending;

    pub(in crate::pipeline) fn path() -> Option<std::path::PathBuf> {
        let dir = super::super::blobs::dir()?;
        Some(journals::path(dir, super::super::offline::context))
    }

    pub(in crate::pipeline) fn present() -> bool {
        path().is_some_and(|p| journals::present(&p))
    }

    static SKIPPED: AtomicU64 = AtomicU64::new(0);

    pub(super) fn skips(p: &Arc<Pending>) -> bool {
        if p.computes() || !super::super::offline::warm(&p.key) {
            return false;
        }
        p.warmed.store(true, Ordering::Relaxed);
        SKIPPED.fetch_add(1, Ordering::Relaxed);
        super::listed_ahead::candidate(p);
        true
    }

    static WRITER: Mutex<Option<std::fs::File>> = Mutex::new(None);
    static OPENED: AtomicBool = AtomicBool::new(false);

    pub(super) fn note(key: &str, blob: Option<&str>) {
        let Some(blob) = blob else {
            return;
        };
        let Some(host) = super::super::offline::context() else {
            return;
        };
        if super::super::offline::noted(key, blob) {
            return;
        }
        let mut w = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if w.is_none() && !OPENED.swap(true, Ordering::Relaxed) {
            *w = path().and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
        }
        if let Some(f) = w.as_mut() {
            let _ = writeln!(f, "{key} {host} {blob}");
        }
    }

    static BEGAN: OnceLock<Instant> = OnceLock::new();

    pub(super) fn hold_began() {
        let _ = BEGAN.set(Instant::now());
    }

    pub(super) fn hold_ended(made: u64) {
        let s = BEGAN.get().map_or(0.0, |b| b.elapsed().as_secs_f64());
        tracing::info!(
            "pipelines: menu hold {s:.1} s, {made} made while it held, {} graphics pipelines left to their first draw",
            SKIPPED.load(Ordering::Relaxed)
        );
    }
}

mod drawn {
    use std::collections::{HashMap, HashSet};
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use super::{Pending, retention};

    struct History {
        order: Vec<String>,
        local: usize,
        set: HashSet<String>,
        mine: HashSet<String>,
    }

    fn path() -> Option<std::path::PathBuf> {
        super::super::blobs::dir().map(|d| d.join("drawn-keys.txt"))
    }

    fn known() -> &'static History {
        static KNOWN: OnceLock<History> = OnceLock::new();
        KNOWN.get_or_init(|| {
            let mut order = Vec::new();
            let mut set = HashSet::new();
            let mut take = |text: String| {
                for key in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    if set.insert(key.to_owned()) {
                        order.push(key.to_owned());
                    }
                }
            };
            let own = path();
            let own_text = own.as_ref().and_then(|p| crate::pipeline::read_key_file(p).ok()).unwrap_or_default();
            let mine: HashSet<String> =
                own_text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect();
            take(own_text);
            let others = own.as_ref().and_then(|p| p.parent()?.parent()?.read_dir().ok());
            for entry in others.into_iter().flatten().flatten() {
                let file = entry.path().join("drawn-keys.txt");
                if own.as_deref() != Some(file.as_path())
                    && let Ok(text) = crate::pipeline::read_key_file(&file)
                {
                    take(text);
                }
            }
            let local = order.len();
            if let Some(shipped) = super::super::manifest::play::in_play() {
                for key in &shipped.drawn {
                    if set.insert(key.clone()) {
                        order.push(key.clone());
                    }
                }
                tracing::info!(
                    earlier_runs = local,
                    manifest = shipped.drawn.len(),
                    added = order.len() - local,
                    "pipelines: the manifest's drawn pipelines join those of earlier runs, to be made and kept before \
                     their first draw"
                );
            }
            let local = if super::recent::enabled() {
                let (led_local, led) = super::recent::reorder(&mut order, local, super::recent::earlier());
                tracing::info!(
                    led,
                    earlier_runs = local,
                    now_local = led_local,
                    "pipelines: the drawn ones of the latest runs lead the others, to be made and kept before their \
                     first draw (COROQ_KEEP_DRAWN_RECENT)"
                );
                led_local
            } else {
                local
            };
            let local = if let Some(needed) = super::needed::in_play() {
                needed.sort(&mut order, |key| key);
                order.len()
            } else {
                local
            };
            History { order, local, set, mine }
        })
    }

    pub(super) fn knows(key: &str) -> bool {
        known().set.contains(key)
    }

    pub(super) fn drawn_here(key: &str) -> bool {
        known().mine.contains(key)
    }

    #[cfg(test)]
    pub(super) fn noted_now(key: &str) -> bool {
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|seen| seen.contains(key))
    }

    struct Later {
        waiting: Option<HashMap<String, Arc<Pending>>>,
        queued: bool,
    }

    static LATER: Mutex<Later> = Mutex::new(Later { waiting: None, queued: false });

    pub(super) fn claim_for_later(p: &Arc<Pending>) -> bool {
        if p.computes() || p.base.is_some() || !knows(&p.key) {
            return false;
        }
        let mut later = LATER.lock().unwrap_or_else(|e| e.into_inner());
        if !later.queued {
            later.waiting.get_or_insert_with(HashMap::new).insert(p.key.clone(), p.clone());
            return true;
        }
        drop(later);
        keep(p);
        true
    }

    pub(super) fn keep_now(which: impl Fn(&str) -> bool) -> usize {
        let now: Vec<Arc<Pending>> = {
            let mut later = LATER.lock().unwrap_or_else(|e| e.into_inner());
            let Some(waiting) = later.waiting.as_mut() else { return 0 };
            waiting.extract_if(|key, _| which(key)).map(|(_, p)| p).collect()
        };
        now.iter().for_each(keep);
        now.len()
    }

    static QUEUED: AtomicU64 = AtomicU64::new(0);
    static LEFT_TO_DRAW: AtomicU64 = AtomicU64::new(0);

    const KEPT_ON_A_SMALL_MACHINE: usize = 2_500;

    pub(super) fn most_kept() -> usize {
        static MOST: OnceLock<usize> = OnceLock::new();
        *MOST.get_or_init(|| {
            let asked = std::env::var("COROQ_KEEP_DRAWN_MOST").ok();
            let small = crate::memory::commit::room().small(crate::memory::commit::physical_budgets_on());
            let most = most_of(asked.as_deref(), small);
            tracing::info!(
                most = if most == usize::MAX { "all".to_owned() } else { most.to_string() },
                small_machine = small,
                "pipelines: the most drawn in earlier runs kept before their first draw (COROQ_KEEP_DRAWN_MOST: all, or a \
                 number; unset, {KEPT_ON_A_SMALL_MACHINE} on a small machine)"
            );
            most
        })
    }

    fn most_of(asked: Option<&str>, small: bool) -> usize {
        match asked.map(str::trim) {
            Some("all") => usize::MAX,
            Some(n) => n.parse().unwrap_or(if small { KEPT_ON_A_SMALL_MACHINE } else { usize::MAX }),
            None if small => KEPT_ON_A_SMALL_MACHINE,
            None => usize::MAX,
        }
    }

    fn keeps(queued: u64, most: usize) -> bool {
        usize::try_from(queued).is_ok_and(|q| q < most)
    }
    static KEPT: Mutex<Vec<Arc<Pending>>> = Mutex::new(Vec::new());
    static DONE: AtomicBool = AtomicBool::new(false);

    static QUADS_QUEUED: AtomicU64 = AtomicU64::new(0);

    fn quads() -> &'static HashSet<String> {
        static QUADS: OnceLock<HashSet<String>> = OnceLock::new();
        QUADS.get_or_init(super::quads_known)
    }

    fn with_a_quad(p: &Pending) -> bool {
        p.base.is_none() && (quads().contains(&p.key) || super::quad_prewarm::for_drawn(p))
    }

    fn keep(p: &Arc<Pending>) {
        if !keeps(QUEUED.load(Ordering::Relaxed), most_kept()) {
            LEFT_TO_DRAW.fetch_add(1, Ordering::Relaxed);
            if super::needed::on() {
                super::needed::made_and_let_go(p);
                if with_a_quad(p) {
                    super::needed::made_and_let_go(&super::shared(Pending::quad_of(p)));
                }
            }
            return;
        }
        keep_one(p);
        if with_a_quad(p) {
            let quad = super::shared(Pending::quad_of(p));
            if keep_one(&quad) {
                QUADS_QUEUED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn keep_one(p: &Arc<Pending>) -> bool {
        if !super::zones::fallback(p) {
            return false;
        }
        if !retention::claim(&QUEUED, &p.asked, retention::limit(most_kept())) {
            if super::zones::trained() {
                super::zones::refund(p);
            }
            return false;
        }
        p.kept_drawn.store(true, Ordering::Relaxed);
        KEPT.lock().unwrap_or_else(|e| e.into_inner()).push(p.clone());
        if super::needed::later(p) {
            return true;
        }
        let behind = in_hold() && super::background::takes_behind(p);
        if !(behind && in_hold()) && super::super::skipped_shader(&p.shaders).is_none() && !p.shaders.is_empty() {
            super::start(p, super::QUEUED);
        }
        true
    }

    pub(super) fn queued() -> bool {
        DONE.load(Ordering::Relaxed)
    }

    static IN_HOLD: AtomicBool = AtomicBool::new(false);

    pub(super) fn in_hold() -> bool {
        IN_HOLD.load(Ordering::SeqCst)
    }

    fn made_in_hold() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| std::env::var("COROQ_DRAWN_IN_HOLD").is_ok_and(|v| v.trim() == "1"))
    }

    pub(super) fn start_in_hold() {
        static STARTED: AtomicBool = AtomicBool::new(false);
        if !made_in_hold() || super::pressure::background_expired() || STARTED.swap(true, Ordering::Relaxed) {
            return;
        }
        IN_HOLD.store(true, Ordering::SeqCst);
        queue_waiting();
        tracing::info!(
            queued = QUEUED.load(Ordering::Relaxed),
            "pipelines: every other one is made, those drawn in earlier runs are made during the rest of the menu's hold, \
             three quarters of the workers at most (COROQ_DRAWN_IN_HOLD=1)"
        );
    }

    fn leave_hold() -> bool {
        if !IN_HOLD.swap(false, Ordering::SeqCst) {
            return false;
        }
        let [left, being_made] = {
            let _queue = super::QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
            [super::AHEAD, super::MAKING].map(|state| in_state(&kept, state))
        };
        let being_made_now = being_made.len();
        *BEING_MADE.lock().unwrap_or_else(|e| e.into_inner()) = being_made;
        for p in &left {
            super::start(p, super::QUEUED);
        }
        tracing::info!(
            queued = QUEUED.load(Ordering::Relaxed),
            left = left.len(),
            being_made = being_made_now,
            "pipelines: the menu's hold is over, those drawn in earlier runs and not made during it are waited for again"
        );
        true
    }

    fn in_state(pipelines: &[Arc<Pending>], state: u8) -> Vec<Arc<Pending>> {
        let is_in = |p: &&Arc<Pending>| {
            p.queue_state.load(Ordering::Relaxed) == state && !p.finished() && !super::needed::is_later(p)
        };
        pipelines.iter().filter(is_in).cloned().collect()
    }

    static BEING_MADE: Mutex<Vec<Arc<Pending>>> = Mutex::new(Vec::new());

    pub(super) fn still_made() -> bool {
        let mut being_made = BEING_MADE.lock().unwrap_or_else(|e| e.into_inner());
        *being_made = in_state(&being_made, super::MAKING);
        !being_made.is_empty()
    }

    #[cfg(test)]
    mod in_hold_tests {
        use super::*;

        #[test]
        fn the_phases_wait_for_those_the_end_of_the_hold_found_being_made() {
            let [made, refused, put_back] = ["made", "refused", "put back"].map(|key| {
                let p = Arc::new(Pending { key: key.to_owned(), ..Pending::new(Vec::new(), None) });
                p.queue_state.store(super::super::MAKING, Ordering::Relaxed);
                p
            });
            assert!(!still_made());
            *BEING_MADE.lock().unwrap() = vec![made.clone(), refused.clone(), put_back.clone()];
            assert!(still_made());
            assert!(made.made.set(None).is_ok() && refused.made.set(None).is_ok());
            assert!(still_made());
            assert_eq!(BEING_MADE.lock().unwrap().len(), 1);
            put_back.queue_state.store(super::super::REQUESTED, Ordering::Relaxed);
            assert!(!still_made());
        }

        #[test]
        fn those_wanted_now_leave_the_others_to_the_end_of_the_hold_and_are_kept_once() {
            use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
            const NAME: &str = "those_wanted_now_leave_the_others_to_the_end_of_the_hold_and_are_kept_once";
            if !is_the_child() {
                return in_a_process_of_its_own(module_path!(), NAME, true);
            }
            let wanted = |key: &str| key == "wanted";
            assert_eq!(keep_now(wanted), 0, "nothing waits");
            let all = ["wanted", "another"].map(|key| {
                let p = Arc::new(Pending { key: key.to_owned(), ..Pending::new(Vec::new(), None) });
                LATER.lock().unwrap().waiting.get_or_insert_with(HashMap::new).insert(p.key.clone(), p.clone());
                p
            });
            let kept = || all.each_ref().map(|p| p.kept_drawn.load(Ordering::Relaxed));
            assert_eq!([keep_now(wanted), keep_now(wanted)], [1, 0]);
            assert_eq!(kept(), [true, false]);
            LATER.lock().unwrap().waiting.as_mut().unwrap().insert("wanted".to_owned(), all[0].clone());
            assert_eq!(keep_now(|_| true), 2);
            assert_eq!(kept(), [true, true]);
            assert_eq!(KEPT.lock().unwrap().len(), 2, "one that comes back is not kept twice");
        }

        #[test]
        fn only_those_not_made_are_waited_for_again() {
            let of = |key: &str, state: u8| {
                let p = Arc::new(Pending { key: key.to_owned(), ..Pending::new(Vec::new(), None) });
                p.queue_state.store(state, Ordering::Relaxed);
                p
            };
            let kept = [of("behind", super::super::AHEAD), of("making", super::super::MAKING), of("over", super::super::MAKING)];
            assert!(kept[2].made.set(None).is_ok());
            let keys = |state: u8| in_state(&kept, state).iter().map(|p| p.key.clone()).collect::<Vec<_>>();
            assert_eq!(keys(super::super::AHEAD), ["behind"]);
            assert_eq!(keys(super::super::MAKING), ["making"]);
        }
    }

    fn queue_waiting() -> bool {
        let later = {
            let mut later = LATER.lock().unwrap_or_else(|e| e.into_inner());
            later.queued = true;
            later.waiting.take()
        };
        let Some(mut later) = later else { return false };
        let history = known();
        let repeated = retention::limit(most_kept())
            .and_then(|_| super::super::manifest::play::in_play())
            .map(|m| &m.recurrent);
        super::stalls::drain(
            &mut later,
            &super::stalls::previous(),
            &history.order,
            history.local,
            repeated,
            |p| keep(&p),
        );
        true
    }

    pub(super) fn queue_after_hold() {
        super::world_load::hold_ended();
        let made_early = leave_hold();
        if !queue_waiting() && !made_early {
            DONE.store(true, Ordering::Relaxed);
            refill_start();
            return;
        }
        let n = QUEUED.load(Ordering::Relaxed);
        DONE.store(true, Ordering::Relaxed);
        refill_start();
        tracing::info!(
            "pipelines: {n} drawn in earlier runs queued after the menu's hold, to be made and kept before their first draw; {} \
             left to their first draw by the bound (COROQ_KEEP_DRAWN_MOST)",
            LEFT_TO_DRAW.load(Ordering::Relaxed)
        );
        tracing::info!(
            quad_mask_variants = QUADS_QUEUED.load(Ordering::Relaxed),
            bases_with_a_variant_drawn = quads().len(),
            of_bases_drawn_here = super::quad_prewarm::counts()[0],
            "pipelines: of those queued after the hold, the quad mask variants an earlier run drew or whose pipeline \
             this PC drew (COROQ_QUAD_PREWARM), each behind its pipeline"
        );
    }

    static REFILLED: AtomicU64 = AtomicU64::new(0);

    fn refill_start() {
        static STARTED: std::sync::Once = std::sync::Once::new();
        if !super::preload_card::refills() {
            return;
        }
        STARTED.call_once(|| {
            let spawned = std::thread::Builder::new().name("coroq-kept-refill".into()).spawn(|| {
                use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
                loop {
                    std::thread::sleep(super::preload_card::REFILL_EVERY);
                    refill_pass();
                }
            });
            if let Err(e) = spawned {
                tracing::warn!("pipelines: no thread to queue again the kept pipelines let go at the ceiling ({e})");
            }
        });
    }

    fn released(p: &Pending) -> bool {
        !p.kept_drawn.load(Ordering::Relaxed)
            && p.asked.load(Ordering::Relaxed) == u64::MAX
            && p.queue_state.load(Ordering::Relaxed) == super::NOT_QUEUED
            && !p.finished()
            && !p.shaders.is_empty()
            && super::super::skipped_shader(&p.shaders).is_none()
    }

    fn refill_pass() {
        if !super::preload_card::under_for_refill() {
            return;
        }
        let taken: Vec<Arc<Pending>> = {
            let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
            kept.iter().filter(|p| released(p)).take(super::preload_card::REFILL_MOST).cloned().collect()
        };
        let mut queued = 0u64;
        for p in &taken {
            if p.asked.compare_exchange(u64::MAX, 0, Ordering::Relaxed, Ordering::Relaxed).is_err() {
                continue;
            }
            p.kept_drawn.store(true, Ordering::Relaxed);
            super::start(p, super::QUEUED);
            queued += 1;
        }
        if queued > 0 {
            REFILLED.fetch_add(queued, Ordering::Relaxed);
        }
    }

    static FILE: OnceLock<super::first_drawn::Lines> = OnceLock::new();
    static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

    pub(super) fn note(p: &Pending) {
        if p.computes() || p.base.is_some() || known().mine.contains(&p.key) {
            return;
        }
        if !SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(p.key.clone()) {
            return;
        }
        FILE.get_or_init(|| super::first_drawn::Lines::of(path())).add(&p.key);
    }

    static HERE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
    static WITHOUT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

    pub(super) fn went_without(first: bool, kept: bool) {
        WITHOUT[0].fetch_add(1, Ordering::Relaxed);
        if first {
            WITHOUT[1].fetch_add(1, Ordering::Relaxed);
            if kept {
                WITHOUT[2].fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    static HERE_ALL: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
    static HERE_KIND: [[AtomicU64; 2]; KINDS] = [const { [const { AtomicU64::new(0) }; 2] }; KINDS];
    const KINDS: usize = 5;

    fn kind_of(p: &Pending) -> usize {
        if p.kept_drawn.load(Ordering::Relaxed) {
            0
        } else if p.base.is_some() {
            1
        } else if p.computes() {
            2
        } else if knows(&p.key) {
            3
        } else {
            4
        }
    }

    pub(super) fn made_here(p: &Pending, took: Duration) {
        let us = took.as_micros() as u64;
        crate::diag::hitch::note_us(crate::diag::hitch::Activity::FirstDrawMakings, us);
        HERE[0].fetch_add(1, Ordering::Relaxed);
        HERE[1].fetch_add(us, Ordering::Relaxed);
        HERE[2].fetch_max(us, Ordering::Relaxed);
        HERE_ALL[0].fetch_add(1, Ordering::Relaxed);
        HERE_ALL[1].fetch_add(us, Ordering::Relaxed);
        if p.kept_drawn.load(Ordering::Relaxed) {
            HERE_ALL[2].fetch_add(1, Ordering::Relaxed);
            HERE_ALL[3].fetch_add(us, Ordering::Relaxed);
        }
        let kind = &HERE_KIND[kind_of(p)];
        kind[0].fetch_add(1, Ordering::Relaxed);
        kind[1].fetch_add(us, Ordering::Relaxed);
    }

    fn kept_line() {
        static SAID: Mutex<Option<(Instant, [u64; 6])>> = Mutex::new(None);
        let (queued, made, refused) = {
            let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
            let made = kept.iter().filter(|p| p.resident() || matches!(p.made.get(), Some(Some(_)))).count() as u64;
            let refused = kept.iter().filter(|p| matches!(p.made.get(), Some(None))).count() as u64;
            (kept.len() as u64, made, refused)
        };
        let [here, here_us, late, late_us] = [0, 1, 2, 3].map(|i| HERE_ALL[i].load(Ordering::Relaxed));
        let refilled = REFILLED.load(Ordering::Relaxed);
        let now = [queued, made, refused, here, late, refilled];
        {
            let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
            if said.as_ref().is_some_and(|(at, last)| *last == now || at.elapsed() < Duration::from_secs(30)) {
                return;
            }
            *said = Some((Instant::now(), now));
        }
        tracing::info!(
            "pipelines drawn in earlier runs: {queued} queued to be made and kept, {made} made and kept, {refused} not made, \
             {} still to make; since the start the title's threads made {here} pipelines at their first draw ({:.0} ms), \
             {late} of them queued to be kept and not made yet ({:.0} ms); queued again under the ceiling after it let \
             them go {refilled} (COROQ_KEPT_REFILL); made past it and kept {} (COROQ_KEPT_PAST_CEILING) (every 30 s at \
             most when it changes)",
            queued.saturating_sub(made + refused),
            here_us as f64 / 1e3,
            late_us as f64 / 1e3,
            super::preload_card::stayed(),
        );
        let k = |i: usize| {
            let [n, us] = [0, 1].map(|j| HERE_KIND[i][j].load(Ordering::Relaxed));
            format!("{n} ({:.0} ms)", us as f64 / 1e3)
        };
        tracing::info!(
            "pipelines made by the title's threads at their first draw since the start, by kind: queued to be kept and \
             not made yet {}, quad mask variants not kept {}, compute {}, graphics an earlier run drew and not kept {}, \
             graphics no earlier run drew {} (with the line above)",
            k(0),
            k(1),
            k(2),
            k(3),
            k(4),
        );
    }

    pub(crate) fn line() {
        let [n, us, most] = [0, 1, 2].map(|i| HERE[i].swap(0, Ordering::Relaxed));
        tracing::info!(
            "pipelines made by the title's threads at their first draw since the last line: {n}, {:.1} ms, the longest {:.1} ms ({} queued after the hold)",
            us as f64 / 1e3,
            most as f64 / 1e3,
            QUEUED.load(Ordering::Relaxed)
        );
        if super::geometry_goes_on() {
            let [draws, pipelines, kept] = [0, 1, 2].map(|i| WITHOUT[i].swap(0, Ordering::Relaxed));
            tracing::info!(
                "pipelines: draws of depth-tested geometry dropped while their pipeline was made since the last line: \
                 {draws}, for {pipelines} pipelines, {kept} of them drawn in earlier runs (COROQ_PIPELINE_GEOMETRY_AHEAD=1)"
            );
        }
        kept_line();
    }
}

mod ahead {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};

    use super::{AVAILABLE, NOT_QUEUED, Pending, QUEUE};

    fn most() -> usize {
        static N: OnceLock<usize> = OnceLock::new();
        *N.get_or_init(|| {
            let n = most_from(std::env::var("COROQ_PIPELINE_SIBLINGS").ok().as_deref());
            if n > 0 {
                tracing::info!(n, "pipelines: a graphics pipeline's first draw queues its siblings to be made ahead (COROQ_PIPELINE_SIBLINGS)");
            }
            n
        })
    }

    fn most_from(asked: Option<&str>) -> usize {
        asked.and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(64)
    }

    pub(super) fn on() -> bool {
        most() > 0
    }

    pub(super) fn at_once() -> usize {
        (super::allowed_workers() / 4).max(1)
    }

    static FAMILIES: Mutex<Option<HashMap<u64, Vec<Arc<Pending>>>>> = Mutex::new(None);

    static COUNT_QUEUED: AtomicU64 = AtomicU64::new(0);
    static COUNT_MADE: AtomicU64 = AtomicU64::new(0);
    static COUNT_ASKED: AtomicU64 = AtomicU64::new(0);
    static COUNT_FOUND: AtomicU64 = AtomicU64::new(0);

    pub(super) fn note(p: &Arc<Pending>) {
        if !on() || p.shaders.is_empty() || p.computes() {
            return;
        }
        let mut families = FAMILIES.lock().unwrap_or_else(|e| e.into_inner());
        families.get_or_insert_with(HashMap::new).entry(p.family).or_default().push(p.clone());
    }

    pub(super) fn first_ask(p: &Arc<Pending>) {
        if !on() {
            return;
        }
        if p.ahead.load(Ordering::Relaxed) {
            COUNT_ASKED.fetch_add(1, Ordering::Relaxed);
            if p.finished() {
                COUNT_FOUND.fetch_add(1, Ordering::Relaxed);
            }
        }
        if p.finished() || p.computes() || p.shaders.is_empty() || super::super::prepare::recording_only() {
            return;
        }
        warm(p);
    }

    fn siblings_of(p: &Arc<Pending>, family: &[Arc<Pending>], most: usize) -> Vec<Arc<Pending>> {
        family
            .iter()
            .filter(|q| {
                !Arc::ptr_eq(q, p)
                    && q.key != p.key
                    && q.queue_state.load(Ordering::Relaxed) == NOT_QUEUED
                    && !q.finished()
                    && super::super::skipped_shader(&q.shaders).is_none()
            })
            .take(most)
            .cloned()
            .collect()
    }

    fn warm(p: &Arc<Pending>) {
        if !super::workers() {
            return;
        }
        let siblings = {
            let families = FAMILIES.lock().unwrap_or_else(|e| e.into_inner());
            let Some(family) = families.as_ref().and_then(|f| f.get(&p.family)) else {
                return;
            };
            siblings_of(p, family, most())
        };
        if siblings.is_empty() {
            return;
        }
        let queued = {
            let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            siblings.iter().filter(|q| queue.push_ahead(q)).count() as u64
        };
        if queued > 0 {
            COUNT_QUEUED.fetch_add(queued, Ordering::Relaxed);
            AVAILABLE.notify_all();
        }
    }

    pub(super) fn made() {
        COUNT_MADE.fetch_add(1, Ordering::Relaxed);
        let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        queue.ahead_now = queue.ahead_now.saturating_sub(1);
        drop(queue);
        AVAILABLE.notify_one();
    }

    pub(super) fn line() {
        if !on() {
            return;
        }
        tracing::info!(
            "pipelines made ahead with a sibling's first draw since the start: {} queued, {} made by the workers, {} drawn since, {} of them found made (COROQ_PIPELINE_SIBLINGS={})",
            COUNT_QUEUED.load(Ordering::Relaxed),
            COUNT_MADE.load(Ordering::Relaxed),
            COUNT_ASKED.load(Ordering::Relaxed),
            COUNT_FOUND.load(Ordering::Relaxed),
            most()
        );
    }
}

use crate::platform::priority_slot::{WorkerSlot, pack_owner, unpack_owner};

thread_local! {
    pub(super) static DEMAND_WORKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

static PIPELINE_WORKER_SLOTS: OnceLock<Box<[WorkerSlot]>> = OnceLock::new();

fn boost_pipeline_owner(p: &Pending) {
    let Some(slots) = PIPELINE_WORKER_SLOTS.get() else { return };
    static PRIORITY: OnceLock<i32> = OnceLock::new();
    let level = *PRIORITY.get_or_init(|| match std::env::var("COROQ_PIPELINE_HOLD_PRIORITY") {
        Ok(v) if v.trim().eq_ignore_ascii_case("normal") => {
            tracing::info!(
                "pipelines: a worker making a pipeline a title thread waits for runs at normal priority meanwhile \
                 (COROQ_PIPELINE_HOLD_PRIORITY=normal)"
            );
            0
        }
        _ => 1,
    });
    donate_priority(p, slots, level);
}

fn donate_priority(p: &Pending, slots: &[WorkerSlot], level: i32) {
    let Some((index, epoch)) = unpack_owner(p.owner.load(Ordering::Acquire)) else { return };
    let Some(slot) = slots.get(index) else { return };
    slot.boost_if_epoch_with(epoch, false, |handle, _, _| {
        handle != 0 && unsafe { windows_sys::Win32::System::Threading::SetThreadPriority(handle as _, level) != 0 }
    });
}

struct PipelineOwnerGuard<'a> {
    p: Arc<Pending>,
    slot: &'a WorkerSlot,
    token: u64,
    requested: bool,
    bulk: bool,
    current_bulk: &'a mut Option<bool>,
}

impl<'a> PipelineOwnerGuard<'a> {
    fn begin(
        p: Arc<Pending>,
        slot: &'a WorkerSlot,
        index: usize,
        requested: bool,
        bulk: bool,
        current_bulk: &'a mut Option<bool>,
    ) -> Self {
        let token = pack_owner(index, slot.begin_recording());
        p.owner.store(token, Ordering::Release);
        Self { p, slot, token, requested, bulk, current_bulk }
    }

    fn prepare(&mut self) {
        let current_bulk = &mut *self.current_bulk;
        if *current_bulk != Some(self.bulk) || self.requested && !self.bulk {
            self.slot.if_unboosted(|| {
                sync_worker_priority(self.bulk, current_bulk);
                if self.requested && !self.bulk {
                    set_compile_priority(0);
                }
            });
        }
    }
}

fn set_compile_priority(level: i32) -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
    unsafe { SetThreadPriority(GetCurrentThread(), level) != 0 }
}

impl Drop for PipelineOwnerGuard<'_> {
    fn drop(&mut self) {
        let _ = self.p.owner.compare_exchange(self.token, 0, Ordering::Release, Ordering::Relaxed);
        self.slot.end_recording();
        if self.slot.is_boosted() {
            *self.current_bulk = None;
        }
        let baseline = if self.bulk { 0 } else { -1 };
        let restored = self.slot.ensure_normal_with(|_, _, _| set_compile_priority(baseline));
        if !restored && self.requested && !self.bulk {
            set_compile_priority(baseline);
        }
    }
}

fn bulk_building() -> bool {
    HOLD.load(Ordering::Relaxed) || AT_PHASES.load(Ordering::Relaxed)
}

fn before_the_phases(hold: bool, at_phases: bool) -> bool {
    hold && !at_phases
}

fn behind_the_load() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    before_the_phases(HOLD.load(Ordering::Relaxed), AT_PHASES.load(Ordering::Relaxed))
        && *ON.get_or_init(|| {
            let on = std::env::var("COROQ_PIPELINES_GIVE_WAY").is_ok_and(|v| v.trim() == "1");
            tracing::info!(
                on,
                "pipelines: until the menu's hold ends or the render phases wait for them, the workers run below the \
                 title's threads, save for the one a draw or a dispatch waits for (COROQ_PIPELINES_GIVE_WAY=1; unset, as \
                 before: at the same priority)"
            );
            on
        })
}

fn at_the_loads_priority() -> bool {
    bulk_building() && !behind_the_load()
}

pub(super) fn trims_go_first() -> bool {
    recovery_on() && bulk_building()
}

fn sync_worker_priority(bulk: bool, current_bulk: &mut Option<bool>) {
    use windows_sys::Win32::System::Threading::{THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL};
    if *current_bulk == Some(bulk) {
        return;
    }
    *current_bulk = Some(bulk);
    set_compile_priority(if bulk { THREAD_PRIORITY_NORMAL } else { THREAD_PRIORITY_BELOW_NORMAL });
}

mod boost {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Instant;

    use super::Pending;

    static WAITS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
    static WAITS_ALL: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

    pub(super) fn waits_since_start() -> [u64; 3] {
        [WAITS_ALL[0].load(Ordering::Relaxed), WAITS_ALL[1].load(Ordering::Relaxed), WAITS_ALL[2].swap(0, Ordering::Relaxed)]
    }

    pub(super) struct Waiting<'a> {
        p: &'a Pending,
        began: Instant,
    }

    impl<'a> Waiting<'a> {
        pub(super) fn begin(p: &'a Pending) -> Waiting<'a> {
            super::placement::lift(p);
            p.waiters.fetch_add(1, Ordering::SeqCst);
            Waiting { p, began: Instant::now() }
        }
    }

    impl Drop for Waiting<'_> {
        fn drop(&mut self) {
            let us = self.began.elapsed().as_micros() as u64;
            WAITS[0].fetch_add(1, Ordering::Relaxed);
            WAITS[1].fetch_add(us, Ordering::Relaxed);
            WAITS[2].fetch_max(us, Ordering::Relaxed);
            WAITS_ALL[0].fetch_add(1, Ordering::Relaxed);
            WAITS_ALL[1].fetch_add(us, Ordering::Relaxed);
            WAITS_ALL[2].fetch_max(us, Ordering::Relaxed);
            crate::diag::hitch::note_us(crate::diag::hitch::Activity::PipelineWaits, us);
            self.p.waiters.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub(super) fn line() {
        let [n, us, most] = [0, 1, 2].map(|i| WAITS[i].swap(0, Ordering::Relaxed));
        tracing::info!(
            "title threads waited for pipelines they did not make since the last line: {n} waits, {:.1} ms, the longest {:.1} ms",
            us as f64 / 1e3,
            most as f64 / 1e3,
        );
    }
}

pub(crate) fn first_draw_line() {
    drawn::line();
    world_load::line();
    needed::line();
    ahead::line();
    boost::line();
    busy_line();
}

#[cfg(test)]
mod owner_tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority};

    fn priority() -> i32 {
        unsafe { GetThreadPriority(GetCurrentThread()) }
    }

    #[test]
    fn requested_jobs_run_normal_and_only_the_matching_owner_inherits_priority() {
        std::thread::spawn(|| {
            let slots = [WorkerSlot::new(), WorkerSlot::new()];
            let _registered = slots[1].register_current_thread();
            let mut current = Some(false);
            assert!(set_compile_priority(-1));
            for requested in [false, true] {
                let p = Arc::new(Pending::new(Vec::new(), None));
                let mut guard = PipelineOwnerGuard::begin(p.clone(), &slots[1], 1, requested, false, &mut current);
                guard.prepare();
                assert_eq!(priority(), if requested { 0 } else { -1 });
                std::thread::scope(|s| {
                    s.spawn(|| donate_priority(&p, &slots, 1)).join().unwrap();
                });
                assert_eq!(priority(), 1);
                guard.prepare();
                assert_eq!(priority(), 1);
                drop(guard);
                assert_eq!(current, None);
                assert_eq!(priority(), -1);
                assert_eq!(p.owner.load(Ordering::Acquire), 0);
            }
        })
        .join()
        .unwrap();
    }

    #[test]
    fn donation_before_bulk_prepare_does_not_leave_gameplay_at_normal_priority() {
        std::thread::spawn(|| {
            let slots = [WorkerSlot::new()];
            let _registered = slots[0].register_current_thread();
            let mut current = Some(false);
            assert!(set_compile_priority(-1));
            let p = Arc::new(Pending::new(Vec::new(), None));
            let mut job = PipelineOwnerGuard::begin(p.clone(), &slots[0], 0, false, true, &mut current);
            donate_priority(&p, &slots, 1);
            job.prepare();
            drop(job);
            assert_eq!(current, None);
            sync_worker_priority(false, &mut current);
            assert_eq!(priority(), -1);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn while_the_title_loads_only_the_pipeline_it_waits_for_is_made_at_its_priority() {
        std::thread::spawn(|| {
            let slots = [WorkerSlot::new()];
            let _registered = slots[0].register_current_thread();
            let noted = || {
                let p = Pending::new(Vec::new(), None);
                p.asked.store(0, Ordering::Relaxed);
                p.slow.store(true, Ordering::Relaxed);
                Arc::new(p)
            };
            let priority_of = |p: &Arc<Pending>, behind: bool| {
                let mut current = Some(false);
                assert!(set_compile_priority(-1));
                let with_the_title = p.goes_with_the_title(true, behind);
                let mut job = PipelineOwnerGuard::begin(p.clone(), &slots[0], 0, with_the_title, false, &mut current);
                job.prepare();
                priority()
            };
            let (nobody, a_draw) = (noted(), noted());
            assert_eq!(a_draw.met_by_a_draw(7), [true, false]);
            assert_eq!([priority_of(&nobody, true), priority_of(&a_draw, true)], [-1, 0]);
            assert_eq!([priority_of(&nobody, false), priority_of(&a_draw, false)], [0, 0]);
            assert!(!a_draw.goes_with_the_title(false, false));
        })
        .join()
        .unwrap();
        assert!(before_the_phases(true, false));
        assert!(!before_the_phases(true, true) && !before_the_phases(false, false) && !before_the_phases(false, true));
    }

    #[test]
    fn a_finishing_pipeline_rejects_late_donations_and_keeps_its_successor() {
        std::thread::spawn(|| {
            let slots = [WorkerSlot::new(), WorkerSlot::new()];
            let _registered = slots[0].register_current_thread();
            assert!(set_compile_priority(-1));
            let p = Arc::new(Pending::new(Vec::new(), None));
            std::thread::scope(|s| {
                let booster = s.spawn(|| {
                    for _ in 0..2000 {
                        donate_priority(&p, &slots, 1);
                    }
                });
                let (mut a, mut b) = (None, None);
                for _ in 0..200 {
                    let first = PipelineOwnerGuard::begin(p.clone(), &slots[0], 0, false, false, &mut a);
                    let next = PipelineOwnerGuard::begin(p.clone(), &slots[1], 1, false, false, &mut b);
                    drop(first);
                    assert_eq!(p.owner.load(Ordering::Acquire), next.token);
                    drop(next);
                }
                booster.join().unwrap();
            });
            assert_eq!(priority(), -1);
        })
        .join()
        .unwrap();
    }
}

#[cfg(test)]
mod world_drawn_tests {
    use super::*;

    #[test]
    fn a_pipeline_of_the_worlds_load_is_remembered_at_its_first_draw() {
        for (key, world, asked, noted) in [
            ("world load, drawn", true, 0, true),
            ("kept from earlier runs, drawn", false, 0, false),
            ("left to its first draw", false, u64::MAX, true),
        ] {
            let p = Arc::new(Pending { key: key.to_owned(), ..Pending::new(Vec::new(), None) });
            p.world.store(world, Ordering::Relaxed);
            p.asked.store(asked, Ordering::Relaxed);
            assert!(p.made.set(None).is_ok());
            assert!(!drawn::noted_now(key));
            assert!(ready(&p).is_none());
            assert_eq!(drawn::noted_now(key), noted, "{key}");
        }
    }
}

#[cfg(test)]
mod kept_once_made_tests {
    use super::*;

    const EACH: [(bool, bool); 2] = [(true, false), (false, true)];

    fn ahead(name: &str, earlier_runs: bool) -> Arc<Pending> {
        let p = Pending { key: name.to_owned(), ..Pending::new(Vec::new(), None) };
        p.asked.store(0, Ordering::Relaxed);
        p.queue_state.store(MAKING, Ordering::Relaxed);
        if earlier_runs { &p.kept_drawn } else { &p.world }.store(true, Ordering::Relaxed);
        Arc::new(p)
    }

    fn marked(p: &Pending) -> bool {
        p.kept_drawn.load(Ordering::Relaxed) || p.world.load(Ordering::Relaxed)
    }

    #[test]
    fn short_of_memory_only_one_that_no_draw_waits_for_is_let_go() {
        for (over_ceiling, world_dropped) in EACH {
            let p = ahead("nobody drew it", over_ceiling);
            assert!(!p.kept_once_made(false, over_ceiling, world_dropped));
            assert_eq!((p.asked.load(Ordering::Relaxed), p.queue_state.load(Ordering::Relaxed)), (u64::MAX, NOT_QUEUED));
            assert!(!marked(&p));

            let p = ahead("memory is not short", over_ceiling);
            assert!(p.kept_once_made(false, false, false) && marked(&p));

            let p = ahead("a draw met it", over_ceiling);
            p.noted_recent.store(true, Ordering::SeqCst);
            assert!(p.kept_once_made(false, over_ceiling, world_dropped), "the draw goes without it");
            assert_eq!((p.asked.load(Ordering::Relaxed), p.queue_state.load(Ordering::Relaxed)), (0, MAKING));
            assert!(marked(&p));

            let p = ahead("a thread waits for it", over_ceiling);
            let waiting = boost::Waiting::begin(&p);
            assert!(p.kept_once_made(false, over_ceiling, world_dropped), "the thread that waits gets nothing");
            drop(waiting);
        }
    }

    #[test]
    fn a_draw_that_comes_as_it_is_let_go_asks_for_it_again() {
        const TURNS: usize = 4_000;
        for (over_ceiling, world_dropped) in EACH {
            let all: Vec<_> = (0..TURNS).map(|n| ahead(&format!("turn {n}"), over_ceiling)).collect();
            let together = std::sync::Barrier::new(2);
            let kept: Vec<bool> = std::thread::scope(|s| {
                s.spawn(|| {
                    for p in &all {
                        together.wait();
                        p.met_by_a_draw(7);
                    }
                });
                all.iter()
                    .map(|p| {
                        together.wait();
                        p.kept_once_made(false, over_ceiling, world_dropped)
                    })
                    .collect()
            });
            for (p, kept) in all.iter().zip(&kept) {
                let asked = p.asked.load(Ordering::Relaxed);
                assert_ne!(asked, u64::MAX, "{}: kept {kept}, and the next making would let it go again", p.key);
            }
        }
    }
}

#[cfg(test)]
mod behind_tests {
    use super::*;

    fn world(key: &str) -> Arc<Pending> {
        let p = Pending { key: key.to_owned(), ..Pending::new(Vec::new(), None) };
        p.asked.store(0, Ordering::Relaxed);
        p.world.store(true, Ordering::Relaxed);
        Arc::new(p)
    }

    fn taken(queue: &mut Queue, background: usize, behind: usize) -> Option<(String, bool)> {
        queue.pop_within(|| background, || behind).map(|(p, ahead)| (p.key.clone(), ahead))
    }

    #[test]
    fn those_behind_are_made_after_all_the_others_and_within_their_own_limit() {
        let mut queue = Queue::new();
        let (first, second, listed, compute) = (world("first"), world("second"), world("listed"), world("compute"));
        for p in [&first, &second] {
            assert!(queue.push_behind(p));
            assert!(!queue.push_behind(p));
            assert!(!p.ahead.load(Ordering::Relaxed));
        }
        assert_eq!(queue.push(&listed, QUEUED), Some(true));
        assert!(queue.push_ahead(&compute));
        assert_eq!(taken(&mut queue, 2, 1), Some(("listed".to_owned(), false)));
        assert_eq!(taken(&mut queue, 2, 1), Some(("compute".to_owned(), true)));
        assert_eq!(taken(&mut queue, 2, 1), None);
        assert!(queue.has_work());
        assert_eq!(taken(&mut queue, 0, 2), Some(("first".to_owned(), true)));
        assert_eq!(queue.ahead_now, 2);
        assert_eq!(taken(&mut queue, 8, 2), None);
        assert_eq!(taken(&mut queue, 8, 3), Some(("second".to_owned(), true)));
        assert!(!queue.has_work());
    }

    #[test]
    fn a_draw_takes_one_from_behind_to_the_front_where_it_is_waited_for() {
        let mut queue = Queue::new();
        let (first, second, listed) = (world("first"), world("second"), world("listed"));
        assert!(queue.push_behind(&first) && queue.push_behind(&second));
        assert_eq!(queue.push(&listed, QUEUED), Some(true));
        assert_eq!(queue.push(&second, REQUESTED), Some(true));
        assert_eq!(taken(&mut queue, 1, 1), Some(("second".to_owned(), false)));
        assert_eq!(taken(&mut queue, 1, 1), Some(("listed".to_owned(), false)));
        assert_eq!(taken(&mut queue, 1, 1), Some(("first".to_owned(), true)));
        assert_eq!(taken(&mut queue, 8, 8), None);
        assert!(!queue.has_work());
    }

    #[test]
    fn one_that_could_not_be_made_yet_goes_back_behind_unless_a_draw_or_the_hold_waits_for_it() {
        let mut queue = Queue::new();
        let p = world("again");
        let turn = |queue: &mut Queue| {
            assert_eq!(taken(queue, 1, 1), Some(("again".to_owned(), true)));
            queue.restore(&p, true)
        };
        assert!(queue.push_behind(&p));
        assert!(!turn(&mut queue));
        assert_eq!((queue.ahead_now, queue.behind.len()), (0, 1));
        for waited_for in [&p.slow, &p.noted_recent, &p.kept_drawn] {
            waited_for.store(true, Ordering::Relaxed);
            p.world.store(!p.kept_drawn.load(Ordering::Relaxed), Ordering::Relaxed);
            assert!(turn(&mut queue));
            assert_eq!(p.queue_state.load(Ordering::Relaxed), REQUESTED);
            assert_eq!(taken(&mut queue, 1, 1), Some(("again".to_owned(), false)));
            waited_for.store(false, Ordering::Relaxed);
            p.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
            assert!(queue.push_behind(&p));
        }
    }

    #[test]
    fn a_small_processor_keeps_them_until_the_world_is_drawn() {
        use background::behind_limit;
        assert_eq!(behind_limit(7, false, false, false), 7);
        assert_eq!(behind_limit(2, true, false, false), 0);
        assert_eq!(behind_limit(2, true, true, false), 2);
        assert_eq!(behind_limit(7, false, true, true), 2);
    }

    #[test]
    fn the_menus_hold_lends_three_quarters_of_the_workers_and_its_end_waits_for_what_is_left() {
        assert_eq!([30, 10, 6, 2, 1].map(background::in_hold_limit), [22, 7, 4, 1, 1]);
        let mut queue = Queue::new();
        let (first, second, third) = (world("first"), world("second"), world("third"));
        assert!([&first, &second, &third].iter().all(|p| queue.push_behind(p)));
        assert_eq!(taken(&mut queue, 1, 2), Some(("first".to_owned(), true)));
        assert_eq!(queue.push(&first, QUEUED), None);
        assert_eq!(queue.push(&third, QUEUED), Some(true));
        assert_eq!(taken(&mut queue, 1, 2), Some(("third".to_owned(), false)));
        assert_eq!(taken(&mut queue, 1, 2), Some(("second".to_owned(), true)));
        assert!(taken(&mut queue, 9, 9).is_none() && !queue.has_work());
    }
}

#[cfg(test)]
mod noted_slow_tests {
    use super::*;

    fn named(key: &str) -> Arc<Pending> {
        Arc::new(Pending { key: key.to_owned(), ..Pending::new(Vec::new(), None) })
    }

    fn taken(queue: &mut Queue, for_draws_alone: bool) -> Option<String> {
        let p = if for_draws_alone { queue.pop_requested() } else { queue.pop_within(|| 1, || 1).map(|(p, _)| p) };
        p.map(|p| p.key.clone())
    }

    #[test]
    fn one_that_a_draw_waits_for_is_made_before_the_slower_ones_nothing_waits_for() {
        for for_draws_alone in [false, true] {
            let mut queue = Queue::new();
            let [slowest, slower, slow, listed] = ["slowest", "slower", "slow", "listed"].map(named);
            assert_eq!(queue.push(&listed, QUEUED), Some(true));
            for (p, ms) in [(&slow, 3_793), (&slowest, 10_499), (&slower, 9_177)] {
                assert_eq!(queue.push_slow(p, ms), Some(true));
                assert_eq!(queue.push_slow(p, ms), None);
                assert_eq!(queue.push(p, QUEUED), None);
            }
            assert_eq!(queue.push(&slow, REQUESTED), Some(false), "it is counted among those to make already");
            assert_eq!(queue.push(&slow, REQUESTED), None, "each draw asks for it");
            assert_eq!(queue.push_slow(&slow, 3_793), None);
            for key in ["slow", "slowest", "slower"] {
                assert_eq!(taken(&mut queue, for_draws_alone).as_deref(), Some(key));
            }
            assert_eq!(taken(&mut queue, false).as_deref(), Some("listed"));
            assert!(!queue.has_work());
        }
    }

    #[test]
    fn the_render_phases_wait_for_one_asked_for_or_noted_slow_not_for_its_old_place() {
        let mut queue = Queue::new();
        let [slow, listed] = ["slow", "listed"].map(named);
        assert_eq!(queue.push(&listed, QUEUED), Some(true));
        assert!(!queue.holds_one_asked_or_slow());
        assert_eq!(queue.push_slow(&slow, 3_793), Some(true));
        assert!(queue.holds_one_asked_or_slow());
        assert_eq!(queue.push(&slow, REQUESTED), Some(false));
        assert!(queue.holds_one_asked_or_slow());
        assert_eq!(taken(&mut queue, false).as_deref(), Some("slow"));
        assert!(!queue.slow.is_empty() && !queue.holds_one_asked_or_slow());
        assert_eq!(taken(&mut queue, false).as_deref(), Some("listed"));
    }

    #[test]
    fn its_old_place_among_the_slow_ones_gives_nothing_more() {
        let mut queue = Queue::new();
        let [slowest, asked] = ["slowest", "asked"].map(named);
        assert_eq!([queue.push_slow(&slowest, 9_177), queue.push_slow(&asked, 3_793)], [Some(true); 2]);
        assert_eq!(queue.push(&asked, REQUESTED), Some(false));
        assert_eq!(taken(&mut queue, false).as_deref(), Some("asked"));
        asked.slow.store(true, Ordering::Relaxed);
        assert!(!queue.restore(&asked, false));
        assert_eq!(taken(&mut queue, false).as_deref(), Some("asked"));
        assert_eq!(taken(&mut queue, false).as_deref(), Some("slowest"));
        assert_eq!(taken(&mut queue, false), None);
        assert!(!queue.has_work());
    }
}

#[cfg(test)]
mod refused_tests {
    use super::*;

    #[test]
    fn a_pipeline_is_refused_only_once_the_answer_is_no() {
        let p = Arc::new(Pending::new(Vec::new(), None));
        assert!(!p.refused());
        p.asked.store(12, Ordering::Relaxed);
        assert!(!p.refused());
        assert!(p.made.set(None).is_ok());
        assert!(p.refused());
        let panicked = Pending::quad_of(&p);
        panicked.asked.store(12, Ordering::Relaxed);
        assert!(panicked.catch_make(|| panic!("test")));
        assert!(panicked.refused());
    }

    #[test]
    fn a_pipeline_that_will_be_made_again_is_not_refused_yet() {
        let p = Pending::new(Vec::new(), None);
        assert!(!p.refused_unless(|_| panic!("asked before the answer")));
        assert!(p.made.set(None).is_ok());
        assert!(!p.refused_unless(|key| key == p.key()));
        assert!(p.refused_unless(|_| false));
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn the_workers_and_the_trimmer_measure_the_memory_side_by_side() {
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    crate::pipeline::guard::TEST_VENDOR.set(Some(0x10DE));
                    let most = worker_plan().most;
                    for _ in 0..500 {
                        assert!((1..=most).contains(&allowed_workers()));
                    }
                });
            }
            s.spawn(|| {
                for _ in 0..100 {
                    let before = HEADROOM.generation();
                    memory_freed();
                    assert_eq!(HEADROOM.generation() > before, recovering());
                    under_memory_floor();
                    ram_short();
                }
            });
        });
    }
}

#[cfg(test)]
mod decoration_tests {
    use super::*;

    fn drawn_by(stage: &'static str, name: &str) -> Pending {
        let container = format!("\0{name}_Wrapped\0rest").into_bytes();
        Pending::new(vec![super::super::containers::shader(stage, &container)], None)
    }

    #[test]
    fn every_form_of_a_characters_decorations_is_waited_for() {
        let mut forms = vec!["PS_BakeDecorations_0656b4af".to_owned(), "PS_DecorationBlend_709f1f6f".to_owned()];
        for form in 0..16 {
            forms.push(format!("PS_BakeDecorations_{form:04b}_b1e4d949"));
            forms.push(format!("PS_BakeDecorations_{form:04b}_583f45fe"));
            forms.push(format!("PS_DecorationBlend_{form:04b}_ff00f5de"));
        }
        for form in &forms {
            let p = drawn_by("pixel", form);
            assert!(p.bakes() && p.lasting(), "{form}");
            assert_eq!(p.made_for(), pressure::For::Bake, "{form}");
            assert!(Pending::quad_of(&Arc::new(p)).bakes(), "{form}");
        }
    }

    #[test]
    fn a_program_that_draws_every_frame_is_not_a_bake() {
        for name in ["PS_DeferredTextured_c5fd36bb", "PS_Decal_Dynamic_Forward_0123abcd", "PS_Composite_97148495"] {
            assert!(!drawn_by("pixel", name).bakes(), "{name}");
        }
        assert!(!drawn_by("mesh", "MSNC_VS_BakeDecorations_b1e4d949").bakes());
    }
}

#[cfg(test)]
mod worker_setting_tests {
    use super::{Workers, capped};

    const EIGHT_CORES: Workers = Workers { most: 14, start: 14, forced: false, in_play: 0 };

    #[test]
    fn the_players_setting_counts_once_the_world_runs() {
        let held = capped(EIGHT_CORES, 4, true);
        assert_eq!((held.most, held.start), (14, 14));
        let at = |phases, shown| held.staying(16, phases, || true, || shown);
        assert_eq!([at(false, false), at(true, false), at(false, true), at(true, true)], [14, 4, 4, 4]);
        assert_eq!(held.staying(16, true, || false, || false), 4);
    }

    #[test]
    fn nothing_asked_leaves_the_automatic_number() {
        let plan = capped(EIGHT_CORES, 0, true);
        assert_eq!(plan, EIGHT_CORES);
        assert_eq!(plan.staying(16, false, || true, || true), 14);
        assert_eq!(plan.staying(16, true, || true, || true), 12);
        assert_eq!(plan.staying(16, true, || false, || true), 14);
    }

    #[test]
    fn a_setting_never_adds_a_worker() {
        let two = Workers { most: 2, start: 2, ..EIGHT_CORES };
        assert_eq!(capped(two, 4, true).staying(4, true, || true, || true), 2);
    }

    #[test]
    fn turned_off_it_holds_the_loading_too() {
        let held = capped(EIGHT_CORES, 4, false);
        assert_eq!((held.most, held.start, held.in_play), (4, 4, 0));
        assert_eq!(held.staying(16, false, || true, || false), 4);
    }

    #[test]
    fn a_forced_number_stays_whole() {
        let forced = Workers { forced: true, ..EIGHT_CORES };
        assert_eq!(capped(forced, 4, true), forced);
        assert_eq!(forced.staying(16, true, || true, || true), 14);
    }
}

#[cfg(test)]
mod shadow_tests {
    use super::{shadow_named, worker_stack};

    #[test]
    fn shadow_programs_are_found_by_the_titles_name() {
        assert!(shadow_named(b"\0\x07MS_VS_CascadeShadows_draw_0123456789abcdef_Wrapped\0rest"));
        assert!(shadow_named(b"PS_LocalShadowTiles_0123_Wrapped"));
        assert!(!shadow_named(b"\0PS_DeferredLighting_0123_Wrapped\0Shadow"));
        assert!(!shadow_named(b"no name here: Shadow"));
    }

    #[test]
    fn workers_reserve_eight_mib_unless_told_otherwise() {
        assert_eq!(worker_stack(None), Some(8 << 20));
        assert_eq!(worker_stack(Some("")), Some(8 << 20));
        assert_eq!(worker_stack(Some("0")), None);
        assert_eq!(worker_stack(Some("16")), Some(16 << 20));
        assert_eq!(worker_stack(Some("4096")), Some(1024 << 20));
        assert_eq!(worker_stack(Some("x")), Some(8 << 20));
    }
}
