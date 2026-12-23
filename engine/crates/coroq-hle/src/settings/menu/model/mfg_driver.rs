use super::fg_reason::{MFG_UNLOCKER_ENV, mfg_unlocker_env};
use super::{launch, tell, tr};
use crate::settings::{MFG_DRIVER, State, editor, locale};
use coroq_gpu::overlay::adapter;
use coroq_gpu::presentation::framegen::{dlssfg, offer::Tier, unlocker};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unlock {
    Loaded,
    Forced,
    Off,
    Next,
    WithThePick,
    NotLoaded,
}

impl Unlock {
    fn now(s: &State) -> Self {
        let native = unlocker::outcome().is_some_and(|o| o.reason_id == "rtx40_native_2x");
        let forced = mfg_unlocker_env() == Some(false);
        Self::of(unlocker::loaded(), forced, launch(s).mfg_unlocker_off, editor::startup().mfg_unlocker_off, native)
    }

    fn of(loaded: bool, forced: bool, off: bool, off_at_start: bool, native: bool) -> Self {
        match (loaded, forced, off, off_at_start, native) {
            (true, ..) => Unlock::Loaded,
            (_, true, ..) => Unlock::Forced,
            (_, _, true, ..) => Unlock::Off,
            (_, _, _, true, _) => Unlock::Next,
            (.., true) => Unlock::WithThePick,
            _ => Unlock::NotLoaded,
        }
    }

    fn reason(self) -> Option<String> {
        let unofficial = |said: String| format!("{said} {}", tr("fg.unlocker_hint"));
        match self {
            Unlock::Loaded => None,
            Unlock::Forced => Some(tell("menu.status.forced", &[MFG_UNLOCKER_ENV])),
            Unlock::Off => Some(unofficial(tell("fg.route.turn_on", &[&tr("menu.mfg_unlocker")]))),
            Unlock::Next => Some(tr("fg.unlock_next")),
            Unlock::WithThePick => Some(unofficial(tr("fg.unlock_at_start"))),
            Unlock::NotLoaded => Some(tr("fg.unlock_not_loaded")),
        }
    }
}

pub(super) struct Limit {
    tier: Tier,
    ngx: u32,
    unlock: Unlock,
    enabled: bool,
    driver: Option<&'static str>,
}

impl Limit {
    pub(super) fn current(s: &State) -> Self {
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
            unlock: Unlock::now(s),
            enabled,
            driver,
        }
    }

    pub(super) fn reason(&self, generated: u32, most: u32) -> Option<String> {
        if generated <= most {
            return None;
        }
        if self.tier == Tier::Rtx40
            && most == 1
            && let Some(why) = self.unlock.reason()
        {
            return Some(why);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_rtx_40_that_stays_at_two_says_what_to_do_from_here() {
        let of = |forced, off, off_at_start, native| Unlock::of(false, forced, off, off_at_start, native);
        assert_eq!(Unlock::of(true, false, true, false, false), Unlock::Loaded);
        assert_eq!(of(true, true, true, false), Unlock::Forced);
        assert_eq!(of(false, true, true, false), Unlock::Off);
        assert_eq!(of(false, true, false, false), Unlock::Off);
        assert_eq!(of(false, false, true, false), Unlock::Next);
        assert_eq!(of(false, false, false, true), Unlock::WithThePick);
        assert_eq!(of(false, false, false, false), Unlock::NotLoaded);
        let card = |unlock| Limit { tier: Tier::Rtx40, ngx: 1, unlock, enabled: true, driver: None };
        let ways = [Unlock::Forced, Unlock::Off, Unlock::Next, Unlock::WithThePick, Unlock::NotLoaded];
        let said = ways.map(|unlock| card(unlock).reason(2, 1).expect("a reason"));
        for (at, one) in said.iter().enumerate() {
            assert!(said[..at].iter().all(|other| other != one), "{one}");
        }
        assert!(said[1].contains(&tr("menu.mfg_unlocker")), "the row that turns it on is in this menu: {}", said[1]);
        assert_eq!(card(Unlock::Off).reason(1, 1), None);
        assert_eq!(card(Unlock::Loaded).reason(2, 1), None);
    }
}
