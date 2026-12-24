// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

pub const VARIABLES: &str = "COROQ_";
pub const MANIFEST: &str = "cqm";

pub fn folder() -> &'static str {
    if cfg!(windows) { "Indica" } else { "indica" }
}

pub fn variable_rest(name: &str) -> Option<&str> {
    name.get(..VARIABLES.len()).filter(|head| head.eq_ignore_ascii_case(VARIABLES)).map(|_| &name[VARIABLES.len()..])
}

pub fn cached_image(local: &Path, console: &str, hash: &str) -> Option<PathBuf> {
    let path = local.join(folder()).join("cache").join(console).join("images").join(format!("coroq-image-{hash}.dll"));
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_start_with_the_product_name() {
        assert_eq!(variable_rest("COROQ_GAME_DIR"), Some("GAME_DIR"));
        assert_eq!(variable_rest("coroq_game_dir"), Some("game_dir"));
        assert_eq!(variable_rest("COROQ_"), Some(""));
        assert_eq!(variable_rest("GAME_DIR"), None);
        assert_eq!(variable_rest("CORO"), None);
    }

    #[test]
    fn the_folder_is_indica_and_cached_images_ignore_legacy_folders() {
        assert_eq!(folder(), if cfg!(windows) { "Indica" } else { "indica" });
        let local = std::env::temp_dir().join(format!("indica-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&local);
        let consoles = "series-x";
        let hash = "0123456789abcdef";
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            let dir = local.join(legacy).join("cache").join(consoles).join("images");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("coroq-image-{hash}.dll")), b"legacy bait").unwrap();
        }
        assert_eq!(cached_image(&local, consoles, hash), None, "legacy cache is never used");
        let indie = local.join(folder()).join("cache").join(consoles).join("images");
        std::fs::create_dir_all(&indie).unwrap();
        std::fs::write(indie.join(format!("coroq-image-{hash}.dll")), b"indica").unwrap();
        assert_eq!(cached_image(&local, consoles, hash), Some(indie.join(format!("coroq-image-{hash}.dll"))));
        for legacy in ["Coroq", "Kelvaroq", "VODKA"] {
            let bait = local.join(legacy).join("cache").join(consoles).join("images").join(format!("coroq-image-{hash}.dll"));
            assert_eq!(std::fs::read(&bait).unwrap(), b"legacy bait", "{legacy} bait changed");
        }
        std::fs::remove_dir_all(&local).unwrap();
    }
}
