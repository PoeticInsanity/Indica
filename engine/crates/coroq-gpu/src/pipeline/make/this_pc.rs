// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use coroq_shader::emit::HostShader;
use coroq_shader::emit::host::{Host, stub_ps, stub_vs};
use coroq_shader::{Container, FourCC};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::containers::{self, short_hash};
use super::super::host::{GraphicsState, HostPipeline};
use super::super::{Shader, blobs, manifest, shader_replace};
use super::cards::{PROGRAMS, as_translated, next_container, program, stage_of, why, why_refused};

const PIPELINES: &str = "COROQ_TEST_PIPELINES";
const FIRST: &str = "COROQ_TEST_FIRST";
const LAST: &str = "COROQ_TEST_LAST";
const CACHE: &str = "COROQ_TEST_CACHE";
const SECONDS: &str = "COROQ_TEST_SECONDS";
const THREADS: &str = "COROQ_TEST_THREADS";

fn number(name: &str) -> Option<usize> {
    std::env::var(name).ok().map(|v| v.trim().parse().expect("a number"))
}

fn named(name: &str) -> PathBuf {
    std::env::var_os(name).unwrap_or_else(|| panic!("{name}")).into()
}

fn engine() -> &'static crate::host::Host {
    let engine = crate::host::host().expect("a card that starts");
    let (vendor, device, name) = crate::host::made_adapter().expect("its name");
    println!("card\t{name} {vendor:04x}:{device:04x}, mesh shaders {}", engine.mesh_shaders());
    shader_replace::open().expect("the replacements");
    crate::raytracing::structures::queries();
    engine
}

fn kept<T, E>(make: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    let mut made = None;
    let left = blobs::offline(|| made.insert(make()).is_ok());
    if let (Some(_), Some(Err(why))) = (blobs::dir(), left) {
        println!("not kept\t{why}");
    }
    made.expect("tried")
}

fn say_kept() {
    let Some(dir) = blobs::dir() else { return };
    blobs::end();
    let counts = blobs::bench_counts();
    for (what, kinds) in [("from their blobs", counts.loaded), ("compiled", counts.compiled)] {
        let [compute, graphics, mesh] = kinds.map(|[n, us, longest]| format!("{n} in {} ms, longest {} ms", us / 1000, longest / 1000));
        println!("{what}\tcompute {compute}; graphics {graphics}; mesh {mesh}");
    }
    println!("blobs\t{} absent, {} damaged, in {}", counts.absent, counts.damaged, dir.display());
}

struct Turn {
    began: Instant,
    most: Duration,
    next: AtomicUsize,
}

impl Turn {
    fn new() -> Self {
        let most = Duration::from_secs(number(SECONDS).unwrap_or(100) as u64);
        Turn { began: Instant::now(), most, next: AtomicUsize::new(number(FIRST).unwrap_or(0)) }
    }

    fn over(&self) -> bool {
        self.began.elapsed() > self.most
    }

    fn shared(&self, one: impl Fn() + Sync) {
        std::thread::scope(|scope| (0..number(THREADS).unwrap_or(8)).for_each(|_| drop(scope.spawn(&one))));
    }
}

fn targets(pixel: &[u8]) -> D3D12_RT_FORMAT_ARRAY {
    const TARGET: u32 = 64;
    let mut targets = D3D12_RT_FORMAT_ARRAY::default();
    let container = Container::parse(pixel).expect("a container");
    let outputs = container.part(FourCC::OSG1).expect("its outputs").data;
    let word = |at: usize| u32::from_le_bytes(outputs[at..at + 4].try_into().expect("four bytes"));
    for element in 0..word(0) as usize {
        let [index, system, kind] = [8, 12, 16].map(|at| word(8 + 32 * element + at));
        if system == TARGET {
            targets.RTFormats[index as usize] = match kind {
                1 => DXGI_FORMAT_R32G32B32A32_UINT,
                2 => DXGI_FORMAT_R32G32B32A32_SINT,
                _ => DXGI_FORMAT_R32G32B32A32_FLOAT,
            };
            targets.NumRenderTargets = targets.NumRenderTargets.max(index + 1);
        }
    }
    targets
}

fn pipeline_of(shader: &Arc<Shader>, host: &Host) -> Result<ID3D12PipelineState, String> {
    let code = || shader.code(false, false).expect("its code").to_vec();
    let mut state = GraphicsState::default();
    state.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    let made = match shader.stage {
        "vertex" => {
            let vertex = HostShader { dxil: code(), ..shader.translated().expect("a translation").host.clone() };
            return host.pipeline(&vertex, &stub_ps()).map(|(_, pipeline)| pipeline);
        }
        "pixel" => {
            let pixel = HostShader { dxil: code(), ..stub_ps() };
            let vertex = OnceLock::from(Some(as_translated(stub_vs(&pixel)?)));
            let vertex = Arc::new(program("stub".to_owned(), "vertex", b"no console program", vertex));
            state.targets = targets(&pixel.dxil);
            HostPipeline::new(&[vertex, shader.clone()], Some(&state), false)
        }
        "mesh" => HostPipeline::new(&[shader.clone()], Some(&state), false),
        _ => HostPipeline::new(&[shader.clone()], None, false),
    };
    made.map(|made| made.pso.clone()).ok_or_else(why_refused)
}

#[test]
#[ignore = "has the driver of a card of this PC, named by COROQ_PREFERRED_PCI, compile the programs of COROQ_TEST_PROGRAMS"]
fn every_program_of_a_file_becomes_a_pipeline_of_the_driver_of_this_pc() {
    let file = File::open(named(PROGRAMS)).expect("the programs");
    let engine = engine();
    let bare = Host { device: engine.device.clone().into() };
    let turn = Turn::new();
    let first = turn.next.swap(0, Relaxed);
    let file = Mutex::new(BufReader::new(file));
    let [made, refused, untranslated, passed] = [const { AtomicUsize::new(0) }; 4];
    let next = || {
        let mut file = file.lock().expect("the programs");
        while turn.next.load(Relaxed) < first {
            next_container(&mut *file)?;
            turn.next.fetch_add(1, Relaxed);
        }
        let container = (!turn.over()).then(|| next_container(&mut *file)).flatten()?;
        turn.next.fetch_add(1, Relaxed);
        Some(container)
    };
    turn.shared(|| {
        while let Some(container) = next() {
            let stage = stage_of(&container).filter(|&stage| stage != "mesh" || engine.mesh_shaders());
            let Some(stage) = stage else {
                passed.fetch_add(1, Relaxed);
                continue;
            };
            let hash = short_hash(blake3::hash(&container));
            let shader = Arc::new(program(hash.clone(), stage, &container, OnceLock::new()));
            let at = Instant::now();
            let translated = shader.translated().is_some();
            let to_translate = at.elapsed().as_millis();
            if !translated {
                untranslated.fetch_add(1, Relaxed);
                println!("{hash}\t{stage}\tuntranslated\t{to_translate}\t0\t");
                continue;
            }
            println!("{hash}\t{stage}\tstarted");
            let at = Instant::now();
            let pipeline = pipeline_of(&shader, &bare);
            let to_compile = at.elapsed().as_millis();
            let count = if pipeline.is_ok() { &made } else { &refused };
            count.fetch_add(1, Relaxed);
            let (said, why) = pipeline.map_or_else(|why| ("refused", why), |_| ("made", String::new()));
            println!("{hash}\t{stage}\t{said}\t{to_translate}\t{to_compile}\t{why}");
        }
    });
    let lost = unsafe { engine.device.GetDeviceRemovedReason() };
    let [made, refused, untranslated, passed] = [made, refused, untranslated, passed].map(AtomicUsize::into_inner);
    println!(
        "total\t{made} made, {refused} refused, {untranslated} do not translate, {passed} passed over, in {} s; next {}",
        turn.began.elapsed().as_secs(),
        turn.next.into_inner()
    );
    assert_eq!(lost, Ok(()));
    assert_ne!(made, 0);
}

#[test]
#[ignore = "has the driver of a card of this PC, named by COROQ_PREFERRED_PCI, make the pipelines of the list COROQ_TEST_PIPELINES from the programs of COROQ_TEST_PROGRAMS"]
fn every_pipeline_of_a_list_is_made_by_the_driver_of_this_pc() {
    let list = manifest::read(&named(PIPELINES)).expect("a list").listed();
    let mut file = BufReader::new(File::open(named(PROGRAMS)).expect("the programs"));
    let programs: HashMap<String, Vec<u8>> = std::iter::from_fn(|| next_container(&mut file))
        .map(|container| (short_hash(blake3::hash(&container)), container))
        .collect();
    if let Some(folder) = std::env::var_os(CACHE) {
        blobs::use_pipeline_cache(folder.into());
    }
    let engine = engine();
    let turn = Turn::new();
    let last = number(LAST).unwrap_or(list.len());
    let [made, refused, missing] = [const { AtomicUsize::new(0) }; 3];
    turn.shared(|| {
        while !turn.over() {
            let at = turn.next.fetch_add(1, Relaxed);
            let Some(item) = list[..last.min(list.len())].get(at) else { return };
            let name: Vec<String> = item.shaders.iter().map(|(stage, hash)| format!("{stage} {hash}")).collect();
            let name = name.join(", ");
            let shaders: Option<Vec<Arc<Shader>>> =
                item.shaders.iter().map(|(stage, hash)| Some(containers::shader(stage, programs.get(hash)?))).collect();
            let Some(shaders) = shaders else {
                missing.fetch_add(1, Relaxed);
                println!("{at}\t{name}\tmissing\t0\t0\t");
                continue;
            };
            let translating = Instant::now();
            for shader in &shaders {
                let _ = shader.translated();
            }
            let to_translate = translating.elapsed().as_millis();
            println!("{at}\t{name}\tstarted");
            let making = Instant::now();
            let pipeline = kept(|| HostPipeline::with_replacements(&shaders, item.graphics().as_deref(), false));
            let to_make = making.elapsed().as_millis();
            let count = if pipeline.is_ok() { &made } else { &refused };
            count.fetch_add(1, Relaxed);
            let said = if pipeline.is_ok() { "made" } else { "refused" };
            let reason = pipeline.err().map_or_else(blobs::how, |refusal| refusal.map(why)).unwrap_or_default();
            println!("{at}\t{name}\t{said}\t{to_translate}\t{to_make}\t{reason}");
        }
    });
    say_kept();
    let lost = unsafe { engine.device.GetDeviceRemovedReason() };
    let [made, refused, missing] = [made, refused, missing].map(AtomicUsize::into_inner);
    println!(
        "total\t{made} made, {refused} refused, {missing} without their programs, of {}, in {} s; next {}",
        list.len(),
        turn.began.elapsed().as_secs(),
        turn.next.into_inner().min(list.len())
    );
    assert_eq!(lost, Ok(()));
    assert_ne!(made, 0);
}
