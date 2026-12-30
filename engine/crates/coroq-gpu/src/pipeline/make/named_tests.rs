// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::{D3D12_COMMAND_LIST_TYPE_COMPUTE, ID3D12CommandAllocator, ID3D12GraphicsCommandList};
use windows::core::Interface;

use coroq_base::binds;

use super::*;
use crate::host::compute_queue::first_bind;
use crate::submission::draw::title_for_test::{in_a_process_of_its_own, is_the_child};
use crate::submission::list::missing_tests::program_of;

#[test]
fn the_report_of_a_damaged_memory_names_the_pipeline_this_thread_bound_last() {
    if !is_the_child() {
        let name = "the_report_of_a_damaged_memory_names_the_pipeline_this_thread_bound_last";
        return in_a_process_of_its_own(module_path!(), name, true);
    }
    crate::host::install_warp();
    let [one, last] = [1, 2].map(|n| {
        let source = format!("[numthreads({n}, 1, 1)] void main() {{}}");
        shared(Pending::new(vec![program_of(n, &source, Vec::new())], None))
    });
    let made = [&one, &last].map(|p| {
        let began = Instant::now();
        loop {
            if let Some(made) = ready(p) {
                return made;
            }
            assert!(began.elapsed() < Duration::from_secs(60), "{}", p.key);
        }
    });
    let device = &crate::host::host().expect("the software card").device;
    let kind = D3D12_COMMAND_LIST_TYPE_COMPUTE;
    let allocator: ID3D12CommandAllocator = unsafe { device.CreateCommandAllocator(kind) }.expect("an allocator");
    let list: ID3D12GraphicsCommandList = unsafe { device.CreateCommandList(0, kind, &allocator, None) }.expect("a list");
    made.iter().for_each(|made| first_bind::set(&list, &made.pso));
    let mut text = String::new();
    binds::tell(&mut text).expect("written");
    let [pipeline, onto] = [made[1].pso.as_raw(), list.as_raw()].map(|at| at as usize);
    assert!(text.contains(&format!("  this thread: {pipeline:#x} on the list {onto:#x}, from 0.0 to ")), "{text}");
    assert!(text.contains(&format!("\n  {pipeline:#x} is the game's {}, {}\n", last.key, made[1].name)), "{text}");
}
