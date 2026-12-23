// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Instant;

use coroq_shader::emit::{ZERO_PROBE_WORDS, zero_probe, zeros_apart};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Result;

const SHOWN: usize = 8;

fn apart(device: &ID3D12Device, queue: &ID3D12CommandQueue) -> Result<Vec<String>> {
    let (shader, expected) = zero_probe();
    let written = super::half_probe::written::<ZERO_PROBE_WORDS>(device, queue, &shader, expected.len())?;
    Ok(zeros_apart(&written, &expected))
}

pub(crate) fn matches(device: &ID3D12Device, queue: &ID3D12CommandQueue) -> Result<bool> {
    let began = Instant::now();
    let found = apart(device, queue).inspect_err(|error| {
        tracing::info!(matched = false, %error, "zero-order probe: did not run");
    })?;
    tracing::info!(
        matched = found.is_empty(),
        apart = found.len(),
        shown = %found.iter().take(SHOWN).map(String::as_str).collect::<Vec<_>>().join("; "),
        ms = began.elapsed().as_secs_f64() * 1e3,
        "zero-order probe: maximum and minimum of the card compared with the console's"
    );
    Ok(found.is_empty())
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Dxgi::*;

    use super::*;

    fn factory() -> IDXGIFactory6 {
        unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }.expect("DXGI")
    }

    fn device(adapter: &IDXGIAdapter1) -> (ID3D12Device, ID3D12CommandQueue) {
        unsafe {
            let name = adapter.GetDesc1().expect("a description").Description;
            println!("on {}", String::from_utf16_lossy(&name).trim_end_matches('\0'));
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device).expect("a device");
            let device = device.expect("a device");
            let queue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).expect("a queue");
            (device, queue)
        }
    }

    #[test]
    fn the_zeros_put_in_order_by_the_program_are_read_as_the_console_has_them() {
        let _alone = crate::host::software_device_alone();
        let (device, queue) = device(&unsafe { factory().EnumWarpAdapter() }.expect("WARP"));
        let found = apart(&device, &queue).expect("a run of the probe");
        let denormal = |line: &str| line.split(": ").next().is_some_and(|case| case.contains("0000001"));
        for line in &found {
            println!("{line}");
        }
        assert!(!found.iter().any(|line| line.contains("in order") && !denormal(line)));
    }

    #[test]
    #[ignore = "asks the cards of this PC, run alone with --ignored --nocapture"]
    fn what_the_cards_of_this_pc_answer() {
        let factory = factory();
        let cards = (0..).map_while(|place| unsafe {
            factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(place, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).ok()
        });
        for card in cards {
            let (device, queue) = device(&card);
            for run in ["first", "second"] {
                let began = Instant::now();
                let found = apart(&device, &queue).expect("a run of the probe");
                println!("  {run} run: {:.1} ms, {} words apart", began.elapsed().as_secs_f64() * 1e3, found.len());
                for line in &found {
                    println!("    {line}");
                }
            }
        }
    }
}
