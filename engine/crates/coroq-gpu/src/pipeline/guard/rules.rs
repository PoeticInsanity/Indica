// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(crate) const AMD: u32 = 0x1002;

pub(crate) const INTEL: u32 = 0x8086;

pub(crate) const AMD_WORKERS: usize = 8;

#[cfg(not(test))]
const STALL_MS: u64 = 120_000;

pub(crate) const COMPILER_MODULE: &str = "amdxc64.dll";

pub(crate) fn largest_compiler(modules: impl IntoIterator<Item = (String, usize, usize)>) -> Option<(usize, usize, String)> {
    modules
        .into_iter()
        .filter(|(path, base, size)| {
            *base != 0
                && *size != 0
                && path.rsplit(['\\', '/']).next().is_some_and(|name| name.eq_ignore_ascii_case(COMPILER_MODULE))
        })
        .max_by_key(|&(_, _, size)| size)
        .map(|(path, base, size)| (base, size, path))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) driver: String,
    pub(crate) kind: String,
    pub(crate) code: u32,
    pub(crate) time: u64,
    pub(crate) injected: bool,
    pub(crate) shaders: String,
}

fn word(text: &str) -> bool {
    !text.is_empty() && !text.contains(char::is_whitespace)
}

impl Entry {
    pub(crate) fn line(&self) -> String {
        let shaders: String = self.shaders.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        format!(
            "{} {} {} {:08x} {} {} {}",
            self.name,
            self.driver,
            self.kind,
            self.code,
            self.time,
            if self.injected { "injected" } else { "fault" },
            shaders.trim()
        )
    }

    pub(crate) fn parse(line: &str) -> Option<Entry> {
        let mut parts = line.trim_end_matches(['\r', '\n']).splitn(7, ' ');
        let name = parts.next()?;
        let driver = parts.next()?;
        let kind = parts.next()?;
        let code = u32::from_str_radix(parts.next()?, 16).ok()?;
        let time = parts.next()?.parse().ok()?;
        let injected = match parts.next()? {
            "fault" => false,
            "injected" => true,
            _ => return None,
        };
        let shaders = parts.next().unwrap_or("");
        let named = name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit());
        (named && word(driver) && word(kind)).then(|| Entry {
            name: name.to_owned(),
            driver: driver.to_owned(),
            kind: kind.to_owned(),
            code,
            time,
            injected,
            shaders: shaders.to_owned(),
        })
    }

    pub(crate) fn holds(&self, driver: &str, injecting: bool) -> bool {
        self.driver == driver && (!self.injected || injecting)
    }
}

fn left_out(text: &str, driver: &str, before: Option<&str>, injecting: bool) -> HashSet<String> {
    let ended_the_program = |e: &Entry| e.code == 0 && before.is_some_and(|before| e.holds(before, injecting));
    text.lines()
        .filter_map(Entry::parse)
        .filter(|e| e.holds(driver, injecting) || ended_the_program(e))
        .map(|e| e.name)
        .collect()
}

pub(crate) struct List {
    path: Option<PathBuf>,
    driver: String,
    injecting: bool,
    names: HashSet<String>,
}

impl List {
    pub(crate) fn load(path: Option<PathBuf>, driver: &str, before: Option<&str>, injecting: bool) -> List {
        let text = path.as_deref().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let names = left_out(&text, driver, before, injecting);
        List { path, driver: driver.to_owned(), injecting, names }
    }

    pub(crate) fn driver(&self) -> &str {
        &self.driver
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub(crate) fn holds(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub(crate) fn len(&self) -> usize {
        self.names.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub(crate) fn add(&mut self, entry: &Entry) -> std::io::Result<()> {
        if entry.holds(&self.driver, self.injecting) {
            self.names.insert(entry.name.clone());
        }
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(format!("{}\n", entry.line()).as_bytes())?;
        file.flush()
    }
}

pub(crate) fn capped(wanted: usize, cap: Option<usize>) -> usize {
    cap.map_or(wanted, |cap| wanted.min(cap))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AmdArch {
    Gcn,
    Rdna1,
    Rdna2,
    Rdna3,
    Rdna4,
    Unknown,
}

impl AmdArch {
    pub(crate) fn name(self) -> &'static str {
        match self {
            AmdArch::Gcn => "gcn",
            AmdArch::Rdna1 => "rdna1",
            AmdArch::Rdna2 => "rdna2",
            AmdArch::Rdna3 => "rdna3",
            AmdArch::Rdna4 => "rdna4",
            AmdArch::Unknown => "unknown",
        }
    }
}

pub(crate) fn amd_arch(device: u32) -> AmdArch {
    match device {
        0x7310..=0x736F => AmdArch::Rdna1,
        0x73F0 => AmdArch::Rdna3,
        0x73A0..=0x743F | 0x13C0 | 0x1435 | 0x1506 | 0x163F | 0x164D | 0x164E | 0x1681 => AmdArch::Rdna2,
        0x7440..=0x74FF | 0x1114 | 0x150E | 0x15BF | 0x15C8 | 0x1586 | 0x164F | 0x1900 | 0x1901 | 0x1902 => AmdArch::Rdna3,
        0x7540..=0x75FF => AmdArch::Rdna4,
        0x6600..=0x69FF => AmdArch::Gcn,
        _ => AmdArch::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct DriverVersion(pub(crate) u64);

impl DriverVersion {
    pub(crate) fn dotted(self) -> String {
        let v = self.0;
        format!("{}.{}.{}.{}", v >> 48, (v >> 32) & 0xFFFF, (v >> 16) & 0xFFFF, v & 0xFFFF)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ArchCap {
    pub(crate) arch: AmdArch,
    pub(crate) from: Option<DriverVersion>,
    pub(crate) cap: usize,
}

pub(crate) const AMD_CAPS: &[ArchCap] = &[
    ArchCap { arch: AmdArch::Rdna2, from: None, cap: AMD_WORKERS },
    ArchCap { arch: AmdArch::Rdna3, from: None, cap: AMD_WORKERS },
    ArchCap { arch: AmdArch::Rdna4, from: None, cap: AMD_WORKERS },
];

pub(crate) fn amd_cap(caps: &[ArchCap], arch: AmdArch, driver: Option<DriverVersion>) -> usize {
    caps.iter()
        .rev()
        .find(|c| c.arch == arch && c.from.is_none_or(|from| driver.is_some_and(|d| d >= from)))
        .map_or(AMD_WORKERS, |c| c.cap)
}

pub(crate) fn intel_cap(total_mb: u64) -> usize {
    match total_mb.div_ceil(1024) {
        1..=16 => 3,
        17..=24 => 4,
        _ => 6,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CapSwitch {
    Table,
    Off,
    Set(usize),
}

pub(crate) fn cap_switch(value: Option<&str>) -> CapSwitch {
    match value.map(str::trim).and_then(|v| v.parse::<usize>().ok()) {
        Some(0) => CapSwitch::Off,
        Some(n) => CapSwitch::Set(n.min(32)),
        None => CapSwitch::Table,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CapRule {
    pub(crate) vendor: &'static str,
    pub(crate) switch: &'static str,
    pub(crate) reason: &'static str,
    pub(crate) why: &'static str,
    pub(crate) by_pc: bool,
}

pub(crate) const AMD_RULE: CapRule = CapRule {
    vendor: "amd",
    switch: "COROQ_COMPILER_WORKERS_AMD",
    reason: "driver stability",
    why: "its compiler faults under many compiles at once",
    by_pc: false,
};

pub(crate) const INTEL_RULE: CapRule = CapRule {
    vendor: "intel",
    switch: "COROQ_COMPILER_WORKERS_INTEL",
    reason: "driver memory",
    why: "its compiler can take 2 GB of this PC's memory for one compile",
    by_pc: true,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CardCap {
    pub(crate) rule: &'static CapRule,
    pub(crate) cap: usize,
    pub(crate) arch: &'static str,
    pub(crate) driver: Option<DriverVersion>,
    pub(crate) set: bool,
}

impl CardCap {
    pub(crate) fn reason(self) -> &'static str {
        if self.set { self.rule.switch } else { self.rule.reason }
    }
}

pub(crate) fn card_cap(
    vendor: u32,
    device: u32,
    driver: Option<DriverVersion>,
    total_mb: u64,
    switch: impl Fn(&'static CapRule) -> CapSwitch,
) -> Option<CardCap> {
    let (rule, arch, own) = match vendor {
        AMD => {
            let arch = amd_arch(device);
            (&AMD_RULE, arch.name(), amd_cap(AMD_CAPS, arch, driver))
        }
        INTEL => (&INTEL_RULE, "arc", intel_cap(total_mb)),
        _ => return None,
    };
    let (cap, set) = match switch(rule) {
        CapSwitch::Off => return None,
        CapSwitch::Set(cap) => (cap, true),
        CapSwitch::Table => (own, false),
    };
    Some(CardCap { rule, cap, arch, driver, set })
}

#[cfg(feature = "diagnostics")]
pub(crate) fn fault_at(value: Option<&str>) -> Option<u64> {
    value?.trim().parse().ok().filter(|&n| n >= 1)
}

#[cfg(not(test))]
pub(crate) fn stuck(ms: u64) -> bool {
    ms >= STALL_MS
}

pub(crate) fn fault_words(code: u32, at: &str, access: u64, address: u64) -> String {
    let what = match code {
        0xC000_0005 => "access violation",
        0xC000_0006 => "in-page error",
        0xC000_001D => "illegal instruction",
        0xC000_0096 => "privileged instruction",
        0xC000_0094 => "integer division by zero",
        0xC000_0095 => "integer overflow",
        0x8000_0002 => "misaligned access",
        0xC000_008C => "array bound exceeded",
        _ => "exception",
    };
    let access = match (code, access) {
        (0xC000_0005 | 0xC000_0006, 1) => format!(", writing {address:#x}"),
        (0xC000_0005 | 0xC000_0006, 8) => format!(", executing {address:#x}"),
        (0xC000_0005 | 0xC000_0006, _) => format!(", reading {address:#x}"),
        _ => String::new(),
    };
    format!("{what} {code:#010x} at {at}{access}")
}

pub(crate) fn settle(in_flight: &[String], suspects: &HashSet<String>) -> (Vec<String>, HashSet<String>) {
    let mut confirmed = Vec::new();
    let mut after = suspects.clone();
    for name in in_flight {
        if suspects.contains(name) {
            confirmed.push(name.clone());
            after.remove(name);
        } else {
            after.insert(name.clone());
        }
    }
    confirmed.sort();
    confirmed.dedup();
    (confirmed, after)
}

pub(crate) fn clears_suspect(removed: bool) -> bool {
    !removed
}

pub(crate) fn in_flight(journal: &str) -> Vec<String> {
    let mut open: Vec<(String, i64)> = Vec::new();
    for line in journal.lines() {
        let line = line.trim();
        let (sign, name) = match line.split_at_checked(1) {
            Some(("+", name)) => (1, name),
            Some(("-", name)) => (-1, name),
            _ => continue,
        };
        if name.len() != 32 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        match open.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 += sign,
            None => open.push((name.to_owned(), sign)),
        }
    }
    open.into_iter().filter(|(_, count)| *count > 0).map(|(name, _)| name).collect()
}

#[cfg(test)]
mod card_caps {
    use super::*;

    fn cap(vendor: u32, device: u32, total_mb: u64, switch: Option<&str>) -> Option<CardCap> {
        card_cap(vendor, device, None, total_mb, |_| cap_switch(switch))
    }

    #[test]
    fn an_intel_card_s_compiles_are_bound_by_the_pc_s_memory() {
        let pcs = [(8_100, 3), (15_760, 3), (16_384, 3), (23_900, 4), (24_576, 4), (32_600, 6), (65_300, 6), (0, 6)];
        for (total_mb, most) in pcs {
            for device in [0xe20b, 0x56a0, 0x64a0] {
                let card = cap(INTEL, device, total_mb, None).expect("a cap on Intel");
                assert_eq!((card.cap, card.set, card.rule.by_pc), (most, false, true), "{total_mb} MB");
                assert_eq!((card.rule.vendor, card.arch, card.reason()), ("intel", "arc", "driver memory"));
            }
        }
    }

    #[test]
    fn the_switch_of_the_card_s_maker_sets_the_cap_or_lifts_it() {
        for (vendor, device, rule) in [(INTEL, 0xe20b, &INTEL_RULE), (AMD, 0x7550, &AMD_RULE)] {
            assert_eq!(cap(vendor, device, 16_000, Some("0")), None);
            let set = cap(vendor, device, 16_000, Some(" 12 ")).expect("set");
            assert_eq!((set.cap, set.set, set.reason()), (12, true, rule.switch));
            assert_eq!(cap(vendor, device, 16_000, Some("99")).map(|c| c.cap), Some(32));
            assert_eq!(cap(vendor, device, 16_000, Some("auto")), cap(vendor, device, 16_000, None));
            card_cap(vendor, device, None, 16_000, |asked| {
                assert_eq!(asked, rule, "each maker has its own switch");
                CapSwitch::Table
            });
        }
        assert_ne!(AMD_RULE.switch, INTEL_RULE.switch);
    }

    #[test]
    fn amd_keeps_eight_a_process_and_the_others_have_no_cap() {
        for device in [0x73bf, 0x744c, 0x7550, 0x7340] {
            let card = cap(AMD, device, 16_000, None).expect("a cap on AMD");
            assert_eq!((card.cap, card.rule.by_pc, card.reason()), (AMD_WORKERS, false, "driver stability"));
            assert_eq!(card.arch, amd_arch(device).name());
        }
        for vendor in [0x10DE, 0x1414, 0] {
            assert_eq!(cap(vendor, 0x2c02, 16_000, None), None);
        }
    }
}

#[cfg(test)]
mod left_out {
    use super::left_out;

    #[test]
    fn a_new_form_makes_again_what_faulted_and_leaves_what_ended_the_program() {
        let (fault, end) = ("c0000005", "00000000");
        let lines = [("a", "old", fault), ("b", "old", end), ("c", "new", fault), ("d", "another", end)]
            .map(|(name, driver, code)| format!("{} {driver} graphics {code} 1766000000 fault ps\n", name.repeat(32)))
            .concat();
        for (driver, before, out) in [("old", None, "ab"), ("new", Some("old"), "bc"), ("new", None, "c")] {
            let mut names: Vec<String> = left_out(&lines, driver, before, false).into_iter().collect();
            names.sort_unstable();
            assert_eq!(names, out.chars().map(|name| name.to_string().repeat(32)).collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod compiler_module {
    use super::largest_compiler;

    #[test]
    fn the_driver_store_compiler_wins_over_a_stub_loaded_first() {
        let store = r"C:\Windows\System32\DriverStore\FileRepository\u0206168.inf_amd64\B026806\AMDXC64.DLL";
        let picked = largest_compiler([
            (r"C:\Windows\System32\amdxc64.dll".to_owned(), 0x7ffd_1000_0000, 0x1_f000),
            (r"C:\Windows\System32\DriverStore\FileRepository\u0206168.inf_amd64\B026806\amdxcffx64.dll".to_owned(), 0x7ffc_8000_0000, 0x900_0000),
            (store.to_owned(), 0x7ffc_931e_0000, 0x878_c000),
        ]);
        assert_eq!(picked, Some((0x7ffc_931e_0000, 0x878_c000, store.to_owned())));
    }

    #[test]
    fn other_modules_and_empty_entries_are_not_the_compiler() {
        assert_eq!(largest_compiler([(r"C:\Windows\System32\amdxcffx64.dll".to_owned(), 0x1000, 0x2000)]), None);
        assert_eq!(largest_compiler([(r"C:\x\amdxc64.dll".to_owned(), 0, 0x2000)]), None);
        assert_eq!(largest_compiler([(r"C:\x\amdxc64.dll".to_owned(), 0x1000, 0)]), None);
        assert_eq!(largest_compiler([("amdxc64.dll".to_owned(), 0x1000, 0x2000)]), Some((0x1000, 0x2000, "amdxc64.dll".to_owned())));
    }
}
