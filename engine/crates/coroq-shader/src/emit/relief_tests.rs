// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::bitcode::{Attr, Module, Term, interp};
use super::super::by_hash::with_relief;
use super::super::exact_check::{self, Verdict};
use super::super::shader::Shader;
use super::super::{HostShader, USER_RELIEF_STEPS, UserData, emit};
use super::relief::{NUMBERS, TITLE_STEPS, without};
use crate::dxbc::Container;
use crate::native::{ComputeIo, HwStage, NativeProgram, RootParam, RootType, StageIo};
use crate::{io, ir, resource, structure};

const SEEDS: u32 = 256;
const SITES: [usize; NUMBERS] = [0x18, 0x10, 0x30];
const TITLE_WORDS: u32 = 4;
const OPERATIONS: i64 = 512;

fn param(root: RootType, user_data: u8, sgprs: u32) -> RootParam {
    RootParam { root, table_offset_dwords: 0, sgprs, base_register: 0, user_data, slot: user_data }
}

fn searched(search: u32) -> HostShader {
    written(TITLE_STEPS[search as usize])
}

fn written(steps: [f32; NUMBERS]) -> HostShader {
    let [near, slope, most] = steps.map(f32::to_bits);
    let words = [
        0xD8D8_0000, 0x0100_0000, 0xD8D8_0004, 0x0200_0000, 0xBE86_03FF, slope, 0xD54B_0003, 0x03FC_0D01, near, 0x7E06_1103,
        0x7E06_0B03, 0x1006_0503, 0x1E08_06FF, most, 0x7E08_1104, 0x4A08_0800, 0xD834_0008, 0x0000_0300, 0xD834_000C, 0x0000_0400,
        0xBF81_0000,
    ];
    let native = NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 8,
        layout: vec![param(RootType::Constants, 0, 1), param(RootType::Descriptor, 1, 2), param(RootType::ResourceHeap, 3, 1)],
        used: vec![],
        io: StageIo::Cs(ComputeIo { rsrc2: TITLE_WORDS << 1 | 1 << 15, threads: [32, 1, 1] }),
        code: words.iter().flat_map(|w: &u32| w.to_le_bytes()).collect(),
    };
    let bytes = crate::dxbc::build(&[]);
    let c = Container::parse(&bytes).unwrap();
    let p = ir::build(&native.code, native.wave64, native.vgprs).unwrap();
    let st = structure::structure(&p).unwrap();
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
    let io = io::raise(&p, &native).unwrap();
    emit(&c, &native, &p, &st, &io, &res).unwrap()
}

fn given(search: u32) -> HostShader {
    with_relief(search, SITES, || searched(search))
}

fn kept(make: impl FnOnce() -> HostShader) -> (HostShader, Module) {
    let (host, kept) = exact_check::capture(make);
    let module = exact_check::module_of(kept, &host.dxil).unwrap();
    (host, module)
}

fn asked(m: &Module) -> Vec<(i64, usize)> {
    (0..OPERATIONS).map(|code| (code, m.call_named(code).len())).filter(|asked| asked.1 != 0).collect()
}

#[test]
fn the_numbers_of_a_search_are_read_where_the_title_reads_nothing() {
    for search in 0..TITLE_STEPS.len() as u32 {
        let (written, before) = kept(|| searched(search));
        let (host, now) = kept(|| given(search));
        let mut steps: Vec<UserData> = host.user_data.clone();
        steps.retain(|word| !written.user_data.contains(word));
        steps.sort_by_key(|word| word.dword);
        assert!(steps.iter().all(|word| word.root == RootType::Other(USER_RELIEF_STEPS)), "{steps:?}");
        assert_eq!(steps.iter().map(|word| word.dword).collect::<Vec<_>>(), [0, 1, 2].map(|n| 3 * search + n));
        let mut places: Vec<u32> = steps.iter().map(|word| word.index).collect();
        places.sort_unstable();
        assert_eq!(places, [1, 2, 3]);
        assert_eq!((host.user_data_dwords(), host.root_dwords()), (written.user_data_dwords(), written.root_dwords()));
        assert_eq!(host.user_data_dwords(), TITLE_WORDS);
        assert_eq!(asked(&now), asked(&before), "an operation more, or another one");
    }
}

#[test]
fn the_title_s_own_numbers_give_what_the_title_s_program_gives() {
    for search in 0..TITLE_STEPS.len() as u32 {
        let verdict = exact_check::compare(|| Ok(searched(search)), || Ok(given(search)), SEEDS);
        assert_eq!(verdict, Verdict::Equal { seeds: SEEDS }, "search {search}");
        assert_eq!(without(|| given(search)).dxil, searched(search).dxil, "search {search}, left as written");
    }
}

#[test]
fn other_numbers_give_what_the_title_s_program_gives_with_them_in_it() {
    for (search, steps) in [(0, [4.0, -3.0, 8.0]), (1, [16.0, -15.0, 32.0]), (2, [30.0, -29.0, 35.0])] {
        let (host, now) = kept(|| given(search));
        let (_, with_them) = kept(|| written(steps));
        let (_, title) = kept(|| searched(search));
        let words = host.user_data.iter().filter(|word| word.root == RootType::Other(USER_RELIEF_STEPS));
        let words: Vec<_> = words.map(|word| (word.index.into(), steps[word.dword as usize % NUMBERS].to_bits())).collect();
        let mut others = 0;
        for seed in 0..SEEDS.into() {
            let run = interp::with_words(words.clone(), || interp::run(&now, seed));
            assert_eq!(interp::first_difference(&run, &interp::run(&with_them, seed)), None, "search {search}, seed {seed}");
            others += u32::from(interp::first_difference(&run, &interp::run(&title, seed)).is_some());
        }
        assert!(others > SEEDS / 4, "search {search}: {others} runs of {SEEDS} tell them from the title's");
    }
}

#[test]
fn a_number_out_of_place_is_told_from_the_steps_of_a_search() {
    let [written, given] = [searched(0), given(0)];
    let told = |now: HostShader| exact_check::beside_the_steps(written.clone(), now, NUMBERS);
    assert_eq!(told(given.clone()), None);
    let step = given.user_data.iter().position(|word| word.root == RootType::Other(USER_RELIEF_STEPS)).unwrap();
    let read = written.user_data[0].index;
    let changes: [fn(&mut HostShader, usize, u32); 5] = [
        |now, step, read| now.user_data[step].index = read,
        |now, step, _| now.user_data[step].dword += 1,
        |now, step, _| drop(now.user_data.remove(step)),
        |now, _, read| now.user_data.retain(|word| word.index != read),
        |now, _, _| now.user_data.push(UserData { index: 9, slot: 0, root: RootType::Constants, dword: 9 }),
    ];
    for (n, change) in changes.into_iter().enumerate() {
        let mut now = given.clone();
        change(&mut now, step, read);
        assert!(told(now).is_some(), "change {n}");
    }
    assert!(told(written.clone()).is_some(), "no number is asked of the engine");
    assert_eq!(exact_check::beside_the_steps(written.clone(), written.clone(), 0), None);
}

#[test]
fn the_steps_are_compared_by_what_is_read_with_them() {
    let ((_, before), (host, now)) = (kept(|| searched(0)), kept(|| given(0)));
    let compared = |now: &Module, steps: [f32; NUMBERS]| {
        let words = host.user_data.iter().filter(|word| word.root == RootType::Other(USER_RELIEF_STEPS));
        let words: Vec<_> = words.map(|word| (word.index.into(), steps[word.dword as usize % NUMBERS].to_bits())).collect();
        exact_check::by_the_reads(&before, now, &words, SEEDS)
    };
    let [near, slope, most] = TITLE_STEPS[0];
    assert_eq!(compared(&now, [near, slope, most]), None);
    for steps in [[slope, near, most], [most, slope, near], [near + 2.0, slope, most], [near, slope + 4.0, most], [near, slope, 3.0]] {
        assert!(matches!(compared(&now, steps), Some(Verdict::Differs { .. })), "{steps:?}");
    }
    assert!(matches!(compared(&before, [near, slope, most]), Some(Verdict::Failed(_))), "a program that asks for no step");
}

#[test]
fn a_read_nothing_shows_is_told_by_the_run_that_tells_reads() {
    let read_at = |x: f32| {
        let mut s = Shader::new(false);
        let (entry, texel, at) = (s.entry, s.t.res_ret, s.m.f32(x.to_bits()));
        s.op(entry, "sample.f32", Attr::ReadOnly, texel, 60, &[at]);
        s.m.terminate(entry, Term::Ret);
        s.m
    };
    let (here, there) = (read_at(0.25), read_at(0.75));
    assert_eq!(interp::first_difference(&interp::run(&here, 1), &interp::run(&there, 1)), None);
    assert!(interp::first_difference(&interp::run_telling_reads(&here, 1), &interp::run_telling_reads(&there, 1)).is_some());
    assert_eq!(interp::first_difference(&interp::run_telling_reads(&here, 1), &interp::run_telling_reads(&here, 1)), None);
}

#[test]
fn a_number_that_is_not_the_title_s_stays_as_written() {
    let other = with_relief(1, SITES, || searched(0));
    let steps: Vec<u32> = other.user_data.iter().filter(|w| w.root == RootType::Other(USER_RELIEF_STEPS)).map(|w| w.dword).collect();
    assert_eq!(steps.len(), 2, "8 and -7 are the numbers of both searches, 15 is not: {steps:?}");
}
