// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

pub const DRIVER: &str = "driver_too_old";
pub const CARD: &str = "not_on_this_card";
pub const BUILD: &str = "game_build";
pub const FAILED: &str = "failed";

pub const DLSS_OLD_DRIVER: &str = "DLSS needs a newer driver";
pub const DLSS_NOT_HERE: &str = "DLSS is not available";
pub const FSR_NOT_HERE: &str = "the FidelityFX runtime offers no upscaler on this device";
pub const NOT_HOOKED: &str = "a hook of the title's upscaler was not placed";
pub const NO_HOOKS: &str = "no hooks for this build";
pub const NO_IMPORT: &str = "no import";
const XESS_DRIVER: [&str; 2] = ["the driver does not run XeSS", "the driver is older than XeSS"];
const XESS_CARD: &str = "the card does not run XeSS";

pub fn id_of(why: &str) -> &'static str {
    let said = |begins: &[&str]| begins.iter().any(|b| why.starts_with(b));
    if said(&[DLSS_OLD_DRIVER]) || said(&XESS_DRIVER) {
        DRIVER
    } else if said(&[DLSS_NOT_HERE, FSR_NOT_HERE, XESS_CARD]) {
        CARD
    } else if said(&[NOT_HOOKED, NO_HOOKS, NO_IMPORT]) {
        BUILD
    } else {
        FAILED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_refusal_is_told_by_what_the_player_can_do_about_it() {
        assert_eq!(id_of(DLSS_OLD_DRIVER), DRIVER);
        assert_eq!(id_of(&format!("{DLSS_NOT_HERE} (SuperSampling.Available Some(0))")), CARD);
        assert_eq!(id_of(&format!("{FSR_NOT_HERE} (FidelityFX 2.1)")), CARD);
        assert_eq!([NOT_HOOKED, NO_HOOKS, "no import ffxQuery"].map(id_of), [BUILD; 3]);
        assert_eq!(["NGX init refused (0xbad00001; core 1)", "Upscaler runtime unavailable", ""].map(id_of), [FAILED; 3]);
    }
}
