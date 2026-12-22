// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;
use std::sync::OnceLock;

use crate::host::vendor_profile::{self, Lever};

pub(super) fn name_of(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?.trim();
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
}

fn name() -> Option<&'static str> {
    static NAME: OnceLock<Option<String>> = OnceLock::new();
    NAME.get_or_init(|| name_of(&std::env::current_exe().ok()?)).as_deref()
}

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let value = std::env::var(Lever::PrepPerExe.switch()).ok();
        vendor_profile::state(Lever::PrepPerExe, value.as_deref(), vendor_profile::vendor()) == Some(true)
    })
}

pub(super) fn feed_context(h: &mut blake3::Hasher) {
    let kept = on();
    let program = name();
    if let (true, Some(program)) = (kept, program) {
        h.update(b"driver cache program ");
        h.update(program.as_bytes());
        h.update(&[0]);
        if let Ok(key) = super::build_key() {
            h.update(key.as_bytes());
        }
    }
    static SAID: OnceLock<()> = OnceLock::new();
    SAID.get_or_init(|| {
        tracing::info!(
            on = kept,
            program = program.unwrap_or("-"),
            "pipelines: the preparation is kept per engine program, the name the NVIDIA driver keys its own shader \
             cache on: another program (a new name, the other processor build) is prepared again, and so is another \
             shader key (shader-key --print), at which the launcher empties the driver's cache; every pipeline is \
             loaded from its blob in that program so that the driver fills its cache for it ({}: on on NVIDIA \
             cards, 0 off, 1 on)",
            Lever::PrepPerExe.switch()
        );
    });
}

#[cfg(test)]
mod tests {
    use super::name_of;
    use std::path::Path;

    #[test]
    fn the_program_is_its_file_name_in_lower_case() {
        assert_eq!(name_of(Path::new(r"D:\x\native\Coroq-Engine-znver5.exe")).as_deref(), Some("coroq-engine-znver5.exe"));
        assert_eq!(name_of(Path::new(r"D:\x\native\COROQ-ENGINE-ZNVER4.EXE")).as_deref(), Some("coroq-engine-znver4.exe"));
        assert_ne!(name_of(Path::new(r"D:\x\native\coroq-engine-znver4.exe")), name_of(Path::new(r"D:\x\native\coroq-engine-znver5.exe")));
        assert_eq!(name_of(Path::new(r"C:\Users\a\Desktop\b\native\coroq-engine.exe")).as_deref(), Some("coroq-engine.exe"));
        assert_eq!(
            name_of(Path::new(r"D:\one\coroq-engine.exe")),
            name_of(Path::new(r"E:\two\other\COROQ-ENGINE.EXE"))
        );
        assert_eq!(name_of(Path::new(r"\")), None);
    }
}
