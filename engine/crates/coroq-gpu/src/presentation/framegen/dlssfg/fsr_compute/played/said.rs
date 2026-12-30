// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::fmt::{Debug, Write as _};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, PCSTR};
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
};

use super::held;

const NO_SCREEN_WITHOUT_A_WINDOW: &str = "GetContainingOutput";
const STOP_AT_A_MESSAGE: i32 = 0x87D;
pub(super) const TOO_LATE: &str = "after the last look: ";
pub(super) const NO_LAYER: &str = "no debug layer of Direct3D 12 on this PC: what it would say of the lists is not looked at";

static FAULTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STOPS: AtomicU32 = AtomicU32::new(0);
static JUDGED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn goes_on(exception: *mut EXCEPTION_POINTERS) -> i32 {
    if unsafe { (*(*exception).ExceptionRecord).ExceptionCode } != STOP_AT_A_MESSAGE {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    STOPS.fetch_add(1, Relaxed);
    EXCEPTION_CONTINUE_EXECUTION
}

struct Aloud;

#[derive(Default)]
struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, " {value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}

impl Subscriber for Aloud {
    fn enabled(&self, of: &Metadata<'_>) -> bool {
        *of.level() <= Level::INFO
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut line = Line::default();
        event.record(&mut line);
        let level = event.metadata().level();
        if *level <= Level::WARN || ["frame generation", "neural"].iter().any(|of| line.0.contains(of)) {
            println!("said: {level}{}", line.0);
        }
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

pub(super) fn aloud() {
    tracing::subscriber::set_global_default(Aloud).expect("the only listener");
    unsafe { AddVectoredExceptionHandler(1, Some(goes_on)) };
}

unsafe extern "system" fn fault(
    _: D3D12_MESSAGE_CATEGORY,
    severity: D3D12_MESSAGE_SEVERITY,
    id: D3D12_MESSAGE_ID,
    text: PCSTR,
    _: *mut core::ffi::c_void,
) {
    let (least, when) = match JUDGED.load(Relaxed) {
        false => (D3D12_MESSAGE_SEVERITY_WARNING, ""),
        true => (D3D12_MESSAGE_SEVERITY_ERROR, TOO_LATE),
    };
    if severity.0 <= least.0 {
        let line = format!("{when}{} (severity {}): {}", id.0, severity.0, unsafe { text.to_string() }.unwrap_or_default());
        println!("{line}");
        held(&FAULTS).push(line);
    }
}

fn of_the_screen() -> windows::core::Result<IDXGIInfoQueue> {
    unsafe { DXGIGetDebugInterface1(0) }
}

pub(super) fn by_the_debug_layers(device: &ID3D12Device) {
    let Ok(messages) = device.cast::<ID3D12InfoQueue1>() else { return println!("{NO_LAYER}") };
    let (alone, mut cookie) = (std::ptr::null_mut(), 0);
    unsafe { messages.RegisterMessageCallback(Some(fault), D3D12_MESSAGE_CALLBACK_FLAG_NONE, alone, &mut cookie) }.expect("a callback");
}

fn from_the_screen(messages: &IDXGIInfoQueue) -> BTreeSet<String> {
    let message = |at: u64| unsafe {
        let mut bytes = 0;
        messages.GetMessage(DXGI_DEBUG_DXGI, at, None, &mut bytes).ok()?;
        let mut room = vec![0u64; bytes.div_ceil(size_of::<u64>())];
        let message = room.as_mut_ptr().cast::<DXGI_INFO_QUEUE_MESSAGE>();
        messages.GetMessage(DXGI_DEBUG_DXGI, at, Some(message), &mut bytes).ok()?;
        let message = message.read();
        let text = std::slice::from_raw_parts(message.pDescription, message.DescriptionByteLength.saturating_sub(1));
        let counts = message.Severity.0 <= DXGI_INFO_QUEUE_MESSAGE_SEVERITY_WARNING.0;
        counts.then(|| format!("DXGI {} (severity {}): {}", message.ID, message.Severity.0, String::from_utf8_lossy(text)))
    };
    (0..unsafe { messages.GetNumStoredMessages(DXGI_DEBUG_DXGI) }).filter_map(message).collect()
}

pub(super) fn faults() -> Vec<String> {
    JUDGED.store(true, Relaxed);
    let of_the_screen = of_the_screen().map(|messages| from_the_screen(&messages)).unwrap_or_default();
    println!("stops of the debug layers: {}", STOPS.load(Relaxed));
    of_the_screen.iter().for_each(|line| println!("{line}"));
    let mut faults = std::mem::take(&mut *held(&FAULTS));
    faults.extend(of_the_screen.into_iter().filter(|line| !line.contains(NO_SCREEN_WITHOUT_A_WINDOW)));
    faults
}
