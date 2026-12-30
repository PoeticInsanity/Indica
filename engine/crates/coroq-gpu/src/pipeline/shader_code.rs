// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use coroq_shader::emit::HostShader;

use super::content_cache::retained;
use super::{KEPT, Shader, Translated, guard, host, shader_cache, translator};
use crate::submission::draw::{ListReads, reads_wanted, takes_listed_words};

#[cfg(test)]
mod for_test;
pub(crate) mod lists;

const SWITCH: &str = "COROQ_SHADER_CODE_RELEASE";
const MOST_RAM_MB: u64 = 24 * 1024 + 512;
const IDLE_MS: u64 = 30_000;
const ROUND: Duration = Duration::from_millis(500);
const ROUND_MOST: Duration = Duration::from_millis(25);
const REST: Duration = Duration::from_secs(5);
const SAY_EVERY: Duration = Duration::from_secs(60);
const NOT_IN_CACHE_MOST: u64 = 64;

pub(super) const READ_BACK: &str = "code read back";

pub(super) type Bytes = Arc<Vec<u8>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Recipe {
    pub(super) edited: bool,
    pub(super) quad: bool,
    pub(super) lean: bool,
    pub(super) fixed_rows: bool,
}

pub(super) enum Slot {
    InPlace(Option<Recipe>),
    Apart(Code),
}

pub(super) struct Code {
    held: Mutex<Option<Bytes>>,
    recipe: Option<Recipe>,
    proof: OnceLock<Option<blake3::Hash>>,
    listed: AtomicBool,
    used_ms: AtomicU64,
    lists: OnceLock<Option<ListReads>>,
    stood_in_for: AtomicBool,
}

static GIVEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static READ_AGAIN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TRANSLATED_AGAIN: AtomicU64 = AtomicU64::new(0);
static STAYS: AtomicU64 = AtomicU64::new(0);
static NOT_IN_CACHE: AtomicU64 = AtomicU64::new(0);
static OVER: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    u64::try_from(EPOCH.get_or_init(Instant::now).elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn releases(value: Option<&str>, total_mb: u64) -> bool {
    match value.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => (1..=MOST_RAM_MB).contains(&total_mb),
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    !OVER.load(Relaxed)
        && *ON.get_or_init(|| {
            if super::make::preparing() {
                return false;
            }
            let total_mb = crate::memory::commit::room().total_mb;
            let on = releases(std::env::var(SWITCH).ok().as_deref(), total_mb);
            tracing::info!(
                "shader code: {} (RAM {total_mb} MB; given back up to 24 GB, {SWITCH}=1 or 0 to choose)",
                if on {
                    "given back once its pipelines are made, read again from the cache when needed"
                } else {
                    "kept in memory"
                }
            );
            on
        })
}

impl Code {
    fn new(bytes: Vec<u8>, recipe: Option<Recipe>) -> Code {
        KEPT[3].fetch_add(bytes.len() as u64, Relaxed);
        Code {
            held: Mutex::new(Some(Arc::new(bytes))),
            recipe,
            proof: OnceLock::new(),
            listed: AtomicBool::new(false),
            used_ms: AtomicU64::new(now_ms()),
            lists: OnceLock::new(),
            stood_in_for: AtomicBool::new(false),
        }
    }

    fn held(&self) -> MutexGuard<'_, Option<Bytes>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(
        &self,
        interface: &HostShader,
        now_ms: u64,
        again: impl FnOnce(Recipe) -> Result<HostShader, String>,
    ) -> Result<Bytes, String> {
        self.used_ms.store(now_ms, Relaxed);
        if let Some(bytes) = &*self.held() {
            return Ok(bytes.clone());
        }
        let (Some(recipe), Some(Some(digest))) = (self.recipe, self.proof.get()) else {
            return Err("given back without its proof".to_owned());
        };
        let mut read = again(recipe)?;
        let bytes = std::mem::take(&mut read.dxil);
        if blake3::hash(&bytes) != *digest && read != *interface {
            return Err("another program was read back".to_owned());
        }
        let mut held = self.held();
        let bytes = held.get_or_insert_with(|| {
            KEPT[3].fetch_add(bytes.len() as u64, Relaxed);
            Arc::new(bytes)
        });
        Ok(bytes.clone())
    }

    fn idle(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.used_ms.load(Relaxed)) >= IDLE_MS
    }

    fn prove(&self, interface: &HostShader, again: impl FnOnce(Recipe) -> Result<HostShader, String>) -> bool {
        let proved = *self.proof.get_or_init(|| {
            let bytes = self.held().clone()?;
            let mut read = again(self.recipe?).ok()?;
            let code = std::mem::take(&mut read.dxil);
            (code == *bytes && read == *interface).then(|| blake3::hash(&code))
        });
        proved.is_some()
    }

    fn let_go(&self, now_ms: u64) -> Option<Bytes> {
        if !self.idle(now_ms) || !matches!(self.proof.get(), Some(Some(_))) {
            return None;
        }
        let mut held = self.held.try_lock().ok()?;
        if held.as_ref().is_none_or(|bytes| Arc::strong_count(bytes) > 1) {
            return None;
        }
        let bytes = held.take()?;
        KEPT[3].fetch_sub(bytes.len() as u64, Relaxed);
        Some(bytes)
    }
}

impl Drop for Code {
    fn drop(&mut self) {
        if let Some(bytes) = &*self.held() {
            KEPT[3].fetch_sub(bytes.len() as u64, Relaxed);
        }
    }
}

impl Translated {
    pub(super) fn sealed(mut self) -> Translated {
        if let Slot::InPlace(recipe) = self.code {
            let recipe = recipe.filter(|_| !self.replaced);
            self.code = Slot::Apart(Code::new(std::mem::take(&mut self.host.dxil), recipe));
        }
        self
    }

    pub(crate) fn lists_read(&self) -> Option<&ListReads> {
        match &self.code {
            Slot::Apart(code) if !code.stood_in_for.load(Relaxed) => code.lists.get()?.as_ref(),
            _ => None,
        }
    }
}

fn stores_by_address(code: &[u8]) -> bool {
    use coroq_shader::gfx10::{Encoding, decode};
    let store = |name: &str| (name.contains("store") || name.contains("atomic")) && !name.contains("scratch");
    decode(code).map_or(true, |code| {
        code.iter()
            .any(|i| matches!(i.encoding, Encoding::Smem | Encoding::Flat | Encoding::Global) && i.name().is_none_or(store))
    })
}

impl Shader {
    pub(crate) fn stores_by_address(&self) -> bool {
        use coroq_shader::{Container, FourCC, native_programs};
        let programs = Container::parse(&self.container).ok().and_then(|c| native_programs(c.part(FourCC::DXIL)?.data).ok());
        programs.is_none_or(|programs| programs.is_empty() || programs.iter().any(|program| stores_by_address(&program.code)))
    }

    pub(crate) fn title_container(&self) -> &[u8] {
        &self.container
    }

    fn translated_again(&self, recipe: Recipe) -> Result<HostShader, String> {
        let edited = if recipe.edited { Some(self.edited_copy().ok_or("its edited copy is gone")?) } else { None };
        let source = edited.as_deref().unwrap_or(&self.container);
        let plain = || super::host_shader(source, recipe.quad, self.prune.as_ref(), self.fp16);
        let rows = || if recipe.fixed_rows { translator::chosen().with_fixed_rows(plain) } else { plain() };
        let run = || if recipe.lean { shader_cache::with_nothing_promoted(rows) } else { rows() };
        let run = || host::emulated::within(self, run);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
            .unwrap_or_else(|_| Err("shader translation panicked".to_owned()))
    }

    pub(super) fn code(&self, quad: bool, lean: bool) -> Option<Bytes> {
        let t = host::translation(self, quad, lean)?;
        let Slot::Apart(code) = &t.code else {
            return Some(Arc::new(t.host.dxil.clone()));
        };
        let read = code.get(&t.host, now_ms(), |recipe| {
            let _zone = coroq_telemetry::zone!("shader code read back", "{} {}", self.stage, self.hash);
            let began = Instant::now();
            let made = retained::made();
            let read = self.translated_again(recipe);
            let us = u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX);
            READ_AGAIN[0].fetch_add(1, Relaxed);
            READ_AGAIN[1].fetch_max(us, Relaxed);
            TRANSLATED_AGAIN.fetch_add(u64::from(retained::made() != made), Relaxed);
            crate::diag::hitch::note_us(crate::diag::hitch::Activity::ShaderTranslations, us);
            read
        });
        read.map_err(|e| {
            tracing::warn!(
                stage = self.stage,
                hash = %self.hash,
                error = %e,
                "shader code: not read back, the pipelines that ask for it are not made ({SWITCH}=0 keeps it in memory)"
            );
            super::untranslated_because(&self.hash, READ_BACK, &e);
        })
        .ok()
    }
}

pub(super) struct Leases {
    stages: Vec<Bytes>,
    programs: Vec<(Arc<Shader>, bool, bool)>,
    faults: u64,
    refused: u64,
}

impl Leases {
    pub(super) fn of<'a>(
        stages: impl Iterator<Item = (&'a Arc<Shader>, bool, bool)>,
    ) -> Result<Leases, &'a Arc<Shader>> {
        let mut leases = Leases {
            stages: Vec::new(),
            programs: Vec::new(),
            faults: guard::faults_on_this_thread(),
            refused: guard::refused_on_this_thread(),
        };
        for (shader, quad, lean) in stages {
            let bytes = shader.code(quad, lean).ok_or(shader)?;
            if reads_wanted()
                && !takes_listed_words(&shader.hash)
                && let Some(t) = host::translation(shader, quad, lean)
                && let Slot::Apart(code) = &t.code
            {
                code.lists.get_or_init(|| lists::read(&t.host, &bytes));
                leases.programs.push((shader.clone(), quad, lean));
            }
            leases.stages.push(bytes);
        }
        Ok(leases)
    }

    pub(super) fn get(&self, stage: usize) -> Option<&[u8]> {
        self.stages.get(stage).map(|bytes| &bytes[..])
    }
}

impl Drop for Leases {
    fn drop(&mut self) {
        if guard::refused_on_this_thread() != self.refused {
            for (shader, quad, lean) in &self.programs {
                if let Some(Translated { code: Slot::Apart(code), .. }) = host::translation(shader, *quad, *lean) {
                    code.stood_in_for.store(true, Relaxed);
                }
            }
        }
        if guard::faults_on_this_thread() != self.faults {
            self.stages.drain(..).for_each(std::mem::forget);
        }
    }
}

static NEW: Mutex<Vec<Weak<Shader>>> = Mutex::new(Vec::new());

pub(super) struct ListedAfter<'a>(pub(super) &'a [Arc<Shader>]);

impl Drop for ListedAfter<'_> {
    fn drop(&mut self) {
        if on() {
            let new = self.0.iter().filter_map(unlisted);
            NEW.lock().unwrap_or_else(|e| e.into_inner()).extend(new);
        }
    }
}

fn unlisted(shader: &Arc<Shader>) -> Option<Weak<Shader>> {
    let Slot::Apart(code) = &shader.translated.get()?.as_ref()?.code else { return None };
    (!code.listed.swap(true, Relaxed)).then(|| Arc::downgrade(shader))
}

fn forms(shader: &Shader) -> impl Iterator<Item = &Translated> {
    let [lean, lean_quad] = &shader.lean;
    [&shader.translated, &shader.quad, lean, lean_quad].into_iter().filter_map(|form| form.get()?.as_ref())
}

fn give_back(shader: &Shader, t: &Translated, now_ms: u64) -> bool {
    let Slot::Apart(code) = &t.code else { return false };
    if code.recipe.is_none() || !code.idle(now_ms) {
        return false;
    }
    let first = code.proof.get().is_none();
    if first {
        let made = retained::made();
        let proved = code.prove(&t.host, |recipe| shader.translated_again(recipe));
        NOT_IN_CACHE.fetch_add(u64::from(retained::made() != made), Relaxed);
        STAYS.fetch_add(u64::from(!proved), Relaxed);
    }
    let Some(bytes) = code.let_go(now_ms) else { return first };
    GIVEN[0].fetch_add(1, Relaxed);
    GIVEN[1].fetch_add(bytes.len() as u64, Relaxed);
    true
}

#[derive(Default)]
struct Pass {
    programs: Vec<Weak<Shader>>,
    at: usize,
    worked: bool,
}

impl Pass {
    fn round(&mut self, now_ms: u64, most: Duration) -> bool {
        let began = Instant::now();
        while let Some(program) = self.programs.get(self.at) {
            self.at += 1;
            if let Some(shader) = program.upgrade() {
                for t in forms(&shader) {
                    self.worked |= give_back(&shader, t, now_ms);
                }
            }
            if began.elapsed() >= most {
                return true;
            }
        }
        self.at = 0;
        self.programs.retain(|program| program.strong_count() > 0);
        std::mem::take(&mut self.worked)
    }
}

fn say(told: &mut [u64; 4]) {
    let counts = [&GIVEN[0], &READ_AGAIN[0], &TRANSLATED_AGAIN, &STAYS].map(|n| n.load(Relaxed));
    if std::mem::replace(told, counts) == counts {
        return;
    }
    let [given, read, translated, stays] = counts;
    tracing::info!(
        "shader code: {} MB in memory; given back {given} times ({} MB), read again {read} times (longest {:.1} ms), \
         {translated} of them translated again; {stays} programs stay in memory, their code was not found the same",
        KEPT[3].load(Relaxed) >> 20,
        GIVEN[1].load(Relaxed) >> 20,
        READ_AGAIN[1].load(Relaxed) as f64 / 1000.0,
    );
}

fn run() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    let mut pass = Pass::default();
    let mut busy = false;
    let mut said = Instant::now();
    let mut told = [0; 4];
    loop {
        std::thread::sleep(if busy { ROUND } else { REST });
        pass.programs.append(&mut NEW.lock().unwrap_or_else(|e| e.into_inner()));
        busy = pass.round(now_ms(), ROUND_MOST);
        if said.elapsed() >= SAY_EVERY {
            said = Instant::now();
            say(&mut told);
            super::container_bytes::file::rest();
        }
        if NOT_IN_CACHE.load(Relaxed) >= NOT_IN_CACHE_MOST {
            OVER.store(true, Relaxed);
            say(&mut told);
            tracing::warn!(
                "shader code: {NOT_IN_CACHE_MOST} programs were not in the shader cache, no more code is given back"
            );
            return;
        }
    }
}

pub(super) fn start() {
    if on()
        && let Err(e) = std::thread::Builder::new().name("coroq-shader-code".into()).spawn(run)
    {
        OVER.store(true, Relaxed);
        tracing::warn!(error = %e, "shader code: no thread to give it back, it is kept in memory");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::commit::pcs::CASES;
    use coroq_shader::HwStage;

    pub(super) fn program(code: &[u8], user_data: u32) -> HostShader {
        HostShader {
            stage: HwStage::Ps,
            dxil: code.to_vec(),
            user_data: Vec::new(),
            samplers: Vec::new(),
            static_samplers: Vec::new(),
            root_cbvs: Vec::new(),
            root_srvs: Vec::new(),
            root_uavs: Vec::new(),
            root_indexed_views: Vec::new(),
            half_views: Vec::new(),
            half_accesses: user_data,
            lds_meetings: [0; 2],
            constant_reads: Vec::new(),
            slot_views: Vec::new(),
            direct_cbvs: Vec::new(),
            promoted_cbvs: Vec::new(),
            promoted_srvs: Vec::new(),
            promoted_table_srvs: Vec::new(),
            promoted_bundle: 0,
            promoted_samplers: Vec::new(),
            promoted_table_uavs: Vec::new(),
            raw_uav_shift_base: 0,
            packed_shifts: false,
        }
    }

    const PLAIN: Recipe = Recipe { edited: false, quad: false, lean: false, fixed_rows: false };

    #[test]
    fn a_program_that_only_jumps_writes_nothing_by_address() {
        const JUMP: u32 = 0xBE80_2002;
        const END: u32 = 0xBF81_0000;
        let global = |of: u32| [0xDC00_8000 | of << 18, 0x007D_0000];
        let ([load, given], [store, taken]) = (global(12), global(28));
        let stores = |words: &[u32]| stores_by_address(&words.iter().flat_map(|word| word.to_le_bytes()).collect::<Vec<u8>>());
        assert!(!stores(&[JUMP, END]));
        assert!(!stores(&[load, given, JUMP, END]));
        assert!(stores(&[store, taken, JUMP, END]));
    }

    fn translated(recipe: Recipe, replaced: bool) -> Translated {
        Translated {
            host: program(b"its code", 7),
            used: Vec::new(),
            stores: false,
            stores_by_address: false,
            stores_images: false,
            threads: None,
            replaced,
            code: Slot::InPlace(Some(recipe)),
        }
        .sealed()
    }

    fn code_of(t: &Translated) -> &Code {
        match &t.code {
            Slot::Apart(code) => code,
            Slot::InPlace(_) => panic!("sealed"),
        }
    }

    fn unread(_: Recipe) -> Result<HostShader, String> {
        panic!("nothing is read back while the code is in memory")
    }

    fn the_same(_: Recipe) -> Result<HostShader, String> {
        Ok(program(b"its code", 7))
    }

    fn later(code: &Code) -> u64 {
        code.used_ms.load(Relaxed) + IDLE_MS
    }

    #[test]
    fn code_goes_back_after_its_last_use_and_is_read_again_the_same() {
        let t = translated(PLAIN, false);
        let code = code_of(&t);
        assert!(t.host.dxil.is_empty(), "the code lives in one place");
        assert_eq!(**code.get(&t.host, now_ms(), unread).unwrap(), *b"its code");
        let later = later(code);
        assert!(code.let_go(later).is_none(), "never before its read-back was compared");
        assert!(code.prove(&t.host, the_same));
        assert!(code.let_go(later - 1).is_none(), "used less than thirty seconds ago");
        let lease = code.get(&t.host, 0, unread).unwrap();
        assert!(code.let_go(later).is_none(), "a pipeline is being made with it");
        drop(lease);
        assert!(code.let_go(later).is_some());
        assert!(code.held().is_none());
        assert!(code.let_go(later).is_none(), "nothing is left to give back");
        assert_eq!(**code.get(&t.host, later, the_same).unwrap(), *b"its code");
        assert_eq!(**code.get(&t.host, later, unread).unwrap(), *b"its code", "in memory again");
        assert!(code.let_go(later).is_none(), "just used");
    }

    #[test]
    fn code_a_faulted_compile_has_seen_stays_in_memory() {
        let t = translated(PLAIN, false);
        let code = code_of(&t);
        assert!(code.prove(&t.host, the_same));
        let compile = |faults| {
            let stages = vec![code.get(&t.host, 0, unread).unwrap()];
            drop(Leases { stages, programs: Vec::new(), faults, refused: guard::refused_on_this_thread() });
        };
        compile(guard::faults_on_this_thread());
        assert!(code.let_go(IDLE_MS).is_some());
        assert_eq!(**code.get(&t.host, 0, the_same).unwrap(), *b"its code");
        compile(guard::faults_on_this_thread() + 1);
        assert!(code.let_go(IDLE_MS).is_none(), "the driver may still point at it");
    }

    #[test]
    fn code_that_is_not_read_back_the_same_stays_in_memory() {
        let wrong: [fn(Recipe) -> Result<HostShader, String>; 3] = [
            |_| Ok(program(b"other code", 7)),
            |_| Ok(program(b"its code", 8)),
            |_| Err("not in the cache".to_owned()),
        ];
        for read in wrong {
            let t = translated(PLAIN, false);
            let code = code_of(&t);
            assert!(!code.prove(&t.host, read));
            assert!(code.let_go(later(code)).is_none());
            assert!(!code.prove(&t.host, the_same), "judged once");
            assert_eq!(**code.get(&t.host, 0, unread).unwrap(), *b"its code");
        }
    }

    #[test]
    fn a_replacements_code_is_never_given_back() {
        let t = translated(PLAIN, true);
        let code = code_of(&t);
        assert!(code.recipe.is_none());
        assert!(!code.prove(&t.host, unread));
        assert!(code.let_go(later(code)).is_none());
    }

    #[test]
    fn a_read_back_that_binds_otherwise_is_refused() {
        let gone = || {
            let t = translated(PLAIN, false);
            assert!(code_of(&t).prove(&t.host, the_same));
            assert!(code_of(&t).let_go(later(code_of(&t))).is_some());
            t
        };
        let t = gone();
        assert!(code_of(&t).get(&t.host, 0, |_| Ok(program(b"other code", 8))).is_err());
        assert!(code_of(&t).get(&t.host, 0, |_| Err("no".to_owned())).is_err());
        assert_eq!(**code_of(&t).get(&t.host, 0, the_same).unwrap(), *b"its code", "a failure does not last");
        let t = gone();
        let read = code_of(&t).get(&t.host, 0, |_| Ok(program(b"other code", 7))).unwrap();
        assert_eq!(**read, *b"other code", "another translation of the same program, bound the same");
    }

    fn shader(translated: Option<Translated>) -> Arc<Shader> {
        let cell = OnceLock::new();
        if let Some(t) = translated {
            assert!(cell.set(Some(t)).is_ok());
        }
        Arc::new(Shader {
            stage: "pixel",
            hash: "0123456789abcdef".to_owned(),
            container: super::super::ContainerBytes::copy(b"no console program"),
            prune: None,
            fp16: 0,
            fixed_rows: false,
            effects: Some(0),
            carries: OnceLock::from(0),
            translated: cell,
            original: OnceLock::new(),
            quad: OnceLock::new(),
            lean: Default::default(),
        })
    }

    #[test]
    fn a_program_is_listed_once_when_it_has_code() {
        assert!(unlisted(&shader(None)).is_none(), "not translated yet, a later pipeline lists it");
        let shader = shader(Some(translated(PLAIN, false)));
        assert!(unlisted(&shader).is_some_and(|listed| Weak::ptr_eq(&listed, &Arc::downgrade(&shader))));
        assert!(unlisted(&shader).is_none());
    }

    #[test]
    fn a_pass_judges_every_form_of_a_program_and_keeps_those_it_cannot_read_again() {
        let unreadable = || translated(Recipe { edited: true, ..PLAIN }, false);
        let shader = shader(Some(unreadable()));
        for form in [&shader.quad, &shader.lean[0], &shader.lean[1]] {
            assert!(form.set(Some(unreadable())).is_ok());
        }
        let codes: Vec<&Code> = forms(&shader).map(code_of).collect();
        assert_eq!(codes.len(), 4);
        let used = codes.iter().map(|code| code.used_ms.load(Relaxed));
        let (soon, later) = (used.clone().min().unwrap() + IDLE_MS - 1, used.max().unwrap() + IDLE_MS);
        let mut pass = Pass { programs: vec![Arc::downgrade(&shader)], ..Pass::default() };
        assert!(!pass.round(soon, REST), "still in use");
        assert!(codes.iter().all(|code| code.proof.get().is_none()));
        assert!(pass.round(later, REST), "judged");
        assert!(codes.iter().all(|code| matches!(code.proof.get(), Some(None))));
        assert!(!pass.round(later, REST), "and done with");
        assert!(codes.iter().all(|code| code.held().is_some()));
        assert_eq!(**shader.code(false, false).unwrap(), *b"its code");
        drop(shader);
        assert!(!pass.round(0, REST));
        assert!(pass.programs.is_empty());
    }

    #[test]
    fn only_a_pc_of_24_gb_or_less_gives_code_back_unless_asked() {
        for case in &CASES {
            let total_mb = case.room.total_mb;
            assert_eq!(releases(None, total_mb), case.name.starts_with("16 GB"), "{}", case.name);
            assert!(releases(Some("1"), total_mb));
            assert!(!releases(Some(" 0 "), total_mb));
        }
        for (total_mb, gives) in [(0, false), (8_096, true), (24_365, true), (24_576, true), (28_400, false)] {
            assert_eq!(releases(None, total_mb), gives, "{total_mb} MB");
        }
    }
}
