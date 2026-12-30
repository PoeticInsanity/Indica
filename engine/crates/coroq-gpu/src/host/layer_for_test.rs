// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::{OsString, c_void};
use std::io::Write;
use std::sync::{Once, OnceLock};

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows::Win32::System::Threading::{GetCurrentThread, GetThreadDescription};
use windows::core::{Interface, PCSTR, w};

use super::runtime_for_test::{factory, named};
use crate::submission::draw::title_for_test::{a_process_for, is_the_child};

const SAYS: &str = "COROQ_TEST_LAYER_SAYS";

#[allow(non_snake_case)]
pub(crate) unsafe fn D3D12GetDebugInterface(layer: &mut Option<ID3D12Debug>) -> windows::core::Result<()> {
    if named() {
        *layer = Some(unsafe { factory().GetConfigurationInterface(&CLSID_D3D12Debug) }?);
        return Ok(());
    }
    unsafe { windows::Win32::Graphics::Direct3D12::D3D12GetDebugInterface(layer) }
}

fn into() -> Option<&'static OsString> {
    static INTO: OnceLock<Option<OsString>> = OnceLock::new();
    INTO.get_or_init(|| std::env::var_os(SAYS)).as_ref()
}

fn named_by_windows() -> String {
    let Ok(name) = (unsafe { GetThreadDescription(GetCurrentThread()) }) else { return String::new() };
    let text = unsafe { name.to_string() }.unwrap_or_default();
    unsafe { LocalFree(Some(HLOCAL(name.0.cast()))) };
    text
}

fn adds(line: &str) {
    let test = std::env::args().skip_while(|word| word != "--exact").nth(1).unwrap_or_default();
    let role = std::env::var("COROQ_TEST_TAPE_ROLE").unwrap_or_default();
    let thread = named_by_windows();
    let line = format!("{}\t{test}\t{role}\t{thread}\t{line}\n", std::process::id());
    let file = std::fs::OpenOptions::new().append(true).create(true).open(into().expect(SAYS));
    file.and_then(|mut file| file.write_all(line.as_bytes())).expect(SAYS);
}

unsafe extern "system" fn say(_: D3D12_MESSAGE_CATEGORY, severity: D3D12_MESSAGE_SEVERITY, id: D3D12_MESSAGE_ID, text: PCSTR, _: *mut c_void) {
    if severity.0 <= D3D12_MESSAGE_SEVERITY_WARNING.0 {
        let text = unsafe { text.to_string() }.unwrap_or_default().replace(['\r', '\n', '\t'], " ");
        adds(&format!("{}\t{}\t{text}", severity.0, id.0));
    }
}

pub(super) fn over_a_card_of_the_tests_own() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("COROQ_D3D12_DEBUG").is_some() {
            let mut layer = None;
            unsafe { D3D12GetDebugInterface(&mut layer) }.expect("the debug layer asked for");
            unsafe { layer.expect("the debug layer asked for").EnableDebugLayer() };
        }
    });
}

pub(super) fn tells(device: &ID3D12Device) {
    if into().is_none() {
        return;
    }
    let messages = device.cast::<ID3D12InfoQueue1>();
    adds(match device.cast::<ID3D12InfoQueue>() {
        _ if messages.is_ok() => "opened\t\t",
        Ok(_) => "opened with a layer that this Windows cannot follow\t\t",
        Err(_) => "opened without the layer\t\t",
    });
    if let Ok(messages) = messages {
        let mut cookie = 0;
        unsafe { messages.RegisterMessageCallback(Some(say), D3D12_MESSAGE_CALLBACK_FLAG_NONE, std::ptr::null_mut(), &mut cookie) }
            .expect(SAYS);
    }
}

#[test]
fn what_the_layer_says_as_the_program_ends_is_written_too() {
    if is_the_child() {
        crate::host::install_warp();
        assert!(crate::host::host().is_some(), "the software card");
        return;
    }
    let file = std::env::temp_dir().join(format!("coroq-layer-says-{}.txt", std::process::id()));
    let mut child = a_process_for(module_path!(), "what_the_layer_says_as_the_program_ends_is_written_too", true);
    let output = child.env(SAYS, &file).env("COROQ_D3D12_DEBUG", "1").output().expect("a process");
    let told = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    assert!(output.status.success(), "{}\n{}", output.status, String::from_utf8_lossy(&output.stderr));
    assert!(told.contains("\topened\t\t\n") && told.contains("\tmain\t2\t0\t"), "{told}");
}

#[test]
fn direct3d_has_the_debug_layer_the_tests_ask_for() {
    let mut debug = None;
    let asked = unsafe { D3D12GetDebugInterface(&mut debug) };
    assert!(
        debug.is_some(),
        "Direct3D has no debug layer here ({asked:?}). The tests that ask for it, every scene of tape::tests among them, \
         pass whatever it would have said. Add Windows' optional feature \"Graphics Tools\": Direct3D refuses the layer of \
         bin/native/D3D12 too (COROQ_TEST_RUNTIME=shipped) where Windows lacks it."
    );
    let mut path = [0u16; 1024];
    let module = unsafe { GetModuleHandleW(w!("d3d12SDKLayers.dll")) }.expect("the file of the debug layer");
    let length = unsafe { GetModuleFileNameW(Some(module), &mut path) } as usize;
    let whose = if named() { "COROQ_TEST_RUNTIME" } else { "Windows" };
    let line = format!("the debug layer these tests ask for: that of {whose}, {}", String::from_utf16_lossy(&path[..length]));
    writeln!(std::io::stderr(), "{line}").expect("a line");
}
