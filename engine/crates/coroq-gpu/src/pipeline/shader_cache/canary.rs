// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use super::super::content_cache::Cache;
use super::measure::{self, Form};
use super::output::{Basis, Lookup};
use super::body;
use coroq_shader::emit::key::Covered;
use coroq_shader::emit::{HostShader, was};

const CANARY_LIMIT: usize = 8;

struct Canary {
    container: Vec<u8>,
    form: Covered,
    lookup: Lookup,
    cache: Cache,
}

impl Canary {
    fn replay(&self, translate: impl FnOnce() -> Result<HostShader, String>) -> Result<bool, String> {
        let lookup = &self.lookup;
        if !lookup.allowed() {
            return Ok(false);
        }
        let Basis::Output { digest, .. } = lookup.basis else {
            return Ok(false);
        };
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| translate().map(|s| body::encode(&s))))
            .ok()
            .and_then(Result::ok);
        let actual = made.as_deref().map(body::digest_body_bytes);
        if actual != Some(digest) {
            if let Some(trust) = &lookup.trust {
                trust.reject(&self.container, Form::of(self.form).name(), lookup.basis, actual);
            }
            if let Some(made) = made.filter(|_| !lookup.before) {
                self.cache
                    .put(&lookup.source, &body::bind(&lookup.source, made))
                    .map_err(|e| format!("{e:#}"))?;
            }
            return Err("translation canary mismatch".into());
        }
        Ok(true)
    }
}

struct Worker {
    tx: std::sync::mpsc::SyncSender<Canary>,
    join: std::thread::JoinHandle<Result<usize, String>>,
}

impl Worker {
    fn start() -> Result<Self, String> {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Canary>(CANARY_LIMIT);
        let join = std::thread::Builder::new()
            .name("coroq-translation-canary".into())
            .spawn(move || {
                use windows_sys::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
                };
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
                let mut completed = 0;
                for job in rx.into_iter().take(CANARY_LIMIT) {
                    let made = || measure::translate_form(&job.container, Form::of(job.form)).map_err(|e| e.to_string());
                    let translate = || if job.lookup.before { was::as_it_was(made) } else { made() };
                    if job.replay(translate)? {
                        completed += 1;
                    }
                }
                Ok(completed)
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { tx, join })
    }
}

pub(super) struct Canaries {
    eligible: AtomicUsize,
    worker: Mutex<Option<Result<Worker, String>>>,
    result: OnceLock<Result<usize, String>>,
}

impl Canaries {
    pub(super) const fn new() -> Self {
        Self {
            eligible: AtomicUsize::new(0),
            worker: Mutex::new(None),
            result: OnceLock::new(),
        }
    }

    pub(super) fn enqueue(&self, container: &[u8], form: Covered, lookup: &Lookup, cache: &Cache) {
        if self.eligible.fetch_add(1, Ordering::Relaxed) >= CANARY_LIMIT {
            return;
        }
        let mut worker = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(worker) = worker.get_or_insert_with(Worker::start) {
            let job = Canary {
                container: container.to_vec(),
                form,
                lookup: lookup.clone(),
                cache: cache.clone(),
            };
            if worker.tx.try_send(job).is_err() {
                tracing::warn!("shader cache: the translation canaries stopped early");
            }
        }
    }

    pub(super) fn finish(&self) -> Result<usize, String> {
        self.result
            .get_or_init(|| {
                let expected = self.eligible.load(Ordering::Acquire).min(CANARY_LIMIT);
                let worker = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take().transpose()?;
                let completed = if let Some(Worker { tx, join }) = worker {
                    drop(tx);
                    join.join().map_err(|_| "translation canary panicked")??
                } else {
                    0
                };
                if completed != expected {
                    return Err(format!("incomplete translation canaries: {completed}/{expected}"));
                }
                Ok(completed)
            })
            .clone()
    }
}
