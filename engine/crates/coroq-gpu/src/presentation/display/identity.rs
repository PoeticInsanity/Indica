// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Graphics::Gdi::{DISPLAY_DEVICE_ACTIVE, DISPLAY_DEVICEW, EnumDisplayDevicesW};
use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
use windows::core::PCWSTR;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Known {
    pub number: String,
    pub id: String,
    pub primary: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Asked {
    pub number: Option<String>,
    pub id: Option<String>,
}

impl Asked {
    pub(super) fn of(config: &super::Config) -> Asked {
        let id = config.monitor_id.clone().filter(|id| on() && config.monitor.is_some() && model(id).is_some());
        Asked { number: config.monitor.clone(), id }
    }

    pub(super) fn known(&self, number: &str, primary: bool) -> Known {
        let id = if self.id.is_some() { interface(number) } else { String::new() };
        Known { number: number.to_owned(), id, primary }
    }

    pub(super) fn find(&self, screens: &[Known]) -> Option<usize> {
        let number = self.number.as_deref()?.trim();
        let named = |s: &Known| s.number.eq_ignore_ascii_case(number);
        let Some(kind) = self.id.as_deref().and_then(model) else {
            return screens.iter().position(named);
        };
        let same = |s: &Known| self.id.as_deref().is_some_and(|id| s.id.eq_ignore_ascii_case(id.trim()));
        let likely = |s: &Known| (!named(s), s.primary, s.number.len(), s.number.to_ascii_uppercase());
        screens
            .iter()
            .position(same)
            .or_else(|| {
                let alike = |s: &Known| model(&s.id).is_some_and(|other| other.eq_ignore_ascii_case(kind));
                (0..screens.len()).filter(|&i| alike(&screens[i])).min_by_key(|&i| likely(&screens[i]))
            })
            .or_else(|| screens.iter().position(|s| s.id.is_empty() && named(s)))
    }

    pub(super) fn say(&self, screens: &[Known], found: Option<usize>) {
        static AWAY: AtomicBool = AtomicBool::new(false);
        static RENUMBERED: AtomicBool = AtomicBool::new(false);
        let Some(number) = self.number.as_deref() else { return };
        let kind = self.id.as_deref().and_then(model).unwrap_or("unknown");
        match found.map(|at| &screens[at]) {
            None if !AWAY.swap(true, Ordering::Relaxed) => tracing::warn!(
                asked = number,
                model = kind,
                monitors = ?screens.iter().map(|s| (s.number.as_str(), model(&s.id).unwrap_or("unknown"))).collect::<Vec<_>>(),
                "display: the chosen monitor is not there; the primary monitor is used (said once)"
            ),
            Some(screen) if !screen.number.eq_ignore_ascii_case(number.trim()) && !RENUMBERED.swap(true, Ordering::Relaxed) => {
                tracing::info!(
                    asked = number,
                    model = kind,
                    monitor = %screen.number,
                    "display: Windows gives the chosen monitor another number now (said once)"
                );
            }
            _ => {}
        }
    }
}

pub(super) fn model(id: &str) -> Option<&str> {
    id.split('#').nth(1).filter(|model| !model.is_empty())
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("COROQ_SCREEN_IDENTITY").ok().as_deref().map(str::trim) != Some("0"))
}

pub(super) fn interface(number: &str) -> String {
    let wide: Vec<u16> = number.encode_utf16().chain([0]).collect();
    let mut first = None;
    for at in 0..16 {
        let mut found = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !unsafe { EnumDisplayDevicesW(PCWSTR(wide.as_ptr()), at, &mut found, EDD_GET_DEVICE_INTERFACE_NAME) }.as_bool() {
            break;
        }
        let end = found.DeviceID.iter().position(|&c| c == 0).unwrap_or(found.DeviceID.len());
        let id = String::from_utf16_lossy(&found.DeviceID[..end]);
        if found.StateFlags.contains(DISPLAY_DEVICE_ACTIVE) {
            return id;
        }
        first.get_or_insert(id);
    }
    first.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASES: &str = include_str!("../../../../../../launcher/src/launcher/testdata/case-screens.txt");

    #[test]
    fn the_chosen_screen_is_the_one_the_launcher_finds() {
        let given = |word: &str| (word != "-").then(|| word.to_owned());
        let (mut screens, mut asked, mut tried) = (Vec::new(), Asked::default(), 0);
        let mut case = "";
        for line in CASES.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words[..] {
                ["case", ..] => (case, screens, asked) = (line, Vec::new(), Asked::default()),
                [kind @ ("primary" | "screen"), number, id] => screens.push(Known {
                    number: number.to_owned(),
                    id: given(id).unwrap_or_default(),
                    primary: kind == "primary",
                }),
                ["chosen", number, id] => asked = Asked { number: given(number), id: given(id) },
                ["found", number] => {
                    let found = asked.find(&screens);
                    assert_eq!(found.map(|at| screens[at].number.clone()), given(number), "{case}");
                    asked.say(&screens, found);
                    tried += 1;
                }
                _ => panic!("{line}"),
            }
        }
        assert_eq!(tried, 20);
    }

    #[test]
    fn a_model_is_read_only_in_an_interface_name() {
        assert_eq!(model(r"\\?\DISPLAY#GSM5BBF#5&1d3a0d5b&0&UID4352#{e6f07b5f}"), Some("GSM5BBF"));
        assert_eq!(model(r"\\.\DISPLAY2"), None);
        assert_eq!(model("a##b"), None);
        assert_eq!(model(""), None);
    }

    #[test]
    fn an_identity_is_asked_only_beside_a_number() {
        let id = r"\\?\DISPLAY#DEL41D9#5&1d3a0d5b&0&UID4354#{e6f07b5f}";
        let config = |monitor: Option<&str>, id: &str| super::super::Config {
            monitor: monitor.map(str::to_owned),
            monitor_id: Some(id.to_owned()),
            ..Default::default()
        };
        assert_eq!(Asked::of(&config(Some(r"\\.\DISPLAY2"), id)).id.as_deref(), Some(id));
        assert_eq!(Asked::of(&config(None, id)), Asked::default());
        assert_eq!(Asked::of(&config(Some(r"\\.\DISPLAY2"), "a side screen")).id, None);
    }
}
