// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use coroq_shader::emit::key;

use super::super::super::host::HostPipeline;
use super::super::super::{blobs, created, shader_cache, shader_replace};
use super::super::{Job, Plan, Taken, holding};

pub type Names = BTreeMap<String, Option<String>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choice {
    pub signature: [u8; 16],
    pub one_in: Option<u64>,
    pub programs: HashSet<String>,
    pub keys: HashSet<String>,
}

impl Choice {
    fn of<'a>(&self, plan: &'a Plan) -> Vec<&'a Job> {
        let holding = holding(&plan.list, |hash| self.programs.contains(hash));
        plan.jobs.iter().filter(|job| holding.contains(&job.record) || self.takes(&job.key)).collect()
    }

    pub(super) fn takes(&self, key: &str) -> bool {
        self.keys.contains(key) || self.one_in.is_some_and(|one_in| one_of(key, one_in))
    }
}

fn one_of(key: &str, one_in: u64) -> bool {
    let [a, b, c, d, e, f, g, h, ..] = *blake3::hash(key.as_bytes()).as_bytes();
    u64::from_le_bytes([a, b, c, d, e, f, g, h]).is_multiple_of(one_in.max(1))
}

pub fn of_pipelines(pipelines: &Path, shared: &Path, translations: &Path, choice: &Choice, jobs: usize) -> Result<Names, String> {
    blobs::use_shared_store(shared.to_owned());
    blobs::use_pipeline_cache(pipelines.to_owned());
    shader_cache::use_shader_cache(translations.to_owned());
    shader_replace::open()?;
    let settled = || key::signature_of(&key::effective_settings()) == choice.signature;
    if !settled() {
        return Err("the shaders are not those of the form asked".into());
    }
    let mut plan = Plan::load(Taken::None).map_err(|e| format!("{e:#}"))?;
    plan.set_waiting_apart();
    let containers = plan.containers();
    let asked = choice.of(&plan);
    let (names, next) = (Mutex::new(Names::new()), AtomicUsize::new(0));
    let work = || {
        let mut resolution = created::Resolution::default();
        while let Some(job) = asked.get(next.fetch_add(1, Ordering::Relaxed)) {
            let item = &plan.list[job.record];
            let Some(shaders) = item.shaders(containers, &mut resolution) else { continue };
            let made = || drop(HostPipeline::with_replacements(&shaders, item.graphics().as_deref(), job.quad));
            let name = blobs::name_alone(made);
            names.lock().unwrap_or_else(|e| e.into_inner()).insert(job.key.clone(), name);
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(work);
        }
    });
    if !settled() {
        return Err("the settings of the shaders moved meanwhile".into());
    }
    Ok(names.into_inner().unwrap_or_else(|e| e.into_inner()))
}
