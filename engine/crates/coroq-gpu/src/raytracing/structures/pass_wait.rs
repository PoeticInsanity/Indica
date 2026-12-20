// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

use crate::host::HostList;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted(std::env::var("COROQ_RT_PASS_BARRIER").ok().as_deref());
        tracing::info!(
            on,
            "host ray tracing: {} (COROQ_RT_PASS_BARRIER)",
            if on {
                "the first decode or instance pass of a build call waits for every earlier write of its list, the \
                 title's included, behind one global UAV barrier"
            } else {
                "a build call's decode and instance passes wait only on the buffers the host names"
            }
        );
        on
    })
}

fn wanted(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

#[derive(Default)]
pub(super) struct PassWait {
    recorded: bool,
}

impl PassWait {
    pub(super) fn before_pass(&mut self, l: &HostList) -> bool {
        if !self.first(on()) {
            return false;
        }
        unsafe { l.list.ResourceBarrier(&[super::uav_barrier()]) };
        true
    }

    fn first(&mut self, on: bool) -> bool {
        on && !std::mem::replace(&mut self.recorded, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_records_one_barrier_before_its_first_pass() {
        let mut wait = PassWait::default();
        assert!(wait.first(true));
        assert!(!wait.first(true));
        assert!(!wait.first(true));
        let mut off = PassWait::default();
        assert!(!off.first(false));
        assert!(!off.first(false));
    }

    #[test]
    fn the_switch_is_on_unless_turned_off() {
        assert!(wanted(None) && wanted(Some("1")));
        assert!(!wanted(Some(" 0 ")) && !wanted(Some("False")));
    }
}
