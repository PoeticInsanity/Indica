// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::sync::{Arc, Mutex, OnceLock};

use coroq_shader::{HwStage, ResourceType, RootType};
use coroq_shader::emit::{HostShader, Vendor, key};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

use super::super::container_bytes::ContainerBytes;
use super::super::containers::short_hash;
use super::super::host::{GraphicsState, HostPipeline, Refusal, take_refusal};
use super::super::shader_code::Slot;
use super::super::shader_code::lists;
use super::super::{Shader, Translated, amd, amd_arch, intel, shader_replace, translator, untranslated_error};
use crate::host::card_as::sheet;
use crate::host::card_as::tests::{has_doubles, has_typed_atomics, is_the_child, missing, of_each_card, that_are};
use crate::host::vendor_profile;
use crate::submission::descriptor::host::{title_end, view_heap_size};

pub(super) const PROGRAMS: &str = "COROQ_TEST_PROGRAMS";

pub(super) fn as_translated(host: HostShader) -> Translated {
    Translated {
        host,
        used: Vec::new(),
        stores: false,
        stores_by_address: false,
        stores_images: false,
        threads: None,
        replaced: false,
        code: Slot::InPlace(None),
    }
    .sealed()
}

fn translated(of: HwStage, code: &[u8]) -> Translated {
    as_translated(HostShader {
        stage: of,
        dxil: code.to_vec(),
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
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
    })
}

pub(super) fn program(hash: String, stage: &'static str, container: &[u8], translated: OnceLock<Option<Translated>>) -> Shader {
    Shader {
        stage,
        hash,
        container: ContainerBytes::copy(container),
        prune: None,
        fp16: 0,
        fixed_rows: false,
        effects: Some(0),
        carries: OnceLock::from(0),
        translated,
        original: OnceLock::new(),
        quad: OnceLock::new(),
        lean: Default::default(),
    }
}

fn shader(name: &str, stage: &'static str, of: HwStage, code: &[u8]) -> Arc<Shader> {
    Arc::new(program(name.to_owned(), stage, b"no console program", OnceLock::from(Some(translated(of, code)))))
}

pub(super) fn next_container(file: &mut impl Read) -> Option<Vec<u8>> {
    let mut whole = vec![0; 28];
    file.read_exact(&mut whole).ok()?;
    assert_eq!(&whole[..4], b"DXBC");
    let size = u32::from_le_bytes(whole[24..].try_into().expect("four bytes"));
    whole.resize(size as usize, 0);
    file.read_exact(&mut whole[28..]).expect("a whole container");
    Some(whole)
}

pub(super) fn why(refusal: Refusal) -> String {
    match refusal {
        Refusal::Unsupported(why) => why.to_owned(),
        Refusal::Host { what, error, .. } => format!("{what}, {:#010x}", error.code().0),
        Refusal::NoDevice => "no device".to_owned(),
        Refusal::Translation { form, .. } => form.to_owned(),
    }
}

pub(super) fn why_refused() -> String {
    why(take_refusal().expect("a reason"))
}

fn refusal(first: &Arc<Shader>, pixel: &Arc<Shader>, state: &GraphicsState) -> Option<String> {
    let made = HostPipeline::new(&[first.clone(), pixel.clone()], Some(state), false);
    made.is_none().then(why_refused)
}

pub(super) fn stage_of(container: &[u8]) -> Option<&'static str> {
    Some(match key::translation_stage(container)? {
        HwStage::Vs => "vertex",
        HwStage::Ms => "mesh",
        HwStage::Ps => "pixel",
        HwStage::Cs => "compute",
        _ => return None,
    })
}

#[test]
fn a_card_refuses_the_pipelines_that_ask_for_what_it_lacks_and_makes_the_others() {
    if !is_the_child() {
        let name = "a_card_refuses_the_pipelines_that_ask_for_what_it_lacks_and_makes_the_others";
        for (sheet, said) in of_each_card(module_path!(), name) {
            println!("{}: {}", sheet.word, said.lines().filter_map(|line| line.strip_prefix("card| ")).collect::<String>());
        }
        return;
    }
    unsafe { std::env::set_var("COROQ_COMPILE_COMMIT_GUARD", "0") };
    crate::host::install_warp_or_say_why();
    let Some(host) = crate::host::made() else { return };
    let mut options = (D3D12_FEATURE_DATA_D3D12_OPTIONS::default(), D3D12_FEATURE_DATA_D3D12_OPTIONS3::default());
    unsafe {
        let (first, third) = (&raw mut options.0, &raw mut options.1);
        host.device
            .CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS, first.cast(), size_of_val(&options.0) as u32)
            .and_then(|()| {
                host.device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS3, third.cast(), size_of_val(&options.1) as u32)
            })
            .expect("what the card has");
    }
    let [vertex, mesh] = [
        shader("vertex", "vertex", HwStage::Vs, include_bytes!("../../host/card_as/programs/vertex.dxil")),
        shader("mesh", "mesh", HwStage::Ms, include_bytes!("../../host/card_as/programs/mesh.dxil")),
    ];
    let [plain, weights, stencil] = [
        shader("plain", "pixel", HwStage::Ps, include_bytes!("../../host/card_as/programs/pixel.dxil")),
        shader("weights", "pixel", HwStage::Ps, include_bytes!("../../host/card_as/programs/barycentrics.dxil")),
        shader("stencil", "pixel", HwStage::Ps, include_bytes!("../../host/card_as/programs/stencil.dxil")),
    ];
    let mut state = GraphicsState::default();
    state.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    state.targets.NumRenderTargets = 1;
    state.targets.RTFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    let by_direct3d = "graphics pipeline, 0x80070057";
    let by_us = "the host GPU has no mesh shaders (or no shader model 6.6)";
    let mut said = Vec::new();
    for (what, first, pixel, has, why) in [
        ("vertices", &vertex, &plain, true, ""),
        ("barycentrics", &vertex, &weights, options.1.BarycentricsSupported.as_bool(), by_direct3d),
        ("stencil values", &vertex, &stencil, options.0.PSSpecifiedStencilRefSupported.as_bool(), by_direct3d),
        ("meshes", &mesh, &plain, host.mesh_shaders(), by_us),
    ] {
        let refusal = refusal(first, pixel, &state);
        assert_eq!(refusal.as_deref(), (!has).then_some(why), "{what}");
        said.push(format!("{what} {}", refusal.map_or("made".to_owned(), |why| format!("refused ({why})"))));
    }
    assert_eq!(unsafe { host.device.GetDeviceRemovedReason() }, Ok(()));
    println!("\ncard| {}", said.join(", "));
}

fn traces(rays: i32) -> bool {
    rays >= D3D12_RAYTRACING_TIER_1_1.0
}

pub(super) fn translate_for_the_card_asked_for() {
    let asked = sheet().expect("COROQ_CARD_AS");
    let [least, most] = asked.offer.waves;
    vendor_profile::settle((asked.vendor, asked.device));
    crate::raytracing::structures::queries();
    translator::set_host_max_wave(most);
    amd::set_wave_lanes(least, most);
    translator::set_host_doubles(has_doubles(asked));
    translator::set_host_vendor(Vendor::from_pci(asked.vendor));
    amd::configure(asked.vendor, asked.device);
    intel::configure(asked.vendor, has_typed_atomics(asked));
    translator::set_host_native_half(asked.vendor == vendor_profile::AMD);
    translator::set_host_zeros_ordered(asked.vendor == vendor_profile::NVIDIA);
    translator::set_host_queries(traces(asked.offer.ray_tracing));
    let views = view_heap_size();
    translator::set_view_heap_limit(views - 1);
    translator::set_view_title_limit(title_end(views));
    shader_replace::open().expect("the replacements");
}

fn each_program_of_the_file(each: impl Fn(&'static str, &Shader) + Sync) -> u64 {
    let file = File::open(std::env::var_os(PROGRAMS).expect("COROQ_TEST_PROGRAMS")).expect("the programs");
    let file = Mutex::new(BufReader::new(file));
    let others = Mutex::new(0u64);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2));
    let one = || loop {
        let Some(container) = next_container(&mut *file.lock().expect("the programs")) else { return };
        let Some(stage) = stage_of(&container) else {
            *others.lock().expect("the others") += 1;
            continue;
        };
        each(stage, &program(short_hash(blake3::hash(&container)), stage, &container, OnceLock::new()));
    };
    std::thread::scope(|scope| (0..threads).for_each(|_| drop(scope.spawn(one))));
    others.into_inner().expect("the others")
}

#[test]
#[ignore = "translates the console programs of the file named by COROQ_TEST_PROGRAMS, one container after the other"]
fn every_program_of_a_file_runs_on_the_card_asked_for_and_its_like_or_is_named() {
    let asked = sheet().expect("COROQ_CARD_AS");
    assert!(crate::host::without_device());
    let arch = |device| (asked.vendor == vendor_profile::AMD).then(|| amd_arch(device));
    let cards = that_are(|card| {
        (card.vendor, card.offer.waves, has_doubles(card), has_typed_atomics(card))
            == (asked.vendor, asked.offer.waves, has_doubles(asked), has_typed_atomics(asked))
            && arch(card.device) == arch(asked.device)
            && traces(card.offer.ray_tracing) == traces(asked.offer.ray_tracing)
    });
    translate_for_the_card_asked_for();
    let counts = Mutex::new(vec![[0u64; 3]; cards.len()]);
    let others = each_program_of_the_file(|stage, shader| {
        let code = shader.code(false, false);
        for (at, &card) in cards.iter().enumerate() {
            let (count, why) = match &code {
                None => (2, untranslated_error(&shader.hash, "translation").unwrap_or_default()),
                Some(code) => match missing(card, code) {
                    Some(why) => (1, why),
                    None => (0, String::new()),
                },
            };
            counts.lock().expect("counts")[at][count] += 1;
            if count > 0 {
                println!("{}\t{}\t{stage}\t{}\t{why}", card.word, shader.hash, ["", "refused", "untranslated"][count]);
            }
        }
    });
    for (card, [run, refused, untranslated]) in cards.iter().zip(counts.into_inner().expect("counts")) {
        println!(
            "{}\ttotal\t{run} run, {refused} refused, {untranslated} do not translate, {others} of stages the layer has not",
            card.word
        );
        assert_ne!(run, 0);
    }
}

#[test]
#[ignore = "translates the console programs of the file named by COROQ_TEST_PROGRAMS and writes the entries each reads through \
            its lists in the file named by COROQ_TEST_LIST_READS"]
fn what_every_program_of_a_file_reads_through_its_lists() {
    assert!(crate::host::without_device());
    translate_for_the_card_asked_for();
    let out = std::env::var_os("COROQ_TEST_LIST_READS").expect("COROQ_TEST_LIST_READS");
    let out = Mutex::new(std::io::BufWriter::new(File::create(out).expect("the file of what is read")));
    each_program_of_the_file(|stage, shader| {
        let code = shader.code(false, false);
        let Some((t, code)) = super::super::host::translation(shader, false, false).zip(code) else { return };
        let began = std::time::Instant::now();
        let reads = lists::read(&t.host, &code);
        let us = began.elapsed().as_nanos() as f64 / 1000.0;
        let reads = reads.map(|reads| reads.entries());
        let line = format!("{}|{stage}|{}|{}|{us:.1}|{reads:?}", shader.hash, t.replaced, code.len());
        writeln!(out.lock().expect("the file"), "{line}").expect("a line");
    });
}

#[test]
#[ignore = "translates the console programs of the file named by COROQ_TEST_PROGRAMS, all of which count the rays of each \
            material, and looks for their counters among what they write"]
fn the_rays_of_a_material_are_counted_in_a_buffer_of_the_table_looked_at() {
    assert!(crate::host::without_device());
    translate_for_the_card_asked_for();
    let of_no_stage = each_program_of_the_file(|_, shader| {
        let hash = &shader.hash;
        let t = shader.translated().unwrap_or_else(|| panic!("{hash} does not translate"));
        assert!(t.replaced, "{hash} is left to its translation");
        let counters = crate::submission::draw::ray_counters_for_test(hash, &t.host);
        let counters = counters.unwrap_or_else(|| panic!("{hash} has no counters: {:?}", t.host.user_data));
        for &entry in counters.entries {
            let looked_at = (ResourceType::Uav, RootType::Table, counters.slot, 8 * entry);
            let writes = t.used.iter().any(|u| (u.kind, u.root, u.slot, u.table_offset_dwords) == looked_at);
            assert!(writes, "{hash} does not write to entry {entry} of its table {}: {:?}", counters.slot, t.used);
        }
        println!("{hash}\t{counters:?}");
    });
    assert_eq!(of_no_stage, 0);
}
