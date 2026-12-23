// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const NVIDIA_CAPTURE: &str = "nvspcap";

pub const OVERLAYS: [(&str, &str); 18] = [
    ("gameoverlayrenderer", "Steam overlay"),
    ("discordhook", "Discord overlay"),
    ("rtsshooks", "RivaTuner Statistics Server (MSI Afterburner)"),
    ("graphics-hook", "OBS capture"),
    (NVIDIA_CAPTURE, "NVIDIA capture module"),
    ("amdihk", "AMD Software overlay"),
    ("eosovh", "Epic Games overlay"),
    ("igo64", "EA app overlay"),
    ("nahimic", "Nahimic audio overlay"),
    ("gtiii-osd", "ASUS GPU Tweak III overlay"),
    ("medalhook", "Medal capture"),
    ("reshade", "ReShade"),
    ("specialk", "Special K"),
    ("bdcam", "Bandicam"),
    ("fraps", "Fraps"),
    ("dxtory", "Dxtory"),
    ("overwolf", "Overwolf"),
    ("owclient", "Overwolf"),
];

pub fn overlay(name: &str) -> Option<&'static str> {
    let file = file_name(name);
    OVERLAYS.iter().find(|(start, _)| starts_with_folded(file, start)).map(|&(_, shown)| shown)
}

pub fn nvidia_capture(name: &str) -> bool {
    starts_with_folded(file_name(name), NVIDIA_CAPTURE)
}

fn file_name(name: &str) -> &[u8] {
    let bytes = name.as_bytes();
    let from = bytes.iter().rposition(|&b| b == b'\\' || b == b'/').map_or(0, |at| at + 1);
    &bytes[from..]
}

fn starts_with_folded(file: &[u8], start: &str) -> bool {
    file.get(..start.len()).is_some_and(|head| head.eq_ignore_ascii_case(start.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overlay_is_named_by_its_file_and_a_driver_is_not() {
        for (path, shown) in [
            (r"C:\Windows\System32\DriverStore\FileRepository\u0.inf_amd64_0\B0\amdihk64.dll", "AMD Software overlay"),
            (r"C:\ProgramData\A-Volute\x64\NahimicOSD.dll", "Nahimic audio overlay"),
            ("GTIII-OSD64.dll", "ASUS GPU Tweak III overlay"),
            ("OWClient.dll", "Overwolf"),
            ("RTSSHooks64.dll", "RivaTuner Statistics Server (MSI Afterburner)"),
        ] {
            assert_eq!(overlay(path), Some(shown), "{path}");
        }
        assert_eq!(overlay(r"C:\Windows\System32\amdxc64.dll"), None);
        assert!(nvidia_capture("NvSpCap64.dll") && !nvidia_capture("nvwgf2umx.dll"));
    }
}
