// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const PAGE: usize = 4096;
const STRIDE: u64 = 64 << 10;
const MOST_SCANNED: u64 = 4 << 30;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub name: String,
    pub bytes: u64,
    pub filled_mb: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Census {
    pub files: usize,
    pub bytes: u64,
    pub own: Vec<Own>,
}

pub fn filled(pages: impl IntoIterator<Item = bool>, stride: u64) -> u64 {
    pages.into_iter().filter(|&used| used).count() as u64 * stride
}

fn sampled_fill(path: &Path, bytes: u64) -> Option<u64> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut page = [0u8; PAGE];
    let mut used = Vec::new();
    let mut at = 0u64;
    while at < bytes {
        file.seek(SeekFrom::Start(at)).ok()?;
        let n = file.read(&mut page).ok()?;
        used.push(page[..n].iter().any(|&b| b != 0));
        at += STRIDE;
    }
    Some(filled(used, STRIDE).min(bytes))
}

pub fn take(folder: &Path, own: &[String], scan: bool) -> Census {
    let mut census = Census::default();
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                census.files += 1;
                census.bytes += meta.len();
            }
        }
    }
    let mut scanned = 0u64;
    for name in own {
        let path = folder.join(name);
        let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
        let filled = if scan && scanned + bytes <= MOST_SCANNED { sampled_fill(&path, bytes).unwrap_or(0) } else { 0 };
        scanned += bytes;
        census.own.push(Own { name: name.clone(), bytes, filled_mb: filled >> 20 });
    }
    census
}

pub fn line(when: &str, c: &Census) -> String {
    let scanned = c.own.iter().any(|o| o.filled_mb > 0);
    let own: Vec<String> = c
        .own
        .iter()
        .map(|o| {
            if scanned {
                format!("{} {} MB, about {} MB of it written", o.name, o.bytes >> 20, o.filled_mb)
            } else {
                format!("{} {} MB", o.name, o.bytes >> 20)
            }
        })
        .collect();
    let own_mb: u64 = c.own.iter().map(|o| o.bytes >> 20).sum();
    let filled_mb: u64 = c.own.iter().map(|o| o.filled_mb).sum();
    format!(
        "driver shader cache folder ({when}): {} files, {} MB in all, {} MB of them other programs' or older ones'; \
         this program's open files {} MB{}: {} (COROQ_DRIVER_WORK_LOG)",
        c.files,
        c.bytes >> 20,
        (c.bytes >> 20).saturating_sub(own_mb),
        own_mb,
        if scanned { format!(", about {filled_mb} MB written") } else { String::new() },
        if own.is_empty() { "none".to_owned() } else { own.join("; ") }
    )
}

#[cfg(test)]
mod tests {
    use super::{Census, Own, filled, line};

    #[test]
    fn the_fill_counts_the_sampled_pages_written() {
        assert_eq!(filled([true, false, true, true], 64 << 10), 3 * (64 << 10));
        assert_eq!(filled([false; 4], 64 << 10), 0);
    }

    #[test]
    fn the_line_names_the_programs_files_and_the_rest() {
        let c = Census {
            files: 3,
            bytes: 300 << 20,
            own: vec![Own { name: "0002a91c2fbd3d8f.nvph".into(), bytes: 256 << 20, filled_mb: 96 }],
        };
        let text = line("later", &c);
        assert!(text.contains("(later): 3 files, 300 MB in all, 44 MB of them other programs'"));
        assert!(text.contains("0002a91c2fbd3d8f.nvph 256 MB, about 96 MB of it written"));
    }
}
