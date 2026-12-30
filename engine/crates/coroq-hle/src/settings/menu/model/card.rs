use super::fg_reason::fg_route_shown;
use super::locks::refused;
use super::{number, tr};
use crate::framewarp;
use coroq_game::settings::Target;
use coroq_gpu::{
    memory::card_budget,
    overlay::adapter,
    platform,
    presentation::{
        antilag,
        framegen::{
            another_presents,
            dlssfg::{self, Generator},
            offer::{self, Tier},
            swap_maker, unlocker, xefg, xefg_mfg,
        },
        low_latency::{self, Row, Unarmed},
        middle_image, reflex,
        upscale::{dlss, int8, nr},
    },
};

#[cfg(any(test, feature = "overlay-shot"))]
thread_local! {
    static SIMULATED: std::cell::Cell<Option<Tier>> = const { std::cell::Cell::new(None) };
    pub(in crate::settings::menu) static EXTRA_IMAGE_WAITS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    static OWN_WAIT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    pub(in crate::settings::menu) static ANOTHER_PRESENTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static AMD_DRIVER_CAN_PACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static UNDER_TEN_GB: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static NO_ROOM_BESIDE_A_GENERATOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static GENERATED_WITH_THE_EXTRA_FRAMES: std::cell::Cell<Option<middle_image::Generated>> =
        const { std::cell::Cell::new(None) };
    pub(in crate::settings::menu) static GENERATION_PAUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static NEURAL_WITHOUT_THE_EXTRA_FRAMES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static LEFT_OUT_BY_FSR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static NO_LIGHTER_FILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static NO_RATES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static GIVEN_UP: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
    pub(in crate::settings::menu) static OWN_FILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(in crate::settings::menu) static STREAMLINE_PRESENTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn warp_waits() -> bool {
    #[cfg(test)]
    if ANOTHER_PRESENTS.get() {
        return true;
    }
    another_presents()
}

pub(super) fn amd_driver_can_pace() -> bool {
    #[cfg(test)]
    if AMD_DRIVER_CAN_PACE.get() {
        return true;
    }
    swap_maker::amd_driver_can_pace()
}

pub(super) fn generation_paused() -> bool {
    #[cfg(test)]
    if GENERATION_PAUSED.get() {
        return true;
    }
    dlssfg::paused_after_losses()
}

pub(super) fn generated_with_the_extra_frames() -> middle_image::Generated {
    #[cfg(test)]
    if let Some(told) = GENERATED_WITH_THE_EXTRA_FRAMES.get() {
        return told;
    }
    middle_image::generated_asked()
}

pub(super) fn takes_the_extra_frames() -> middle_image::Takes {
    let takes = middle_image::takes(tier().unwrap_or(Tier::Unknown));
    #[cfg(test)]
    if LEFT_OUT_BY_FSR.get() {
        return middle_image::Takes { fsr: false, ..takes };
    }
    takes
}

pub(super) fn neural_with_the_extra_frames() -> bool {
    #[cfg(test)]
    if NEURAL_WITHOUT_THE_EXTRA_FRAMES.get() {
        return false;
    }
    middle_image::neural_asked()
}

pub(super) fn room_beside_a_generator() -> bool {
    #[cfg(test)]
    if NO_ROOM_BESIDE_A_GENERATOR.get() {
        return false;
    }
    middle_image::room_beside_a_generator()
}

pub(super) fn generator_by_itself(s: &super::State) -> Generator {
    match own_generator(s) {
        Some("xess") => Generator::Xess,
        Some("fsr") => Generator::Fsr,
        _ if preview() => Generator::Dlss,
        _ => dlssfg::by_itself(),
    }
}

pub(super) fn under_ten_gb() -> bool {
    #[cfg(test)]
    if UNDER_TEN_GB.get() {
        return true;
    }
    adapter::under_ten_gb()
}

pub(in crate::settings::menu) fn tier() -> Option<Tier> {
    if !*adapter::ENABLED {
        return None;
    }
    #[cfg(any(test, feature = "overlay-shot"))]
    if let Some(card) = SIMULATED.get() {
        return Some(card);
    }
    Some(adapter::current().unwrap_or(Tier::Unknown))
}

pub(super) fn reflex_visible() -> bool {
    tier().is_none_or(|t| reflex::offered_on(adapter::nvidia(t)))
}

pub(super) fn latency_row() -> Option<Row> {
    if !low_latency::one_row() {
        return None;
    }
    let row = match tier() {
        Some(Tier::Amd) => Some(Row::AntiLag),
        Some(Tier::Intel) => Some(Row::Xell),
        Some(_) => None,
        None => low_latency::row(),
    };
    row.filter(|&r| r != Row::Reflex)
}

fn own_wait(row: Row) -> bool {
    #[cfg(test)]
    if let Some(on) = OWN_WAIT.get() {
        return on;
    }
    low_latency::own_wait_beside(row)
}

pub(in crate::settings::menu) fn latency_beside() -> Option<Row> {
    latency_row().filter(|&row| own_wait(row))
}

fn maker_set(row: Row) -> Option<(&'static str, bool)> {
    let set = low_latency::maker_switched(row).filter(|_| !preview())?;
    let by_the_launcher = set.1 && super::editor::startup().vendor_latency;
    (!by_the_launcher).then_some(set)
}

pub(super) fn latency_by_maker(s: &super::State, row: Row) -> bool {
    maker_set(row).map_or_else(|| super::launch(s).vendor_latency, |(_, on)| on)
}

pub(super) fn own_wait_lock(row: Row) -> Option<String> {
    maker_set(row).filter(|&(_, on)| on).map(|(switch, _)| super::tell("menu.status.forced", &[&format!("{switch}=1")]))
}

pub(super) fn latency_on(s: &super::State, i: usize) -> bool {
    super::choices::in_force(s, i).is_none_or(|k| s.opts[i].def.choices[k].value != 0.0)
}

pub(super) fn latency_visible() -> bool {
    if latency_beside().is_some() {
        return true;
    }
    match latency_row() {
        Some(Row::AntiLag) => {
            preview()
                || antilag::unavailable().is_none()
                || (antilag::reporting() && antilag::state().is_some())
        }
        Some(_) => true,
        None => reflex_visible(),
    }
}

pub(super) fn latency_lock(row: Row) -> Option<String> {
    if preview() {
        return None;
    }
    match row {
        Row::Reflex => None,
        Row::AntiLag => match antilag::state().filter(|state| state.locked())? {
            antilag::State::Bypassed => match antilag::unarmed() {
                Some(why @ Unarmed::Switched(_)) => Some(switched_note(why)),
                Some(Unarmed::OnRequest(_)) => None,
                None => Some(tr("menu.antilag.bypassed")),
            },
            state => Some(tr(state.label())),
        },
        Row::Xell => match low_latency::xell_armed() {
            Err(why @ Unarmed::Switched(_)) => Some(switched_note(why)),
            Err(Unarmed::OnRequest(_)) => None,
            Ok(()) => low_latency::xell_unavailable().map(refused),
        },
    }
}

fn xess_generates_next(s: &super::State) -> bool {
    let generates = super::word(s, "frame_generation").is_some_and(|word| word != "off");
    super::word(s, "frame_generator").map_or_else(|| generates && own_generator(s) == Some("xess"), |word| word == "xess")
}

pub(super) fn latency_waits(s: &super::State, row: Row) -> bool {
    if preview() {
        return row.own_switch().is_some() && !(row == Row::Xell && xess_generates_next(s));
    }
    let why = match row {
        Row::Reflex => None,
        Row::AntiLag => antilag::unarmed(),
        Row::Xell => low_latency::xell_armed().err(),
    };
    matches!(why, Some(Unarmed::OnRequest(_)))
}

pub(super) fn latency_shows_off(row: Row, waits: bool, next: bool, allowed: bool) -> bool {
    (waits && !next) || (row == Row::AntiLag && !allowed)
}

fn switched_note(why: Unarmed) -> String {
    super::locale::format(&tr("menu.status.forced"), &[&low_latency::assignment(why)])
}

pub(in crate::settings::menu) fn latency_off(s: &super::State, i: usize) -> bool {
    if s.opts[i].def.target != Target::Reflex || latency_beside().is_some() {
        return false;
    }
    latency_row().is_some_and(|row| latency_shows_off(row, latency_waits(s, row), super::launch(s).vendor_latency, antilag::allowed()))
}

pub(in crate::settings::menu) fn latency_waiting(s: &super::State, i: usize) -> bool {
    if s.opts[i].def.target != Target::Reflex {
        return false;
    }
    if let Some(row) = latency_beside() {
        let changed = super::launch(s).vendor_latency != super::editor::startup().vendor_latency;
        return changed && maker_set(row).is_none() && latency_on(s, i);
    }
    latency_row().is_some_and(|row| latency_waits(s, row))
}

pub(in crate::settings::menu) fn latency_pick(s: &super::State, i: usize, to: super::Pick) -> Option<(bool, bool)> {
    let def = s.opts[i].def;
    if def.target != Target::Reflex {
        return None;
    }
    let row = latency_row()?;
    if latency_beside().is_some() {
        return Some((false, false));
    }
    let level = to.is_none_or(|k| def.choices[k].value != 0.0);
    Some((level, level && row == Row::AntiLag && !antilag::allowed()))
}

pub(super) fn xess_warped() -> bool {
    framewarp::setting() && !xefg::asked()
}

fn xess_picked(s: &super::State) -> Option<bool> {
    super::word(s, "frame_generator").map(|word| word == "xess" && !xess_warped())
}

pub(super) fn reflex_held_on(s: &super::State) -> bool {
    let xess = || xess_picked(s).unwrap_or_else(xefg::asked);
    latency_row().is_none() && super::word(s, "frame_generation").is_some_and(|word| word != "off") && !xess()
}

pub(super) fn own_wait_held_on(s: &super::State, i: usize) -> bool {
    let Some(row) = latency_row() else { return false };
    let makers = latency_on(s, i) && latency_by_maker(s, row);
    let ours_named = latency_beside().is_some() && latency_on(s, i) && !makers;
    let held = if preview() {
        let generates = super::word(s, "frame_generation").is_some_and(|word| word != "off");
        generates && !xess_generates_next(s) && !makers && low_latency::own_wait_with_frames(row)
    } else {
        low_latency::own_held_on()
    };
    held && !ours_named
}

pub(super) fn preview() -> bool {
    #[cfg(any(test, feature = "overlay-shot"))]
    if SIMULATED.get().is_some() {
        return true;
    }
    false
}

#[cfg(any(test, feature = "overlay-shot"))]
pub(in crate::settings) fn shown_as(card: Option<Tier>) {
    SIMULATED.set(card);
}

#[cfg(test)]
pub(in crate::settings) fn own_wait_as(on: Option<bool>) {
    OWN_WAIT.set(on);
}

const RATES: &str = "shading_rates";

pub(super) fn lacks(feature: &str) -> bool {
    #[cfg(test)]
    if NO_RATES.get() {
        return feature == RATES;
    }
    feature == RATES && !preview() && coroq_gpu::submission::shading_rates() == Some(false)
}

pub(super) fn neural_waits() -> bool {
    if preview() { tier() == Some(Tier::Rtx40) } else { nr::at_the_next_start() }
}

pub(super) fn lighter_waits() -> bool {
    preview() || int8::at_the_next_start()
}

pub(super) fn extra_image_waits() -> bool {
    #[cfg(any(test, feature = "overlay-shot"))]
    if let Some(waits) = EXTRA_IMAGE_WAITS.get() {
        return waits;
    }
    !preview() && !middle_image::ready()
}

pub(super) fn lighter_there() -> bool {
    #[cfg(test)]
    if NO_LIGHTER_FILE.get() {
        return false;
    }
    preview() || int8::there()
}

pub(super) fn amd() -> bool {
    tier().is_none_or(|t| t == Tier::Amd)
}

pub(super) fn route_visible() -> bool {
    tier().map_or_else(fg_route_shown, |t| matches!(t, Tier::Rtx20 | Tier::Rtx30))
}

pub(super) fn multiplies_by_itself() -> bool {
    tier().unwrap_or_else(offer::tier) == Tier::Rtx50
}

pub(super) fn release_given_up() -> Option<&'static str> {
    #[cfg(test)]
    if let Some(release) = GIVEN_UP.get() {
        return Some(release);
    }
    unlocker::release_given_up()
}

pub(super) fn streamline_presents_instead() -> bool {
    #[cfg(test)]
    if STREAMLINE_PRESENTS.get() {
        return true;
    }
    unlocker::streamline_presents_instead()
}

pub(super) fn own_unlocker() -> Option<String> {
    if !matches!(tier().unwrap_or_else(offer::tier), Tier::Rtx20 | Tier::Rtx30 | Tier::Rtx40 | Tier::Rtx50) {
        return None;
    }
    #[cfg(test)]
    if OWN_FILE.get() {
        return Some("version.dll".to_owned());
    }
    unlocker::own_file_name()
}

pub(super) fn mfg_unlocker_visible() -> bool {
    tier().map_or_else(|| unlocker::family() == Tier::Rtx40.word(), |t| t == Tier::Rtx40)
}

pub(super) fn dlss_lock() -> Option<String> {
    match tier()? {
        Tier::Amd | Tier::Intel | Tier::Unknown => Some(tr("panel.nvidia_only")),
        Tier::OtherNvidia => Some(tr("panel.rtx_only")),
        _ if preview() => None,
        _ => dlss::not_offered(1).map(refused),
    }
}

pub(super) fn generator_lock(s: &super::State) -> Option<String> {
    let card = tier()?;
    if !adapter::nvidia(card) {
        return Some(tr("panel.nvidia_only"));
    }
    let own_route = preview() || dlss::native_at_start();
    let older = matches!(card, Tier::Rtx20 | Tier::Rtx30) && own_route && !route_next(s);
    if older && route_warped(s) {
        return Some(tr("fg.why.frame_warp"));
    }
    (older || matches!(card, Tier::OtherNvidia)).then(|| tr("panel.fg_native"))
}

pub(super) fn route_next(s: &super::State) -> bool {
    super::launch(s).fg_route && !framewarp::setting()
}

pub(super) fn route_warped(s: &super::State) -> bool {
    super::launch(s).fg_route && framewarp::setting()
}

pub(super) fn own_upscaler() -> Option<&'static str> {
    if !preview() && !dlss::native_at_start() {
        return dlss::automatic_now();
    }
    Some(match tier().unwrap_or_else(offer::tier) {
        Tier::Rtx50 | Tier::Rtx40 | Tier::Rtx30 | Tier::Rtx20 => "dlss",
        Tier::Intel if preview() || dlss::xess_first() => "xess",
        _ => "fsr",
    })
}

pub(super) fn own_generator(s: &super::State) -> Option<&'static str> {
    if !preview() && !dlss::native_at_start() {
        return xefg::first().or_else(dlssfg::engine_choice).map(Generator::word);
    }
    let scheduled = preview() || platform::hags().is_none_or(|hags| hags.enabled);
    let card = tier().unwrap_or_else(offer::tier);
    Some(first_generator(card, scheduled, route_next(s), xess_first(card, framewarp::setting())).word())
}

fn xess_first(card: Tier, warped: bool) -> bool {
    let arc = if preview() { card == Tier::Intel } else { swap_maker::auto_prefers_xess() };
    arc && !warped
}

pub(in crate::settings) fn auto_takes_xess() -> bool {
    swap_maker::auto_takes_xess(xess_first(tier().unwrap_or(Tier::Unknown), false))
}

fn first_generator(card: Tier, scheduled: bool, route: bool, xess: bool) -> Generator {
    if xess {
        return Generator::Xess;
    }
    let made = match card {
        Tier::Rtx50 | Tier::Rtx40 => true,
        Tier::Rtx30 | Tier::Rtx20 => route,
        _ => false,
    };
    if made && scheduled { Generator::Dlss } else { Generator::Fsr }
}

pub(super) fn unprobed_multiplier(s: &super::State, generated: u32) -> Option<String> {
    let card = tier()?;
    if super::word(s, "frame_generator") == Some("fsr") {
        return multiplier_limit("FSR", 2, generated);
    }
    let xess = xess_picked(s).unwrap_or_else(|| xefg::asked() || xess_first(card, framewarp::setting()));
    if xess && generated > 0 && xefg::offered().is_some() && !preview() {
        return super::fg_reason::multiplier_reason(s, generated);
    }
    let unlocked = super::fg_reason::mfg_unlocker_env().unwrap_or(super::launch(s).mfg_unlocker);
    let more = card == Tier::Intel || super::fg_reason::xefg_mfg_env().unwrap_or(super::launch(s).xefg_mfg);
    unprobed_limit(card, xess.then_some(if more { xefg_mfg::MOST_GENERATED + 1 } else { 2 }), route_next(s), unlocked, generated)
}

fn unprobed_limit(card: Tier, xess: Option<u32>, route: bool, unlocked: bool, generated: u32) -> Option<String> {
    let (name, most) = if let Some(most) = xess {
        ("XeSS", most)
    } else {
        match card {
            Tier::Rtx50 => return (generated > 3).then(|| tr("fg.why.not_asked")),
            Tier::Rtx40 if unlocked => ("DLSS", unlocker::MOST_GENERATED + 1),
            Tier::Rtx40 if (2..=unlocker::MOST_GENERATED).contains(&generated) => return super::mfg_driver::turned_off(),
            Tier::Rtx40 => ("DLSS", 2),
            Tier::Rtx30 | Tier::Rtx20 if route => ("DLSS", unlocker::route_ceiling() + 1),
            _ => ("FSR", 2),
        }
    };
    multiplier_limit(name, most, generated)
}

fn multiplier_limit(name: &str, most: u32, generated: u32) -> Option<String> {
    (generated >= most)
        .then(|| super::locale::format(&tr("fg.limit_most"), &[name, &format!("×{most}")]))
}

pub(super) fn limit_name(mib: u64) -> String {
    if mib == 0 {
        tr("menu.prompts.auto")
    } else {
        size(mib)
    }
}

pub(super) fn size(mib: u64) -> String {
    if mib < 1024 {
        format!("{mib}\u{a0}{}", tr("panel.mib"))
    } else {
        let tenths = (mib as f64 / 102.4).round() / 10.;
        format!("{}\u{a0}{}", number(&tenths.to_string()), tr("panel.binary_unit"))
    }
}

pub(super) fn forced_budget() -> String {
    if *card_budget::limits::WIDE {
        tr("panel.global_budget")
    } else if *adapter::ENABLED {
        tr("panel.budget_forced")
    } else {
        super::locale::format(&tr("menu.status.forced"), &["--card-budget"])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dlss_generates_first_where_the_card_and_windows_let_it() {
        use Generator::{Dlss, Fsr};
        for (card, scheduled, route, first) in [
            (Tier::Rtx50, true, false, Dlss),
            (Tier::Rtx40, true, false, Dlss),
            (Tier::Rtx40, false, true, Fsr),
            (Tier::Rtx30, true, true, Dlss),
            (Tier::Rtx30, true, false, Fsr),
            (Tier::Rtx20, false, true, Fsr),
            (Tier::OtherNvidia, true, true, Fsr),
            (Tier::Amd, true, true, Fsr),
            (Tier::Intel, true, true, Fsr),
            (Tier::Unknown, true, true, Fsr),
        ] {
            assert_eq!(first_generator(card, scheduled, route, false), first, "{card:?}, {scheduled}, {route}");
        }
        assert_eq!(first_generator(Tier::Intel, true, true, true), Generator::Xess);
    }

    #[test]
    fn xess_makes_as_many_pictures_as_it_is_told_to() {
        for (card, most) in [(Tier::Intel, 4), (Tier::Amd, 2), (Tier::Rtx50, 4)] {
            assert_eq!(unprobed_limit(card, Some(most), false, true, most - 1), None, "{card:?}");
            assert!(unprobed_limit(card, Some(most), false, true, most).is_some_and(|said| said.contains("XeSS")), "{card:?}");
        }
    }

    #[test]
    fn an_older_rtx_card_takes_more_than_one_picture_by_its_own_route_alone() {
        assert_eq!(unprobed_limit(Tier::Rtx30, None, true, true, unlocker::route_ceiling()), None);
        assert!(unprobed_limit(Tier::Rtx30, None, true, true, unlocker::route_ceiling() + 1).is_some_and(|said| said.contains("DLSS")));
        assert!(unprobed_limit(Tier::Rtx30, None, false, true, 2).is_some_and(|said| said.contains("FSR")));
    }

    #[test]
    fn a_newer_rtx_card_is_not_told_a_limit_it_does_not_have() {
        for unlocked in [false, true] {
            assert_eq!(unprobed_limit(Tier::Rtx50, None, false, unlocked, 3), None);
            for beyond in [4, 5, 7] {
                assert_eq!(unprobed_limit(Tier::Rtx50, None, false, unlocked, beyond), Some(tr("fg.why.not_asked")), "{beyond}");
            }
        }
        assert_eq!(unprobed_limit(Tier::Rtx40, None, false, true, 5), None);
        assert!(unprobed_limit(Tier::Rtx40, None, false, true, 6).is_some_and(|said| said.contains("×6")));
        assert_eq!(unprobed_limit(Tier::Rtx40, None, false, false, 1), None);
        for generated in 2..=unlocker::MOST_GENERATED {
            let said = unprobed_limit(Tier::Rtx40, None, false, false, generated).expect("a reason");
            assert!(said.contains(&tr("menu.mfg_unlocker")), "{said}");
        }
        assert!(unprobed_limit(Tier::Rtx40, None, false, false, 7).is_some_and(|said| said.contains("×2")));
    }

    #[test]
    fn every_card_finds_in_the_menu_what_the_layer_decides_for_it() {
        for card in crate::settings::menu::cards::that_start() {
            let on = &card.word;
            shown_as(Some(card.tier));
            assert_eq!(card.upscaler == "dlss", card.rtx(), "{on}");
            assert_eq!(own_upscaler(), Some(card.upscaler.as_str()), "{on}");
            let locked = match card.tier {
                Tier::Amd | Tier::Intel => Some("panel.nvidia_only"),
                Tier::OtherNvidia => Some("panel.rtx_only"),
                _ => None,
            };
            assert_eq!(dlss_lock(), locked.map(tr), "{on}");
            let row = latency_row().map_or("reflex", |row| if row == Row::AntiLag { "anti_lag" } else { "xell" });
            assert_eq!(row, card.latency, "{on}");
            assert_eq!(reflex_visible(), card.latency == "reflex", "{on}");
            assert_eq!(route_visible(), matches!(card.tier, Tier::Rtx20 | Tier::Rtx30), "{on}");
            assert_eq!(mfg_unlocker_visible(), card.tier == Tier::Rtx40, "{on}");
            let xess = xess_first(card.tier, false);
            assert!(!xess_first(card.tier, true), "{on}");
            let most = (1..8).find(|&made| unprobed_limit(card.tier, xess.then_some(4), false, true, made).is_some());
            let made = match card.tier {
                Tier::Rtx50 => (Generator::Dlss, Some(4)),
                Tier::Rtx40 => (Generator::Dlss, Some(6)),
                Tier::Intel => (Generator::Xess, Some(4)),
                _ => (Generator::Fsr, Some(2)),
            };
            assert_eq!((first_generator(card.tier, true, false, xess), most), made, "{on}");
        }
        shown_as(None);
    }
}
