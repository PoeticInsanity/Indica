// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use windows::Win32::Graphics::Direct3D12::*;

use crate::host::PresentQueue;
use crate::host::fence_state::tests::until;
use crate::presentation::framegen::dlssfg;
use crate::presentation::{display, framewarp, middle_image};
use crate::submission::draw::title_for_test::{in_a_process_with, is_the_child};

#[test]
fn the_report_of_a_lost_card_says_where_the_pictures_were() {
    const NAME: &str = "the_report_of_a_lost_card_says_where_the_pictures_were";
    if !is_the_child() {
        return in_a_process_with(module_path!(), NAME, true, &[("COROQ_MIDDLE_IMAGE", "1")]);
    }
    crate::host::install_warp();
    let host = crate::host::host().expect("the software card");
    let device = &host.device;
    let told = super::super::removal_context;
    for off in ["output: the title's own size", "frame generation: off", "Frame Warp: off", "the image in the middle: not asked for yet"] {
        assert!(told().contains(&format!("{off}; ")), "{off}: {}", told());
    }
    assert!(told().contains("the present queue: there is none"), "{}", told());

    let queue = PresentQueue::for_test(host);
    let direct = D3D12_COMMAND_LIST_TYPE_DIRECT;
    let gate: ID3D12Fence = unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.expect("a fence");
    let lists: [(ID3D12CommandAllocator, ID3D12GraphicsCommandList); 3] = std::array::from_fn(|_| unsafe {
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(direct).expect("an allocator");
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, direct, &allocator, None).expect("a list");
        list.Close().expect("closed");
        (allocator, list)
    });
    display::set_title_output([3440, 1440]);
    dlssfg::generated_by_swap_chain(3);
    framewarp::set_setting(true);
    assert_eq!(middle_image::word(), "1");
    middle_image::may_follow(true);
    middle_image::drawn(9.0);
    let first = queue.run(&[], &lists[0].1, None).expect("a copy to the window");
    until("the first copy is done", || queue.completed() == first);
    unsafe { queue.queue.Wait(&gate, 1) }.expect("a queue that stands");
    let generated = queue.run_generated(&[], &lists[1].1, None).expect("a generated picture");
    let copied = queue.run(&[], &lists[2].1, None).expect("a copy to the window");
    assert_eq!([first, generated, copied], [1, 2, 3]);

    let at_work = |text: String| {
        for on in [
            "output: 3440x1440; frame generation: FSR, 4x, by the engine; Frame Warp: on, ready; the image in the middle: on, the last \
             one seen to end ",
            "; the present queue: last number set 3, last seen finished 1; last copy to the window: 3, not seen finished; last picture of \
             frame generation: 2, not seen finished",
        ] {
            assert!(text.contains(on), "{on}: {text}");
        }
    };
    at_work(told());
    assert!(crate::host::remove_device_for_test());
    until("the card is lost", || queue.completed() == u64::MAX);
    at_work(told());
    let held = queue.sent_for_test();
    let text = told();
    assert!(text.contains("the present queue: a thread is giving it a work, last seen finished 1; "), "{text}");
    drop(held);
}
