// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D12::*;

use super::*;
use crate::pipeline::driver_cache::places::tests::reads_right;
use crate::pipeline::driver_cache::places::{BYTES_THAT_VARY, OWN_ORDER, PROGRAM, blob_of, same_program, signature};
use crate::pipeline::make::{DEMAND_WORKER, retry};
use crate::pipeline::{blobs, pressure, sampler_order};
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const FOLDER: &str = "COROQ_TEST_MARKS";
const CASE: &str = "COROQ_TEST_MARKS_CASE";
const SWITCH: &str = "COROQ_SAMPLER_PLACES";
const AHEAD: &str = "COROQ_STATIC_SAMPLER_AHEAD";
const ROOM: usize = 1 << 20;
const PLAIN: &[u8] = include_bytes!("../../../host/card_as/programs/plain.dxil");
const SAMPLED: &[u8] = include_bytes!("../../../host/card_as/programs/sampled.dxil");

struct Program {
    code: &'static [u8],
    signature: Vec<u8>,
    root: ID3D12RootSignature,
}

impl Program {
    fn of(code: &'static [u8], signature: Vec<u8>) -> Program {
        let device = &crate::host::host().expect("a device").device;
        let root = unsafe { device.CreateRootSignature(0, &signature) }.expect("a root signature");
        Program { code, signature, root }
    }

    fn reading(own: u32) -> Program {
        Program::of(PROGRAM, signature(own).expect("a root signature"))
    }

    fn reading_one(own: u32) -> Program {
        Program::of(SAMPLED, signature(own).expect("a root signature"))
    }

    fn plain() -> Program {
        let written = D3D12_ROOT_PARAMETER1 {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
            Anonymous: D3D12_ROOT_PARAMETER1_0 { Descriptor: D3D12_ROOT_DESCRIPTOR1::default() },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        Program::of(PLAIN, sampler_order::serialize(&[written], &[]).expect("a root signature"))
    }

    fn name(&self) -> String {
        blobs::name("compute", &self.signature, &[self.code], "")
    }

    fn create(&self, cached: Option<&[u8]>) -> windows::core::Result<ID3D12PipelineState> {
        let cached = cached.map_or_else(Default::default, |blob| D3D12_CACHED_PIPELINE_STATE {
            pCachedBlob: blob.as_ptr().cast(),
            CachedBlobSizeInBytes: blob.len(),
        });
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&self.root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: self.code.as_ptr().cast(), BytecodeLength: self.code.len() },
            CachedPSO: cached,
            ..Default::default()
        };
        unsafe { crate::host::host().expect("a device").device.CreateComputePipelineState(&desc) }
    }

    fn made(&self) -> String {
        let name = self.name();
        blobs::pipeline(&name, "compute", |cached| self.create(cached)).expect("a pipeline");
        let how = blobs::how().expect("how it was made");
        while blobs::COUNTS.queue.load(Relaxed) != 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        how
    }

    fn kept(&self) -> (Vec<u8>, Option<u64>) {
        let blobs::Found::Blob(stored) = blobs::read(&self.name()) else { panic!("not kept") };
        let (blob, start) = split(&stored);
        (blob.to_vec(), start)
    }

    fn keep(&self, stored: &[u8]) {
        blobs::write(&self.name(), stored, true).expect("kept");
    }
}

fn looked_at() -> Counts {
    SAMPLE.lock().expect("a sample").counts()
}

fn from_blob(how: &str) -> bool {
    how.starts_with("from its blob")
}

fn made_again(how: &str) -> bool {
    how.starts_with("compiled") && how.contains(ELSEWHERE)
}

fn one_start() {
    let today = places::today();
    let [reading, plain] = [Program::reading(1), Program::plain()];
    assert!([&reading, &plain].iter().all(|program| program.made().starts_with("compiled (no blob)")));
    println!("a blob of {} bytes, one without samplers of {}", reading.kept().0.len(), plain.kept().0.len());
    assert!(today.is_some() && reading.kept().1 == today);
    assert_eq!(plain.kept().1, None, "no static sampler, no mark");
    assert!([&reading, &plain].iter().all(|program| from_blob(&program.made())));

    let blob = reading.kept().0;
    reading.keep(&with_mark(&blob, today.expect("a start") ^ 1));
    let how = reading.made();
    assert!(made_again(&how), "one of another start: {how}");
    assert_eq!(reading.kept(), (blob.clone(), today), "the same program, with this start's mark");
    assert!(from_blob(&reading.made()), "once");

    let taken = reading.create(Some(&with_mark(&blob, 7)));
    println!("a blob with a mark after it, as a version that knows none gives it: {:?}", taken.as_ref().map(|_| ()));
    assert_eq!(places::before(), Before::NotAsked);
}

fn older_ones_fit(looks: u32, found: Before) {
    let program = Program::reading(2);
    program.made();
    let blob = program.kept().0;
    program.keep(&blob);
    let hows: Vec<String> = (0..looks).map(|_| program.made()).collect();
    assert!(hows.iter().all(|how| from_blob(how)), "{hows:?}");
    assert_eq!((places::before(), program.kept()), (found, (blob, None)), "used as they are");
}

fn older_ones_read_others() {
    let plain = Program::plain();
    let without = |looks| (0..looks).all(|_| from_blob(&plain.made()));
    plain.made();
    assert!(without(3) && looked_at() == [[0; 3]; 2], "nothing to tell apart yet");
    for own in 0..ENOUGH_APART {
        assert_eq!(places::before(), Before::NotAsked);
        let program = Program::reading(10 + own);
        program.made();
        let blob = program.kept().0;
        program.keep(&blob.iter().map(|byte| byte ^ 0x10).collect::<Vec<_>>());
        assert!(made_again(&program.made()), "not what the driver makes of it now");
        assert_eq!(program.kept(), (blob, places::today()));
        assert!(own > 0 || without(ENOUGH_WITHOUT + 3));
        assert_eq!(looked_at(), [[0, own as u8 + 1, 0], [ENOUGH_WITHOUT as u8, 0, 0]]);
    }
    assert_eq!(places::before(), Before::Elsewhere);
    made_again_once_and_marked(&Program::reading(5));
    assert!(from_blob(&plain.made()), "one without static samplers stays");
}

fn only_workers_at_leisure_look() {
    let program = Program::reading(3);
    program.made();
    let blob = program.kept().0;
    program.keep(&blob);
    let looks = |alike: u8| {
        assert!(from_blob(&program.made()));
        assert_eq!(looked_at(), [[alike, 0, 0], [0; 3]]);
    };
    looks(0);
    blobs::on_compiler_thread();
    looks(1);
    DEMAND_WORKER.set(true);
    looks(1);
    DEMAND_WORKER.set(false);
    looks(2);

    pressure::room_for(Some(1));
    assert!(retry::slot_to_spare("the last one").is_none() && !pressure::deferred());
    pressure::room_for(Some(ROOM));

    let failing = |cached: Option<&[u8]>| {
        if cached.is_some() { program.create(cached) } else { Err(E_FAIL.into()) }
    };
    blobs::pipeline(&program.name(), "compute", failing).expect("from its blob");
    looks(2);
}

fn of_an_earlier_version_on_the_card(owns: u32) {
    let large: Vec<_> = (owns..owns + 4).map(|own| (own, Program::reading(own))).collect();
    let small: Vec<_> = (owns + 4..owns + 12).map(Program::reading_one).collect();
    let plain = Program::plain();
    let every: Vec<_> = large.iter().map(|(_, program)| program).chain(&small).chain([&plain]).collect();
    println!("\nmade by {:x}", crate::host::made_vendor().unwrap_or(0));
    if places::today().is_none() {
        assert!(every.iter().all(|program| program.made().starts_with("compiled (no blob)")));
        return assert!(every.iter().all(|program| program.kept().1.is_none()));
    }
    let read = || {
        let one = |(own, program): &(u32, Program)| {
            if reads_right(*own, &program.kept().0) { "right" } else { "others" }
        };
        println!("the large ones kept read\t{}", large.iter().map(one).collect::<Vec<_>>().join(" "));
    };
    read();
    for program in &every {
        let kept = program.kept().0;
        let compiled = || blob_of(&program.create(None).ok()?).ok();
        let now = compiled().expect("compiled");
        let apart = kept.iter().zip(&now).filter(|(kept, now)| kept != now).count();
        println!("{} bytes and {}, {apart} apart\t{:?}", kept.len(), now.len(), compared(&kept, compiled));
    }
    let again = |programs: &[&Program]| programs.iter().filter(|program| made_again(&program.made())).count();
    let (first, last) = every[..every.len() - 1].split_at(8);
    let mut found = 0;
    for _ in 0..MOST {
        if places::before() == Before::NotAsked {
            found += again(first);
            plain.made();
        }
    }
    let after = again(last);
    println!("said to be {:?}: {found} made again before that, {after} after it", places::before());
    read();
    assert!(every.iter().all(|program| from_blob(&program.made())));
}

fn made_again_once_and_marked(program: &Program) {
    program.made();
    let blob = program.kept().0;
    program.keep(&blob);
    assert!(made_again(&program.made()), "an older one");
    assert_eq!(program.kept(), (blob, places::today()));
    assert!(from_blob(&program.made()));
}

#[test]
fn programs_are_kept_with_the_start_they_were_made_in() {
    const NAME: &str = "programs_are_kept_with_the_start_they_were_made_in";
    if is_the_child() {
        let folder = PathBuf::from(std::env::var_os(FOLDER).expect("a folder"));
        crate::pipeline::use_pipeline_cache(folder);
        crate::host::install_warp();
        crate::host::host().expect("a device");
        println!("\nbefore: {:?}", places::before());
        let case = std::env::var(CASE).expect("a case");
        pressure::room_for(Some(ROOM));
        if case != "at leisure" {
            blobs::on_compiler_thread();
        }
        match case.as_str() {
            "one start" => one_start(),
            "at leisure" => only_workers_at_leisure_look(),
            "some older ones fit" => older_ones_fit(ENOUGH_ALIKE - 5, Before::NotAsked),
            "and some more" => older_ones_fit(5, Before::Fits),
            "older ones read others" => older_ones_read_others(),
            "after them" => made_again_once_and_marked(&Program::reading(6)),
            "nothing" => {}
            case => panic!("{case}"),
        }
        blobs::flush_packs(Duration::from_secs(10));
        return;
    }
    let root = std::env::temp_dir().join(format!("coroq-marks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let run = |folder: &str, case: &str| {
        let said = ran(NAME, true, &root.join(folder), &[(CASE, case)]);
        said.lines().find_map(|line| line.strip_prefix("before: ")).expect("before").to_owned()
    };
    let first = run("a", "one start");
    assert_eq!(first, "NotAsked");
    assert_eq!(run("a", "some older ones fit"), "NotAsked");
    assert_eq!(run("a", "and some more"), "NotAsked", "a sample goes on from one start to the next");
    assert_eq!(run("a", "nothing"), "Fits", "found once");

    assert_eq!(run("b", "older ones read others"), "NotAsked");
    assert_eq!(run("b", "after them"), "Elsewhere");

    run("c", "at leisure");
    let _ = std::fs::remove_dir_all(&root);
}

fn ran(name: &str, warp: bool, folder: &Path, set: &[(&str, &str)]) -> String {
    std::fs::create_dir_all(folder).expect("a folder");
    let mut process = a_process_for(module_path!(), name, warp);
    let run = process.env_remove(AHEAD).env(FOLDER, folder).envs(set.iter().copied()).output().expect("a process");
    let said = [run.stdout, run.stderr].map(|said| String::from_utf8_lossy(&said).into_owned()).concat();
    println!("--- {set:?}\n{said}");
    assert!(run.status.success() && said.contains("1 passed"), "{set:?}\n{said}");
    said
}

#[test]
#[ignore = "asks the PC's own card for a few seconds, run alone with --ignored --nocapture"]
fn what_an_earlier_version_kept_elsewhere_is_found_on_the_card() {
    const NAME: &str = "what_an_earlier_version_kept_elsewhere_is_found_on_the_card";
    if is_the_child() {
        crate::pipeline::use_pipeline_cache(std::env::var_os(FOLDER).expect("a folder").into());
        crate::host::host().expect("a device");
        pressure::room_for(Some(ROOM));
        blobs::on_compiler_thread();
        of_an_earlier_version_on_the_card(std::env::var(CASE).expect("a case").parse().expect("a number"));
        blobs::flush_packs(Duration::from_secs(10));
        return;
    }
    let root = std::env::temp_dir().join(format!("coroq-marks-card-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let owns = OWN_ORDER | (std::process::id() & 0x7FFF) << 9;
    let [here, elsewhere] = [("here", owns, "0"), ("elsewhere", owns + 0x100, "3")].map(|(folder, owns, ahead)| {
        let (folder, owns) = (root.join(folder), owns.to_string());
        ran(NAME, false, &folder, &[(CASE, &owns), (SWITCH, "0"), (AHEAD, ahead)]);
        ran(NAME, false, &folder, &[(CASE, &owns)])
    });
    let _ = std::fs::remove_dir_all(&root);
    if here.contains("made by 10de") {
        assert!(here.contains("said to be Fits: 0 made again before that, 0 after it"));
        assert!(elsewhere.contains("said to be Elsewhere: 8 made again before that, 4 after it"));
    }
}

#[test]
fn a_mark_is_read_back_and_what_comes_before_it_is_the_blob() {
    let blob = [3; 100];
    let stored = with_mark(&blob, 0x0123_4567_89AB_CDEF);
    assert_eq!(split(&stored), (&blob[..], Some(0x0123_4567_89AB_CDEF)));
    assert_eq!(super::blob(&stored), &blob[..]);
    for unmarked in [&blob[..], &blob[..3], &[]] {
        assert_eq!(split(unmarked), (unmarked, None));
    }
}

#[test]
fn a_program_is_apart_only_where_the_driver_repeats_itself() {
    let told = |answers: &[Option<&'static [u8]>]| {
        let next = std::cell::Cell::new(0);
        let one = compared(b"kept", || {
            let answer = answers[next.replace(next.get() + 1)];
            answer.map(<[u8]>::to_vec)
        });
        (one, next.get())
    };
    assert_eq!(told(&[Some(b"kept")]), (Some(Compared::Alike), 1));
    assert_eq!(told(&[Some(b"other"), Some(b"other")]), (Some(Compared::Apart), 2));
    assert_eq!(told(&[Some(b"other"), Some(b"another")]), (Some(Compared::Unsure), 2));
    assert_eq!(told(&[Some(b"other"), Some(b"kept")]), (Some(Compared::Unsure), 2));
    assert_eq!(told(&[Some(b"other"), None]), (Some(Compared::Unsure), 2));
    assert_eq!(told(&[None]), (None, 1));
}

#[test]
fn the_few_bytes_the_driver_writes_anew_each_time_are_no_difference() {
    let kept = vec![5; 1000];
    let with = |bytes: usize| [vec![6; bytes], vec![5; 1000 - bytes]].concat();
    assert!([0, 16, 24, BYTES_THAT_VARY].iter().all(|&bytes| same_program(&kept, &with(bytes))));
    assert!(!same_program(&kept, &with(BYTES_THAT_VARY + 1)) && !same_program(&kept, &kept[1..]));

    let calls = std::cell::Cell::new(0);
    let now = || {
        calls.set(calls.get() + 1);
        Some(with(24 * (calls.get() % 2)))
    };
    assert_eq!((compared(&kept, now), calls.replace(0)), (Some(Compared::Alike), 1));
    assert_eq!((compared(&[7; 1000], now), calls.get()), (Some(Compared::Apart), 2));
}

#[test]
fn a_sample_condemns_the_older_ones_only_on_sure_ground() {
    let sample = |with: [u8; 3], without: [u8; 3]| Sample::of([with, without]).says();
    assert_eq!(sample([0; 3], [0; 3]), Before::NotAsked);
    assert_eq!(sample([47, 0, 0], [0; 3]), Before::NotAsked);
    assert_eq!(sample([48, 0, 0], [0; 3]), Before::Fits);
    assert_eq!(sample([48, 1, 0], [0; 3]), Before::NotAsked);
    assert_eq!(sample([0, 6, 0], [47, 0, 0]), Before::NotAsked, "whether the driver repeats itself is not known yet");
    assert_eq!(sample([0, 6, 0], [48, 0, 0]), Before::Elsewhere);
    assert_eq!(sample([42, 6, 9], [48, 0, 9]), Before::Elsewhere, "some of another start");
    assert_eq!(sample([43, 6, 0], [48, 0, 0]), Before::NotAsked);
    assert_eq!(sample([0, 5, 0], [48, 0, 0]), Before::NotAsked);
    assert_eq!(sample([0, 90, 0], [47, 1, 0]), Before::Fits, "the driver gives others at each start");
    assert_eq!(sample([90, 5, 0], [10, 0, 0]), Before::NotAsked);
    assert_eq!(sample([90, 5, 1], [10, 0, 0]), Before::Fits, "too few to tell");
    assert_eq!(sample([0, 0, 96], [0; 3]), Before::Fits, "the driver does not repeat itself");
    assert_eq!(sample([0, 96, 0], [47, 0, 95]), Before::NotAsked);
    assert_eq!(sample([0, 96, 0], [47, 0, 96]), Before::Fits);
}

#[test]
fn a_sample_asks_no_more_than_it_needs() {
    let wants = |with: [u8; 3], without: [u8; 3]| {
        let sample = Sample::of([with, without]);
        assert_eq!(Sample::of(sample.counts()), sample);
        [true, false].map(|samplers| sample.wants(samplers))
    };
    assert_eq!(wants([0; 3], [0; 3]), [true, false], "the ones without are only looked at beside one apart");
    assert_eq!(wants([20, 1, 0], [47, 0, 9]), [true, true]);
    assert_eq!(wants([20, 1, 0], [48, 0, 9]), [true, false]);
    assert_eq!(wants([90, 5, 1], [0; 3]), [false, true]);
    let one = Sample::of([[0; 3]; 2]).and(true, Compared::Apart).and(false, Compared::Unsure);
    assert_eq!(one.counts(), [[0, 1, 0], [0, 0, 1]]);
}
