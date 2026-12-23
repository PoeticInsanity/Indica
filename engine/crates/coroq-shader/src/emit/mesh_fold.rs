// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;

use super::bitcode::mesh_fold::{ASKED, LANES};
use super::bitcode::{Attr, V, opt};
use super::by_hash::Feed;
use super::shader::Shader;
use crate::native::{Decoded, StageIo};

pub use super::bitcode::mesh_fold::Folded;

#[cfg(feature = "test-kernels")]
pub mod probe;

const TRIANGLES: u8 = 2;
const TAG: u64 = 0x4d45_5348_464f_4c44;
const AFTER: u32 = opt::DEAD | opt::FOLD | opt::REUSE | opt::LICM;

thread_local! {
    static HELD: Cell<bool> = const { Cell::new(false) };
    static SAID: Cell<Option<Result<Folded, &'static str>>> = const { Cell::new(None) };
    static UNASKED: Cell<bool> = const { Cell::new(false) };
    static IN_VAIN: Cell<bool> = const { Cell::new(false) };
}

struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        HELD.set(self.0);
    }
}

pub fn without<R>(f: impl FnOnce() -> R) -> R {
    let _restore = Restore(HELD.replace(true));
    f()
}

pub(super) fn held() -> bool {
    HELD.get()
}

pub fn take_said() -> Option<Result<Folded, &'static str>> {
    SAID.take()
}

pub(super) struct Fallback(());

impl Fallback {
    pub(super) fn new() -> Self {
        UNASKED.set(false);
        IN_VAIN.set(false);
        Fallback(())
    }

    pub(super) fn again(&self) -> bool {
        IN_VAIN.take() && !UNASKED.replace(true)
    }
}

impl Drop for Fallback {
    fn drop(&mut self) {
        UNASKED.set(false);
    }
}

fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("COROQ_MESH_FOLD").is_none_or(|v| v.to_str().map(str::trim) != Some("0")))
}

pub(super) fn wants_request(s: &Shader) -> bool {
    !UNASKED.get() && matches!((s.threads, s.mesh), (Some([threads, 1, 1]), Some(mesh)) if takes(threads, mesh.topology))
}

pub(super) fn request(s: &mut Shader, block: usize, word: V) {
    let (asked, void) = (s.m.i32(ASKED), s.t.void);
    s.op(block, "setMeshOutputCounts", Attr::NoUnwind, void, 168, &[word, asked]);
}

fn waves() -> u32 {
    #[cfg(feature = "test-kernels")]
    if let Some(lanes) = probe::waves() {
        return lanes;
    }
    super::lower::host_max_wave()
}

pub fn active() -> bool {
    let passes = super::shader_opt() & opt::MODULE != 0;
    on() && passes && !held() && super::emulated::asked().mesh.is_none() && (1..=LANES).contains(&waves())
}

fn takes(threads: u32, topology: u8) -> bool {
    active() && matches!(threads, 64 | 96 | 128) && topology == TRIANGLES
}

pub fn folds(container: &[u8]) -> bool {
    let program = crate::Container::parse(container).and_then(|c| super::translated_program(&c));
    matches!(program.map(|p| p.io), Ok(StageIo::Ms(ms)) if takes(ms.threads, ms.topology))
}

pub(super) fn feed(decoded: Option<&Decoded>, f: &mut Feed) -> bool {
    let Some(StageIo::Ms(ms)) = decoded.map(|d| &d.program.io) else { return false };
    if !takes(ms.threads, ms.topology) {
        return false;
    }
    f.u64(TAG);
    f.list(sources(), |f, &b| f.u8(b));
    true
}

pub fn sources() -> &'static [u8; 32] {
    const SOURCES: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/mesh_fold_sources.rs"));
    &SOURCES
}

pub(super) fn apply(s: &mut Shader, passes: u32) {
    #[cfg(feature = "test-kernels")]
    if probe::before(s) {
        return;
    }
    fold(s, passes);
    #[cfg(feature = "test-kernels")]
    probe::after(s);
}

fn fold(s: &mut Shader, passes: u32) {
    let (Some([threads, 1, 1]), Some(mesh)) = (s.threads, s.mesh) else { return };
    if UNASKED.get() || !takes(threads, mesh.topology) {
        return;
    }
    let done = s.m.fold_mesh_threads(threads).and_then(|(m, folded)| {
        let before = std::mem::replace(&mut s.m, m);
        s.threads = Some([LANES, 1, 1]);
        #[cfg(feature = "test-kernels")]
        probe::reshape(s, folded, threads);
        s.m.set_group(s.host_threads(), None);
        s.m.optimise_in(passes & AFTER, false);
        if let Some(why) = s.m.refused_once_folded() {
            (s.m, s.threads) = (before, Some([threads, 1, 1]));
            return Err(why);
        }
        Ok(folded)
    });
    SAID.set(Some(done));
    match done {
        Ok(_) => super::fired("MESH-FOLD"),
        Err(_) => IN_VAIN.set(s.m.drop_requests()),
    }
}
