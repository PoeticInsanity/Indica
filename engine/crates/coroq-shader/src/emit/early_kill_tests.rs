// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::bitcode::Module;
use super::container::{SigElement, signature};
use super::exact_check::{Verdict, capture, module_of, same_pixels};
use super::profile::TEST_VENDOR;
use super::{Container, FourCC, HwStage, NativeProgram, Vendor, emit, live_quads_lowered};
use crate::native::{PsInput, StageIo, Usage};
use crate::{io, ir, resource, structure};

const QUADS: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kill {
    Last,
    First,
    FirstAndAlone,
}

const OPEN: [u32; 7] =
    [0xBECC_047E, 0xBEFE_0A7E, 0xC808_0000, 0xC809_0001, 0xC80C_0100, 0xC80D_0101, 0x7E08_02F2];
const SLOPE: [u32; 7] = [0x0608_0502, 0xD8D4_8055, 0x0500_0004, 0xD8D4_8000, 0x0600_0004, 0xBF8C_C07F, 0x080A_0D05];
const THROW: [u32; 3] = [0xBE80_047E, 0x7C28_0680, 0x8ACC_7E4C];
const WHOLE_QUADS: [u32; 2] = [0xBE82_0A4C, 0x87FE_0200];
const ALIVE_ONLY: [u32; 1] = [0x87FE_4C00];
const SHOW: [u32; 4] = [0x87FE_4C7E, 0xF800_180F, 0x0505_0505, 0xBF81_0000];
const NOTHING: [u32; 4] = [0xBEFE_044C, 0xF800_1890, 0x0000_0000, 0xBF81_0000];
const NONE_ALIVE: u32 = 0xBF84_0000;

fn words(kill: Kill) -> Vec<u32> {
    let mut words = OPEN.to_vec();
    if kill == Kill::Last {
        words.extend(SLOPE);
    }
    words.extend(THROW);
    let leaves = words.len();
    words.push(NONE_ALIVE);
    words.extend(if kill == Kill::FirstAndAlone { ALIVE_ONLY.as_slice() } else { WHOLE_QUADS.as_slice() });
    if kill != Kill::Last {
        words.extend(SLOPE);
    }
    words.extend(SHOW);
    words[leaves] |= (words.len() - leaves - 1) as u32;
    words.extend(NOTHING);
    words
}

fn made(kill: Kill) -> Module {
    let words = words(kill);
    let texcoord = PsInput { usage: Usage::Generic, row: 0, mask: 0b1111, attr: 0, flat: false, fp16: false, pack2: false, row2: 0 };
    let native = NativeProgram {
        stage: HwStage::Ps,
        wave64: true,
        vgprs: 8,
        layout: vec![],
        used: vec![],
        io: StageIo::Ps { inputs: vec![texcoord], input_addr: 1 << 1, db_shader_control: 0, patches: vec![] },
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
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
    live_quads_lowered();
    let (host, kept) = capture(|| emit(&c, &native, &p, &st, &io, &res).unwrap());
    let together = u32::from(kill != Kill::FirstAndAlone);
    assert_eq!(live_quads_lowered(), [together, 0], "{kill:?}: the kills a quad without a live lane leaves at");
    module_of(kept, &host.dxil).unwrap()
}

#[test]
fn a_pixel_thrown_away_before_its_neighbours_are_read_leaves_them_what_it_left() {
    let was = TEST_VENDOR.replace(Some(Vendor::Nvidia));
    let [last, first, alone] = [Kill::Last, Kill::First, Kill::FirstAndAlone].map(made);
    TEST_VENDOR.set(was);
    let verdict = same_pixels([(&last, vec![]), (&first, vec![])], QUADS);
    assert!(matches!(verdict, Verdict::Proven(_)), "{verdict:?}");
    let verdict = same_pixels([(&last, vec![]), (&alone, vec![])], QUADS);
    assert!(matches!(verdict, Verdict::Differs { .. }), "{verdict:?}");
}
