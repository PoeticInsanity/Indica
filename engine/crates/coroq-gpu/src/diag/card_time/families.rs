// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use super::{BARRIERS, COPIES, DISPATCHES, LAYER};

const PHASES: usize = 48;
const FAMILIES: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(super) enum Kind {
    Draws,
    Dispatches,
    Copies,
    Barriers,
    Layer,
    Other,
}

const KINDS: [&str; 6] = ["draws", "dispatches", "copies and clears", "barriers", "the layer's work", "the rest"];

pub(super) fn kind(name: &str, pass: Option<&str>) -> Kind {
    match pass {
        Some(pass) if DISPATCHES.contains(&pass) => Kind::Dispatches,
        Some(_) => Kind::Draws,
        None if name.starts_with(BARRIERS) => Kind::Barriers,
        None if name.starts_with(COPIES) => Kind::Copies,
        None if name.starts_with(LAYER) => Kind::Layer,
        None => Kind::Other,
    }
}

const IN_MANY_FILES: [&str; 2] = ["CS_RaytracingResolve", "CS_InterpolateStrands"];

pub(super) fn family<'a>(name: &'a str, pass: Option<&'a str>) -> &'a str {
    let Some(pass) = pass else { return name };
    if !DISPATCHES.contains(&pass) {
        return pass;
    }
    match name.split_once(" [") {
        Some((program, _)) => match program.split_once(':') {
            Some((file, entry)) => IN_MANY_FILES.into_iter().find(|name| entry.starts_with(name)).unwrap_or(file),
            None => program,
        },
        None => "dispatches without a name",
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Counts(pub(super) [f64; 3]);

impl Counts {
    pub(super) fn add(&mut self, other: Counts) {
        self.0.iter_mut().zip(other.0).for_each(|(all, n)| *all += n);
    }
}

impl std::fmt::Display for Counts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [stretches, calls, waits] = self.0;
        write!(f, "{stretches:.1}, {calls:.1}, {waits:.1}")
    }
}

#[derive(Default)]
pub(super) struct Table {
    kinds: [f64; KINDS.len()],
    phases: HashMap<String, ([f64; KINDS.len()], Counts)>,
    families: HashMap<String, (f64, Counts)>,
}

impl Table {
    pub(super) fn add(
        &mut self,
        phase: Option<&str>,
        name: &str,
        pass: Option<&str>,
        tag: &str,
        ms: f64,
        counts: Counts,
    ) {
        let kind = kind(name, pass) as usize;
        self.kinds[kind] += ms;
        let phase = self.phases.entry(format!("{}{tag}", phase.unwrap_or("no phase named"))).or_default();
        phase.0[kind] += ms;
        phase.1.add(counts);
        let family = self.families.entry(format!("{}{tag}", family(name, pass))).or_default();
        family.0 += ms;
        family.1.add(counts);
    }

    pub(super) fn kinds(&self) -> String {
        let parts: Vec<String> = KINDS.iter().zip(self.kinds).map(|(name, ms)| format!("{name} {ms:.3}")).collect();
        parts.join(", ")
    }

    pub(super) fn phases(&self) -> String {
        let all = |kinds: &[f64; KINDS.len()]| kinds.iter().sum::<f64>();
        let mut rows: Vec<_> = self.phases.iter().collect();
        rows.sort_by(|a, b| all(&b.1.0).total_cmp(&all(&a.1.0)).then_with(|| a.0.cmp(b.0)));
        let left = rows.iter().skip(PHASES).fold(0.0, |left, row| left + all(&row.1.0));
        let parts: Vec<String> = rows
            .iter()
            .take(PHASES)
            .map(|(phase, (kinds, counts))| {
                let inside: Vec<String> = kinds.iter().map(|ms| format!("{ms:.3}")).collect();
                format!("{:.3} ({counts}) {phase} ({})", all(kinds), inside.join(" "))
            })
            .collect();
        format!("{}; {left:.3} in {} more", parts.join(" | "), rows.len().saturating_sub(PHASES))
    }

    pub(super) fn families(&self) -> String {
        let mut rows: Vec<_> = self.families.iter().collect();
        rows.sort_by(|a, b| b.1.0.total_cmp(&a.1.0).then_with(|| a.0.cmp(b.0)));
        let shown = super::rows(FAMILIES);
        let left = rows.iter().skip(shown).fold(0.0, |left, row| left + row.1.0);
        let parts: Vec<String> = rows
            .iter()
            .take(shown)
            .map(|(name, (ms, counts))| format!("{ms:.3} ({counts}) {name}"))
            .collect();
        format!("{}; {left:.3} in {} more", parts.join(" | "), rows.len().saturating_sub(shown))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPATCH: Option<&str> = Some(DISPATCHES[0]);
    const TARGETS: Option<&str> = Some("draws 1712x960, 5 targets and depth");

    #[test]
    fn a_dispatch_belongs_to_the_file_of_its_program() {
        assert_eq!(family("sr_denoising:CS_TemporalResolve [cs 0011]", DISPATCH), "sr_denoising");
        assert_eq!(family("CS_Alone [cs 0011]", DISPATCH), "CS_Alone");
        for file in ["standard_inst", "ped_standard"] {
            let name = format!("{file}:CS_RaytracingResolve_f21e9178 [cs 0022]");
            assert_eq!(family(&name, DISPATCH), "CS_RaytracingResolve", "{file}");
        }
        assert_eq!(family("cs 00112233", DISPATCH), "dispatches without a name");
        assert_eq!(family("draws: PS_A [ps 0011]", TARGETS), "draws 1712x960, 5 targets and depth");
        assert_eq!(family("layer: texture uploads", None), "layer: texture uploads");
    }

    #[test]
    fn the_kinds_tell_the_titles_work_from_the_layers() {
        for (name, pass, expected) in [
            ("sr_denoising:CS_A [cs 0011]", DISPATCH, Kind::Dispatches),
            ("draws 1712x960, depth only", TARGETS, Kind::Draws),
            ("layer: texture uploads", None, Kind::Layer),
            (crate::diag::card_time::TITLE_TEXTURE_COPIES, None, Kind::Copies),
            (crate::diag::card_time::TITLE_BEHIND_WRITES, None, Kind::Barriers),
            (crate::diag::card_time::GUEST_LIST_OPENING, None, Kind::Other),
        ] {
            assert_eq!(kind(name, pass), expected, "{name}");
        }
    }

    #[test]
    fn a_table_adds_by_phase_and_by_family() {
        let mut table = Table::default();
        table.add(Some("phase 3: lighting"), "tiled:CS_A [cs 01]", DISPATCH, "", 1.0, Counts([2.0, 5.0, 4.0]));
        table.add(Some("phase 3: lighting"), "tiled:CS_B [cs 02]", DISPATCH, "", 0.5, Counts([1.0, 1.0, 1.0]));
        table.add(Some("phase 1: depth"), "any", TARGETS, "", 0.25, Counts([4.0, 90.0, 0.0]));
        table.add(None, "layer: texture uploads", None, "", 0.125, Counts([1.0, 0.0, 0.0]));
        assert_eq!(
            table.kinds(),
            "draws 0.250, dispatches 1.500, copies and clears 0.000, barriers 0.000, the layer's work 0.125, the rest 0.000"
        );
        assert!(table.phases().starts_with(
            "1.500 (3.0, 6.0, 5.0) phase 3: lighting (0.000 1.500 0.000 0.000 0.000 0.000) | 0.250 (4.0, 90.0, 0.0) phase 1: depth"
        ));
        assert!(
            table
                .families()
                .starts_with("1.500 (3.0, 6.0, 5.0) tiled | 0.250 (4.0, 90.0, 0.0) draws 1712x960, 5 targets and depth | 0.125 (1.0")
        );
        assert!(table.families().ends_with("; 0.000 in 0 more"));
    }
}
