// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::bitcode::Module;
use super::super::bitcode::interp::{self, Event, Trace, Val};
use super::super::container::{SigElement, signature};
use super::super::exact_check::{Verdict, capture, module_of, same_shown_pixels};
use super::super::profile::TEST_VENDOR;
use super::super::{Container, FourCC, Vendor, emit};
use super::{TEST_HOST_WAVE, with_helpers_waiting};
use crate::native::{HwStage, NativeProgram, PsInput, StageIo, Usage};
use crate::{io, ir, resource, structure};

const QUADS: u32 = 128;
const IS_HELPER: i64 = 221;

const fn sop1(op: u32, sdst: u32, ssrc: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | op << 8 | ssrc
}
const fn sop2(op: u32, sdst: u32, ssrc0: u32, ssrc1: u32) -> u32 {
    0x8000_0000 | op << 23 | sdst << 16 | ssrc1 << 8 | ssrc0
}
const fn sopp(op: u32, words: i32) -> u32 {
    0xBF80_0000 | op << 16 | words as u32 & 0xFFFF
}
const fn vop1(op: u32, vdst: u32, src: u32) -> u32 {
    0x7E00_0000 | vdst << 17 | op << 9 | src
}
const fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
    op << 25 | vdst << 17 | vsrc1 << 9 | src0
}
const fn vopc(op: u32, src0: u32, vsrc1: u32) -> u32 {
    0x7C00_0000 | op << 17 | vsrc1 << 9 | src0
}
const fn int(n: u32) -> u32 {
    128 + n
}
const fn v(n: u32) -> u32 {
    256 + n
}

const LIVE: u32 = 76;
const AROUND: u32 = 80;
const WALKING: u32 = 82;
const TURN: u32 = 84;
const EXEC: u32 = 126;
const NOBODY: u32 = 193;

const S_AND_B64: u32 = 0x0f;
const S_ANDN2_B64: u32 = 0x15;
const S_MUL_I32: u32 = 0x26;
const S_MOV_B64: u32 = 0x04;
const S_CMP_EQ_U32: u32 = 0xBF06_0000;
const S_BRANCH: u32 = 0x02;
const S_CBRANCH_SCC1: u32 = 0x05;
const S_CBRANCH_EXECZ: u32 = 0x08;
const V_MOV_B32: u32 = 0x01;
const V_CVT_F32_U32: u32 = 0x06;
const V_LSHRREV_B32: u32 = 0x16;
const V_AND_B32: u32 = 0x1b;
const V_ADD_NC_U32: u32 = 0x25;
const V_CMPX_EQ_U32: u32 = 0xd2;
const V_CMPX_GE_U32: u32 = 0xd6;

const OPEN: [u32; 6] = [0xBECC_047E, 0xBEFE_0A7E, 0xC808_0000, 0xC809_0001, 0xC80C_0100, 0xC80D_0101];
const LIST: [u32; 8] = [
    vop2(V_LSHRREV_B32, 4, int(20), 2),
    vop2(V_AND_B32, 4, int(7), 4),
    vop2(V_LSHRREV_B32, 5, int(20), 3),
    vop2(V_AND_B32, 5, int(7), 5),
    vop2(V_ADD_NC_U32, 5, int(1), 5),
    vop1(V_MOV_B32, 6, int(0)),
    vop1(V_MOV_B32, 7, int(0)),
    vop1(V_MOV_B32, 8, int(0)),
];
const NUMBER: u32 = vop2(V_ADD_NC_U32, 9, v(6), 4);
const LEAST_OF_ALL: [u32; 21] = [
    0xBE80_25C1, 0x8782_004C, 0xD501_000A, 0x000A_12C1, 0x2614_14E9, 0xDE54_C10A, 0x2614_14E9, 0x9360_120A, 0x2614_14E9, 0x0009_240A,
    0x2614_14FA, 0xFF09_400A, 0xD778_000B, 0x0201_010A, 0x2614_150B, 0xD760_0002, 0x0001_410A, 0x2614_1402, 0xD760_0002, 0x0001_010A,
    0xBEFE_0400,
];
const SHOW: [u32; 8] = [
    sop1(S_MOV_B64, EXEC, AROUND),
    vop1(V_CVT_F32_U32, 7, v(7)),
    vop1(V_CVT_F32_U32, 8, v(8)),
    vop1(V_CVT_F32_U32, 5, v(5)),
    sop2(S_AND_B64, EXEC, EXEC, LIVE),
    0xF800_180F,
    0x0505_0807,
    0xBF81_0000,
];

const LOOP: std::ops::RangeInclusive<usize> = 0x44..=0xd4;
const LISTING: [&str; 30] = [
    "s_and_b64 exec, s[0:1], s[82:83]",
    "v_add_nc_u32 v9, v6, v4",
    "v_add_nc_u32 v8, 1, v8",
    "s_or_saveexec_b64 s[0:1], -1",
    "s_and_b64 s[2:3], s[76:77], s[0:1]",
    "v_cndmask_b32 v10, -1, v9, s[2:3]",
    "v_min_u32 v10, v10, v10 dpp8:[1,0,3,2,5,4,7,6]",
    "v_min_u32 v10, v10, v10 dpp8:[2,2,0,0,6,6,4,4]",
    "v_min_u32 v10, v10, v10 dpp8:[4,4,4,4,0,0,0,0]",
    "v_min_u32 v10, v10, v10 row_mirror bound_ctrl:1",
    "v_permlanex16_b32 v11, v10, 0, 0",
    "v_min_u32 v10, v11, v10",
    "v_readlane_b32 s2, v10, 32",
    "v_min_u32 v10, s2, v10",
    "v_readlane_b32 s2, v10, 0",
    "s_mov_b64 exec, s[0:1]",
    "s_cmp_eq_u32 s2, -1",
    "s_cbranch_scc1 label_00D8",
    "s_mov_b64 s[84:85], exec",
    "v_cmpx_eq_u32 exec, s2, v9",
    "s_cbranch_execz label_00C4",
    "s_mul_i32 s3, s2, 48",
    "v_add_nc_u32 v6, 1, v6",
    "v_add_nc_u32 v7, s3, v7",
    "s_and_b64 exec, s[84:85], s[82:83]",
    "s_mov_b64 s[0:1], exec",
    "v_cmpx_ge_u32 exec, v6, v5",
    "s_andn2_b64 s[82:83], s[82:83], exec",
    "s_cbranch_scc1 label_0044",
    "s_mov_b64 exec, s[80:81]",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Walk {
    OwnList,
    NumberMadeBefore,
    NumberReadByAll,
    AnotherEnd,
}

fn words(walk: Walk) -> Vec<u32> {
    let mut words = [&OPEN[..], &LIST[..]].concat();
    if walk == Walk::NumberMadeBefore {
        words.push(NUMBER);
    }
    words.extend([sop1(S_MOV_B64, AROUND, EXEC), sop1(S_MOV_B64, WALKING, EXEC), sopp(S_BRANCH, 1)]);
    let back = words.len();
    words.push(sop2(S_AND_B64, EXEC, 0, WALKING));
    if walk != Walk::NumberMadeBefore {
        words.push(NUMBER);
    }
    words.push(vop2(V_ADD_NC_U32, 8, int(1), 8));
    words.extend(LEAST_OF_ALL);
    let end = if walk == Walk::AnotherEnd { int(64) } else { NOBODY };
    words.push(S_CMP_EQ_U32 | end << 8 | 2);
    let leaves = words.len();
    words.extend([0, sop1(S_MOV_B64, TURN, EXEC), vopc(V_CMPX_EQ_U32, 2, 9), sopp(S_CBRANCH_EXECZ, 3)]);
    words.extend([sop2(S_MUL_I32, 3, 2, int(48)), vop2(V_ADD_NC_U32, 6, int(1), 6), vop2(V_ADD_NC_U32, 7, 3, 7)]);
    words.push(sop2(S_AND_B64, EXEC, TURN, WALKING));
    if walk == Walk::NumberReadByAll {
        words.push(vop2(V_ADD_NC_U32, 7, 2, 7));
    }
    words.extend([sop1(S_MOV_B64, 0, EXEC), vopc(V_CMPX_GE_U32, v(6), 5), sop2(S_ANDN2_B64, WALKING, WALKING, EXEC)]);
    words.push(sopp(S_CBRANCH_SCC1, back as i32 - words.len() as i32 - 1));
    words[leaves] = sopp(S_CBRANCH_SCC1, (words.len() - leaves - 1) as i32);
    words.extend(SHOW);
    words
}

fn made(walk: Walk) -> (Vec<u8>, Module) {
    let texcoord = PsInput { usage: Usage::Generic, row: 0, mask: 0b1111, attr: 0, flat: false, fp16: false, pack2: false, row2: 0 };
    let native = NativeProgram {
        stage: HwStage::Ps,
        wave64: true,
        vgprs: 12,
        layout: vec![],
        used: vec![],
        io: StageIo::Ps { inputs: vec![texcoord], input_addr: 1 << 1, db_shader_control: 0, patches: vec![] },
        code: words(walk).iter().flat_map(|w| w.to_le_bytes()).collect(),
    };
    let element = |name: &str, kind, usage| SigElement {
        name: name.into(),
        index: 0,
        kind,
        comp: 9,
        interp: 0,
        row: Some(0),
        col: 0,
        cols: 4,
        usage,
        half: false,
    };
    let inputs = signature(&[element("TEXCOORD", 0, 0)], true);
    let outputs = signature(&[element("SV_Target", 16, 15)], false);
    let bytes = crate::dxbc::build(&[(FourCC::ISG1, &inputs), (FourCC::OSG1, &outputs)]);
    let c = Container::parse(&bytes).unwrap();
    let p = ir::build(&native.code, native.wave64, native.vgprs).unwrap();
    let st = structure::structure(&p).unwrap();
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
    let io = io::raise(&p, &native).unwrap();
    let (host, kept) = capture(|| emit(&c, &native, &p, &st, &io, &res).unwrap());
    let module = module_of(kept, &host.dxil).unwrap();
    (host.dxil, module)
}

fn both(walk: Walk) -> [(Vec<u8>, Module); 2] {
    let was = (TEST_VENDOR.replace(Some(Vendor::Nvidia)), TEST_HOST_WAVE.replace(Some(32)));
    let both = [with_helpers_waiting(|| made(walk)), made(walk)];
    TEST_VENDOR.set(was.0);
    TEST_HOST_WAVE.set(was.1);
    both
}

fn shown(run: &Trace) -> [f32; 4] {
    let mut shown = [0.0; 4];
    for event in &run.events {
        let Event::Call { name, args } = event else { continue };
        if name.starts_with("dx.op.storeOutput") {
            let [col, value] = [3, 4].map(|k| args.get(k).and_then(Val::bits).unwrap());
            shown[col as usize] = f32::from_bits(value as u32);
        }
    }
    shown
}

#[test]
fn the_program_walks_a_list_as_the_burning_ground_does() {
    let code: Vec<u8> = words(Walk::OwnList).iter().flat_map(|w| w.to_le_bytes()).collect();
    let list = crate::gfx10::decode(&code).unwrap();
    let text: Vec<String> = list.iter().filter(|i| i.offset >= *LOOP.start()).map(|i| i.text(true)).take(LISTING.len()).collect();
    assert_eq!(text, LISTING);
    assert!(list.iter().any(|i| i.offset == *LOOP.end() && i.name() == Some("s_cbranch_scc1")));
}

#[test]
fn a_helper_pixel_leaves_at_the_end_of_its_own_list_and_the_others_keep_their_values() {
    let [(_, waiting), (_, own)] = both(Walk::OwnList);
    let [before, now] = [&waiting, &own].map(|m| m.call_named(IS_HELPER).len());
    assert_eq!(now, before + 1);
    let verdict = same_shown_pixels([&waiting, &own], QUADS);
    assert!(matches!(verdict, Verdict::Proven(_)), "{verdict:?}");
    let mut longest = [0.0f32; 2];
    for seed in 0..u64::from(QUADS) {
        for (m, longest) in [&waiting, &own].into_iter().zip(&mut longest) {
            let quad = interp::with_scenes(|| interp::groups::quad(m, seed));
            for [_, turns, numbers, _] in quad.iter().filter(|(helper, _)| *helper).map(|(_, run)| shown(run)) {
                *longest = longest.max(turns - numbers);
            }
        }
    }
    assert!(longest[0] > 1000.0, "a helper pixel no one waits for turns until the limit: {longest:?}");
    assert_eq!(longest[1], 0.0, "one turn for each number of its own list");
}

#[test]
fn another_loop_keeps_the_answer_of_the_wave() {
    for walk in [Walk::NumberMadeBefore, Walk::NumberReadByAll, Walk::AnotherEnd] {
        let [(waiting, _), (own, _)] = both(walk);
        assert!(waiting == own, "{walk:?}");
    }
}
