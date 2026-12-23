// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

use anyhow::{Context, Result};

use super::pack::{Kind, Reader};
use super::record::{ATTACHED, FILE, SURROUNDINGS};
use crate::device::console;

const ENGINE: &str = "engine";
const CARD: &str = "card";
const CONSOLE: &str = "console";
const OURS: &str = "COROQ_";
const OF_THE_RECORDER: &str = "COROQ_FRAME_RECORD";
const OF_THE_CARD: [&str; 7] = [
    "COROQ_ADAPTER",
    "COROQ_CARD_AS",
    "COROQ_D3D12_WARP",
    "COROQ_DEDICATED_GPU",
    "COROQ_HOST_DEVICE",
    "COROQ_PREFERRED_PCI",
    "COROQ_RANKED_PROBES",
];

pub(super) fn now() -> String {
    let mut lines = vec![format!("{ENGINE}={}", env!("CARGO_PKG_VERSION")), format!("{CONSOLE}={}", console::current().name())];
    lines.extend(crate::host::adapter_identity().map(|card| format!("{CARD}={card}")));
    let ours = std::env::vars().filter(|(name, _)| name.starts_with(OURS));
    lines.extend(ours.map(|(name, value)| format!("{name}={}", value.replace(['\r', '\n'], " "))));
    lines.join("\n")
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Surroundings {
    pub engine: String,
    pub card: String,
    pub console: String,
    pub variables: Vec<(String, String)>,
    pub files: Vec<(String, Vec<u8>)>,
}

fn for_every_pc(name: &str, value: &str) -> bool {
    name.starts_with(OURS)
        && !name.starts_with(OF_THE_RECORDER)
        && !OF_THE_CARD.contains(&name)
        && !value.contains(['\\', '/'])
}

impl Surroundings {
    pub fn read(folder: &Path) -> Result<Surroundings> {
        let reader = Reader::open(&folder.join(FILE))?;
        let facts = |a: u64| reader.of(Kind::Facts).filter(move |chunk| chunk.a == a);
        let text = reader.bytes(facts(SURROUNDINGS).next().context("the recording was not finished")?)?;
        let mut read = Surroundings::of(&String::from_utf8_lossy(&text));
        for chunk in facts(ATTACHED) {
            let bytes = reader.bytes(chunk)?;
            let end = bytes.iter().position(|&b| b == 0).context("an attached file has no name")?;
            read.files.push((String::from_utf8_lossy(&bytes[..end]).into_owned(), bytes[end + 1..].to_vec()));
        }
        Ok(read)
    }

    fn of(text: &str) -> Surroundings {
        let mut read = Surroundings::default();
        for (name, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match name {
                ENGINE => read.engine = value.to_owned(),
                CARD => read.card = value.to_owned(),
                CONSOLE => read.console = value.to_owned(),
                _ if for_every_pc(name, value) => read.variables.push((name.to_owned(), value.to_owned())),
                _ => {}
            }
        }
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_set_comes_back_without_the_folders_nor_the_card_of_the_recording() {
        let text = "engine=1.2.3\nconsole=Xbox Series S\ncard=a card\nCOROQ_A=1\nCOROQ_B=C:\\folder\nCOROQ_FRAME_RECORD_AT=2:20\nPATH=x\n\
                    COROQ_D3D12_WARP=1\nCOROQ_PREFERRED_PCI=10de:2c02\nCOROQ_CARD_AS=rx7600";
        let read = Surroundings::of(text);
        assert_eq!((read.engine.as_str(), read.card.as_str(), read.console.as_str()), ("1.2.3", "a card", "Xbox Series S"));
        assert_eq!(read.variables, [("COROQ_A".to_owned(), "1".to_owned())]);
        let now = Surroundings::of(&now());
        assert_eq!(now.engine, env!("CARGO_PKG_VERSION"));
    }
}
