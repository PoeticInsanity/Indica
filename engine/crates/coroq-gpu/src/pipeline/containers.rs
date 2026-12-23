use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_base::logging::PRECOMPILE;

use crate::memory::commit::host_part::PROGRAMS_IN_FILE;

use super::container_bytes::file;
use super::{ContainerBytes, KEPT, Shader};

pub(super) fn resolve_once() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        enabled(
            std::env::var("COROQ_REPLAY_SHADER_RESOLVE")
                .ok()
                .as_deref(),
        )
    })
}

fn enabled(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

pub(super) fn short_hash(full: blake3::Hash) -> String {
    full.to_hex()[..16].to_owned()
}

static INTERNED_SHADERS: Mutex<Option<HashMap<[u8; 32], Arc<Shader>>>> = Mutex::new(None);

struct Content<T> {
    bytes: T,
    full: blake3::Hash,
}

impl<T: AsRef<[u8]>> Content<T> {
    fn new(bytes: T) -> Self {
        Self {
            full: blake3::hash(bytes.as_ref()),
            bytes,
        }
    }

    fn intern(
        &self,
        stage: &'static str,
        store: impl FnOnce(&T) -> ContainerBytes,
        stats: &mut Resolution,
    ) -> Arc<Shader> {
        stats.interns += 1;
        let mut shaders = INTERNED_SHADERS.lock().unwrap_or_else(|e| e.into_inner());
        shaders
            .get_or_insert_with(HashMap::new)
            .entry(*self.full.as_bytes())
            .or_insert_with(|| {
                let len = self.bytes.as_ref().len() as u64;
                KEPT[0].fetch_add(1, Relaxed);
                KEPT[1].fetch_add(len, Relaxed);
                stats.created += 1;
                stats.kept_bytes += len;
                let container = store(&self.bytes);
                if matches!(container, ContainerBytes::InFile(..)) {
                    PROGRAMS_IN_FILE.fetch_add(len, Relaxed);
                }
                Arc::new(Shader {
                    stage,
                    hash: short_hash(self.full),
                    container,
                    prune: None,
                    fp16: 0,
                    fixed_rows: false,
                    effects: None,
                    carries: OnceLock::new(),
                    translated: OnceLock::new(),
                    original: OnceLock::new(),
                    quad: OnceLock::new(),
                    lean: Default::default(),
                })
            })
            .clone()
    }
}

pub(super) fn shader(stage: &'static str, bytes: &[u8]) -> Arc<Shader> {
    let content = Content::new(bytes);
    content.intern(
        stage,
        |s| file::known(&content.full).unwrap_or_else(|| ContainerBytes::copy(s)),
        &mut Resolution::default(),
    )
}

fn rehash(stage: &'static str, bytes: &ContainerBytes, stats: &mut Resolution) -> Arc<Shader> {
    stats.hashes += 1;
    stats.rehashed_bytes += bytes.len() as u64;
    Content::new(bytes).intern(stage, |s| (*s).clone(), stats)
}

struct Indexed {
    content: Content<ContainerBytes>,
    resolved: OnceLock<Arc<Shader>>,
}

impl Indexed {
    fn shader(&self, stage: &'static str, stats: &mut Resolution) -> Arc<Shader> {
        let mut first = false;
        let shader = self.resolved.get_or_init(|| {
            first = true;
            self.content.intern(stage, ContainerBytes::clone, stats)
        });
        if !first && shader.stage != stage {
            return rehash(stage, &self.content.bytes, stats);
        }
        Arc::clone(shader)
    }
}

enum Entries {
    Plain(HashMap<String, ContainerBytes>),
    Indexed(HashMap<String, Indexed>),
}

pub(super) struct Containers {
    entries: Entries,
    pub(super) in_file: Option<file::Known>,
    records: usize,
    indexing: Duration,
}

#[cfg(test)]
pub(super) fn index_containers(bytes: &[u8], once: bool) -> Containers {
    index_source(&file::Source::Read(bytes.to_vec()), once)
}

pub(super) fn index_source(source: &file::Source, once: bool) -> Containers {
    let began = Instant::now();
    let (found, whole) = coroq_base::store::containers_in(source, 0);
    let mut in_file = source.known(whole);
    let mut kept = |full: &blake3::Hash, bytes: &[u8]| match &mut in_file {
        Some(known) => known.keep(full, bytes),
        None => ContainerBytes::copy(bytes),
    };
    let records = found.len();
    let entries = if once {
        let mut entries = HashMap::with_capacity(records);
        for bytes in found {
            let full = blake3::hash(bytes);
            let content = Content { bytes: kept(&full, bytes), full };
            entries.insert(
                short_hash(full),
                Indexed {
                    content,
                    resolved: OnceLock::new(),
                },
            );
        }
        Entries::Indexed(entries)
    } else {
        Entries::Plain(
            found
                .into_iter()
                .map(|b| {
                    let full = blake3::hash(b);
                    (short_hash(full), kept(&full, b))
                })
                .collect(),
        )
    };
    Containers {
        entries,
        in_file,
        records,
        indexing: began.elapsed(),
    }
}

impl Containers {
    pub(super) fn len(&self) -> usize {
        match &self.entries {
            Entries::Plain(map) => map.len(),
            Entries::Indexed(map) => map.len(),
        }
    }

    pub(super) fn get(&self, hash: &str) -> Option<&ContainerBytes> {
        match &self.entries {
            Entries::Plain(map) => map.get(hash),
            Entries::Indexed(map) => Some(&map.get(hash)?.content.bytes),
        }
    }

    pub(super) fn contains_key(&self, hash: &str) -> bool {
        self.get(hash).is_some()
    }

    pub(super) fn resolve(
        &self,
        shaders: &[(&'static str, String)],
        stats: &mut Resolution,
    ) -> Option<Vec<Arc<Shader>>> {
        let n = stats.descriptions;
        let began = (n % 64 == (n / 64) % 64).then(Instant::now);
        stats.descriptions += 1;
        let result: Option<Vec<_>> = shaders
            .iter()
            .map(|(stage, name)| {
                stats.references += 1;
                let shader = match &self.entries {
                    Entries::Plain(map) => rehash(stage, map.get(name)?, stats),
                    Entries::Indexed(map) => map.get(name)?.shader(stage, stats),
                };
                stats.conflicts += u64::from(shader.stage != *stage);
                Some(shader)
            })
            .collect();
        if result.is_none() {
            stats.missing += 1;
        }
        if let Some(began) = began {
            stats.sampled += began.elapsed();
            stats.samples += 1;
        }
        result
    }

    pub(super) fn report_index(&self, source: &file::Source, read: Duration) {
        tracing::info!(
            target: PRECOMPILE,
            resolve_once = matches!(self.entries, Entries::Indexed(_)),
            mapped = matches!(source, file::Source::Mapped(_)),
            bytes = source.len(),
            records = self.records,
            distinct = self.len(),
            read_us = read.as_micros() as u64,
            index_us = self.indexing.as_micros() as u64,
            "pipelines: replay shader index"
        );
    }
}

#[derive(Clone, Default)]
pub(super) struct Resolution {
    descriptions: u64,
    references: u64,
    missing: u64,
    hashes: u64,
    rehashed_bytes: u64,
    interns: u64,
    created: u64,
    kept_bytes: u64,
    conflicts: u64,
    samples: u64,
    sampled: Duration,
}

impl Resolution {
    pub(super) fn merge(&mut self, other: Self) {
        self.descriptions += other.descriptions;
        self.references += other.references;
        self.missing += other.missing;
        self.hashes += other.hashes;
        self.rehashed_bytes += other.rehashed_bytes;
        self.interns += other.interns;
        self.created += other.created;
        self.kept_bytes += other.kept_bytes;
        self.conflicts += other.conflicts;
        self.samples += other.samples;
        self.sampled += other.sampled;
    }

    pub(super) fn report(&self, pass: &str, walk: Duration) {
        let estimate = self.sampled.as_nanos() * u128::from(self.descriptions)
            / u128::from(self.samples.max(1));
        tracing::info!(
            target: PRECOMPILE,
            pass,
            descriptions = self.descriptions,
            references = self.references,
            missing = self.missing,
            stage_conflicts = self.conflicts,
            full_hashes = self.hashes,
            rehashed_bytes = self.rehashed_bytes,
            intern_locks = self.interns,
            created = self.created,
            kept_bytes = self.kept_bytes,
            reused = self.references - self.missing - self.created,
            samples = self.samples,
            sampled_ns = self.sampled.as_nanos() as u64,
            estimated_worker_us = (estimate / 1000) as u64,
            walk_us = walk.as_micros() as u64,
            "pipelines: replay shader resolution"
        );
    }
}

#[cfg(test)]
mod tests {
    use coroq_base::store::append_containers;

    use super::*;

    fn named(bytes: &[u8]) -> String {
        short_hash(blake3::hash(bytes))
    }

    fn list(programs: &[Vec<u8>]) -> Vec<(&'static str, String)> {
        let stages = ["vs", "ps", "cs"].into_iter().cycle();
        stages.zip(programs).map(|(stage, bytes)| (stage, named(bytes))).collect()
    }

    fn in_a_file(name: &str, programs: &[Vec<u8>], test: impl FnOnce(&std::path::Path)) {
        let folder = std::env::temp_dir().join(format!("coroq-containers-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("programs.bin");
        let bodies: Vec<&[u8]> = programs.iter().map(Vec::as_slice).collect();
        append_containers(&path, 0, &bodies).unwrap();
        test(&path);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn programs(seed: u8) -> Vec<Vec<u8>> {
        (0..12).map(|k| (0..900 + 700 * k).map(|i| (i % 251) as u8 ^ seed.wrapping_add(k as u8)).collect()).collect()
    }

    #[test]
    fn a_program_is_named_once_unless_asked_otherwise() {
        assert!(enabled(None) && enabled(Some("1")));
        assert!(!enabled(Some("0")) && !enabled(Some(" 0 ")));
    }

    #[test]
    fn a_program_changed_by_one_byte_is_no_longer_the_one_a_pipeline_asks_for() {
        let programs = programs(0x31);
        let asked = list(&programs);
        in_a_file("changed", &programs, |path| {
            let whole = std::fs::read(path).unwrap();
            let changed = whole.windows(programs[7].len()).position(|bytes| bytes == programs[7]).unwrap() + 4_321;
            for (mapped, once) in [(false, false), (false, true), (true, false), (true, true)] {
                let found = |stats: &mut Resolution| {
                    let source = file::Source::of(path, mapped);
                    assert_eq!(matches!(source, file::Source::Mapped(_)), mapped);
                    let index = index_source(&source, once);
                    let alone = |k: usize| index.resolve(&asked[k..=k], &mut Resolution::default()).is_some();
                    let each: Vec<bool> = (0..asked.len()).map(alone).collect();
                    (index.resolve(&asked, stats).is_some(), each)
                };
                let mut stats = Resolution::default();
                assert_eq!(found(&mut stats), (true, vec![true; 12]), "mapped {mapped}, once {once}");
                assert_eq!((stats.missing, stats.hashes), (0, if once { 0 } else { 12 }));
                let mut bytes = whole.clone();
                bytes[changed] ^= 1;
                std::fs::write(path, &bytes).unwrap();
                let mut stats = Resolution::default();
                let others: Vec<bool> = (0..12).map(|k| k != 7).collect();
                assert_eq!(found(&mut stats), (false, others), "mapped {mapped}, once {once}");
                assert_eq!(stats.missing, 1);
                std::fs::write(path, &whole).unwrap();
            }
        });
    }

    #[test]
    fn a_program_named_once_is_the_one_named_at_each_use() {
        let programs = programs(0x72);
        let mut asked = list(&programs);
        asked.extend(list(&programs).into_iter().rev());
        asked.push(("cs", named(&programs[0])));
        in_a_file("same", &programs, |path| {
            let source = file::Source::of(path, false);
            let [each, once] = [false, true].map(|once| {
                let index = index_source(&source, once);
                assert_eq!(index.len(), 12);
                index.resolve(&asked, &mut Resolution::default()).expect("every program is there")
            });
            for (((stage, name), each), once) in asked.iter().zip(&each).zip(&once) {
                assert!(Arc::ptr_eq(each, once), "{stage} {name}");
                assert_eq!(&once.hash, name);
                assert_eq!(named(&once.container), *name);
            }
        });
    }
}
