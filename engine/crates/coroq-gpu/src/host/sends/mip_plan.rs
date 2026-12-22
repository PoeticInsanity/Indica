// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATES,
};

use crate::host::{FastMap, FastSet};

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
    fn waits(&self) -> bool;
    fn left(&self) -> bool;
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

impl<'a, T: MipTexture> Planned<'a, T> {
    fn textures(&self) -> (&'a T, Option<&'a T>) {
        match *self {
            Planned::Upload { into } => (into, None),
            Planned::Copy { from, into, .. } => (into, Some(from)),
            Planned::Shows { hosted, .. } => (hosted, None),
        }
    }
}

pub(super) trait MipOp {
    type Texture: MipTexture;
    fn planned(&self) -> Planned<'_, Self::Texture>;
}

pub(super) fn set_aside<O: MipOp>(ops: Vec<O>) -> (Vec<O>, Vec<O>) {
    let mut late = FastSet::default();
    let ready: Vec<bool> = ops
        .iter()
        .map(|op| {
            let (into, from) = op.planned().textures();
            let waits = [Some(into), from].into_iter().flatten().any(|t| late.contains(&t.key()) || t.waits());
            if waits {
                late.insert(into.key());
            }
            !waits
        })
        .collect();
    if late.is_empty() {
        return (ops, Vec::new());
    }
    let (mut now, mut later) = (Vec::new(), Vec::new());
    for (op, ready) in ops.into_iter().zip(ready) {
        if ready { now.push(op) } else { later.push(op) }
    }
    let mut wanted = FastSet::default();
    let mut kept: Vec<O> = later
        .into_iter()
        .rev()
        .filter(|op| {
            let planned = op.planned();
            let (into, from) = planned.textures();
            let kept = match planned {
                Planned::Shows { .. } => !into.left(),
                _ => wanted.contains(&into.key()),
            };
            if kept {
                wanted.insert(from.unwrap_or(into).key());
            }
            kept
        })
        .collect();
    kept.reverse();
    (now, kept)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATE_COMMON;

    #[derive(Clone)]
    struct Texture {
        name: usize,
        refused: Rc<Cell<bool>>,
        left: Rc<Cell<bool>>,
    }

    fn texture(name: usize, refused: bool) -> Texture {
        Texture { name, refused: Rc::new(Cell::new(refused)), left: Rc::default() }
    }

    impl MipTexture for Texture {
        type Made = usize;

        fn key(&self) -> usize {
            self.name
        }

        fn meet(&self) -> Option<(usize, D3D12_RESOURCE_STATES)> {
            (!self.refused.get()).then_some((self.name, D3D12_RESOURCE_STATE_COPY_DEST))
        }

        fn rest(&self) -> D3D12_RESOURCE_STATES {
            D3D12_RESOURCE_STATE_COMMON
        }

        fn waits(&self) -> bool {
            self.refused.get()
        }

        fn left(&self) -> bool {
            self.left.get()
        }
    }

    enum Op {
        Upload(Texture),
        Copy(Texture, Texture),
        Shows(u64, Texture),
    }

    impl MipOp for Op {
        type Texture = Texture;

        fn planned(&self) -> Planned<'_, Texture> {
            match self {
                Op::Upload(into) => Planned::Upload { into },
                Op::Copy(from, into) => Planned::Copy { from, into, subresources: &[(0, 1)] },
                Op::Shows(handle, hosted) => Planned::Shows { handle: *handle, change: Some(0), hosted },
            }
        }
    }

    #[derive(Default)]
    struct Log(Vec<String>);

    impl MipRecord<Op> for Log {
        fn transition(&mut self, _: &usize, _: D3D12_RESOURCE_STATES, _: D3D12_RESOURCE_STATES) {}
        fn flush(&mut self) {}
        fn upload(&mut self, _: &Op, into: Option<&usize>) {
            self.0.push(format!("upload {into:?}"));
        }
        fn copy(&mut self, from: &usize, into: &usize, _: &[(u32, u32)]) {
            self.0.push(format!("copy {from} {into}"));
        }
        fn shows(&mut self, handle: u64, _: Option<u64>, hosted: &Texture) {
            self.0.push(format!("shows {handle} {}", hosted.name));
        }
        fn kept(&mut self, handle: u64, _: Option<u64>, _: &Texture, from: &Texture) {
            self.0.push(format!("kept {handle} {}", from.name));
        }
    }

    fn drained(ops: Vec<Op>) -> (Vec<String>, Vec<Op>) {
        let (now, later) = set_aside(ops);
        let mut log = Log::default();
        replay_guarded(&now, &mut MipTargets::new(true), &mut log, true);
        log.0.sort();
        (log.0, later)
    }

    fn two_changes(second: &Texture, third: &Texture) -> Vec<Op> {
        vec![
            Op::Upload(second.clone()),
            Op::Shows(2, second.clone()),
            Op::Copy(second.clone(), third.clone()),
            Op::Upload(third.clone()),
            Op::Shows(2, third.clone()),
        ]
    }

    #[test]
    fn what_needs_a_refused_texture_waits_in_order_and_the_rest_goes() {
        let [first, second, third, fourth] = [(1, false), (2, true), (3, false), (4, false)].map(|(n, r)| texture(n, r));
        let mut ops = vec![Op::Upload(first.clone()), Op::Shows(1, first)];
        ops.extend(two_changes(&second, &third));
        ops.extend([Op::Upload(fourth.clone()), Op::Shows(3, fourth)]);
        let (log, later) = drained(ops);
        assert_eq!(log, ["shows 1 1", "shows 3 4", "upload Some(1)", "upload Some(4)"]);
        assert_eq!(later.len(), 5);
        let (log, later) = drained(later);
        assert!(log.is_empty());
        second.refused.set(false);
        let (now, later) = set_aside(later);
        assert!(later.is_empty());
        let mut log = Log::default();
        replay_guarded(&now, &mut MipTargets::new(true), &mut log, true);
        let at = |what: &str| log.0.iter().position(|l| l == what).unwrap();
        assert!(at("upload Some(2)") < at("copy 2 3") && at("shows 2 2") < at("shows 2 3"));
        assert_eq!(log.0.len(), 5);
    }

    #[test]
    fn what_no_handle_shows_any_more_is_let_go() {
        let (second, third) = (texture(2, true), texture(3, false));
        second.left.set(true);
        let (_, later) = drained(two_changes(&second, &third));
        let (log, _) = {
            second.refused.set(false);
            drained(later)
        };
        assert_eq!(log, ["copy 2 3", "shows 2 3", "upload Some(2)", "upload Some(3)"]);
        second.refused.set(true);
        third.left.set(true);
        assert!(drained(two_changes(&second, &third)).1.is_empty());
    }

    #[test]
    fn nothing_waits_when_every_texture_is_there() {
        let (second, third) = (texture(2, false), texture(3, false));
        let (now, later) = set_aside(two_changes(&second, &third));
        assert_eq!((now.len(), later.len()), (5, 0));
    }
}
