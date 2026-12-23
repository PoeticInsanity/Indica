// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod card;
mod heard;
mod load;
mod noted;
mod particles;
mod record;
mod said;
mod stacks;
mod update;
mod world;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use crate::submission::indirect::emulated::tests::turned;
use load::{CITY, PHASES, Phase, ROAD, THREADS};
use record::{Frame, Script};
pub(crate) use said::Said;
use stacks::Stacks;
use world::{CHANGED, World};

fn number(name: &str, otherwise: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(otherwise)
}

fn middle(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or(0.0)
}

fn newer_device() {
    use crate::device::title_device::{CHECKED_VERSION, create, device};
    let _ = device();
    let iid = crate::device::object::guid(0x5405c344, 0xd457, 0x444e, [0xb4, 0xdd, 0x23, 0x66, 0xe4, 0x5a, 0xee, 0x39]);
    let mut out = std::ptr::null();
    assert_eq!(create(std::ptr::null(), &CHECKED_VERSION, &iid, &mut out), 0);
}

fn told(frames: &[Frame], load: &[Phase; PHASES]) {
    let of = |f: &dyn Fn(&Frame) -> f64| middle(frames.iter().map(f).collect());
    let list =
        |f: &dyn Fn(&Frame, usize) -> f64| (0..THREADS).map(|t| format!("{:.3}", of(&|r| f(r, t)))).collect::<Vec<_>>().join(" ");
    println!("city: frames {} wave {:.3} submit {:.3}", frames.len(), of(&|f| f.wave), of(&|f| f.sent));
    println!("city: threads wall {} | sum {:.3}", list(&|f, t| f.marks.wall[t]), of(&|f| f.marks.wall.iter().sum()));
    println!("city: threads spent {} | sum {:.3}", list(&|f, t| f.marks.spent[t]), of(&|f| f.marks.spent.iter().sum()));
    let phases: Vec<String> =
        load.iter().enumerate().map(|(p, phase)| format!("{} {:.3}", phase.name, of(&|f| f.marks.phases[p]))).collect();
    println!("city: phases {}", phases.join(" | "));
    println!("city: update {:.3} whole {:.3}", of(&|f| f.update), of(&|f| f.whole));
}

fn others(before: &HashMap<u32, (String, u64)>, submitting: u64, rate: f64) {
    let mut spent: BTreeMap<String, u64> = BTreeMap::from([("submits".into(), submitting)]);
    for (id, (name, cycles)) in stacks::spent() {
        let own = name.trim_end_matches(|c: char| c.is_ascii_digit());
        if !own.starts_with("title:") {
            let was = before.get(&id).filter(|was| was.0 == name).map_or(0, |was| was.1);
            *spent.entry(own.into()).or_default() += cycles.saturating_sub(was);
        }
    }
    let spent: Vec<String> = spent.iter().map(|(name, cycles)| format!("{name} {:.3}", *cycles as f64 / rate)).collect();
    println!("city: other threads {}", spent.join(" | "));
}

fn heap_passes(frames: f64) -> String {
    let taken = |count: &AtomicU64| count.swap(0, Relaxed) as f64 / frames;
    format!(
        "{:.2} passes, {:.0} views looked at, {:.0} copies held, {:.3} ms",
        taken(&super::HEAP_BUFFER_PASSES),
        taken(&super::HEAP_PASS_VIEWS[0]),
        taken(&super::HEAP_PASS_VIEWS[1]),
        taken(&super::HEAP_BUFFER_MICROS) / 1e3
    )
}

fn lines(frames: usize) {
    let frames = frames as f64;
    if !tracing::enabled!(tracing::Level::INFO) {
        return;
    }
    let ([spare, idle], [room, ..]) = (crate::submission::list::spare_counts(), super::list_room());
    println!("city: list states: {spare} spare, {idle} idle host lists; their table lists' room {} MB", room >> 20);
    println!("city: the layer's own lines");
    crate::submission::record_lean::line(frames);
    crate::submission::record_workers::log(frames);
    crate::submission::draw::heap_gate_line(frames);
    #[cfg(feature = "diagnostics")]
    {
        crate::diag::heap_constants::log_heap_constant_checks(frames);
        crate::diag::pass_recorder::line(frames);
        crate::diag::null_views::log_null_views(frames);
        crate::memory::fed_heap::line(frames);
        crate::submission::descriptor::host::drawstat::line(frames);
        crate::submission::descriptor::makings_line();
        crate::submission::descriptor::stage::line(frames);
    }
}

fn private_mb() -> usize {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    let mut seen = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    unsafe { K32GetProcessMemoryInfo(windows_sys::Win32::System::Threading::GetCurrentProcess(), &mut seen, seen.cb) };
    seen.PagefileUsage >> 20
}

#[test]
#[ignore = "a bench: run by itself"]
fn one_frame_of_the_city() {
    let said = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        said(why);
        std::process::exit(101);
    }));
    stacks::tell_falls();
    Said::aloud();
    crate::platform::processors::cpu_as::pose().expect("COROQ_CPU_AS");
    if let Some(kept) = record::kept_on() {
        let all = crate::platform::processors::on_this_pc().map_or(0, |n| u64::MAX >> (64 - n.clamp(1, 64)));
        crate::platform::processors::set_offload(all & !(kept as u64));
        crate::host::on_frame_thread(record::settle_beside);
    }
    for (name, value) in [("COROQ_D3D12_WARP", "1"), ("COROQ_GPU_UPLOAD_HEAPS", "1")] {
        if std::env::var_os(name).is_none() {
            unsafe { std::env::set_var(name, value) };
        }
    }
    let counting = crate::diag::card_time::times();
    card::empty(counting);
    crate::host::install_warp();
    newer_device();
    let at = std::time::Instant::now();
    let world = World::new();
    let load = if std::env::var("COROQ_TEST_CITY_LOAD").as_deref() == Ok("road") { &ROAD } else { &CITY };
    let script = Script::new(load);
    let (seconds, roots) = (at.elapsed().as_secs_f64(), card::roots());
    println!("city: made in {seconds:.1} s, {} commands a frame, {roots} root signatures", script.commands);
    let warned = Said::warnings();
    let (warm, kept) = (number("COROQ_TEST_CITY_WARM", 60), number("COROQ_TEST_CITY_FRAMES", 240));
    let stacks = std::env::var_os("COROQ_TEST_CITY_STACKS");
    let over = AtomicBool::new(false);
    let bench = record::Bench::new(&world, &script);
    std::thread::scope(|scope| {
        bench.begin(scope);
        bench.run(warm);
        if counting {
            card::counts(1.0);
            heap_passes(1.0);
            crate::submission::tablefill::text_for_test(1.0);
            turned();
        }
        lines(warm);
        let taker = stacks.is_some().then(|| scope.spawn(|| Stacks::taken(&over)));
        let (before, from) = (stacks::spent(), record::cycles());
        let frames = bench.run(kept);
        others(&before, record::cycles() - from, bench.rate() * kept.max(1) as f64);
        over.store(true, Relaxed);
        if let (Some(taker), Some(path)) = (taker, &stacks) {
            let taken = taker.join().expect("the stacks");
            std::fs::write(path, taken.text(bench.rate() * 1e3, frames.len())).expect("the file of the stacks");
        }
        told(&frames, load);
        lines(kept);
        if counting {
            println!("city: the card was asked, a frame: {}", card::counts(kept as f64));
            println!("city: the heap's views, a frame: {}", heap_passes(kept as f64));
            println!("city: tables, a frame: {}", crate::submission::tablefill::text_for_test(kept as f64));
            println!("city: the records of groups, a frame: passes {:.0}", turned()[1] as f64 / kept as f64);
        }
        bench.end();
    });
    println!("city: {} MB of private memory, {} warnings", private_mb(), Said::warnings() - warned);
}

fn a_few_frames(with: &[(&str, &str)]) -> std::process::Output {
    let own = module_path!().split_once("::").expect("a module").1;
    std::process::Command::new(std::env::current_exe().expect("the tests' program"))
        .args(["--exact", &format!("{own}::one_frame_of_the_city"), "--nocapture", "--test-threads=1", "--include-ignored"])
        .envs([("COROQ_TEST_CITY_WARM", "6"), ("COROQ_TEST_CITY_FRAMES", "6"), ("COROQ_TEST_CITY_LOOSE", "1")])
        .envs(with.iter().copied())
        .output()
        .expect("the bench")
}

#[test]
fn every_command_of_the_city_reaches_the_card() {
    let run = a_few_frames(&[("COROQ_CARD_TIMES", "1"), ("COROQ_INDIRECT_MISSING_GUARD", "0")]);
    let said = String::from_utf8_lossy(&run.stdout);
    let counted = |of: &str, what: &str| -> usize {
        let count = said.split(&format!("{of}, a frame: ")).nth(1).and_then(|all| {
            all.lines().next()?.split(", ").find_map(|each| each.rsplit_once(' ').filter(|each| each.0 == what)?.1.parse().ok())
        });
        count.unwrap_or_else(|| panic!("no count of {what}: {said}{}", String::from_utf8_lossy(&run.stderr)))
    };
    let asked = |what: &str| counted("the card was asked", what);
    let commands: usize = CITY.iter().flat_map(|phase| phase.works).map(|work| work.1).sum();
    let passes = counted("the records of groups", "passes");
    let reached: usize = ["draws", "dispatches", "indirect draws", "mesh draws"].map(asked).iter().sum();
    assert_eq!(reached, commands + passes, "{said}");
    assert_eq!(asked("copies of a buffer"), 0);
    let looked: Option<usize> = said.split(" passes, ").nth(1).and_then(|pass| pass.split(' ').next()?.parse().ok());
    assert!(cfg!(feature = "diagnostics") || looked.is_some_and(|views| views <= 2 * CHANGED), "{said}");
    assert!(run.status.success() && said.contains(" of private memory, 0 warnings"), "{said}");
}

#[test]
fn a_frame_of_cut_lists_is_sent_without_a_wait_for_the_card() {
    let run = a_few_frames(&[
        ("COROQ_ARC_COMMANDS", "1"),
        ("COROQ_ARC_LIST_UNITS", "256"),
        ("COROQ_TEST_CITY_LOG", "info"),
        ("COROQ_TEST_CITY_LIMIT", "25"),
    ]);
    let said = String::from_utf8_lossy(&run.stdout);
    assert!(said.contains("a title list goes on in another host list"), "{said}");
    assert!(run.status.success(), "{said}{}", String::from_utf8_lossy(&run.stderr));
}
