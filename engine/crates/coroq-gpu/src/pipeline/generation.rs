// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

use coroq_shader::emit::{self, key, was};

use super::make::by_hand;
use super::translator::{self, Translator};
use super::{blobs, offline, shader_cache, shader_replace};

mod package;
mod receipts;
#[cfg(test)]
pub(super) mod tests;

use package::Digest;
pub use package::{Cards, FILE, Form, Package, revision};
pub(super) use receipts::{Before, Made, Programs, Receipt, Receipts, blocked, made_line, of_hash, ready_line};

pub const SWITCH: &str = "COROQ_SHADER_GENERATION";

fn on() -> bool {
    std::env::var(SWITCH).is_ok_and(|v| v.trim() == "1")
}

pub(super) fn package() -> Option<&'static Package> {
    static PACKAGE: OnceLock<Option<Package>> = OnceLock::new();
    PACKAGE
        .get_or_init(|| {
            if !on() {
                return None;
            }
            let opened = shader_replace::folder()
                .and_then(|folder| package::open(&folder, offline::exact_key().map_err(str::to_owned)?));
            match opened {
                Ok(Some(package)) => Some(package),
                Ok(None) => {
                    tracing::info!("shader generation: no {FILE} beside the replacement shaders ({SWITCH})");
                    None
                }
                Err(why) => {
                    tracing::warn!("shader generation: {FILE} is not used: {why} ({SWITCH})");
                    None
                }
            }
        })
        .as_ref()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Before,
    Held(u32),
    Renewed(u32),
}

pub(super) struct Kept {
    pub(super) package: &'static Package,
    pub(super) form: &'static Form,
    renewed: HashMap<u64, u32>,
    direct: bool,
    context: String,
    receipts: Receipts,
    preparing: bool,
}

impl Kept {
    fn of(package: &'static Package, form: &'static Form, direct: bool, context: String, receipts: Receipts) -> Kept {
        let renewed = with_ours(&form.renewed, by_hand::taken_here());
        Kept { package, form, renewed, direct, context, receipts, preparing: false }
    }

    pub(super) fn context(&self) -> &str {
        &self.context
    }

    pub(super) fn way(&self, program: u64) -> Way {
        way(&self.renewed, program, |revision| self.preparing || self.receipts.ready((program, revision)))
    }

    pub(super) fn programs_of<'a>(&self, hashes: impl IntoIterator<Item = &'a str>) -> Programs {
        programs_of(&self.renewed, hashes)
    }

    pub(super) fn receipts_in_play(&self) -> impl Iterator<Item = (&str, &Made)> {
        let shown = |program: (u64, u32)| self.renewed.get(&program.0) == Some(&program.1) && self.receipts.ready(program);
        self.receipts.in_play(shown)
    }

    pub(super) fn preparing(&self) -> bool {
        self.preparing
    }
}

fn way(renewed: &HashMap<u64, u32>, program: u64, ready: impl Fn(u32) -> bool) -> Way {
    match renewed.get(&program) {
        None => Way::Before,
        Some(&revision) if ready(revision) => Way::Renewed(revision),
        Some(&revision) => Way::Held(revision),
    }
}

fn programs_of<'a>(renewed: &HashMap<u64, u32>, hashes: impl IntoIterator<Item = &'a str>) -> Programs {
    let mut programs: Programs = hashes
        .into_iter()
        .filter_map(of_hash)
        .filter_map(|program| renewed.get(&program).map(|&revision| (program, revision)))
        .collect();
    programs.sort_unstable();
    programs.dedup();
    programs
}

fn with_ours<'a>(listed: &HashMap<u64, u32>, ours: impl Iterator<Item = (&'a str, Digest)>) -> HashMap<u64, u32> {
    let mut renewed = listed.clone();
    for (program, code) in ours.filter_map(|(hash, code)| Some((of_hash(hash)?, code))) {
        let its = renewed.entry(program).or_default();
        *its = revision(blake3::Hasher::new().update(&its.to_le_bytes()).update(&code));
    }
    renewed
}

static KEPT: OnceLock<Option<Kept>> = OnceLock::new();

pub(super) fn stand_in(form: &'static Form, direct: bool, context: String) -> bool {
    let kept = |package| Kept::of(package, form, direct, context, Receipts::default());
    package().is_some_and(|package| KEPT.set(Some(kept(package))).is_ok())
}

pub(super) fn kept() -> Option<&'static Kept> {
    thread_local! {
        static ASKED: Cell<bool> = const { Cell::new(false) };
    }
    if let Some(kept) = KEPT.get() {
        return kept.as_ref();
    }
    if blobs::dir().is_none() || ASKED.replace(true) {
        return None;
    }
    let kept = KEPT.get_or_init(|| {
        let package = package()?;
        match decide(package) {
            Ok(kept) => {
                tracing::info!(
                    context = kept.context(),
                    direct_views = kept.direct,
                    renewed = kept.renewed.len(),
                    preparing = kept.preparing,
                    "shader generation: the programs already prepared are kept, only the renewed ones are made again ({SWITCH})"
                );
                Some(kept)
            }
            Err(why) => {
                tracing::info!("shader generation: every program is this version's own: {why} ({SWITCH})");
                None
            }
        }
    });
    ASKED.set(false);
    kept.as_ref()
}

pub(super) fn as_kept<T>(make: impl FnOnce() -> T) -> T {
    if kept().is_some() { was::as_it_was(make) } else { make() }
}

pub(super) fn holds(hash: &str) -> bool {
    kept().is_some_and(|kept| of_hash(hash).is_some_and(|program| !matches!(kept.way(program), Way::Renewed(_))))
}

fn decide(package: &'static Package) -> Result<Kept, String> {
    let dir = blobs::dir().ok_or("no pipeline store")?;
    if translator::chosen() != Translator::Current {
        return Err("another translator is asked for".into());
    }
    crate::host::adapter_identity().ok_or("no card")?;
    if super::host::emulated::stands_in() {
        return Err("no proof for a card that lacks mesh shaders or barycentrics".into());
    }
    crate::submission::descriptor::host::probe_view_limit();
    let direct = emit::promote_bindings_for_this_pc(package.by_cores);
    if emit::promote_bindings_settled().is_some_and(|settled| settled != direct) {
        return Err("the way to the views was settled before".into());
    }
    let settings = key::effective_settings_with(direct);
    if settings.custom() || shader_cache::host_custom() || shader_replace::custom() {
        return Err("switches of the shaders are set".into());
    }
    let signature = key::signature_of(&settings);
    let form =
        package.form(signature).ok_or_else(|| format!("no proof for the form {} of this PC", key::hex(&signature)))?;
    if shader_cache::unlike(&package.here) {
        return Err("a program was found unlike the one before on this PC".into());
    }
    form.settle(package);
    let before = offline::context_before(package, form).ok_or("no context of the version before")?;
    let own = offline::context_of_now(emit::promote_bindings_for_this_pc(true)).ok_or("no context")?;
    let [there, here] = [&before, &own].map(|context| offline::renewed::noted(dir, context));
    if !stays(there, here) {
        return Err(format!("{there} pipelines of the version before ({before}) are ready for this card and driver, {here} of this one"));
    }
    if !package.by_cores {
        emit::set_host_lists(false);
        emit::set_lists_under_gib(emit::PROMOTE_RAM_GIB);
    }
    let receipts = std::fs::read_to_string(offline::renewed::journal(dir, &before)).unwrap_or_default();
    let kept = Kept::of(package, form, direct, before, Receipts::parse(&receipts));
    Ok(Kept { preparing: offline::preparing(), ..kept })
}

fn stays(before: usize, own: usize) -> bool {
    own == 0 || before > own
}
