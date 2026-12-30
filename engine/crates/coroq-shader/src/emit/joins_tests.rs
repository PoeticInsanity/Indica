// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::{HostShader, Refused, TEST_SCALAR_WAVE, emit, emit_program, widen, widen_after};
use super::joins::{Known, TEST_WALKED, split_ahead};
use super::{LANE_MASK, Parts, lower, noting_several_refused, take_needs, with_one_refused};
use crate::dxbc::Container;
use crate::native::{ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::{ShaderError, io, ir, resource, structure};

const VIEW_SOME_LANES_LOAD: [u32; 16] = [
    0xBE81_0380, 0xF408_0200, 0xFA00_0000, 0xF408_0300, 0xFA00_0020, 0x7D84_0080, 0xBE82_3C6A, 0xBF88_0002, 0xF408_0200, 0xFA00_0010,
    0xBEFE_0302, 0xE030_2000, 0x8002_0100, 0xE070_2000, 0x8003_0100, 0xBF81_0000,
];
const LOADED_BY_SOME: [&str; 11] = [
    "s_mov_b32 s1, 0",
    "s_load_dwordx4 s[8:11], s[0:1], null",
    "s_load_dwordx4 s[12:15], s[0:1], 0x000020",
    "v_cmp_eq_u32 vcc_lo, 0, v0",
    "s_and_saveexec_b32 s2, vcc_lo",
    "s_cbranch_execz label_0028",
    "s_load_dwordx4 s[8:11], s[0:1], 0x000010",
    "s_mov_b32 exec_lo, s2",
    "buffer_load_dword v1, v0, s[8:11], 0 idxen",
    "buffer_store_dword v1, v0, s[12:15], 0 idxen",
    "s_endpgm",
];

const TWO_TIMES_ONE_WAY_BRINGS: [u32; 13] = [
    0xBE81_0380, 0xF408_0300, 0xFA00_0020, 0xF490_0180, 0x0000_0000, 0xBF06_8002, 0xBF85_0002, 0xBE86_0380, 0xBE87_0381, 0x8008_8106,
    0x8009_8107, 0xE070_2000, 0x8003_0000,
];
const BROUGHT_ONE_WAY: [&str; 10] = [
    "s_mov_b32 s1, 0",
    "s_load_dwordx4 s[12:15], s[0:1], 0x000020",
    "s_memtime s[6:7], s[0:1], s0",
    "s_cmp_eq_u32 s2, 0",
    "s_cbranch_scc1 label_0024",
    "s_mov_b32 s6, 0",
    "s_mov_b32 s7, 1",
    "s_add_u32 s8, s6, 1",
    "s_add_u32 s9, s7, 1",
    "buffer_store_dword v0, v0, s[12:15], 0 idxen",
];

struct Program {
    native: NativeProgram,
    p: ir::Program,
    st: structure::Structured,
    io: io::Io,
    res: resource::Resources,
}

fn program(words: &[u32], listing: &[&str]) -> Program {
    let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let text: Vec<String> = crate::gfx10::decode(&code).unwrap().iter().map(|i| i.text(false)).collect();
    assert_eq!(text, listing);
    let view = |kind, table_offset_dwords| UsedResource {
        kind,
        root: RootType::Table,
        table_offset_dwords,
        lower_bound: 0,
        stride: 4,
        dwords: 4,
        user_data: 0,
        slot: 0,
    };
    let native = NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 4,
        layout: vec![RootParam {
            root: RootType::Table,
            table_offset_dwords: 0,
            sgprs: 1,
            base_register: 0,
            user_data: 0,
            slot: 0,
        }],
        used: vec![view(ResourceType::Srv, 0), view(ResourceType::Uav, 8)],
        io: StageIo::Cs(ComputeIo { rsrc2: 2, threads: [32, 1, 1] }),
        code,
    };
    let p = ir::build(&native.code, native.wave64, native.vgprs).unwrap();
    let st = structure::structure(&p).unwrap();
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
    let io = io::raise(&p, &native).unwrap();
    Program { native, p, st, io, res }
}

impl Program {
    fn parts(&self) -> Parts<'_> {
        Parts {
            native: &self.native,
            p: &self.p,
            st: &self.st,
            io: &self.io,
            res: &self.res,
            inputs: vec![],
            outputs: vec![],
            prims: vec![],
            mesh_stride: 0,
            cb_shader_mask: 0,
        }
    }

    fn with_container<R>(&self, f: impl FnOnce(&Container) -> R) -> R {
        let bytes = crate::dxbc::build(&[]);
        f(&Container::parse(&bytes).unwrap())
    }

    fn whole(&self) -> Result<HostShader, ShaderError> {
        self.with_container(|c| emit(c, &self.native, &self.p, &self.st, &self.io, &self.res))
    }
}

fn walked<R>(f: impl FnOnce() -> R) -> R {
    let was = TEST_WALKED.replace(true);
    let r = f();
    TEST_WALKED.set(was);
    r
}

fn without_scalar_waves<R>(f: impl FnOnce() -> R) -> R {
    let was = TEST_SCALAR_WAVE.replace(Some(0));
    let r = f();
    TEST_SCALAR_WAVE.set(was);
    r
}

#[test]
fn the_joins_told_before_the_walk_are_those_it_meets() {
    let program = program(&VIEW_SOME_LANES_LOAD, &LOADED_BY_SOME);
    let x = program.parts();
    let told = split_ahead(&x, &Known::default()).expect("a view some lanes load");
    let met = || {
        take_needs();
        let refused = lower(&x).map(|_| ()).unwrap_err();
        assert!(matches!(refused, ShaderError::Unsupported { offset: 0, what: LANE_MASK }), "{refused}");
        take_needs()
    };
    assert_eq!(walked(met), told);
    assert_eq!(met(), told);
}

#[test]
fn a_view_some_lanes_load_gives_the_same_program_either_way() {
    let program = program(&VIEW_SOME_LANES_LOAD, &LOADED_BY_SOME);
    let alike = || {
        let told = program.whole().unwrap();
        assert_eq!(told.dxil, walked(|| program.whole()).unwrap().dxil);
        assert_eq!(told.dxil, with_one_refused(|| program.whole()).unwrap().dxil);
    };
    alike();
    without_scalar_waves(alike);
}

#[test]
fn a_program_widened_from_its_plain_form_is_the_one_widened_from_nothing() {
    let program = program(&VIEW_SOME_LANES_LOAD, &LOADED_BY_SOME);
    let Program { native, p, st, io, res } = &program;
    let from_its_plain_form = |c: &Container| {
        let from_nothing = widen(c, native, p, false).unwrap().0;
        take_needs();
        let Err(ShaderError::Unsupported { offset, what }) = emit_program(c, native, p, st, io, res) else {
            panic!("its plain form is refused");
        };
        let refused = Refused { offset, what, needs: take_needs() };
        assert_eq!(widen_after(c, native, p, false, Some(refused)).unwrap().0.dxil, from_nothing.dxil);
    };
    without_scalar_waves(|| program.with_container(from_its_plain_form));
}

#[test]
fn joins_refused_together_leave_the_program_they_leave_one_by_one() {
    let words = [&TWO_TIMES_ONE_WAY_BRINGS[..], &[0xBF81_0000]].concat();
    let listing = [&BROUGHT_ONE_WAY[..], &["s_endpgm"]].concat();
    let program = program(&words, &listing);
    let made = || lower(&program.parts()).unwrap().dxil;
    let (together, several) = noting_several_refused(made);
    assert!(several);
    let (one_by_one, several) = noting_several_refused(|| with_one_refused(made));
    assert!(!several);
    assert_eq!(together, one_by_one);
}

#[test]
fn a_program_refused_after_joins_marked_together_says_what_it_says_one_by_one() {
    let words = [&TWO_TIMES_ONE_WAY_BRINGS[..], &[0x7E02_0208, 0xE070_2000, 0x8003_0100, 0xBF81_0000]].concat();
    let stored = ["v_mov_b32 v1, s8", "buffer_store_dword v1, v0, s[12:15], 0 idxen", "s_endpgm"];
    let program = program(&words, &[&BROUGHT_ONE_WAY[..], &stored].concat());
    let refusal = |r: Result<HostShader, ShaderError>| r.map(|_| ()).unwrap_err().to_string();
    assert_eq!(refusal(program.whole()), refusal(with_one_refused(|| program.whole())));
}
