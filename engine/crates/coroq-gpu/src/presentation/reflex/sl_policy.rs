// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Limit {
    Off,
    Base,
    Output,
    Fixed(u32),
}

pub(super) fn parse_limit(value: &str) -> Limit {
    match value.trim() {
        "" | "0" | "off" => Limit::Off,
        "base" => Limit::Base,
        "output" => Limit::Output,
        other => match other.parse::<u32>() {
            Ok(us @ 1_000..=200_000) => Limit::Fixed(us),
            _ => {
                tracing::warn!(value, "Reflex: COROQ_SL_REFLEX_LIMIT is not off, base, output or 1000 to 200000 us; the Streamline limit stays off");
                Limit::Off
            }
        },
    }
}

pub(super) fn sl_limit_us(limit: Limit, on: bool, interval_us: u32, generated_each: u32) -> u32 {
    if !on || interval_us == 0 {
        return 0;
    }
    match limit {
        Limit::Off => 0,
        Limit::Base => interval_us,
        Limit::Output => interval_us.div_ceil(generated_each.saturating_add(1)),
        Limit::Fixed(us) => us,
    }
}

fn limit() -> Limit {
    static LIMIT: OnceLock<Limit> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        let limit = parse_limit(&std::env::var("COROQ_SL_REFLEX_LIMIT").unwrap_or_default());
        if limit != Limit::Off {
            tracing::info!(?limit, "Reflex: Streamline's frame limit follows COROQ_SL_REFLEX_LIMIT");
        }
        limit
    })
}

pub(super) fn limit_now(on: bool) -> u32 {
    let limit = limit();
    if limit == Limit::Off {
        return 0;
    }
    let generated_each = if limit == Limit::Output && crate::presentation::framegen::streamline::on() {
        crate::presentation::framegen::dlssfg::generated_each()
    } else {
        0
    };
    sl_limit_us(limit, on, crate::submission::frame::interval_us(), generated_each)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlSleep {
    Auto,
    Always,
    Off,
}

pub(super) fn parse_sl_sleep(value: &str) -> SlSleep {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => SlSleep::Auto,
        "1" | "on" | "true" | "always" => SlSleep::Always,
        "0" | "off" | "false" => SlSleep::Off,
        _ => {
            tracing::warn!(value, "Reflex: COROQ_SL_REFLEX_SLEEP is not auto, 1 or 0; auto is used");
            SlSleep::Auto
        }
    }
}

pub(super) const fn should_sl_sleep(
    policy: SlSleep,
    dlss_fg_running: bool,
    dlss_fg_unlocker: bool,
    sleep_under_unlocker: bool,
    limit_active: bool,
) -> bool {
    match policy {
        SlSleep::Auto => sleep_under_unlocker || !(dlss_fg_running && dlss_fg_unlocker) || limit_active,
        SlSleep::Always => true,
        SlSleep::Off => false,
    }
}

pub(super) fn parse_sleep_under_unlocker(value: Option<&str>) -> bool {
    value.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

pub(super) fn sleep_under_unlocker() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_sleep_under_unlocker(std::env::var("COROQ_SL_REFLEX_SLEEP_UNLOCKER").ok().as_deref());
        tracing::info!(
            on,
            "Reflex: {} (COROQ_SL_REFLEX_SLEEP_UNLOCKER)",
            if on {
                "in auto, Streamline's sleep keeps running while DLSS frame generation runs through the unlocker"
            } else {
                "in auto, Streamline's sleep is skipped while DLSS frame generation runs through the unlocker without a \
                 Streamline limit"
            }
        );
        on
    })
}

pub(super) fn sl_sleep_policy() -> SlSleep {
    static POLICY: OnceLock<SlSleep> = OnceLock::new();
    *POLICY.get_or_init(|| {
        let policy = parse_sl_sleep(&std::env::var("COROQ_SL_REFLEX_SLEEP").unwrap_or_default());
        match policy {
            SlSleep::Auto => tracing::info!(
                "Reflex: Streamline's sleep before each game tick follows the frame generation in use \
                 (COROQ_SL_REFLEX_SLEEP=auto; 1 always, 0 never)"
            ),
            SlSleep::Always => tracing::info!(
                "Reflex: Streamline's sleep runs before every game tick, also under the unlocker (COROQ_SL_REFLEX_SLEEP=1)"
            ),
            SlSleep::Off => tracing::info!(
                "Reflex: no Streamline sleep before the game ticks; its markers go on (COROQ_SL_REFLEX_SLEEP=0)"
            ),
        }
        policy
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_take_named_modes_and_bounded_microseconds() {
        for value in ["", "0", "off", "999", "200001", "-1000", "4294967296", "other"] {
            assert_eq!(parse_limit(value), Limit::Off, "{value}");
        }
        assert_eq!(parse_limit("base"), Limit::Base);
        assert_eq!(parse_limit("output"), Limit::Output);
        for us in [1_000, 16_667, 200_000] {
            assert_eq!(parse_limit(&us.to_string()), Limit::Fixed(us));
        }
    }

    #[test]
    fn the_limit_tracks_the_base_or_rounds_up_each_output_interval() {
        for limit in [Limit::Off, Limit::Base, Limit::Output, Limit::Fixed(12_000)] {
            assert_eq!(sl_limit_us(limit, false, 33_333, 1), 0);
            assert_eq!(sl_limit_us(limit, true, 0, 1), 0);
        }
        assert_eq!(sl_limit_us(Limit::Off, true, 33_333, 1), 0);
        assert_eq!(sl_limit_us(Limit::Base, true, 33_333, 1), 33_333);
        assert_eq!(sl_limit_us(Limit::Fixed(12_000), true, 33_333, 1), 12_000);
        assert_eq!(sl_limit_us(Limit::Output, true, 33_333, 0), 33_333);
        assert_eq!(sl_limit_us(Limit::Output, true, 33_333, 1), 16_667);
        assert_eq!(sl_limit_us(Limit::Output, true, 33_333, 3), 8_334);
        assert_eq!(sl_limit_us(Limit::Output, true, 33_333, u32::MAX), 1);
    }

    #[test]
    fn sleep_policies_parse_auto_always_off_and_invalid() {
        for value in ["", "auto", " AUTO ", "invalid", "2"] {
            assert_eq!(parse_sl_sleep(value), SlSleep::Auto, "{value}");
        }
        for value in ["1", "on", "ON", "true", "always", " True "] {
            assert_eq!(parse_sl_sleep(value), SlSleep::Always, "{value}");
        }
        for value in ["0", "off", "OFF", "false", " False "] {
            assert_eq!(parse_sl_sleep(value), SlSleep::Off, "{value}");
        }
    }

    #[test]
    fn the_sleep_keeps_running_under_the_unlocker_in_auto() {
        for unlocked in [false, true] {
            for running in [false, true] {
                for limited in [false, true] {
                    assert!(should_sl_sleep(SlSleep::Auto, running, unlocked, true, limited));
                }
            }
        }
        assert!(should_sl_sleep(SlSleep::Always, true, true, true, false));
        assert!(!should_sl_sleep(SlSleep::Off, true, true, true, true));
        assert!(!should_sl_sleep(SlSleep::Off, false, false, true, false));
    }

    #[test]
    fn the_former_rule_skips_only_while_unlocked_generation_runs_in_auto() {
        assert!(should_sl_sleep(SlSleep::Auto, false, false, false, false));
        assert!(should_sl_sleep(SlSleep::Auto, true, false, false, false));
        assert!(should_sl_sleep(SlSleep::Auto, false, true, false, false));
        assert!(!should_sl_sleep(SlSleep::Auto, true, true, false, false));
        assert!(should_sl_sleep(SlSleep::Auto, true, true, false, true));
        assert!(should_sl_sleep(SlSleep::Always, false, false, false, false));
        assert!(should_sl_sleep(SlSleep::Always, true, true, false, false));
        assert!(!should_sl_sleep(SlSleep::Off, false, false, false, false));
        assert!(!should_sl_sleep(SlSleep::Off, true, false, false, true));
    }

    #[test]
    fn the_unlocker_switch_is_on_unless_turned_off() {
        for value in [None, Some(""), Some("1"), Some("on"), Some("other")] {
            assert!(parse_sleep_under_unlocker(value), "{value:?}");
        }
        for value in ["0", "off", " OFF ", "false"] {
            assert!(!parse_sleep_under_unlocker(Some(value)), "{value}");
        }
    }
}
