// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;

pub(super) const FILE: &str = "other-screens.txt";
const KEPT: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Word {
    Took,
    PlayingOnce,
    Playing,
    Refused,
}

impl Word {
    const ALL: [Word; 4] = [Word::Took, Word::PlayingOnce, Word::Playing, Word::Refused];

    fn written(self) -> &'static str {
        match self {
            Word::Took => "took",
            Word::PlayingOnce => "playing once",
            Word::Playing => "playing",
            Word::Refused => "refused",
        }
    }
}

fn lines(dir: &Path) -> Vec<String> {
    let kept = std::fs::read_to_string(dir.join(FILE)).unwrap_or_default();
    kept.lines().map(str::to_owned).collect()
}

fn about<'a>(line: &'a str, pair: &str) -> Option<&'a str> {
    let (word, of) = line.split_once('\t')?;
    (of == pair).then_some(word)
}

pub(super) fn read(dir: &Path, pair: &str) -> Option<Word> {
    let lines = lines(dir);
    let word = lines.iter().find_map(|line| about(line, pair))?;
    Word::ALL.into_iter().find(|known| known.written() == word)
}

pub(super) fn write(dir: &Path, pair: &str, word: Word) -> io::Result<()> {
    let others = lines(dir).into_iter().filter(|line| about(line, pair).is_none()).take(KEPT - 1);
    let mut file = String::new();
    for line in std::iter::once(format!("{}\t{pair}", word.written())).chain(others) {
        file.push_str(&line);
        file.push('\n');
    }
    let mut to = File::create(dir.join(FILE))?;
    to.write_all(file.as_bytes())?;
    to.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_holds_for_one_pair_of_card_and_screen() {
        let dir = super::super::tests::a_folder("notes");
        let of = |version: &str, driver: &str, screen: &str| {
            format!("coroq {version}; A card [1002:13c0], driver {driver}; the screen {screen} on Another [10de:2c02], driver 32.0.15.9636")
        };
        let first = of("1.6.0", "32.0.1.1", "GSM5BBF");
        let others = [of("1.6.1", "32.0.1.1", "GSM5BBF"), of("1.6.0", "32.0.1.2", "GSM5BBF"), of("1.6.0", "32.0.1.1", "DEL4141")];
        assert_eq!(read(&dir, &first), None);
        for word in Word::ALL {
            write(&dir, &first, word).expect("a word");
            assert_eq!(read(&dir, &first), Some(word));
            assert!(others.iter().all(|pair| read(&dir, pair).is_none()), "tried again when one of them changes");
        }
        write(&dir, &others[2], Word::Took).expect("a word");
        assert_eq!([&first, &others[2]].map(|pair| read(&dir, pair)), [Some(Word::Refused), Some(Word::Took)]);
        for n in 0..KEPT {
            write(&dir, &of("1.6.0", "32.0.1.1", &format!("SCREEN{n}")), Word::Took).expect("a word");
        }
        assert_eq!((lines(&dir).len(), read(&dir, &first)), (KEPT, None), "the file does not grow");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
