// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use coroq_pipeline::{PackfileOptions, PackfileStore, ReadOutcome, WriterHook, packfile_cache_enabled};
use coroq_shader::emit::HostShader;
use coroq_shader::emit::emulated::shared::{Reads, SOURCES};

use super::super::super::{blobs, code_digest, shader_cache, translator};
use super::content_cache::CacheKey;

#[allow(dead_code)]
#[path = "../../shader_cache/body.rs"]
mod body;

const SWITCH: &str = "COROQ_TRIANGLE_LISTS_KEPT";
const NAME: &str = "lists";
const FORMAT: u32 = 1;
const READS: usize = Reads::WORDS * 4;

static STORE: OnceLock<Option<Kept>> = OnceLock::new();
static READ_BACK: AtomicU32 = AtomicU32::new(0);

pub(super) fn read_back() -> u32 {
    READ_BACK.load(Relaxed)
}

struct Kept(PackfileStore);

impl Kept {
    fn open(folder: &Path, scope: [u8; 32]) -> anyhow::Result<Kept> {
        let options = PackfileOptions {
            writer_thread_name: Some("coroq-lists-pack".to_owned()),
            before_batch: Some(WriterHook(Arc::new(|| {
                super::super::set_compile_priority(windows_sys::Win32::System::Threading::THREAD_PRIORITY_LOWEST);
            }))),
            ..PackfileOptions::default()
        };
        PackfileStore::open_with_options(folder, NAME, scope, options).map(Kept)
    }

    fn put(&self, key: &CacheKey, bytes: Vec<u8>) {
        if !self.0.is_read_only() && !self.0.write_failed() {
            let _ = self.0.put_with_replace(*key.as_bytes(), bytes.into(), true);
        }
    }

    fn read(&self, key: &CacheKey) -> Option<(HostShader, Reads)> {
        let ReadOutcome::Hit(bytes) = self.0.get_checked(key.as_bytes()) else { return None };
        let (reads, shader) = bytes.split_first_chunk::<READS>()?;
        let shader = body::decode(&with_its_reads(key, reads), shader)?;
        let mut words = [0; Reads::WORDS];
        for (word, bytes) in words.iter_mut().zip(reads.chunks_exact(4)) {
            *word = u32::from_le_bytes(bytes.try_into().ok()?);
        }
        Some((shader, Reads::of_words(words)?))
    }

    fn keep(&self, key: &CacheKey, (shader, reads): &(HostShader, Reads)) {
        let mut bytes = reads.words().map(u32::to_le_bytes).concat();
        let bound = with_its_reads(key, &bytes);
        bytes.extend(body::bind(&bound, body::encode(shader)));
        self.put(key, bytes);
    }

    fn knows(&self, pipeline: &str) -> bool {
        self.0.contains(named(pipeline).as_bytes())
    }

    fn note(&self, pipeline: &str) {
        if !self.knows(pipeline) {
            self.put(&named(pipeline), pipeline.as_bytes().to_vec());
        }
    }
}

fn with_its_reads(key: &CacheKey, reads: &[u8]) -> CacheKey {
    CacheKey::for_version("triangle lists, what they read", FORMAT, &[&key.as_bytes()[..], reads].concat())
}

fn named(pipeline: &str) -> CacheKey {
    CacheKey::for_version("triangle lists, a pipeline drawn from them", FORMAT, pipeline.as_bytes())
}

fn key_of(container: &[u8], fixed_rows: bool) -> CacheKey {
    let translator = translator::chosen();
    let marks = [translator.differs_by_diagnostics(container), translator.differs_without_queries(container), fixed_rows];
    let source = shader_cache::build();
    let around = [translator.host_profile().key()].into_iter().chain(marks.map(u8::from)).collect::<Vec<_>>();
    let input = [&source[..], &around[..], &translator.rules_for(container)[..], container].concat();
    CacheKey::for_version("triangle lists, a mesh program", FORMAT, &input)
}

fn scope() -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(b"coroq triangle lists\0");
    hash.update(&FORMAT.to_le_bytes());
    for digest in [SOURCES, code_digest::SHADER_CACHE, code_digest::TRANSLATION_PATH] {
        hash.update(&digest);
    }
    *hash.finalize().as_bytes()
}

fn asked(value: Option<&str>, by_itself: bool) -> bool {
    value.map_or(by_itself, |v| v.trim() == "1")
}

fn opened() -> Option<Kept> {
    if !asked(std::env::var(SWITCH).ok().as_deref(), !super::in_play()) || !packfile_cache_enabled() {
        return None;
    }
    let folder = blobs::store()?.join(coroq_base::store::TRANSLATIONS).join(NAME);
    match Kept::open(&folder, scope()) {
        Ok(kept) => {
            let stats = kept.0.open_stats();
            tracing::info!(
                folder = %folder.display(),
                entries = stats.live_entries,
                data_kb = stats.data_bytes >> 10,
                of_another_version = stats.scope_reset,
                truncated_bytes = stats.truncated_data_bytes,
                read_only = kept.0.is_read_only(),
                "triangle lists: their translations are kept on the disk ({SWITCH}: 1 kept, the default while their pipelines \
                 are made before the world; 0 translated again at every start)"
            );
            Some(kept)
        }
        Err(error) => {
            tracing::warn!(%error, folder = %folder.display(), "triangle lists: their translations are not kept on the disk");
            None
        }
    }
}

fn store() -> Option<&'static Kept> {
    STORE.get_or_init(opened).as_ref()
}

pub(in crate::pipeline) fn translated(
    container: &[u8],
    fixed_rows: bool,
    afresh: impl FnOnce() -> Result<(HostShader, Reads), String>,
) -> Result<(HostShader, Reads), String> {
    let Some(kept) = store() else { return afresh() };
    through(kept, &key_of(container, fixed_rows), afresh)
}

fn through(
    kept: &Kept,
    key: &CacheKey,
    afresh: impl FnOnce() -> Result<(HostShader, Reads), String>,
) -> Result<(HostShader, Reads), String> {
    if let Some(found) = kept.read(key) {
        READ_BACK.fetch_add(1, Relaxed);
        return Ok(found);
    }
    let made = afresh()?;
    kept.keep(key, &made);
    Ok(made)
}

pub(super) fn known(pipeline: &str) -> bool {
    store().is_some_and(|kept| kept.knows(pipeline))
}

pub(super) fn note(pipeline: &str) {
    if let Some(kept) = store() {
        kept.note(pipeline);
    }
}

#[cfg(test)]
mod tests;
