// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::Win32::Graphics::Direct3D12::{
    ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource,
};

use super::{ahead, dlss, ffx, fsr};
use crate::device::object::This;

mod pass;

pub(crate) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| enabled_by(std::env::var("COROQ_DARK_ENTRY_FIX").ok().as_deref()))
}

fn enabled_by(value: Option<&str>) -> bool {
    value.map(str::trim) != Some("0")
}

static PASS: OnceLock<pass::Pass> = OnceLock::new();
static SHOWN_WITHOUT: AtomicBool = AtomicBool::new(false);

pub(crate) fn one_was_shown_without() -> bool {
    SHOWN_WITHOUT.swap(false, Ordering::Relaxed)
}

fn pass_of(device: &ID3D12Device) -> Option<&'static pass::Pass> {
    if PASS.get().is_none()
        && let Ok(made) = pass::Pass::new(device)
    {
        let _ = PASS.set(made);
    }
    PASS.get()
}

pub(super) fn prepare() {
    if let Some(host) = crate::host::made().filter(|_| enabled()) {
        pass_of(&host.device);
    }
}

#[derive(Default)]
pub(super) struct Recovery {
    restart: AtomicBool,
    pass: OnceLock<Option<&'static pass::Pass>>,
    recovered: OnceLock<()>,
    unavailable: OnceLock<()>,
    meanwhile: OnceLock<()>,
    without: AtomicU32,
}

impl Recovery {
    pub(super) fn dispatch(
        &self,
        enabled: bool,
        provider: &str,
        desc: *const u8,
        attempt: impl FnOnce(*const u8, bool) -> u32,
        native: impl FnOnce() -> bool,
    ) -> u32 {
        if !enabled {
            return attempt(desc, false);
        }
        let restart =
            self.restart.load(Ordering::Acquire) && self.restart.swap(false, Ordering::AcqRel);
        let result = if restart {
            let mut frame = unsafe { desc.cast::<fsr::DispatchUpscale>().read_unaligned() };
            frame.reset = 1;
            attempt((&raw const frame).cast(), true)
        } else {
            attempt(desc, false)
        };
        if result == ffx::OK {
            let images = if restart { self.without.swap(0, Ordering::Relaxed) } else { 0 };
            if images > 0 {
                tracing::info!(images, "upscaler: {provider} is back, after the images shown without it while a part was made");
            }
            return result;
        }

        self.restart.store(true, Ordering::Release);
        if native() {
            self.recovered.get_or_init(|| {
                tracing::warn!(
                    provider,
                    result,
                    "upscaler: using current native colour after reconstruction failed"
                );
            });
            ffx::OK
        } else {
            self.unavailable.get_or_init(|| {
                tracing::warn!(
                    provider,
                    result,
                    "upscaler: native resolve unavailable after reconstruction failed"
                );
            });
            result
        }
    }

    pub(super) fn meanwhile(&self, desc: *const u8, maker: &str, seen: bool) -> bool {
        let made = self.native(desc);
        if made {
            self.went_without(seen);
        }
        if made && seen {
            self.meanwhile.get_or_init(|| {
                tracing::info!("upscaler: {maker}'s runtime is making a feature; the pictures go on in the title's own colour until it is made (said once)");
            });
        }
        made
    }

    fn went_without(&self, seen: bool) {
        self.without.fetch_add(1, Ordering::Relaxed);
        SHOWN_WITHOUT.fetch_or(seen, Ordering::Relaxed);
        self.restart.store(true, Ordering::Release);
    }

    pub(super) fn native(&self, desc: *const u8) -> bool {
        let frame = unsafe { desc.cast::<fsr::DispatchUpscale>().read_unaligned() };
        let title_list = frame.command_list as This;
        let color = frame.resources[0];
        let output = frame.resources[fsr::OUTPUT_SLOT];
        let Some(host) = crate::host::made() else {
            return false;
        };
        if unsafe { host.device.GetDeviceRemovedReason() }.is_err() {
            return false;
        }
        let mut recorded = false;
        crate::submission::list::with_state(title_list, |list, state| {
            crate::presentation::framegen::dlssfg::without_reconstruction(title_list);
            if !compatible(color, output) {
                return;
            }
            let _native = list.list.native_section();
            let (Some(source), Some(target)) = (
                dlss::input_resource(list, color.resource as This),
                dlss::output_resource(list, output.resource as This),
            ) else {
                return;
            };
            let Some(held) = self.resolve(&host.device, &list.list, source, target, &frame) else {
                return;
            };
            list.hold(Box::new(held));
            state.after_foreign(list);
            crate::memory::copy_back::origin::dispatched(
                list.id(),
                color.resource as This,
                output.resource as This,
            );
            recorded = true;
        });
        recorded
    }

    fn resolve(
        &self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        source: &ID3D12Resource,
        target: &ID3D12Resource,
        frame: &fsr::DispatchUpscale,
    ) -> Option<pass::Held> {
        let pass = (*self.pass.get_or_init(|| pass_of(device)))?;
        let jitter = drawn_off_by(frame.jitter, ahead::goes_on_in_play());
        pass.record(device, list, (source, target), frame.render, frame.upscale, jitter)
    }
}

fn drawn_off_by(jitter: [f32; 2], told: bool) -> [f32; 2] {
    jitter.map(|side| if told && side.is_finite() { side } else { 0.0 })
}

fn compatible(color: ffx::Resource, output: ffx::Resource) -> bool {
    !color.resource.is_null()
        && !output.resource.is_null()
        && color.resource != output.resource
        && matches!(
            color.state,
            ffx::STATE_COMPUTE_READ | ffx::STATE_PIXEL_COMPUTE_READ
        )
        && output.state == ffx::STATE_UNORDERED_ACCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jitter_that_is_no_number_moves_nothing() {
        assert_eq!(drawn_off_by([0.25, -0.375], true), [0.25, -0.375]);
        assert_eq!(drawn_off_by([f32::NAN, -0.375], true), [0.0, -0.375]);
        assert_eq!(drawn_off_by([0.25, f32::INFINITY], true), [0.25, 0.0]);
        assert_eq!(drawn_off_by([0.25, -0.375], false), [0.0; 2]);
    }

    #[test]
    fn only_an_image_the_player_sees_is_told_as_shown_without() {
        let recovery = Recovery::default();
        recovery.went_without(false);
        assert!(!one_was_shown_without() && recovery.restart.load(Ordering::Relaxed));
        recovery.went_without(true);
        recovery.went_without(false);
        assert!(one_was_shown_without() && !one_was_shown_without(), "once");
        assert_eq!(recovery.without.load(Ordering::Relaxed), 3);
    }
}
