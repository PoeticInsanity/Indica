//! Single versioned feature policy for Indica 0.2.0-exp.4.
//!
//! The policy is applied before launcher or runtime settings are consumed.
//! Saved user preferences are preserved separately from the effective state:
//! an unavailable or unverified feature is reported as ignored and falls back
//! to the documented Stock/Off/Auto behavior regardless of UI state, migrated
//! profiles, command line switches, or inherited environment variables.

/// Build/designation covered by this policy.
pub const BUILD_VERSION: &str = "0.2.0-exp.4";
/// Stable identifier logged by the launcher and runtime.
pub const POLICY_ID: &str = "indica-exp.4-feature-policy-v1";
/// Bump when effective availability or defaults in this file change.
pub const POLICY_VERSION: u32 = 1;

/// Raw Reflections backend availability. 0.2.0-exp.4 keeps the backend
/// visible as an unavailable option because the required matched gameplay
/// acceptance checks are not yet verified for this build.
pub const RAW_REFLECTIONS_AVAILABLE: bool = false;
/// Deferred Light denoiser availability.
pub const LIGHT_DENOISER_AVAILABLE: bool = false;
/// Deferred Raw Sun Shadow Reconstruction availability.
pub const RAW_SUN_AVAILABLE: bool = false;
/// Unverified CPU placement overrides stay off (Auto on the 0.2.0-exp.4 line).
pub const CPU_PLACEMENT_OVERRIDES_AVAILABLE: bool = false;
/// Unverified title-thread priority overrides stay off.
pub const TITLE_PRIORITY_OVERRIDES_AVAILABLE: bool = false;
/// Unverified translator thread-count overrides stay off.
pub const TRANSLATOR_THREAD_OVERRIDES_AVAILABLE: bool = false;

pub const RAW_REFLECTIONS_REASON: &str =
    "Raw Reflections is unavailable in 0.2.0-exp.4 because matched gameplay acceptance is not verified; using Stock.";
pub const LIGHT_DENOISER_REASON: &str =
    "Light denoiser is unavailable in 0.2.0-exp.4; using Stock.";
pub const RAW_SUN_REASON: &str =
    "Raw Sun Shadow Reconstruction is unavailable in 0.2.0-exp.4; using Off.";
pub const CPU_PLACEMENT_REASON: &str =
    "CPU placement overrides are unavailable in 0.2.0-exp.4; using Auto.";
pub const TITLE_PRIORITY_REASON: &str =
    "List translator priority overrides are unavailable in 0.2.0-exp.4; using Auto.";
pub const TRANSLATOR_THREADS_REASON: &str =
    "Translator thread overrides are unavailable in 0.2.0-exp.4; using Auto.";

/// Effective Ray Reconstruction denoiser. Raw is only effective when enabled
/// by this policy; Light is reserved and always resolves to Stock.
pub fn effective_rr_denoiser(requested: &str) -> &'static str {
    if RAW_REFLECTIONS_AVAILABLE && requested.trim().eq_ignore_ascii_case("raw") {
        "raw"
    } else {
        "stock"
    }
}

/// Effective Raw Sun Shadow Reconstruction state.
pub fn effective_sun_rr(_requested: bool) -> bool {
    RAW_SUN_AVAILABLE
}

/// Effective CPU placement selector.
pub fn effective_cpu_placement(_requested: &str) -> &'static str {
    "auto"
}

/// Effective list translator priority selector.
pub fn effective_list_priority(_requested: &str) -> &'static str {
    "auto"
}

/// Effective translator thread selector.
pub fn effective_translator_threads(_requested: &str) -> &'static str {
    "auto"
}

/// True when a saved/runtime requested value is not the effective value and
/// should be logged as ignored by the policy.
pub fn rr_denoiser_ignored(requested: &str) -> bool {
    !requested.trim().eq_ignore_ascii_case(effective_rr_denoiser(requested))
}

pub fn sun_rr_ignored(requested: bool) -> bool {
    requested != effective_sun_rr(requested)
}

pub fn cpu_placement_ignored(requested: &str) -> bool {
    !requested.eq_ignore_ascii_case(effective_cpu_placement(requested))
}

pub fn list_priority_ignored(requested: &str) -> bool {
    !requested.eq_ignore_ascii_case(effective_list_priority(requested))
}

pub fn translator_threads_ignored(requested: &str) -> bool {
    !requested.eq_ignore_ascii_case(effective_translator_threads(requested))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp4_policy_blocks_unavailable_and_unverified_features() {
        assert_eq!(BUILD_VERSION, "0.2.0-exp.4");
        assert_eq!(POLICY_ID, "indica-exp.4-feature-policy-v1");
        assert_eq!(POLICY_VERSION, 1);
        assert!(!RAW_REFLECTIONS_AVAILABLE);
        assert!(!LIGHT_DENOISER_AVAILABLE);
        assert!(!RAW_SUN_AVAILABLE);
        assert!(!CPU_PLACEMENT_OVERRIDES_AVAILABLE);
        assert!(!TITLE_PRIORITY_OVERRIDES_AVAILABLE);
        assert!(!TRANSLATOR_THREAD_OVERRIDES_AVAILABLE);
        for requested in ["stock", "raw", "RAW", "light", "Light", "other", ""] {
            assert_eq!(effective_rr_denoiser(requested), "stock", "{requested}");
        }
        assert!(!effective_sun_rr(true));
        assert!(!effective_sun_rr(false));
        for requested in ["auto", "x3d", "generic", "X3D"] {
            assert_eq!(effective_cpu_placement(requested), "auto", "{requested}");
        }
        for requested in ["auto", "on", "legacy", "ON"] {
            assert_eq!(effective_list_priority(requested), "auto", "{requested}");
        }
        for requested in ["auto", "4", "6", "8"] {
            assert_eq!(effective_translator_threads(requested), "auto", "{requested}");
        }
        for reason in [
            RAW_REFLECTIONS_REASON,
            LIGHT_DENOISER_REASON,
            RAW_SUN_REASON,
            CPU_PLACEMENT_REASON,
            TITLE_PRIORITY_REASON,
            TRANSLATOR_THREADS_REASON,
        ] {
            assert!(reason.contains("0.2.0-exp.4"));
            assert!(reason.contains("using "));
        }
    }

    #[test]
    fn ignored_request_predicates_report_saved_preferences_accurately() {
        assert!(rr_denoiser_ignored("raw"));
        assert!(rr_denoiser_ignored("light"));
        assert!(!rr_denoiser_ignored("stock"));
        assert!(!rr_denoiser_ignored("STOCK"));
        assert!(sun_rr_ignored(true));
        assert!(!sun_rr_ignored(false));
        assert!(cpu_placement_ignored("x3d"));
        assert!(cpu_placement_ignored("generic"));
        assert!(!cpu_placement_ignored("auto"));
        assert!(list_priority_ignored("on"));
        assert!(list_priority_ignored("legacy"));
        assert!(!list_priority_ignored("auto"));
        assert!(translator_threads_ignored("6"));
        assert!(translator_threads_ignored("4"));
        assert!(!translator_threads_ignored("auto"));
    }
}
