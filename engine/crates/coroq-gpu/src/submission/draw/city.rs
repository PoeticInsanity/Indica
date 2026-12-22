// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod card;
mod load;
mod record;
mod said;
mod stacks;
mod world;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use load::{CITY, PHASES, Phase, ROAD, THREADS};
use record::{Frame, Script};
use said::Said;
use stacks::Stacks;
use world::World;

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

#[cfg(feature = "diagnostics")]
fn lines(frames: f64) {
    crate::diag::heap_constants::log_heap_constant_checks(frames);
    crate::diag::pass_recorder::line(frames);
    crate::diag::null_views::log_null_views(frames);
    crate::memory::fed_heap::line(frames);
    crate::submission::descriptor::host::drawstat::line(frames);
    crate::submission::descriptor::makings_line();
    crate::submission::descriptor::stage::line(frames);
    crate::submission::draw::heap_gate_line(frames);
    crate::submission::record_lean::line(frames);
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
        }
        #[cfg(feature = "diagnostics")]
        lines(1.0);
        let taker = stacks.is_some().then(|| scope.spawn(|| Stacks::taken(&over)));
        let frames = bench.run(kept);
        over.store(true, Relaxed);
        if let (Some(taker), Some(path)) = (taker, &stacks) {
            let taken = taker.join().expect("the stacks");
            std::fs::write(path, taken.text(bench.rate() * 1e3, frames.len())).expect("the file of the stacks");
        }
        told(&frames, load);
        #[cfg(feature = "diagnostics")]
        {
            println!("city: the layer's own lines");
            lines(kept as f64);
        }
        if counting {
            println!("city: the card was asked, a frame: {}", card::counts(kept as f64));
            println!("city: the heap's views, a frame: {}", heap_passes(kept as f64));
            println!("city: tables, a frame: {}", crate::submission::tablefill::text_for_test(kept as f64));
        }
        bench.end();
    });
    println!("city: {} warnings", Said::warnings() - warned);
}
