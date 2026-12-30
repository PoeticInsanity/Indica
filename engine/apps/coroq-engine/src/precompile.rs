// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod first_builds;
mod held;
mod kept_answer;
mod progress;
pub(super) mod place;
pub(super) mod quiet;
mod room;
mod shipped;
mod workers;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use coroq_base::logging::{PRECOMPILE, PRECOMPILE_WARNINGS};
use coroq_hle::modules::graphics::d3d12x::manifest::{self, BuildId, Manifest};
use coroq_hle::modules::graphics::d3d12x::offline::{self, Built, Counts, ManifestFile, Plan, Role, Taken, Told};
use coroq_hle::modules::graphics::d3d12x;
pub(super) use kept_answer::note_variables;
use held::Held;
use progress::{Phase, Progress};

const RELAUNCHED: &str = "COROQ_PRECOMPILE_RELAUNCHED";

fn relaunched() -> bool {
    std::env::var_os(RELAUNCHED).is_some()
}

pub(super) fn start_log() {
    match coroq_base::logging::init_precompile(!relaunched() && !workers::is_worker() && !first_builds::is_child()) {
        Ok(path) => tracing::info!(target: PRECOMPILE, "precompile: log {}", path.display()),
        Err(e) => tracing::warn!("precompile: no log of its own ({e}), it logs to stderr alone"),
    }
    let mut set: Vec<String> = std::env::vars_os()
        .filter_map(|(name, value)| {
            let name = name.into_string().ok()?;
            let value = value.to_string_lossy();
            let value = if value.contains(['\\', '/', ':']) { "<path>".into() } else { value };
            name.starts_with("COROQ_").then(|| format!("{name}={value}"))
        })
        .collect();
    set.sort();
    tracing::info!(
        target: PRECOMPILE,
        "precompile: Indica {} {}{}{}, variables set: {}",
        coroq_base::DISPLAY_VERSION,
        env!("COROQ_COMMIT"),
        if relaunched() { ", the copy started after the host device's removal" } else { "" },
        if workers::is_worker() {
            ", a worker process"
        } else if first_builds::is_child() {
            ", the ray-tracing structures' process"
        } else {
            ""
        },
        if set.is_empty() { "none".to_owned() } else { set.join(" ") }
    );
}

struct Relaunched {
    code: i32,
    done: usize,
    failed: usize,
}

fn counts(line: &str) -> Option<(usize, usize)> {
    let mut words = line.strip_prefix("precompile ")?.split(' ');
    let done = words.next()?.parse().ok()?;
    words.next()?.parse::<usize>().ok()?;
    let failed = words.next()?.parse().ok()?;
    words.next().is_none().then_some((done, failed))
}

fn relaunch(
    made: usize,
    shown: usize,
    total: usize,
    report: &mut impl FnMut(usize, usize) -> io::Result<()>,
    progress: &mut Progress,
) -> Result<Relaunched> {
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(std::env::args_os().skip(1))
        .env(RELAUNCHED, "1")
        .env("COROQ_PRECOMPILE_PROGRESS", "0")
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    quiet::for_copy(&mut command);
    let mut child = command.spawn()?;
    tracing::info!(target: PRECOMPILE, pid = child.id(), "precompile: the copy is started");
    let (mut done, mut failed) = (shown, 0);
    let passed = child.stdout.take().map_or(Ok(()), |out| -> io::Result<()> {
        for line in io::BufReader::new(out).lines() {
            let line = line?;
            match counts(&line) {
                Some((d, f)) => {
                    done = done.max((made + d).min(total));
                    failed = f;
                    progress.counts(done, total, failed);
                    report(done, failed)?;
                }
                None => {
                    let mut out = io::stdout().lock();
                    writeln!(out, "{line}")?;
                    out.flush()?;
                }
            }
        }
        Ok(())
    });
    if passed.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    passed?;
    let code = status.code().unwrap_or(1);
    tracing::info!(target: PRECOMPILE, code, done, total, failed, "precompile: the copy ended");
    Ok(Relaunched { code, done, failed })
}

static STOP: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn interrupt(event: u32) -> i32 {
    if matches!(event, 0 | 1) {
        STOP.store(true, Ordering::Release);
        return 1;
    }
    0
}

fn watch_cancel() -> io::Result<()> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
    }
    unsafe {
        SetConsoleCtrlHandler(Some(interrupt), 1);
        SetConsoleCtrlHandler(None, 0);
    }
    if std::env::var_os("COROQ_DESKTOP_LOG").is_some()
        || std::env::var_os("COROQ_PRECOMPILE_BATCH").is_some_and(|v| v == "0")
    {
        std::thread::Builder::new()
            .name("precompile-input".into())
            .spawn(|| {
                use std::io::BufRead;
                for line in io::stdin().lock().split(b'\n') {
                    let Ok(line) = line else { break };
                    if let Some((n, all)) = thread_line(&line) {
                        workers::forward_threads(n);
                        quiet::threads(n, all);
                        tracing::info!(target: PRECOMPILE, threads = n, all, "precompile: the launcher sets the threads that make pipelines (0: all the PC allows)");
                    } else if let Some(on) = quiet::line(&line) {
                        workers::forward_quiet(on);
                        quiet::set(on);
                    }
                }
                STOP.store(true, Ordering::Release);
                workers::close_inputs();
            })?;
    }
    Ok(())
}

fn thread_line(line: &[u8]) -> Option<(usize, bool)> {
    let words: Vec<&str> = std::str::from_utf8(line).ok()?.split_ascii_whitespace().collect();
    match words[..] {
        ["threads", n] => n.parse().ok().map(|n| (n, n == 0)),
        ["threads", n, "all"] => n.parse().ok().map(|n| (n, true)),
        _ => None,
    }
}

pub(crate) fn installed_build() -> std::result::Result<BuildId, String> {
    let game = coroq_base::Config::load()
        .ok()
        .and_then(|c| c.game_dir)
        .ok_or("COROQ_GAME_DIR is not set")?;
    let config = coroq_base::manifest::find_title_manifest(&game)
        .ok_or_else(|| "the game folder holds no MicrosoftGame.config".to_owned())
        .and_then(|path| {
            std::fs::read_to_string(path)
                .map_err(|e| format!("the game folder's MicrosoftGame.config does not read ({})", e.kind()))
        })?;
    let exe = shipped::title_executable(&config)
        .ok_or("the game folder's MicrosoftGame.config names no executable")?;
    crate::tools::manifest::build_id(&game.join(exe))
        .map_err(|_| "the executable MicrosoftGame.config names does not read as an image".to_owned())
}

struct Chosen {
    path: Option<PathBuf>,
    file: Option<ManifestFile>,
    refused: Option<String>,
}

impl Chosen {
    fn find(named: Option<&Path>, console: crate::Console) -> Chosen {
        let Some(path) = offline::manifest_path(named) else {
            return Chosen { path: None, file: None, refused: None };
        };
        let file = match ManifestFile::open(&path) {
            Ok(file) => file,
            Err(e) => {
                return Chosen { path: Some(path), file: None, refused: Some(format!("not read ({e})")) };
            }
        };
        let refused = match &file.manifest {
            Err(why) => Some(format!("it does not read as a manifest ({why})")),
            Ok(m) => {
                let console = manifest::Console::from(console).name();
                shipped::refusal(console, m.console.name(), &m.build, installed_build())
            }
        };
        Chosen { path: Some(path), file: Some(file), refused }
    }

    fn manifest(&self) -> Option<&Manifest> {
        self.file.as_ref().and_then(|f| f.manifest.as_ref().ok())
    }

    fn taken(&self) -> Taken<'_> {
        let Some(file) = &self.file else {
            return Taken::None;
        };
        match (&file.manifest, &self.refused) {
            (Ok(manifest), None) => Taken::Used { manifest, digest: &file.digest },
            _ => Taken::Refused { digest: &file.digest },
        }
    }

    fn line(&self, console: crate::Console, counts: Option<Counts>, added: usize) -> String {
        let Some(path) = &self.path else {
            return format!(
                "precompile: pipeline manifest: none for {} (no --manifest, no {}, none packaged): the cache's list alone",
                manifest::Console::from(console).name(),
                offline::MANIFEST_VAR
            );
        };
        let found = match (&self.file, self.manifest(), counts) {
            (Some(file), Some(m), Some(c)) => format!(
                "{}, file {}, the pipelines of {}: {} records, {} with their shaders saved, {} waiting for them; ",
                m.build,
                file.digest,
                m.console.name(),
                c.total,
                c.buildable,
                c.waiting
            ),
            _ => String::new(),
        };
        let taken = match &self.refused {
            None => format!("used, {added} records added beside the cache's list"),
            Some(why) => format!("refused, {why}: the cache's list alone"),
        };
        format!("precompile: pipeline manifest {}: {found}{taken}", path.display())
    }
}

pub(super) fn behind_the_others() {
    tracing::info!(target: PRECOMPILE, "precompile: {}", place::behind_the_others());
}

pub(super) fn lower(threads: Option<usize>, background: bool) -> bool {
    if let Ok(Some(worker)) = workers::worker() {
        quiet::share(worker.workers);
        offline::shared_between(worker.workers);
        offline::set_maximum(worker.all);
        offline::keep_for_the_pc(worker.kept_mb);
    }
    let threads = threads.or_else(|| std::env::var("COROQ_PRECOMPILE_THREADS").ok().and_then(|v| v.trim().parse().ok()));
    if let Some(n) = threads.filter(|&n| n > 0) {
        offline::set_thread_cap(n);
        tracing::info!(target: PRECOMPILE, threads = n, "precompile: at most {n} threads make pipelines");
    }
    let background = background || std::env::var_os("COROQ_PRECOMPILE_BACKGROUND").is_some_and(|v| v == "1");
    if background {
        use windows_sys::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, PROCESS_MODE_BACKGROUND_BEGIN, SetPriorityClass,
        };
        let (class, mode) = unsafe {
            (SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS), SetPriorityClass(GetCurrentProcess(), PROCESS_MODE_BACKGROUND_BEGIN))
        };
        tracing::info!(
            target: PRECOMPILE,
            below_normal = class != 0,
            background_mode = mode != 0,
            "precompile: in the background (below-normal priority, Windows' background mode)"
        );
    }
    background
}

pub(crate) fn manifest_for_play(console: crate::Console) {
    let chosen = Chosen::find(None, console);
    let name = manifest::Console::from(console).name();
    let Some(path) = chosen.path.clone() else {
        tracing::info!("pipelines: no manifest of pipeline keys for {name} (none packaged, no {})", offline::MANIFEST_VAR);
        return;
    };
    let Chosen { file, refused, .. } = chosen;
    match (file.map(|f| f.manifest), refused) {
        (Some(Ok(m)), None) => {
            let (records, marks, drawn) =
                (m.records.len(), m.marks.len(), m.marks.iter().filter(|k| k.drawn.is_some()).count());
            let build = m.build;
            let taken = manifest::play::use_in_play(m);
            tracing::info!(
                records,
                marks,
                drawn,
                taken,
                "pipelines: the manifest of pipeline keys {} ({build}) is the run's: its drawn pipelines are made and kept \
                 before their first draw",
                path.display()
            );
        }
        (_, why) => tracing::info!(
            "pipelines: the manifest of pipeline keys {} is not the run's: {}",
            path.display(),
            why.unwrap_or_else(|| "it does not read".to_owned())
        ),
    }
}

pub(super) fn run(
    cache: Option<PathBuf>,
    check: bool,
    console: crate::Console,
    manifest: Option<PathBuf>,
) -> Result<()> {
    offline::for_preparation();
    if first_builds::is_child() {
        return first_builds::child();
    }
    let watched = !check && !workers::is_worker();
    if watched {
        coroq_hle::modules::system::lifecycle::stay_awake_to_prepare();
        coroq_hle::settings::watch_driver_cache(None, true);
    }
    let ran = precompile(cache, check, console, manifest.as_deref());
    if !check && let Err(e) = &ran {
        tracing::error!(target: PRECOMPILE, "precompile: ended with an error: {e:#}");
    }
    if watched {
        coroq_hle::settings::driver_cache_last_check();
    }
    ran
}

fn precompile(
    cache: Option<PathBuf>,
    check: bool,
    console: crate::Console,
    named: Option<&Path>,
) -> Result<()> {
    let worker = if check { None } else { workers::worker()? };
    if !check && worker.is_none() {
        crate::preflight::check(crate::preflight::For::Precompile);
    }
    let root = match cache {
        Some(path) => path,
        None => coroq_base::Config::load()?.cache_dir,
    };
    let pipelines = root.join(console.pipeline_subdir());
    let shared = coroq_base::store::shared_dir(&root);
    let shaders = shared.as_deref().unwrap_or(&root).join(coroq_base::store::TRANSLATIONS);
    coroq_base::ensure_outside_repo(&shaders)?;
    coroq_base::ensure_outside_repo(&pipelines)?;
    coroq_hle::device::console::set(console.into());
    let asked = check
        .then(|| {
            kept_answer::Asked::before(kept_answer::Sources {
                pipelines: pipelines.clone(),
                shared: shared.clone(),
                console: manifest::Console::from(console).name(),
                manifest: named.map(Path::to_owned),
                scope: offline::scope(),
            })
        })
        .flatten();
    let split = if check || worker.is_some() || relaunched() { None } else { workers::split(offline::thread_cap()) };
    offline::set_role(match (worker, split) {
        (Some(w), _) => Role::Worker { slot: w.slot, tag: w.tag.clone() },
        (None, Some(_)) => Role::Parent,
        (None, None) if check => Role::Count,
        (None, None) => Role::Single,
    });
    let mut progress = if check {
        None
    } else {
        std::fs::create_dir_all(&pipelines)?;
        let path = progress::path_for(&pipelines);
        if let Some(parent) = path.as_deref().and_then(|p| p.parent()) {
            std::fs::create_dir_all(parent)?;
        }
        let progress = Progress::new(path)?;
        watch_cancel()?;
        Some(progress)
    };
    if !check {
        tracing::info!(
            target: PRECOMPILE,
            "precompile: console {}, cache {}{}",
            console.pipeline_subdir(),
            pipelines.display(),
            worker.map_or(String::new(), |w| format!(", worker {} of {}", w.slot, w.workers))
        );
    }
    if let Some(shared) = shared {
        coroq_base::ensure_outside_repo(&shared)?;
        if worker.is_none() {
            crate::shared_store::migrate(&root, &pipelines, &shared, !check);
        }
        d3d12x::use_shared_store(shared);
    }
    d3d12x::use_pipeline_cache(pipelines.clone());
    d3d12x::use_shader_cache(shaders);
    if worker.is_none()
        && let Some(said) = offline::look_at_windows_cache()
    {
        tracing::info!(target: PRECOMPILE, "precompile: {said}");
    }
    if split.is_some() {
        let (said, whole) = offline::merge_shards(false);
        tracing::info!(target: PRECOMPILE, whole, "precompile: the shards an earlier run's workers left: {said}");
        offline::settle_guard();
    }
    let chosen = Chosen::find(named, console);
    let mut plan = Plan::load(chosen.taken())?;
    let counts = chosen.manifest().map(|m| plan.manifest_counts(m));
    tracing::info!(target: PRECOMPILE, "{}", chosen.line(console, counts, plan.added()));
    if let Some(w) = worker {
        let kept = plan.retain_keys(&w.keys);
        tracing::info!(
            target: PRECOMPILE,
            "precompile: worker {}: {kept} of the {} jobs handed to it are to make",
            w.slot,
            w.keys.len()
        );
    }
    let apart = (worker.is_none() && offline::waiting_apart()).then(|| plan.set_waiting_apart());
    let total = plan.outstanding();
    let Some(ref mut progress) = progress else {
        let total = if total == 0 { 0 } else { plan.buildable() };
        if total == 0 {
            plan.finish()?;
        }
        plan.settle()?;
        let manifest = named.is_some().then(|| counts.filter(|_| chosen.refused.is_none()).unwrap_or_default());
        let level = plan.essential().map(|e| (e.scope, e.total));
        let answer = shipped::count_lines(total, level, apart, manifest, plan.renewed());
        println!("{answer}");
        if total == 0
            && let Some(mut asked) = asked
        {
            asked.least = offline::windows_cache_least();
            asked.keep(&answer);
        }
        return Ok(());
    };
    let apart = apart.unwrap_or_default();

    if worker.is_none()
        && let Some(e) = plan.essential()
    {
        let mut out = io::stdout().lock();
        writeln!(out, "{}", shipped::scope_line(e.scope, total, e.total))?;
    }
    let mut said_finalizing = false;
    let mut report = |done, failed| -> io::Result<()> {
        let mut out = io::stdout().lock();
        writeln!(out, "precompile {done} {total} {failed}")?;
        // The buildable jobs are done; workers may still drain driver background work and the
        // parent still has to merge their shards and write the final receipt. Tell an attached
        // launcher that the process is finalizing instead of complete while it stays alive.
        if worker.is_none() && !said_finalizing && total > 0 && done >= total && failed == 0 {
            said_finalizing = true;
            writeln!(out, "precompile-finalizing")?;
        }
        out.flush()
    };
    report(0, 0)?;
    progress.threads(plan.active_threads());
    progress.at_work(plan.at_work());
    progress.time_left(Some(plan.time_left()));
    progress.counts(0, total, 0);
    progress.phase(Phase::Building)?;
    let mut built = match split {
        Some(_) if offline::hurried(&STOP) => plan.none_made(),
        Some(split) if total > 0 => {
            progress.threads(split.threads);
            progress.time_left(None);
            let built = workers::run(&plan, split, &pipelines, total, &STOP, &mut |done, failed, at_work| {
                if let Some(w) = at_work {
                    progress.at_work(w);
                }
                progress.counts(done, total, failed);
                report(done, failed)
            })?;
            let (said, whole) = offline::merge_shards(!offline::hurried(&STOP));
            if whole {
                tracing::info!(target: PRECOMPILE, "precompile: the workers' shards merged: {said}");
            } else {
                tracing::warn!(
                    target: PRECOMPILE,
                    "precompile: the workers' shards not all merged ({said}): the next precompile or start merges them"
                );
            }
            built
        }
        _ => {
            if total > 0 && !offline::hurried(&STOP) {
                if let Some(w) = worker.filter(|w| w.disable_dxcache) {
                    match offline::disable_driver_disk_cache() {
                        Ok(status) => tracing::info!(
                            target: PRECOMPILE,
                            status,
                            "precompile: worker {}: the NVIDIA driver's own shader disk cache turned off",
                            w.slot
                        ),
                        Err(why) => tracing::info!(
                            target: PRECOMPILE,
                            "precompile: worker {}: the driver's shader disk cache left as it is ({why})",
                            w.slot
                        ),
                    }
                }
                d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
            }
            let (mut last, mut said) = (Instant::now(), Instant::now());
            let mut held = Held::default();
            let built = plan.build(&STOP, |told| {
                let (done, failed) = match told {
                    Told::Counts(done, failed) => (done, failed),
                    Told::Leaves(built) => leave(worker, built, total, &mut report, progress, false),
                    Told::Stuck(built) => leave(worker, built, total, &mut report, progress, true),
                };
                if done == total || last.elapsed() >= Duration::from_millis(200) {
                    let at_work = plan.at_work();
                    progress.at_work(at_work);
                    progress.time_left(Some(plan.time_left()));
                    progress.counts(done, total, failed);
                    report(done, failed)?;
                    if worker.is_none() {
                        held.look((done < total).then_some(at_work))?;
                    }
                    if worker.is_some() && (done == total || said.elapsed() >= Duration::from_secs(2)) {
                        workers::say_at_work(&at_work)?;
                        said = Instant::now();
                    }
                    last = Instant::now();
                }
                Ok(())
            })?;
            held.over()?;
            if total > 0
                && !STOP.load(Ordering::Acquire)
                && let Some(said) = offline::drain_driver_work(&STOP)
            {
                tracing::info!(target: PRECOMPILE, "precompile: {said}");
            }
            built
        }
    };
    if let Some(w) = worker {
        built.done += w.keys.len().saturating_sub(total);
        return worker_end(w, &built, total, &mut report);
    }
    if split.is_none()
        && !offline::hurried(&STOP)
        && let Some(said) = offline::tidy_caches()
    {
        tracing::info!(target: PRECOMPILE, "precompile: {said}");
    }
    let mut copy = None;
    if built.left() > 0 {
        if relaunched() || STOP.load(Ordering::Acquire) {
            built.give_up();
        } else {
            tracing::warn!(
                target: PRECOMPILE,
                left = built.left(),
                "precompile: the host device was removed ({}): the jobs left go to a copy of this process, on a new device",
                built.removed().unwrap_or("no reason given")
            );
            match relaunch(built.done - built.failed, built.done, total, &mut report, progress) {
                Ok(ran) => copy = Some(ran),
                Err(e) => {
                    tracing::warn!(target: PRECOMPILE, "precompile: no copy ran ({e:#}): the jobs left failed");
                    built.give_up();
                }
            }
        }
    }
    let (done, failed) = copy.as_ref().map_or((built.done, built.failed), |c| (c.done, c.failed));
    let waiting = if copy.is_none() { built.waiting_for_containers().min(failed) } else { 0 };
    let failed = failed - waiting;
    let waiting = waiting + apart;
    progress.counts(done, total, failed);
    progress.phase(Phase::Saving)?;
    let cancelled = done < total && STOP.load(Ordering::Acquire);
    let failure = match &copy {
        Some(c) => !cancelled && (c.code != 0 || failed > 0 || done < total),
        None => failed > 0,
    };
    if copy.is_none() && !cancelled && failed == 0 {
        plan.finish()?;
    }
    if copy.is_none() {
        plan.settle()?;
    }
    if copy.is_none() && !cancelled {
        first_builds::run(&STOP);
    }
    if let Some(said) = offline::note_windows_cache() {
        tracing::info!(target: PRECOMPILE, "precompile: once done, {said}");
    }
    if waiting > 0 {
        tracing::info!(
            target: PRECOMPILE,
            waiting,
            "precompile: {waiting} pipelines wait for shaders the title gives at its first entry into the world: they are made then, behind the world curtain, and by the next precompile"
        );
    }
    progress.phase(if cancelled {
        Phase::Cancelled
    } else if failure {
        Phase::Failed
    } else {
        Phase::Done
    })?;
    report(done, failed)?;
    if copy.is_none() && !cancelled {
        match d3d12x::shader_cache::finish_canaries() {
            Ok(0) => {}
            Ok(verified) => tracing::info!(target: PRECOMPILE, verified, "precompile: translation canaries agree with the release tables"),
            Err(e) => tracing::warn!(target: PRECOMPILE, "precompile: translation canaries: {e}"),
        }
    }
    built.wait(apart);
    let (logged, not_logged) = coroq_base::logging::precompile_lines();
    let copied = copy.as_ref().map_or(String::new(), |c| {
        format!("; the copy on a new device ended with exit code {}: {done} of {total} done, {failed} failed", c.code)
    });
    tracing::info!(
        target: PRECOMPILE,
        "precompile: summary: {built}{copied}; {}; warning lines: {logged} logged, {not_logged} past the first {PRECOMPILE_WARNINGS} not logged",
        if cancelled { "cancelled" } else if failure { "failed" } else { "done" }
    );
    if let Some(c) = copy {
        if c.code != 0 {
            coroq_base::logging::flush();
            std::process::exit(c.code);
        }
        return Ok(());
    }
    ensure!(
        cancelled || failed == 0,
        "{failed} of {total} pipelines could not be cached"
    );
    Ok(())
}

fn leave(
    worker: Option<&workers::Worker>,
    built: &mut Built,
    total: usize,
    report: &mut impl FnMut(usize, usize) -> io::Result<()>,
    progress: &mut Progress,
    stuck: bool,
) -> ! {
    if let Some(w) = worker {
        built.done += w.keys.len().saturating_sub(total);
        let _ = worker_end(w, built, total, report);
    } else {
        let failed = built.failed.saturating_sub(built.waiting_for_containers());
        progress.counts(built.done, total, failed);
        let _ = progress.phase(if stuck { Phase::Failed } else { Phase::Cancelled });
        let _ = report(built.done, failed);
        tracing::info!(target: PRECOMPILE, "precompile: summary: {built}; {}", if stuck { "stuck" } else { "cancelled" });
    }
    coroq_base::logging::flush();
    if stuck {
        offline::end_now(if worker.is_some() { 0 } else { offline::STUCK_EXIT });
    }
    std::process::exit(0)
}

fn worker_end(
    w: &workers::Worker,
    built: &Built,
    total: usize,
    report: &mut impl FnMut(usize, usize) -> io::Result<()>,
) -> Result<()> {
    let failed = built.failed - built.waiting_for_containers().min(built.failed);
    report(built.done, failed)?;
    {
        let mut out = io::stdout().lock();
        writeln!(out, "{}", built.worker_line())?;
        out.flush()?;
    }
    let (logged, not_logged) = coroq_base::logging::precompile_lines();
    tracing::info!(
        target: PRECOMPILE,
        "precompile: worker {} summary: {built}; {} of {total} jobs; {}; warning lines: {logged} logged, {not_logged} past the first {PRECOMPILE_WARNINGS} not logged",
        w.slot,
        built.done,
        if STOP.load(Ordering::Acquire) { "stopped" } else { "ended" }
    );
    if let Some(files) = offline::driver_files() {
        tracing::info!(target: PRECOMPILE, "precompile: worker {}: {files}", w.slot);
    }
    Ok(())
}
