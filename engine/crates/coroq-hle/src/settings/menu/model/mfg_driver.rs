use super::tr;
use crate::settings::{MFG_DRIVER, locale};
use coroq_gpu::overlay::adapter;
use coroq_gpu::presentation::framegen::{dlssfg, offer::Tier, unlocker};

pub(super) struct Limit {
    tier: Tier,
    ngx: u32,
    unlocked: bool,
    at_start: bool,
    enabled: bool,
    driver: Option<&'static str>,
}

impl Limit {
    pub(super) fn current() -> Self {
        let tier = adapter::current().unwrap_or(Tier::Unknown);
        let ngx = dlssfg::ngx_most();
        let enabled = *MFG_DRIVER;
        let driver = if enabled && tier == Tier::Rtx50 && matches!(ngx, 1 | 2) {
            adapter::nvidia_driver()
        } else {
            None
        };
        Self {
            tier,
            ngx,
            unlocked: unlocker::loaded(),
            at_start: unlocker::outcome().is_some_and(|o| o.reason_id == "rtx40_native_2x"),
            enabled,
            driver,
        }
    }

    pub(super) fn reason(&self, generated: u32, most: u32) -> Option<String> {
        if generated <= most {
            return None;
        }
        if self.tier == Tier::Rtx40 && most == 1 && !self.unlocked {
            return Some(format!(
                "{} {}",
                tr(if self.at_start { "fg.unlock_at_start" } else { "fg.unlock_in_launcher" }),
                tr("fg.unlocker_hint")
            ));
        }
        if !self.enabled || self.tier != Tier::Rtx50 || most != self.ngx || generated > 3 {
            return None;
        }
        let blocked = match self.ngx {
            1 => "×3/×4",
            2 => "×4",
            _ => return None,
        };
        let version = self
            .driver
            .map_or_else(|| "NVIDIA".to_owned(), |v| format!("NVIDIA {v}"));
        Some(locale::format(
            &tr("fg.mfg_driver"),
            &[&version, &format!("×{}", most + 1), blocked],
        ))
    }
}
