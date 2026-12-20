// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATES,
};

use crate::host::FastMap;

pub(super) fn mip_index() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_MIP_INDEX").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "mip handles: the textures a list already met are found {} (COROQ_MIP_INDEX{})",
            if on { "by an index of their identities" } else { "by a walk over them" },
            if on { "=0: by a walk, as before" } else { "=0" }
        );
        on
    })
}

pub(super) fn copy_guard() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("COROQ_MIP_COPY_GUARD").is_none_or(|v| v != "0");
        tracing::info!(
            target: "coroq_gpu::host",
            on,
            "mip handles: a texture a heap evacuation could not copy into {} (COROQ_MIP_COPY_GUARD{})",
            if on { "is not shown: its handle keeps the texture it shows" } else { "is shown all the same" },
            if on { "=0: shown all the same, as before" } else { "=0" }
        );
        on
    })
}

pub(super) trait MipTexture: Clone {
    type Made;
    fn key(&self) -> usize;
    fn meet(&self) -> Option<(Self::Made, D3D12_RESOURCE_STATES)>;
    fn rest(&self) -> D3D12_RESOURCE_STATES;
}

pub(super) enum Planned<'a, T> {
    Upload {
        into: &'a T,
    },
    Copy {
        from: &'a T,
        into: &'a T,
        subresources: &'a [(u32, u32)],
    },
    Shows {
        handle: u64,
        change: Option<u64>,
        hosted: &'a T,
    },
}

pub(super) trait MipOp {
    type Texture: MipTexture;
    fn planned(&self) -> Planned<'_, Self::Texture>;
}

pub(super) enum Step<'a, O, M> {
    Upload { op: &'a O, into: Option<&'a M> },
    Copy { from: &'a M, into: &'a M, subresources: &'a [(u32, u32)] },
}

pub(super) trait MipRecord<O: MipOp> {
    fn transition(&mut self, made: &<O::Texture as MipTexture>::Made, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES);
    fn flush(&mut self);
    fn upload(&mut self, op: &O, into: Option<&<O::Texture as MipTexture>::Made>);
    fn copy(
        &mut self,
        from: &<O::Texture as MipTexture>::Made,
        into: &<O::Texture as MipTexture>::Made,
        subresources: &[(u32, u32)],
    );
    fn shows(&mut self, handle: u64, change: Option<u64>, hosted: &O::Texture);
    fn kept(&mut self, handle: u64, change: Option<u64>, hosted: &O::Texture, from: &O::Texture);
    fn wave(&mut self, steps: &[Step<'_, O, <O::Texture as MipTexture>::Made>]) {
        for step in steps {
            match *step {
                Step::Upload { op, into } => self.upload(op, into),
                Step::Copy { from, into, subresources } => self.copy(from, into, subresources),
            }
        }
    }
}

pub(super) struct Met<T: MipTexture> {
    key: usize,
    pub(super) texture: T,
    pub(super) made: T::Made,
    pub(super) state: D3D12_RESOURCE_STATES,
}

pub(super) struct MipTargets<T: MipTexture> {
    met: Vec<Met<T>>,
    by_key: Option<FastMap<usize, usize>>,
}

impl<T: MipTexture> MipTargets<T> {
    pub(super) fn new(indexed: bool) -> Self {
        MipTargets { met: Vec::new(), by_key: indexed.then(FastMap::default) }
    }

    pub(super) fn find(&mut self, texture: &T) -> Option<usize> {
        let key = texture.key();
        let found = match &self.by_key {
            Some(by_key) => by_key.get(&key).copied(),
            None => self.met.iter().position(|m| m.key == key),
        };
        if found.is_some() {
            return found;
        }
        let (made, state) = texture.meet()?;
        let at = self.met.len();
        self.met.push(Met { key, texture: texture.clone(), made, state });
        if let Some(by_key) = &mut self.by_key {
            by_key.insert(key, at);
        }
        Some(at)
    }

    fn set_state<O: MipOp<Texture = T>>(&mut self, at: usize, state: D3D12_RESOURCE_STATES, record: &mut impl MipRecord<O>) {
        let m = &mut self.met[at];
        if m.state != state {
            record.transition(&m.made, m.state, state);
            m.state = state;
        }
    }

    pub(super) fn met(&self) -> &[Met<T>] {
        &self.met
    }
}

enum Queued<'a, O> {
    Upload { op: &'a O, into: Option<usize> },
    Copy { from: usize, into: usize, subresources: &'a [(u32, u32)] },
}

struct Wave<'a, O> {
    steps: Vec<Queued<'a, O>>,
    states: Vec<Option<D3D12_RESOURCE_STATES>>,
    touched: Vec<usize>,
}

impl<'a, O: MipOp> Wave<'a, O> {
    fn new() -> Self {
        Wave { steps: Vec::new(), states: Vec::new(), touched: Vec::new() }
    }

    fn fits(&self, at: usize, state: D3D12_RESOURCE_STATES) -> bool {
        self.states.get(at).copied().flatten().is_none_or(|s| s == state)
    }

    fn want(&mut self, at: usize, state: D3D12_RESOURCE_STATES) {
        if self.states.len() <= at {
            self.states.resize(at + 1, None);
        }
        if self.states[at].is_none() {
            self.states[at] = Some(state);
            self.touched.push(at);
        }
    }

    fn flush(&mut self, targets: &mut MipTargets<O::Texture>, record: &mut impl MipRecord<O>) {
        if self.steps.is_empty() {
            return;
        }
        for at in self.touched.drain(..) {
            if let Some(state) = self.states[at].take() {
                targets.set_state(at, state, record);
            }
        }
        record.flush();
        let met = &targets.met;
        let steps: Vec<Step<'_, O, <O::Texture as MipTexture>::Made>> = self
            .steps
            .drain(..)
            .map(|step| match step {
                Queued::Upload { op, into } => Step::Upload { op, into: into.map(|at| &met[at].made) },
                Queued::Copy { from, into, subresources } => {
                    Step::Copy { from: &met[from].made, into: &met[into].made, subresources }
                }
            })
            .collect();
        record.wave(&steps);
    }
}

pub(super) fn replay<O: MipOp>(ops: &[O], targets: &mut MipTargets<O::Texture>, record: &mut impl MipRecord<O>) {
    replay_guarded(ops, targets, record, copy_guard());
}

pub(super) fn replay_guarded<O: MipOp>(
    ops: &[O],
    targets: &mut MipTargets<O::Texture>,
    record: &mut impl MipRecord<O>,
    guard: bool,
) {
    let mut unfilled: Vec<(usize, O::Texture)> = Vec::new();
    let mut wave = Wave::new();
    for op in ops {
        match op.planned() {
            Planned::Upload { into } => {
                let at = targets.find(into);
                if let Some(at) = at {
                    if !wave.fits(at, D3D12_RESOURCE_STATE_COPY_DEST) {
                        wave.flush(targets, record);
                    }
                    wave.want(at, D3D12_RESOURCE_STATE_COPY_DEST);
                }
                wave.steps.push(Queued::Upload { op, into: at });
            }
            Planned::Copy { from, into, subresources } => {
                let (f, i) = (targets.find(from), targets.find(into));
                let (Some(f), Some(i)) = (f, i) else {
                    if guard {
                        unfilled.push((into.key(), from.clone()));
                    }
                    continue;
                };
                if f == i {
                    wave.flush(targets, record);
                    targets.set_state(f, D3D12_RESOURCE_STATE_COPY_SOURCE, record);
                    targets.set_state(i, D3D12_RESOURCE_STATE_COPY_DEST, record);
                    record.flush();
                    record.copy(&targets.met[f].made, &targets.met[i].made, subresources);
                } else {
                    if !wave.fits(f, D3D12_RESOURCE_STATE_COPY_SOURCE) || !wave.fits(i, D3D12_RESOURCE_STATE_COPY_DEST) {
                        wave.flush(targets, record);
                    }
                    wave.want(f, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    wave.want(i, D3D12_RESOURCE_STATE_COPY_DEST);
                    wave.steps.push(Queued::Copy { from: f, into: i, subresources });
                }
                unfilled.retain(|(key, _)| *key != into.key());
            }
            Planned::Shows { handle, change, hosted } => {
                let _ = targets.find(hosted);
                if change.is_none()
                    && let Some(at) = unfilled.iter().position(|(key, _)| *key == hosted.key())
                {
                    let (_, from) = unfilled.swap_remove(at);
                    record.kept(handle, change, hosted, &from);
                    continue;
                }
                record.shows(handle, change, hosted);
            }
        }
    }
    wave.flush(targets, record);
    for at in 0..targets.met.len() {
        let rest = targets.met[at].texture.rest();
        targets.set_state(at, rest, record);
    }
    record.flush();
}
