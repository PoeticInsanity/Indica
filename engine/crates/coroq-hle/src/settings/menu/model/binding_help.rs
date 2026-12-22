use super::{tell, tr};
use crate::modules::input::gameinput::driving;
use crate::settings::bindings::{self, Action};
use crate::settings::profile::Profile;
use std::sync::LazyLock;

pub(super) fn for_action(action: Action, profile: &Profile) -> String {
    static HINT: LazyLock<bool> = LazyLock::new(|| {
        std::env::var_os("COROQ_DRIVING_LS_HINT").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"))
    });
    if !action.pad() {
        return tr(&format!("bind.{}.help", action.name()));
    }
    let shown = action == Action::LeftStickClick && *HINT && driving::installed();
    let horn = if shown { horn(profile, bindings::at(driving::HORN_PLACE)) } else { None };
    horn.map_or_else(String::new, |vk| tell("menu.keys.driving_ls", &[&bindings::key_label(vk)]))
}

fn horn(profile: &Profile, vk: u8) -> Option<u8> {
    let panel = [profile.hotkey, profile.cycle_key].contains(&vk);
    let other = Action::ALL.into_iter().any(|a| a != Action::LeftStickClick && profile.keys.keys(a).contains(&vk));
    (vk != 0 && !panel && !other).then_some(vk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_horn_is_named_only_when_no_other_key_takes_it() {
        let mut profile = Profile::default();
        assert_eq!(horn(&profile, 0), None);
        let free = (b'A'..=b'Z').find(|&vk| horn(&profile, vk).is_some());
        let taken = profile.keys.keys(Action::A)[0];
        assert!(taken == 0 || horn(&profile, taken).is_none());
        if let Some(free) = free {
            profile.hotkey = free;
            assert_eq!(horn(&profile, free), None);
        }
    }
}
