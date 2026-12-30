// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R16_FLOAT;
use windows::core::Interface;

use super::*;
use crate::memory::alias_pool::tiles::tests::{Card, every_word};
use crate::pipeline::Shader;
use crate::raytracing::structures;
use crate::submission::barriers::{
    ACCESS_COMMON, ACCESS_NO_ACCESS, LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS, SYNC_ALL, SYNC_NONE, TextureBarrier, WHOLE,
    record_textures,
};
use crate::submission::draw::title_for_test::*;
use crate::submission::list::compute_tests::{host_that_says_what_is_wrong, landed, list_of, sent, set_aside};
use crate::submission::list::missing_tests::program_that_walks;
use crate::submission::queue::host_queues::GRAPHICS;

const CASE: &str = "COROQ_TEST_MASK_OF_THE_LAMPS";
const SWITCH: &str = "COROQ_RT_ABSENT_LAMPS";
const SHADOWS_OF_THE_LAMPS: u64 = 0xb0f7_1128_0e29_8008;
const REFLECTIONS: u64 = 0x6d7f_e774_5ab9_c6d8;
const HELD: u32 = 0x3400_3400;
const PUT_OUT: u32 = 0;
const LIT: u32 = 0x3c00_3c00;

struct Mask {
    of_the_title: This,
    heaps: [This; 2],
    table: u64,
}

impl Mask {
    fn new(size: [u32; 2]) -> Mask {
        let of_the_title = object(&D3D12_RESOURCE_DESC {
            Width: size[0].into(),
            Height: size[1],
            Format: DXGI_FORMAT_R16_FLOAT,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..texture(PLANE, 64, 1, 1)
        });
        let heap = view_heap(lamps::MASK_ENTRY + 4, true);
        let table = descriptor::heap(heap).handle(3).expect("a place of the heap");
        let view = D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: DXGI_FORMAT_R16_FLOAT, ..texture_uav() };
        let nothing = std::ptr::null();
        descriptor::create_uav(nothing, of_the_title, nothing, &words(&view), table + u64::from(lamps::MASK_ENTRY) * 32);
        Mask { of_the_title, heaps: [heap, sampler_heap(16)], table }
    }

    fn holds(&self, host: &crate::host::Host, card: &Card, word: u32) {
        let made = crate::textures::resource::host_copy(self.of_the_title).expect("a texture of the card");
        made.stated(WHOLE, LAYOUT_UNORDERED_ACCESS);
        let taken = TextureBarrier {
            sync: [SYNC_NONE, SYNC_ALL],
            access: [ACCESS_NO_ACCESS, ACCESS_COMMON],
            layout: [LAYOUT_UNDEFINED, LAYOUT_UNORDERED_ACCESS],
            resource: made.texture.as_raw(),
            sub: WHOLE,
            flags: 0,
        };
        card.run(host, |list| record_textures(list, &[taken]));
        card.filled_in(host, (&made.texture, 0), D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS, word);
    }

    fn launched(&self, program: u64) {
        let title_s = list_of(0);
        let list = crate::submission::list::host_list(title_s).expect("a list");
        let mut state = State::default();
        state.set_heaps(&self.heaps);
        state.set_table(true, TABLE_SLOT as u32, self.table);
        state.set_pipeline(Shader::pipeline_for_test(vec![program_that_walks(program)], None).expect("a pipeline"));
        state.dispatch(list, 40, 23, 1, false);
        landed(sent(title_s, GRAPHICS, "the shadows of the lamps"), "the shadows of the lamps");
    }

    fn is(&self, host: &crate::host::Host, card: &Card, word: u32) -> bool {
        let made = crate::textures::resource::host_copy_made(self.of_the_title).expect("a texture of the card");
        every_word(&card.read_in(host, (&made.texture, 0), D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS), word)
    }
}

#[test]
fn far_lamps_stay_lit_when_ray_tracing_was_asked_for_and_could_not_start() {
    const NAME: &str = "far_lamps_stay_lit_when_ray_tracing_was_asked_for_and_could_not_start";
    if !is_the_child() {
        for (case, setup, switch) in [("fails", "fail", ""), ("as before", "fail", "0"), ("runs", "", ""), ("off", "", "")] {
            let more = [(CASE, case), ("COROQ_RT_SETUP", setup), (SWITCH, switch), ("COROQ_RT_POSITIONS_MB", "8")];
            in_a_process_with(module_path!(), NAME, true, &more);
        }
        return;
    }
    let case = std::env::var(CASE).expect("the case");
    let host = host_that_says_what_is_wrong(&[]);
    structures::configure(case != "off");
    let card = Card::new(host);
    let (mask, smaller) = (Mask::new([320, 184]), Mask::new([214, 122]));
    mask.launched(SHADOWS_OF_THE_LAMPS);
    mask.holds(host, &card, HELD);
    mask.launched(SHADOWS_OF_THE_LAMPS);
    assert!(mask.is(host, &card, HELD), "{case}: nothing failed yet");
    crate::raytracing::bvh::now_hooked(0);
    let made = structures::reserves_blocks().is_some();
    set_aside(D3D12_MESSAGE_ID_CREATERESOURCE_STATE_IGNORED);
    assert_eq!((made, structures::setup_failed()), (case == "runs", case == "fails" || case == "as before"), "{case}");
    mask.launched(REFLECTIONS);
    assert!(mask.is(host, &card, HELD), "{case}: another program that no ray answers");
    mask.launched(SHADOWS_OF_THE_LAMPS);
    let lit = case == "fails";
    assert!(mask.is(host, &card, if lit { LIT } else { HELD }), "{case}: what the lamps are multiplied by");
    mask.holds(host, &card, PUT_OUT);
    mask.launched(SHADOWS_OF_THE_LAMPS);
    assert!(mask.is(host, &card, PUT_OUT), "{case}: filled once, not for each picture");
    smaller.holds(host, &card, HELD);
    smaller.launched(SHADOWS_OF_THE_LAMPS);
    assert!(smaller.is(host, &card, if lit { LIT } else { HELD }), "{case}: the title made another, of another size");
}
