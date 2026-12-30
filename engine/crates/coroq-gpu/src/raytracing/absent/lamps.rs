// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use super::{failed, light};
use crate::host::HostList;
use crate::textures::resource::HostTexture;

const SWITCH: &str = "COROQ_RT_ABSENT_LAMPS";

const TRACES_THEIR_SHADOWS: &str = "b0f711280e298008";

pub(crate) const MASK_ENTRY: u32 = 6;

const LIT: f32 = 1.0;

static LAST: Mutex<Weak<HostTexture>> = Mutex::new(Weak::new());

fn wanted(value: Option<&str>) -> bool {
    !value.map(str::trim).is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("off"))
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var(SWITCH).ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: it could not start, so no ray finds the shadows of the far lamps: {} ({SWITCH})",
            if on {
                "their mask is filled once with light, and again when the title makes another"
            } else {
                "their mask keeps what the memory held, which may put them out"
            }
        );
        on
    })
}

pub(crate) fn left_without_rays(program: &str) -> bool {
    program == TRACES_THEIR_SHADOWS && failed() && on()
}

pub(crate) fn light(list: &HostList, mask: &Arc<HostTexture>) -> bool {
    static TIMES: AtomicU32 = AtomicU32::new(0);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if std::ptr::eq(last.as_ptr(), Arc::as_ptr(mask)) {
        return false;
    }
    if !light::record_share(list, &mask.texture, LIT) {
        left("the mask is not a 2D texture of one 16-bit float open to unordered access, or there is no pass for it");
        return false;
    }
    *last = Arc::downgrade(mask);
    let times = TIMES.fetch_add(1, Relaxed) + 1;
    if times.is_power_of_two() {
        let desc = unsafe { mask.texture.GetDesc() };
        tracing::info!(
            times,
            width = desc.Width,
            height = desc.Height,
            "host ray tracing: the mask of the far lamps' shadows is filled with light"
        );
    }
    true
}

pub(crate) fn left(why: &'static str) {
    static TIMES: AtomicU32 = AtomicU32::new(0);
    if (TIMES.fetch_add(1, Relaxed) + 1).is_power_of_two() {
        tracing::warn!(why, "host ray tracing: the mask of the far lamps' shadows is left as it is");
    }
}
