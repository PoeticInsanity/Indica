// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const DRIVER_ID_BIT: u64 = 1 << 31;

const DRIVER_MARK: char = '*';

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

pub fn asked_version(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    (!value.is_empty() && !value.eq_ignore_ascii_case("auto") && !value.eq_ignore_ascii_case("default"))
        .then(|| value.to_owned())
}

fn named(offered: &Offered, asked: &str) -> bool {
    let label = offered.label();
    let asked = asked.trim();
    let asked = asked.strip_prefix(['v', 'V']).unwrap_or(asked);
    label == asked || label.starts_with(&format!("{asked}."))
}

pub fn preferred<'a>(offered: &'a [Offered], fsr4_by_default: bool, asked: Option<&str>) -> Option<&'a Offered> {
    if let Some(asked) = asked {
        let matching: Vec<Offered> = offered.iter().filter(|o| named(o, asked)).cloned().collect();
        if let Some(pick) = selected(&matching) {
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

pub const FSR4_NOT_OFFERED: &str = "not_offered";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fsr4 {
    pub offered: bool,
    pub served: Option<String>,
    pub reason_id: Option<&'static str>,
}

impl Fsr4 {
    pub fn left_to_choose(&self) -> bool {
        let major = self.served.as_deref().and_then(|v| v.split('.').next()?.parse::<u32>().ok());
        self.offered && major.is_some_and(|major| major < 4)
    }
}

pub fn fsr4(offered: &[Offered], running: Option<&Offered>, pick: Option<&Offered>) -> Fsr4 {
    let served = running.or(pick).or_else(|| selected(offered));
    let is_offered = offered.iter().any(Offered::is_fsr4) || served.is_some_and(Offered::is_fsr4);
    Fsr4 {
        offered: is_offered,
        served: served.map(|o| {
            o.number()
                .map_or_else(|| o.label(), |[a, b, c]| format!("{a}.{b}.{c}"))
        }),
        reason_id: (served.is_some() && !is_offered).then_some(FSR4_NOT_OFFERED),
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
        assert_eq!(preferred(&offered, false, Some("4")).map(|o| o.id), Some(0x412));
        assert_eq!(preferred(&offered, true, Some("3.1")).map(|o| o.id), Some(0x316));
        assert_eq!(preferred(&offered, true, Some("3.1.5")).map(|o| o.id), Some(0x315));
        assert_eq!(preferred(&offered, false, Some("2")).map(|o| o.id), Some(0x234));
        assert_eq!(preferred(&offered, false, Some("5")).map(|o| o.id), Some(0x316));
        assert_eq!(asked_version(Some(" auto ")), None);
        assert_eq!(asked_version(Some("")), None);
        assert_eq!(asked_version(Some(" 4 ")).as_deref(), Some("4"));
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
        let status = fsr4(&offered, None, pick);
        assert!(status.offered);
        assert_eq!(status.served.as_deref(), Some("3.1.6"));
        assert_eq!(status.reason_id, None);
        assert!(status.left_to_choose(), "the card has FSR 4, the game runs another");
        assert!(!fsr4(&offered, offered.first(), pick).left_to_choose(), "FSR 4 runs");
        assert!(!fsr4(&offered[1..], None, pick).left_to_choose(), "FSR 4 is not there");
        assert!(!fsr4(&[], None, None).left_to_choose());
    }
}
