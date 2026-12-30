// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use coroq_shader::HwStage;
use coroq_shader::emit::emulated::shared::{Copies, Counted, Entry, Names, translate_shared};
use coroq_shader::emit::key;

use super::*;

const PROGRAMS: &str = "COROQ_TEST_PROGRAMS";
const MOST: usize = 200;
const SCOPE: [u8; 32] = [7; 32];

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = std::env::temp_dir().join(format!("coroq-lists-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Folder(folder)
    }

    fn open(&self, scope: [u8; 32]) -> Kept {
        Kept::open(&self.0, scope).expect("the lists' translations")
    }

    fn file(&self) -> PathBuf {
        self.0.join(format!("{NAME}.data"))
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.file()).expect("what is kept")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn key(n: u8) -> CacheKey {
    CacheKey::for_version("a mesh program", FORMAT, &[n])
}

fn made(n: u8) -> (HostShader, Reads) {
    let shader = HostShader {
        stage: HwStage::Vs,
        dxil: vec![n; 4000 + usize::from(n)],
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: vec![n],
        root_srvs: Vec::new(),
        root_uavs: Vec::new(),
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        lds_meetings: [0; 2],
        constant_reads: Vec::new(),
        slot_views: vec![(n, 5)],
        direct_cbvs: Vec::new(),
        promoted_cbvs: Vec::new(),
        promoted_srvs: Vec::new(),
        promoted_table_srvs: Vec::new(),
        promoted_bundle: 0,
        promoted_samplers: Vec::new(),
        promoted_table_uavs: Vec::new(),
        raw_uav_shift_base: 0,
        packed_shifts: false,
    };
    (shader, every_way_to_read()[usize::from(n)])
}

fn every_way_to_read() -> Vec<Reads> {
    let at = |user, entry| Entry { user, entry };
    let mut all = Vec::new();
    for copies in [Copies::None, Copies::Any, Copies::Bounded, Copies::BoundedAndNamed] {
        for n in 0..64u32 {
            let on = |k: u32| n >> k & 1 != 0;
            let names = Names { user: on(1).then_some(3), kind: on(2).then_some(5), below_zero: on(3) };
            let list = on(5).then_some((at(6, 2), on(1)));
            all.push(Reads {
                mesh: at(n, 4095 - n),
                word: on(3).then_some(n),
                wraps: on(0),
                copies,
                names: on(4).then_some(names),
                skips_names: on(2),
                counted: on(1).then_some(Counted { words: at(9, n), list }),
            });
        }
    }
    all
}

fn never() -> Result<(HostShader, Reads), String> {
    Err("translated again".into())
}

#[test]
fn what_a_program_reads_comes_back_from_its_words_and_from_no_others() {
    for reads in every_way_to_read() {
        let words = reads.words();
        assert_eq!(Reads::of_words(words), Some(reads));
        for at in 0..words.len() {
            for bit in 0..32 {
                let mut other = words;
                other[at] ^= 1 << bit;
                assert_ne!(Reads::of_words(other), Some(reads), "word {at}, bit {bit} of {reads:?}");
            }
        }
    }
}

#[test]
fn a_translation_is_made_once_and_read_at_the_next_start_under_its_own_key_only() {
    let folder = Folder::new("once");
    {
        let kept = folder.open(SCOPE);
        assert_eq!(through(&kept, &key(1), || Err("a program that is refused".into())), Err("a program that is refused".into()));
        for n in 1..40 {
            assert_eq!(through(&kept, &key(n), || Ok(made(n))), Ok(made(n)));
            assert_eq!(through(&kept, &key(n), never), Ok(made(n)), "in the same start");
        }
        assert!(!kept.knows("0123456789abcdef"));
        kept.note("0123456789abcdef");
    }
    let kept = folder.open(SCOPE);
    for n in 1..40 {
        assert_eq!(through(&kept, &key(n), never), Ok(made(n)), "at the next start");
    }
    assert_eq!(through(&kept, &key(40), never), never());
    assert_eq!(["0123456789abcdef", "0123456789abcdee"].map(|name| kept.knows(name)), [true, false]);
}

#[test]
fn another_version_starts_from_nothing_and_leaves_nothing_behind() {
    let folder = Folder::new("version");
    (1..40).for_each(|n| folder.open(SCOPE).keep(&key(n), &made(n)));
    let before = folder.bytes().len();
    let kept = folder.open([8; 32]);
    assert!(kept.0.open_stats().scope_reset && kept.0.is_empty());
    assert_eq!(kept.read(&key(1)), None);
    drop(kept);
    assert!(before > 39 * 4000 && folder.bytes().len() < 100, "{before} bytes, then {}", folder.bytes().len());
}

#[test]
fn a_file_cut_anywhere_gives_whole_translations_or_none_and_goes_on() {
    let folder = Folder::new("cut");
    (1..4).for_each(|n| folder.open(SCOPE).keep(&key(n), &made(n)));
    let whole = folder.bytes();
    for left in (0..whole.len()).step_by(617).chain([whole.len() - 1]) {
        std::fs::write(folder.file(), &whole[..left]).expect("cut");
        let kept = folder.open(SCOPE);
        let whole_one = |&n: &u8| kept.read(&key(n)).inspect(|found| assert_eq!(found, &made(n))).is_some();
        let read: Vec<_> = (1..4).filter(whole_one).collect();
        assert!(read.len() < 3, "{left} bytes of {} gave {read:?}", whole.len());
        for n in 1..4 {
            assert_eq!(through(&kept, &key(n), || Ok(made(n))), Ok(made(n)));
        }
        drop(kept);
        let again = folder.open(SCOPE);
        (1..4).for_each(|n| assert_eq!(through(&again, &key(n), never), Ok(made(n)), "{left} bytes left, then made again"));
    }
}

#[test]
fn a_damaged_translation_is_made_again_and_the_others_stay() {
    let folder = Folder::new("damaged");
    (1..4).for_each(|n| folder.open(SCOPE).keep(&key(n), &made(n)));
    let whole = folder.bytes();
    let second = whole.windows(64).position(|bytes| bytes == [2; 64]).expect("the second program");
    for at in [second, second - 40, second + 3000] {
        let mut damaged = whole.clone();
        damaged[at] ^= 0x10;
        std::fs::write(folder.file(), &damaged).expect("damaged");
        let kept = folder.open(SCOPE);
        let translated = Cell::new(0);
        for n in 1..4 {
            let afresh = || {
                translated.set(translated.get() + 1);
                Ok(made(n))
            };
            assert_eq!(through(&kept, &key(n), afresh), Ok(made(n)));
        }
        assert_eq!(translated.get(), 1, "byte {at}");
        drop(kept);
        let again = folder.open(SCOPE);
        (1..4).for_each(|n| assert_eq!(through(&again, &key(n), never), Ok(made(n)), "byte {at}, then made again"));
    }
}

#[test]
fn two_games_at_once_share_what_is_there_and_only_the_first_writes() {
    let folder = Folder::new("two");
    folder.open(SCOPE).keep(&key(1), &made(1));
    let first = folder.open(SCOPE);
    let second = folder.open(SCOPE);
    let other_version = folder.open([8; 32]);
    assert_eq!([&first, &second, &other_version].map(|kept| kept.0.is_read_only()), [false, true, true]);
    assert_eq!(through(&second, &key(1), never), Ok(made(1)));
    assert_eq!(through(&other_version, &key(1), || Ok(made(9))), Ok(made(9)));
    assert_eq!(through(&second, &key(2), || Ok(made(2))), Ok(made(2)));
    second.note("0123456789abcdef");
    assert_eq!(through(&first, &key(3), || Ok(made(3))), Ok(made(3)));
    drop((first, second, other_version));
    let kept = folder.open(SCOPE);
    assert_eq!([1, 2, 3, 9].map(|n| kept.read(&key(n)).is_some()), [true, false, true, false]);
    assert!(!kept.knows("0123456789abcdef"));
}

#[test]
fn they_are_kept_unless_told_not_to_be_or_made_during_the_game() {
    let said = |by_itself| [None, Some("0"), Some(""), Some("1"), Some(" 1 ")].map(|value| asked(value, by_itself));
    assert_eq!(said(true), [true, false, false, true, true]);
    assert_eq!(said(false), [false, false, false, true, true]);
}

#[test]
#[ignore = "reads the mesh programs of the file named by COROQ_TEST_PROGRAMS, on the PC that holds it"]
fn the_programs_of_a_file_come_back_from_the_disk_as_they_were_translated() {
    let file = std::fs::File::open(std::env::var_os(PROGRAMS).expect(PROGRAMS)).expect("the programs");
    let mut file = std::io::BufReader::new(file);
    let mesh = |container: &Vec<u8>| key::translation_stage(container) == Some(HwStage::Ms);
    let programs: Vec<_> = std::iter::from_fn(|| next_program(&mut file)).filter(mesh).take(MOST).collect();
    let folder = Folder::new("title");
    let mut longest = [Duration::ZERO; 2];
    let mut timed = |which: usize, make: &mut dyn FnMut() -> Result<(HostShader, Reads), String>| {
        let began = Instant::now();
        let made = make();
        longest[which] = longest[which].max(began.elapsed());
        (made, began.elapsed())
    };
    let kept = folder.open(SCOPE);
    let mut spent = [Duration::ZERO; 2];
    let mut first = Vec::new();
    for container in &programs {
        let afresh = || shader_cache::with_nothing_promoted(|| translate_shared(container)).map_err(|e| e.to_string());
        let (made, took) = timed(0, &mut || through(&kept, &key_of_a_test(container), &afresh));
        spent[0] += took;
        first.push(made);
    }
    drop(kept);
    let bytes = folder.bytes().len();
    let kept = folder.open(SCOPE);
    for (container, first) in programs.iter().zip(&first).filter(|(_, first)| first.is_ok()) {
        let (made, took) = timed(1, &mut || through(&kept, &key_of_a_test(container), never));
        spent[1] += took;
        assert_eq!(&made, first);
    }
    let translated = first.iter().filter(|made| made.is_ok()).count();
    println!(
        "{} mesh programs, {translated} drawn from lists: translated in {:.0?}, {:.1?} at most; read back in {:.1?}, \
         {:.1?} at most; {} KB on the disk",
        programs.len(),
        spent[0],
        longest[0],
        spent[1],
        longest[1],
        bytes >> 10
    );
    assert!(translated > 0);
}

fn key_of_a_test(container: &[u8]) -> CacheKey {
    CacheKey::for_version("a program of the file", FORMAT, container)
}

fn next_program(file: &mut impl std::io::Read) -> Option<Vec<u8>> {
    let mut whole = vec![0; 28];
    file.read_exact(&mut whole).ok()?;
    let size = u32::from_le_bytes(whole[24..].try_into().expect("four bytes")) as usize;
    whole.resize(size, 0);
    file.read_exact(&mut whole[28..]).expect("a whole program");
    Some(whole)
}
