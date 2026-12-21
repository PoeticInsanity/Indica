//! Holds for retail settings that break the picture above a level.
//! Adapted from larp-more-better v0.6.3 (`crates/larp-hle/src/settings.rs`,
//! `clamp_ultra_setting`; GPL-3.0-or-later) via VGLALALA/vodka-rdna@c36dd0f.
//!
//! Each hold has a switch that lets the setting run as asked:
//!
//! | Setting | Held at | Why | Switch |
//! |---|---|---|---|
//! | `rt_directional_shadows` | Low | hair glows in sunlight above it | `LARP_RT_SUN_ABOVE_LOW=1` |
//! | `rt_local_shadows` | the title's own | blocky tiles from local lights above it | `LARP_RT_LOCAL_SHADOWS_ABOVE_RETAIL=1` |
//!
//! `LARP_ULTRA_HOLDS=0` turns both holds off at once.

use std::sync::OnceLock;

/// Which holds are lifted (each `true` lets its setting run as asked).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Free {
    pub sun: bool,
    pub local: bool,
}

impl Free {
    const ALL: Free = Free {
        sun: true,
        local: true,
    };

    /// `lifted`: `LARP_ULTRA_HOLDS` is off; `on` reads a switch.
    fn from(lifted: bool, on: impl Fn(&str) -> bool) -> Free {
        if lifted {
            return Free::ALL;
        }
        Free {
            sun: on("LARP_RT_SUN_ABOVE_LOW"),
            local: on("LARP_RT_LOCAL_SHADOWS_ABOVE_RETAIL"),
        }
    }
}

fn free() -> Free {
    static FREE: OnceLock<Free> = OnceLock::new();
    *FREE.get_or_init(|| {
        let words = ["0", "off", "false", "no", "1", "on", "true", "yes"];
        let lifted = larp_core::switch::word("LARP_ULTRA_HOLDS", &words)
            .is_some_and(|w| matches!(w, "0" | "off" | "false" | "no"));
        let free = Free::from(lifted, larp_core::switch::on);
        if free == Free::ALL {
            println!("settings       the retail setting holds are off (LARP_ULTRA_HOLDS=0)");
        }
        free
    })
}

/// The value to put for `key`, given what we wrote (`None`: nothing of ours)
/// and the title's own; `None` leaves the block as it is.
pub(super) fn value(key: &str, written: Option<f64>, title: Option<f64>) -> Option<f64> {
    value_with(key, written, title, free())
}

fn value_with(key: &str, written: Option<f64>, title: Option<f64>, free: Free) -> Option<f64> {
    let asked = written.or(title);
    let above_title = |w: Option<f64>| match (w, title) {
        (Some(w), Some(t)) if w > t => Some(t),
        _ => None,
    };
    let held = match key {
        "rt_directional_shadows" if !free.sun && asked.is_some_and(|v| v > 0.0) => Some((
            0.0,
            "rt_directional_shadows held at Low: above it hair glows in sunlight (LARP_RT_SUN_ABOVE_LOW=1 lets it run)",
        )),
        "rt_local_shadows" if !free.local => above_title(written).map(|t| {
            (
                t,
                "rt_local_shadows held at the title's own: local lights cast blocky tiles above it (LARP_RT_LOCAL_SHADOWS_ABOVE_RETAIL=1 lets it run)",
            )
        }),
        _ => None,
    };
    match held {
        Some((v, why)) => {
            say(key, why);
            Some(v)
        }
        None => written,
    }
}

/// Says each hold once a run.
fn say(key: &str, why: &str) {
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    if !said.iter().any(|k| k == key) {
        said.push(key.to_owned());
        println!("settings       {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::{Free, value_with};

    const HELD: Free = Free {
        sun: false,
        local: false,
    };

    #[test]
    fn retail_values_that_break_the_picture_are_held() {
        let v = |key, w, t| value_with(key, w, t, HELD);
        // Sun RT shadows: Low, whether ours or the title's asked for more.
        assert_eq!(v("rt_directional_shadows", Some(3.0), Some(0.0)), Some(0.0));
        assert_eq!(v("rt_directional_shadows", None, Some(2.0)), Some(0.0));
        assert_eq!(v("rt_directional_shadows", None, Some(0.0)), None);
        assert_eq!(v("rt_directional_shadows", Some(0.0), Some(2.0)), Some(0.0));
        // Local shadows: never above the title's own, and only ours is held.
        assert_eq!(v("rt_local_shadows", Some(3.0), Some(1.0)), Some(1.0));
        assert_eq!(v("rt_local_shadows", Some(0.0), Some(1.0)), Some(0.0));
        assert_eq!(v("rt_local_shadows", None, Some(3.0)), None);
        // Other settings pass.
        assert_eq!(v("global_illumination_quality", None, Some(3.0)), None);
        assert_eq!(v("shadow_quality", Some(3.0), Some(1.0)), Some(3.0));
        assert_eq!(v("shadow_quality", None, Some(1.0)), None);
    }

    #[test]
    fn each_switch_lifts_its_hold() {
        let free = Free::from(false, |name| name == "LARP_RT_SUN_ABOVE_LOW");
        assert!(free.sun && !free.local);
        assert_eq!(
            value_with("rt_directional_shadows", Some(3.0), Some(0.0), free),
            Some(3.0)
        );
        assert_eq!(value_with("rt_local_shadows", Some(3.0), Some(1.0), free), Some(1.0));
        let local = Free::from(false, |name| name == "LARP_RT_LOCAL_SHADOWS_ABOVE_RETAIL");
        assert!(!local.sun && local.local);
        assert_eq!(
            value_with("rt_directional_shadows", Some(3.0), Some(0.0), local),
            Some(0.0)
        );
        assert_eq!(value_with("rt_local_shadows", Some(3.0), Some(1.0), local), Some(3.0));
        let all = Free::from(true, |_| false);
        assert_eq!(all, Free::ALL);
        assert_eq!(value_with("rt_local_shadows", Some(3.0), Some(1.0), all), Some(3.0));
        assert_eq!(Free::from(false, |_| false), Free::default());
    }
}
