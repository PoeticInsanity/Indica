// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::models::Model;

const DRIVER_ID_BIT: u64 = 1 << 31;

const DRIVER_MARK: char = '*';

const LIGHT: &str = "-light";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub version: String,
    pub from_driver: bool,
    pub running: bool,
    pub light: bool,
}

impl Offered {
    pub fn from_driver(&self) -> bool {
        self.name.trim_end().ends_with(DRIVER_MARK) || self.id & DRIVER_ID_BIT != 0
    }

    pub fn label(&self) -> String {
        self.name
            .trim_end()
            .trim_end_matches(DRIVER_MARK)
            .trim_end()
            .to_owned()
    }

    pub fn number(&self) -> Option<[u32; 3]> {
        let token = self
            .name
            .split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .find(|t| t.starts_with(|c: char| c.is_ascii_digit()))?;
        let mut parts = token
            .split('.')
            .filter(|p| !p.is_empty())
            .map(str::parse::<u32>);
        let mut number = [0; 3];
        for slot in &mut number {
            match parts.next() {
                Some(Ok(n)) => *slot = n,
                Some(Err(_)) => return None,
                None => break,
            }
        }
        Some(number)
    }

    pub fn is_fsr4(&self) -> bool {
        self.number().is_some_and(|[major, ..]| major >= 4)
    }

    fn rank(&self) -> ([u32; 3], u64) {
        (self.number().unwrap_or_default(), self.id & !DRIVER_ID_BIT)
    }

    pub fn served(&self, running: bool) -> Served {
        Served {
            version: self.label(),
            from_driver: self.from_driver(),
            running,
            light: false,
        }
    }
}

pub fn selected(offered: &[Offered]) -> Option<&Offered> {
    let newest = |driver: bool| {
        offered
            .iter()
            .filter(|o| o.from_driver() == driver)
            .max_by_key(|o| o.rank())
    };
    match (newest(false), newest(true)) {
        (Some(shipped), Some(driver)) if driver.rank() > shipped.rank() => Some(driver),
        (Some(shipped), _) => Some(shipped),
        (None, driver) => driver,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    version: String,
    light: bool,
}

impl Asked {
    fn names(&self, offered: &Offered) -> bool {
        let label = offered.label();
        label == self.version || label.starts_with(&format!("{}.", self.version))
    }

    pub(in crate::presentation::upscale) fn model(&self) -> Option<Model> {
        let major: u32 = self.version.split('.').next()?.parse().ok()?;
        (major >= 4).then_some(if self.light { Model::Light } else { Model::Full })
    }
}

pub fn asked_version(value: Option<&str>) -> Option<Asked> {
    let value = value?.trim().to_ascii_lowercase();
    if matches!(value.as_str(), "" | "auto" | "default") {
        return None;
    }
    let (version, light) = value.strip_suffix(LIGHT).map_or((value.as_str(), false), |version| (version, true));
    Some(Asked { version: version.strip_prefix('v').unwrap_or(version).to_owned(), light })
}

pub fn preferred<'a>(offered: &'a [Offered], fsr4_by_default: bool, asked: Option<&Asked>) -> Option<&'a Offered> {
    if let Some(asked) = asked {
        let matching = |shipped: bool| -> Vec<Offered> {
            offered.iter().filter(|o| asked.names(o) && !(shipped && o.from_driver())).cloned().collect()
        };
        if let Some(pick) = selected(&matching(asked.light)).or(selected(&matching(false))) {
            return offered.iter().find(|o| *o == pick);
        }
    }
    if fsr4_by_default {
        return selected(offered);
    }
    let three: Vec<Offered> = offered.iter().filter(|o| o.number().is_some_and(|[major, ..]| major == 3)).cloned().collect();
    match selected(&three) {
        Some(pick) => offered.iter().find(|o| *o == pick),
        None => selected(offered),
    }
}

pub fn attempts(offered: &[Offered], first: Option<u64>) -> Vec<Option<u64>> {
    let mut order = vec![first];
    if first.is_some() {
        order.push(None);
    }
    let mut threes: Vec<&Offered> = offered
        .iter()
        .filter(|o| o.number().is_some_and(|[major, ..]| major == 3) && first != Some(o.id))
        .collect();
    threes.sort_by_key(|o| std::cmp::Reverse(o.rank()));
    order.extend(threes.into_iter().map(|o| Some(o.id)));
    order
}

pub fn before_fsr4(offered: &[Offered]) -> Vec<Option<u64>> {
    let mut older: Vec<&Offered> = offered.iter().filter(|o| !o.is_fsr4()).collect();
    older.sort_by_key(|o| std::cmp::Reverse(o.rank()));
    older.into_iter().map(|o| Some(o.id)).collect()
}

pub const FSR4_NOT_OFFERED: &str = "not_offered";
pub const FSR4_REFUSED: &str = "refused";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fsr4 {
    pub offered: bool,
    pub light: bool,
    pub advised: Option<&'static str>,
    pub served: Option<String>,
    pub reason_id: Option<&'static str>,
}

impl Fsr4 {
    pub fn left_to_choose(&self) -> bool {
        let major = self.served.as_deref().and_then(|v| v.split('.').next()?.parse::<u32>().ok());
        self.offered && major.is_some_and(|major| major < 4)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OnCard {
    pub full: bool,
    pub light: bool,
    pub advised: Option<Model>,
}

pub fn fsr4(
    offered: &[Offered],
    running: Option<&Offered>,
    pick: Option<&Offered>,
    card: OnCard,
    refused: bool,
) -> Fsr4 {
    let served = running.or(pick).or_else(|| selected(offered));
    let listed = offered.iter().any(Offered::is_fsr4) || served.is_some_and(Offered::is_fsr4);
    let is_offered = !refused && (card.full || (listed && !card.light));
    Fsr4 {
        offered: is_offered,
        light: !refused && card.light,
        advised: card.advised.filter(|_| !refused).map(Model::word),
        served: served.map(|o| {
            o.number()
                .map_or_else(|| o.label(), |[a, b, c]| format!("{a}.{b}.{c}"))
        }),
        reason_id: match served {
            Some(_) if refused => Some(FSR4_REFUSED),
            Some(served) if !is_offered && !served.is_fsr4() => Some(FSR4_NOT_OFFERED),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered() -> Vec<Offered> {
        [(0x412, "4.1.2"), (0x316, "3.1.6"), (0x315, "3.1.5"), (0x234, "2.3.4")]
            .into_iter()
            .map(|(id, name)| Offered { id, name: name.to_owned() })
            .collect()
    }

    #[test]
    fn fsr4_is_told_from_the_versions_before_it() {
        let told: Vec<bool> = offered().iter().map(Offered::is_fsr4).collect();
        assert_eq!(told, [true, false, false, false]);
        assert!(Offered { id: DRIVER_ID_BIT | 0x500, name: "5.0.0 *".to_owned() }.is_fsr4());
        assert!(!Offered { id: 1, name: "unknown".to_owned() }.is_fsr4());
    }

    #[test]
    fn fsr3_is_preferred_off_rdna4_and_fsr4_stays_the_default_on_it() {
        let offered = offered();
        assert_eq!(preferred(&offered, false, None).map(|o| o.id), Some(0x316));
        assert_eq!(preferred(&offered, true, None).map(|o| o.id), Some(0x412));
        assert_eq!(preferred(&offered[3..], false, None).map(|o| o.id), Some(0x234));
    }

    #[test]
    fn an_asked_version_wins_and_an_unknown_one_falls_back_to_the_default() {
        let offered = offered();
        let pick = |asked: &str, by_default| preferred(&offered, by_default, asked_version(Some(asked)).as_ref()).map(|o| o.id);
        assert_eq!(pick("4", false), Some(0x412));
        assert_eq!(pick("4-light", false), Some(0x412));
        assert_eq!(pick("3.1", true), Some(0x316));
        assert_eq!(pick("v3.1.5", true), Some(0x315));
        assert_eq!(pick("2", false), Some(0x234));
        assert_eq!(pick("5", false), Some(0x316));
        assert_eq!(asked_version(Some(" auto ")), None);
        assert_eq!(asked_version(Some("")), None);
        assert_eq!(asked_version(Some(" 4 ")), Some(Asked { version: "4".to_owned(), light: false }));
    }

    #[test]
    fn the_light_model_is_asked_by_its_own_word_and_is_only_in_the_file_of_the_package() {
        let model = |asked: &str| asked_version(Some(asked)).and_then(|asked| asked.model());
        assert_eq!(model("4"), Some(Model::Full));
        assert_eq!(model("4.1.2"), Some(Model::Full));
        assert_eq!(model(" 4-Light "), Some(Model::Light));
        assert_eq!([model("3.1"), model("3.1-light"), model("auto"), model("light")], [None; 4]);
        let newer = Offered { id: DRIVER_ID_BIT | 0x413, name: "4.1.3 *".to_owned() };
        let with_driver: Vec<Offered> = [newer.clone()].into_iter().chain(offered()).collect();
        let pick = |offered: &[Offered], asked: &str| preferred(offered, false, asked_version(Some(asked)).as_ref()).map(|o| o.id);
        assert_eq!(pick(&with_driver, "4"), Some(newer.id));
        assert_eq!(pick(&with_driver, "4-light"), Some(0x412));
        assert_eq!(pick(&[newer.clone()], "4-light"), Some(newer.id), "the driver's rather than none");
    }

    #[test]
    fn after_a_refusal_only_the_older_versions_are_tried() {
        assert_eq!(before_fsr4(&offered()), vec![Some(0x316), Some(0x315), Some(0x234)]);
        assert_eq!(before_fsr4(&offered()[..1]), vec![]);
    }

    #[test]
    fn attempts_fall_back_to_the_runtime_pick_then_each_fsr3() {
        let offered = offered();
        assert_eq!(attempts(&offered, Some(0x412)), vec![Some(0x412), None, Some(0x316), Some(0x315)]);
        assert_eq!(attempts(&offered, Some(0x316)), vec![Some(0x316), None, Some(0x315)]);
        assert_eq!(attempts(&offered, None), vec![None, Some(0x316), Some(0x315)]);
    }

    #[test]
    fn the_status_names_the_preferred_version_before_a_context_runs() {
        let offered = offered();
        let pick = preferred(&offered, false, None);
        let fsr4 = |offered: &[Offered], running, pick| fsr4(offered, running, pick, OnCard::default(), false);
        let status = fsr4(&offered, None, pick);
        assert!(status.offered);
        assert_eq!(status.served.as_deref(), Some("3.1.6"));
        assert_eq!(status.reason_id, None);
        assert!(status.left_to_choose(), "the card has FSR 4, the game runs another");
        assert!(!fsr4(&offered, offered.first(), pick).left_to_choose(), "FSR 4 runs");
        let missing = fsr4(&offered[1..], None, pick);
        assert!(!missing.left_to_choose(), "FSR 4 is not there");
        assert_eq!(missing.reason_id, Some(FSR4_NOT_OFFERED));
        assert!(!fsr4(&[], None, None).left_to_choose());
    }

    #[test]
    fn a_card_that_can_be_unlocked_has_fsr4_until_its_driver_refuses_it() {
        let offered = &offered()[1..];
        let pick = preferred(offered, false, None);
        let both = OnCard { full: true, light: true, advised: None };
        let status = fsr4(offered, None, pick, both, false);
        assert!(status.offered && status.light && status.left_to_choose() && status.reason_id.is_none());
        assert_eq!(status.advised, None, "AMD does not list it for this card");
        let listed = OnCard { advised: Some(Model::Light), ..both };
        assert_eq!(fsr4(offered, None, pick, listed, false).advised, Some("4-light"));
        let refused = fsr4(offered, pick, pick, listed, true);
        assert!(!refused.offered && !refused.light && refused.advised.is_none() && !refused.left_to_choose());
        assert_eq!((refused.reason_id, refused.served.as_deref()), (Some(FSR4_REFUSED), Some("3.1.6")));
    }

    #[test]
    fn a_card_with_the_light_model_alone_never_says_it_has_the_full_one() {
        let light = OnCard { full: false, light: true, advised: None };
        let offered = offered();
        let before = fsr4(&offered[1..], offered.get(1), None, light, false);
        assert!(!before.offered && before.light);
        assert_eq!((before.reason_id, before.served.as_deref()), (Some(FSR4_NOT_OFFERED), Some("3.1.6")));
        let runs = fsr4(&offered, offered.first(), None, light, false);
        assert!(!runs.offered && runs.light, "what is listed is the light one, unlocked");
        assert_eq!((runs.reason_id, runs.served.as_deref()), (None, Some("4.1.2")));
        let by_amd = fsr4(&offered, offered.first(), None, OnCard::default(), false);
        assert!(by_amd.offered && !by_amd.light, "RX 9000");
    }
}
