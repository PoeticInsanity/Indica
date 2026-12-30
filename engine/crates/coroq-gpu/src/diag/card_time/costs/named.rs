// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::super::named::{begins, ends};
use super::*;

const COPIED: u64 = 64 << 20;
const REAL: Size = Size { items: 4096, lists: 1, runs: 1, warm: Duration::from_millis(150) };
const READS: &str = "COROQ_COST_CHECK_READS";
const STOP: &str = "COROQ_COST_STOP";
const VENDOR: &str = "COROQ_COST_VENDOR";

fn passes(bench: &Bench, l: &ID3D12GraphicsCommandList7, [from, to]: &[ID3D12Resource; 2]) {
    let copies = || {
        bench.state(l);
        (0..4).for_each(|_| unsafe { l.CopyBufferRegion(to, 0, from, 0, COPIED) });
    };
    let pictures: [(&str, &dyn Fn()); 6] = [
        ("sums, a full screen", &|| bench.screen(l)),
        ("one group at a time, a wait after each", &|| bench.chain(l, false)),
        ("copies of 64 MB", &copies),
        ("many small triangles", &|| bench.triangles(l)),
        ("long pixels, sixteen layers", &|| bench.some_pixels(l)),
        ("long sums, a wait after each", &|| bench.lengthy(l)),
    ];
    for (name, work) in pictures {
        begins(l, Some("bench"), name);
        work();
        record_global(l, EVERYTHING);
        ends(l);
    }
}

fn seconds(usual: u64) -> Duration {
    Duration::from_secs(std::env::var("COROQ_COST_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(usual))
}

fn held(device: &ID3D12Device) -> (u32, String) {
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        let adapter: IDXGIAdapter1 = factory.EnumAdapterByLuid(device.GetAdapterLuid()).expect("the card held");
        let desc = adapter.GetDesc1().expect("the card held");
        let name = String::from_utf16_lossy(&desc.Description);
        (desc.VendorId, name.trim_end_matches('\0').into())
    }
}

fn play(bench: &Bench, seconds: Duration, each: impl Fn(u32)) {
    let (vendor, name) = held(&bench.device);
    println!("the card held is {name}, vendor {vendor:04x}");
    if let Ok(asked) = std::env::var(VENDOR) {
        assert_eq!(asked, format!("{vendor:04x}"), "not the card asked for, nothing is sent to it");
    }
    let stop = std::env::var_os(STOP).map(std::path::PathBuf::from);
    let given = [0, 1].map(|_| buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, COPIED));
    let (start, mut lists, mut longest) = (Instant::now(), 0, Duration::ZERO);
    while lists == 0 || start.elapsed() < seconds {
        if stop.as_ref().is_some_and(|stop| stop.exists()) {
            println!("asked to stop");
            break;
        }
        let one = Instant::now();
        bench.run(|l| passes(bench, l, &given));
        longest = longest.max(one.elapsed());
        lists += 1;
        if lists == 1 {
            println!("the first list took {:.1} ms", longest.as_secs_f64() * 1e3);
        }
        each(lists);
    }
    let mean = start.elapsed().as_secs_f64() * 1e3 / f64::from(lists.max(1));
    println!("{lists} lists of six named passes, {mean:.1} ms each, {:.1} the longest, ended by itself", longest.as_secs_f64() * 1e3);
}

#[test]
#[ignore = "names passes on the card for twenty seconds, for a tool that reads its counters, run alone with --ignored --nocapture"]
fn passes_named_for_a_tool() {
    let bench = Bench::new(device(Some(chosen())), REAL);
    play(&bench, seconds(20), |_| ());
}

#[test]
fn named_passes_are_well_recorded() {
    let _alone = crate::host::software_device_alone();
    let (bench, messages) = checked();
    let given = [0, 1].map(|_| buffer(&bench.device, D3D12_HEAP_TYPE_DEFAULT, COPIED));
    bench.run(|l| passes(&bench, l, &given));
    let errors = errors(&messages);
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
#[ignore = "the same lists at their real size on the software card, every call checked, run alone with --ignored --nocapture"]
fn named_passes_are_well_recorded_at_their_real_size() {
    let _alone = crate::host::software_device_alone();
    let reads = std::env::var_os(READS).is_some_and(|v| v == "1");
    if reads {
        let mut debug: Option<ID3D12Debug1> = None;
        unsafe {
            D3D12GetDebugInterface(&mut debug).expect("the debug layer");
            debug.expect("the debug layer").SetEnableGPUBasedValidation(true);
        }
    }
    let (bench, messages) = checked_at(REAL);
    play(&bench, seconds(60), |lists| {
        let (kept, dropped) = unsafe { (messages.GetNumStoredMessages(), messages.GetNumMessagesDiscardedByMessageCountLimit()) };
        println!("list {lists}: {kept} messages of any kind, {dropped} dropped");
        let errors = errors(&messages);
        assert!(errors.is_empty(), "{errors:#?}");
    });
    for message in said(&messages, D3D12_MESSAGE_SEVERITY_MESSAGE) {
        println!("said, not an error: {message}");
    }
    println!("4,096 items, reads checked too: {reads}, no error");
}
