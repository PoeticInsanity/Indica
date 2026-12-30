// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::Instant;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
};

use super::super::super::haptics::radio::{LINK_LEAST, LinkCheck, Radio};
use super::super::super::haptics::{self, Feel};
use super::write;

pub(super) struct Stream {
    pub radio: Arc<Radio>,
    check: Option<LinkCheck>,
}

impl Stream {
    pub fn start(device: &OwnedHandle, longest_output: usize, radio: Radio) -> Option<Stream> {
        let radio = Arc::new(radio);
        let writes = radio.clone();
        let started = device.try_clone().and_then(|device| {
            std::thread::Builder::new()
                .name("coroq-ps-haptics".into())
                .spawn(move || {
                    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
                    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
                    if !event.is_null() {
                        writes.run(longest_output, |report| {
                            write(device.as_raw_handle(), event, report)
                        });
                        unsafe { CloseHandle(event) };
                    }
                    writes.close();
                })
        });
        match started {
            Ok(thread) => radio.wakes(thread.thread().clone()),
            Err(error) => {
                tracing::warn!(%error, "DualSense vibration: no thread for its samples over Bluetooth");
                return None;
            }
        }
        let check = (haptics::feel() != Feel::On).then(LinkCheck::default);
        if check.is_none() {
            radio.ready();
        }
        Some(Stream { radio, check })
    }

    pub fn received(&mut self, now: Instant) {
        let Some(rate) = self.check.as_mut().and_then(|check| check.report(now)) else {
            return;
        };
        self.check = None;
        if rate >= LINK_LEAST {
            self.radio.ready();
            tracing::info!(rate, "DualSense: the Bluetooth link carries the samples for the pad's actuators and speaker");
        } else {
            self.radio.close();
            tracing::info!(
                rate,
                least = LINK_LEAST,
                "DualSense: the pad's emulation plays the motors, and the PC the speaker's sounds: this Bluetooth link brings \
                 too few input reports a second to carry samples as well"
            );
        }
    }

    pub fn stalled(&self) {
        if self.radio.speaking() {
            self.radio.hush();
            tracing::info!(
                "DualSense speaker: the PC plays everything: the pad's input stopped while its sounds went out over Bluetooth"
            );
        } else if self.radio.streaming() {
            self.radio.close();
            tracing::info!(
                "DualSense vibration: the pad's emulation plays the motors: the pad's input stopped while its samples \
                 went out over Bluetooth"
            );
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.radio.close();
    }
}
