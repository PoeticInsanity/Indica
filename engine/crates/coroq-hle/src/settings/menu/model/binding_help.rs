use super::{tell, tr};
use crate::modules::input::gameinput::driving;
use crate::settings::bindings::{self, Action, Context};
use crate::settings::profile::Profile;
use std::sync::LazyLock;

pub(super) fn for_action(action: Action, context: Context, profile: &Profile) -> String {
    static HINT: LazyLock<bool> = LazyLock::new(|| {
        std::env::var_os("COROQ_DRIVING_LS_HINT").is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"))
    });
    if !action.pad() {
        return tr(&format!("bind.{}.help", action.name()));
    }
    let shown = action == Action::LeftStickClick && *HINT && driving::installed();
    let horn = if shown { horn(profile, bindings::at(driving::HORN_PLACE)) } else { None };
    horn.map_or_else(
        || tr(&format!("bind.use.{}", use_of(action, context))),
        |vk| tell("menu.keys.driving_ls", &[&bindings::key_label(vk)]),
    )
}

fn use_of(action: Action, context: Context) -> &'static str {
    let (foot, wheel, air, menu) = (
        context == Context::OnFoot,
        matches!(context, Context::Vehicle | Context::Boat),
        context == Context::Aircraft,
        context == Context::Menu,
    );
    match action {
        Action::A if foot => "jump",
        Action::A if wheel => "handbrake",
        Action::A if menu => "confirm",
        Action::B if foot => "crouch",
        Action::B if wheel => "headlights",
        Action::B if air => "yaw_right",
        Action::B if menu => "back",
        Action::X if foot => "reload",
        Action::X if wheel => "melee",
        Action::X if air => "yaw_left",
        Action::Y if foot => "interact",
        Action::Y if wheel || air => "leave",
        Action::LeftShoulder => if menu { "tab_previous" } else { "weapon" },
        Action::RightShoulder if foot => "cover",
        Action::RightShoulder if wheel || air => "shoot",
        Action::RightShoulder if menu => "tab_next",
        Action::LeftTrigger if foot => "aim",
        Action::LeftTrigger if wheel => "brake",
        Action::LeftTrigger if air => "throttle_down",
        Action::RightTrigger if foot => "shoot",
        Action::RightTrigger if wheel => "accelerate",
        Action::RightTrigger if air => "throttle_up",
        Action::LeftStickClick if foot => "run",
        Action::LeftStickClick if wheel => "horn",
        Action::LeftStickClick if air => "gear",
        Action::RightStickClick if foot => "behind_zoom",
        Action::RightStickClick if !menu => "behind",
        Action::View => "map",
        Action::Menu => "pause",
        Action::DpadUp | Action::DpadDown | Action::DpadLeft | Action::DpadRight if menu => "select",
        Action::DpadUp => "phone",
        Action::DpadDown => "minimap",
        Action::MoveUp | Action::MoveDown | Action::MoveLeft | Action::MoveRight if menu => "select",
        Action::MoveUp | Action::MoveDown | Action::MoveLeft | Action::MoveRight if foot => "move",
        Action::MoveUp | Action::MoveDown if wheel => "lean",
        Action::MoveLeft | Action::MoveRight if wheel => "steer",
        Action::MoveUp | Action::MoveDown if air => "pitch",
        Action::MoveLeft | Action::MoveRight if air => "bank",
        Action::LookUp | Action::LookDown | Action::LookLeft | Action::LookRight if !menu => "look",
        _ => "other",
    }
}

fn horn(profile: &Profile, vk: u8) -> Option<u8> {
    let panel = [profile.hotkey, profile.cycle_key].contains(&vk);
    let other = Action::ALL.into_iter().any(|a| a != Action::LeftStickClick && profile.keys.keys(a).contains(&vk));
    (vk != 0 && !panel && !other).then_some(vk)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{lang::Lang, locale};

    #[test]
    fn every_button_says_what_it_does_in_every_situation_and_language() {
        let mut said = std::collections::BTreeSet::new();
        for (action, context) in Action::PAD.into_iter().flat_map(|action| Context::ALL.map(|context| (action, context))) {
            said.insert(use_of(action, context));
            let help = for_action(action, context, &Profile::default());
            assert_eq!(help, tr(&format!("bind.use.{}", use_of(action, context))), "{action:?}, {context:?}");
        }
        assert_eq!(said.len(), 39);
        for lang in Lang::ALL {
            for name in &said {
                assert!(locale::get(lang, &format!("bind.use.{name}")).is_some_and(|text| !text.trim().is_empty()), "{lang:?}, {name}");
            }
        }
        for (action, context, name) in [
            (Action::A, Context::OnFoot, "jump"),
            (Action::X, Context::OnFoot, "reload"),
            (Action::X, Context::Vehicle, "melee"),
            (Action::A, Context::Boat, "handbrake"),
            (Action::Y, Context::Aircraft, "leave"),
            (Action::LeftStickClick, Context::Vehicle, "horn"),
            (Action::RightShoulder, Context::Menu, "tab_next"),
            (Action::RightTrigger, Context::Passenger, "other"),
            (Action::DpadLeft, Context::OnFoot, "other"),
            (Action::DpadRight, Context::Vehicle, "other"),
        ] {
            assert_eq!(use_of(action, context), name, "{action:?}, {context:?}");
        }
    }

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
