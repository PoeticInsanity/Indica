// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::BufReader;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use coroq_shader::HwStage;
use coroq_shader::emit::emulated::drawable::{self, Written};
use coroq_shader::emit::key;

use super::title::{PROGRAMS, slice_asked_for};
use super::*;

fn of_the_title(stage: &'static str, container: &[u8]) -> Arc<Shader> {
    Arc::new(Shader {
        stage,
        hash: crate::pipeline::containers::short_hash(blake3::hash(container)),
        container: ContainerBytes::copy(container),
        prune: None,
        fp16: 0,
        fixed_rows: false,
        effects: Some(0),
        carries: OnceLock::from(0),
        translated: OnceLock::new(),
        original: OnceLock::new(),
        quad: OnceLock::new(),
        lean: Default::default(),
    })
}

fn before_pixels(container: &[u8], g: &mut GraphicsState) -> Result<Arc<Shader>, String> {
    let pixel = drawable::pixel(container, false)?;
    for &(row, written) in &pixel.targets {
        g.targets.NumRenderTargets = g.targets.NumRenderTargets.max(row + 1);
        g.targets.RTFormats[row as usize] = match written {
            Written::Floats => DXGI_FORMAT_R16G16B16A16_FLOAT,
            Written::Words => DXGI_FORMAT_R32G32B32A32_UINT,
            Written::Numbers => DXGI_FORMAT_R32G32B32A32_SINT,
        };
    }
    Ok(shader("vertex", "ahead".to_owned(), drawable::ahead_of(&pixel, &pixel, 0, true)?.vertex))
}

struct Tried {
    lacks: Lacks,
    form: Form,
    shaders: Vec<Arc<Shader>>,
    g: GraphicsState,
}

fn tried(container: &[u8]) -> Result<Option<Tried>, String> {
    let mut g = GraphicsState::default();
    g.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    g.samples = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
    g.depth_format = DXGI_FORMAT_D32_FLOAT_S8X24_UINT;
    g.depth.DepthEnable = true.into();
    g.depth.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
    g.depth.DepthFunc = D3D12_COMPARISON_FUNC_GREATER_EQUAL;
    Ok(Some(match key::translation_stage(container) {
        Some(HwStage::Ms) => Tried {
            lacks: Lacks { meshes: true, weights: false },
            form: Form::Corner,
            shaders: vec![of_the_title("mesh", container)],
            g,
        },
        Some(HwStage::Ps) => {
            let ps = of_the_title("pixel", container);
            if !code_of(&ps, forms::reads_barycentrics) {
                return Ok(None);
            }
            let first = before_pixels(container, &mut g)?;
            Tried { lacks: Lacks { meshes: false, weights: true }, form: Form::Weights, shaders: vec![first, ps], g }
        }
        _ => return Ok(None),
    }))
}

fn timed(make: impl FnOnce() -> Created) -> Result<Duration, String> {
    let started = Instant::now();
    match make() {
        Ok(made) => {
            let took = started.elapsed();
            drop(made);
            Ok(took)
        }
        Err(Some(Refusal::Host { what, error, debug })) => Err(format!("{what}: {error}, {}", debug.unwrap_or_default())),
        Err(Some(Refusal::Unsupported(why))) => Err(why.to_owned()),
        Err(Some(Refusal::Translation { form, error, .. })) => Err(format!("no {form}: {}", error.unwrap_or_default())),
        Err(_) => Err("no device".to_owned()),
    }
}

impl Tried {
    fn both(self) -> [Result<Duration, String>; 2] {
        let Tried { lacks, form, shaders, g } = self;
        let last = shaders.last().expect("a program");
        code_of(last, |_| true);
        let key = (last.hash.clone(), last.effects, form);
        made_as(last, form);
        let both = [
            timed(|| HostPipeline::of_stages(&shaders, Some(&g), false)),
            timed(|| pipeline_without(lacks, &shaders, &g, false).expect("a form of its own")),
        ];
        if let Some(made) = lock(&MADE).as_mut() {
            made.remove(&key);
        }
        both
    }
}

#[derive(Default)]
struct Sums {
    made: usize,
    refused: usize,
    refused_natively: usize,
    time: [Duration; 2],
    longest: [Duration; 2],
}

#[test]
#[ignore = "has a driver of this PC make pipelines of the programs of the file named by COROQ_TEST_PROGRAMS, and of their forms"]
fn a_driver_makes_every_form_of_a_file_it_makes_the_program_of() {
    let file = File::open(std::env::var_os(PROGRAMS).expect(PROGRAMS)).expect("the programs");
    install_the_card();
    println!("made by {}", crate::host::adapter_name().expect("a card"));
    let programs = Mutex::new(title::Programs { file: BufReader::new(file), next: 0, slice: slice_asked_for() });
    let sums = Mutex::new(Sums::default());
    let one = || loop {
        let Some(container) = programs.lock().expect("the programs").next() else { return };
        let name = crate::pipeline::containers::short_hash(blake3::hash(&container));
        let said = match tried(&container) {
            Ok(None) => continue,
            Ok(Some(tried)) => tried.both(),
            Err(why) => [Err(why.clone()), Err(why)],
        };
        let mut sums = sums.lock().expect("sums");
        match said {
            [Ok(own), Ok(form)] => {
                sums.made += 1;
                for (n, took) in [own, form].into_iter().enumerate() {
                    sums.time[n] += took;
                    sums.longest[n] = sums.longest[n].max(took);
                }
                println!("{name}\tmade\t{:.1}\t{:.1}", own.as_secs_f64() * 1e3, form.as_secs_f64() * 1e3);
            }
            [Err(why), other] => {
                sums.refused_natively += 1;
                println!("{name}\tREFUSED NATIVELY\t{}\t{other:?}", why.replace('\n', " | "));
            }
            [Ok(_), Err(why)] => {
                sums.refused += 1;
                println!("{name}\tREFUSED\t{}", why.replace('\n', " | "));
            }
        }
    };
    let threads = std::env::var("COROQ_TEST_THREADS").map_or(4, |n| n.parse().expect("a number of threads"));
    std::thread::scope(|scope| (0..threads).for_each(|_| drop(scope.spawn(one))));
    let Sums { made, refused, refused_natively, time, longest } = sums.into_inner().expect("sums");
    println!(
        "{made} made both ways, {refused} refused by the form alone, {refused_natively} refused as they are; \
         {:.1} s for the programs, {:.1} s for their forms; the longest {:.0} ms and {:.0} ms",
        time[0].as_secs_f64(),
        time[1].as_secs_f64(),
        longest[0].as_secs_f64() * 1e3,
        longest[1].as_secs_f64() * 1e3
    );
    assert_ne!(made, 0);
    assert_eq!(refused, 0);
}
