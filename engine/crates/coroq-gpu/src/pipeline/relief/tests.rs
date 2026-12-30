// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use coroq_shader::emit::{HostShader, USER_RELIEF_STEPS, title_step, with_relief};
use coroq_shader::native::StageIo;
use coroq_shader::{HwStage, RootParam, RootType};
use windows::Win32::Graphics::Direct3D12::*;

use super::super::amd::pictures::{CLEARED, Pictures, Targets, made_with, part, state};
use super::{STEPS, TITLE, choose, step, word};

const SITES: [usize; 3] = [0x10, 0x0, 0x2c];
const TITLE_CONSTANT: u32 = 3;
const TITLE_LOOPS_END: f32 = 35.0;

fn searched(search: usize) -> HostShader {
    let [near, slope, most] = coroq_shader::emit::TITLE_STEPS[search].map(f32::to_bits);
    let words = [
        0xBE86_03FF, slope, 0x1004_00FF, 0x3D00_0000, 0xD54B_0002, 0x03FC_0D02, near, 0x7E04_1102, 0x7E04_0B02, 0x1006_0203,
        0x1004_0702, 0x1E06_04FF, most, 0x7E06_1103, 0x7E06_0B03, 0xF800_180F, 0x0203_0203, 0xBF81_0000,
    ];
    let param = |root, user_data, sgprs| RootParam {
        root,
        table_offset_dwords: 0,
        sgprs,
        base_register: 0,
        user_data,
        slot: user_data,
    };
    let layout = vec![
        param(RootType::Descriptor, 0, 2),
        param(RootType::ResourceHeap, 2, 1),
        param(RootType::Constants, TITLE_CONSTANT as u8, 1),
    ];
    let io = StageIo::Ps { inputs: Vec::new(), input_addr: 0b1111 << 8, db_shader_control: 0, patches: Vec::new() };
    let ends = [part(&[("SV_Position", 0, 1, 15)]), part(&[("SV_Target", 0, 64, 15)])];
    made_with((layout, Vec::new()), HwStage::Ps, io, &words, ends, false)
}

fn drawn(pictures: &Pictures, shader: &HostShader, level: usize) -> Vec<u32> {
    let mut values = vec![0u32; shader.user_data_dwords() as usize];
    for told in &shader.user_data {
        values[told.index as usize] = match told.root {
            RootType::Other(USER_RELIEF_STEPS) => step(level, told.dword),
            RootType::Constants => 0.125f32.to_bits(),
            other => panic!("{other:?}"),
        };
    }
    let words = D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: values.len() as u32 },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    };
    let root = crate::host::root_signature_from_params(&pictures.device, &[words]).expect("a root signature");
    let off = state(D3D12_COMPARISON_FUNC_ALWAYS, D3D12_STENCIL_OP_KEEP);
    let off = D3D12_DEPTH_STENCIL_DESC { DepthEnable: false.into(), StencilEnable: false.into(), ..off };
    let pipeline = pictures.pipeline(&root, shader, off);
    let Targets { pictures: targets, views, .. } = &pictures.targets();
    let (_allocator, list) = pictures.list(&pipeline);
    let copies = unsafe {
        for &view in views {
            list.ClearRenderTargetView(view, &[CLEARED; 4], None);
        }
        list.OMSetRenderTargets(2, Some(views.as_ptr()), false, None);
        list.SetGraphicsRootSignature(&root);
        list.SetGraphicsRoot32BitConstants(0, values.len() as u32, values.as_ptr().cast(), 0);
        Pictures::whole(&list, 0.0, 1.0);
        list.DrawInstanced(3, 1, 0, 0);
        [pictures.copied(&list, &targets[0], 0, D3D12_RESOURCE_STATE_RENDER_TARGET)]
    };
    let [picture] = pictures.finished(&list, copies);
    picture
}

#[test]
fn the_title_s_level_draws_its_picture_to_the_bit_and_each_level_another_one() {
    let _alone = crate::host::software_device_alone();
    let pictures = Pictures::new();
    for search in 0..STEPS[TITLE].len() {
        let written = searched(search);
        let given = with_relief(search as u32, SITES, || searched(search));
        assert_eq!(given.user_data_dwords(), written.user_data_dwords());
        assert_eq!(given.user_data.len(), written.user_data.len() + 3);
        let before = drawn(&pictures, &written, TITLE);
        let levels: [Vec<u32>; STEPS.len()] = std::array::from_fn(|level| drawn(&pictures, &given, level));
        assert!(before == levels[TITLE], "search {search}: the title's level is not its picture");
        let steps = levels.each_ref().map(|picture| picture.iter().step_by(4).map(|&n| f32::from_bits(n)).sum::<f32>());
        assert!(steps.is_sorted_by(|a, b| a < b), "search {search}: {steps:?} steps in all, from low to ultra");
        assert!(before.iter().step_by(4).any(|&n| n == title_step(search as u32 * 3 + 2).unwrap().to_bits()), "the most is reached");
    }
}

#[test]
fn a_draw_reads_the_title_s_steps_until_a_level_is_chosen_and_never_nothing() {
    let read = || std::array::from_fn::<u32, 9, _>(|dword| word(dword as u32));
    let title = std::array::from_fn(|dword| title_step(dword as u32).unwrap().to_bits());
    assert_eq!(read(), title);
    for (level, taken) in [(0, 0), (1, 1), (2, 2), (3, 3), (9, 3)] {
        choose(Some(level));
        assert_eq!(read(), std::array::from_fn(|dword| step(taken, dword as u32)));
        assert_eq!(read() == title, level == TITLE);
        assert!(read().iter().all(|&bits| bits != 0));
    }
    choose(None);
    assert_eq!(read(), title);
}

#[test]
fn far_away_every_level_takes_one_step_and_none_outruns_the_title_s_loops() {
    for searches in STEPS {
        for [near, slope, most] in searches {
            assert_eq!(near + slope, 1.0);
            assert!(near <= most && most <= TITLE_LOOPS_END);
        }
    }
    for pair in STEPS.windows(2) {
        assert!((0..3).all(|search| pair[0][search][0] < pair[1][search][0]));
    }
}
