// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeSet;
use std::ffi::{CString, c_char, c_void};
use std::sync::mpsc;

use super::super::update::{create_update, submit_blob_delete, submit_blob_write, submit_update_async};
use super::super::{
    AsyncBlock, Container, Provider, XGameSaveBlobInfo, XGameSaveContainerInfo, close_container, containers, delete,
    enumerate_blob_info_by_name, give, hold_save_lock, remaining as remaining_on_disk, report, used_bytes, xasync,
};
use super::*;
use crate::modules::system::xgameruntime::S_OK;

mod session;

const PENDING: HRESULT = 0x8000_000A_u32 as i32;
const SOON: Duration = Duration::from_secs(20);
const HEAD: &str = "Save Game Header";
const DATA: &str = "Save Game Data";

static FULL: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

pub(super) fn full(root: &Path) -> bool {
    FULL.lock().unwrap_or_else(|e| e.into_inner()).contains(root)
}

struct Game {
    saves: PathBuf,
    provider: Provider,
    _alone: MutexGuard<'static, ()>,
}

impl Drop for Game {
    fn drop(&mut self) {
        background::drain();
        settled(&self.provider.root);
        shelves().remove(&self.provider.root);
        let _ = std::fs::remove_dir_all(&self.saves);
    }
}

fn game(what: &str) -> Game {
    let alone = background::ALONE.lock().unwrap_or_else(|e| e.into_inner());
    assert!(background::ready());
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let saves = std::env::temp_dir().join(format!("coroq-save-shelf-{what}-{}-{unique}", std::process::id()));
    let provider = Provider::open(&saves, None).unwrap();
    settled(&provider.root);
    Game { saves, provider, _alone: alone }
}

fn settled(root: &Path) {
    let (told, done) = mpsc::channel();
    assert!(background::aside(Box::new(move || told.send(()).unwrap())));
    done.recv_timeout(SOON * 3).unwrap();
    drop(lock_storage());
    assert!(shelves().get(root).is_none_or(|s| s.saves.values().all(|held| held.waiting == 0)));
}

fn bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let next = |_| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x as u8
    };
    (0..len).map(next).collect()
}

#[test]
fn a_timed_copy_begins_after_the_save_already_sent_and_holds_it() {
    use super::super::snapshots;
    let game = game("copied");
    let into = game.saves.with_extension("copies");
    let places: &'static _ = Box::leak(Box::new(snapshots::Places::of(&game.saves, &into)));
    let holds = lock_storage();
    let mut sent = game.send("SARC0000", "one", &[(DATA, Some(b"just sent"))]);
    let copying = std::thread::spawn(|| snapshots::timed(places));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!into.exists() && background::pending());
    drop(holds);
    assert_eq!(sent.done(), S_OK);
    copying.join().unwrap();
    let copies: Vec<_> = std::fs::read_dir(&into).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(copies.len(), 1);
    let root = copies[0].join(game.root().strip_prefix(&game.saves).unwrap());
    let version = load_named_version(&locate_container(&root, "SARC0000"), "SARC0000").unwrap().unwrap();
    assert_eq!(std::fs::read(version.blob(0)).unwrap(), b"just sent");
    std::fs::remove_dir_all(into).unwrap();
}

struct Sent(Box<AsyncBlock>);

impl Sent {
    fn status(&mut self) -> HRESULT {
        xasync::XAsyncGetStatus(&raw mut *self.0, false)
    }

    fn done(&mut self) -> HRESULT {
        xasync::XAsyncGetStatus(&raw mut *self.0, true)
    }
}

impl Game {
    fn root(&self) -> PathBuf {
        self.provider.root.clone()
    }

    fn container(&self, name: &str) -> *mut Container {
        give(self.provider.container(name))
    }

    fn send(&self, name: &str, display: &str, blobs: &[(&str, Option<&[u8]>)]) -> Sent {
        let none = std::ptr::null();
        let (container, display) = (self.container(name), CString::new(display).unwrap());
        let mut update = std::ptr::null_mut();
        assert_eq!(create_update(none, container, display.as_ptr(), &mut update), S_OK);
        for (blob, data) in blobs {
            let blob = CString::new(*blob).unwrap();
            let hr = match data {
                Some(data) => submit_blob_write(none, update, blob.as_ptr(), data.as_ptr(), data.len()),
                None => submit_blob_delete(none, update, blob.as_ptr()),
            };
            assert_eq!(hr, S_OK);
        }
        let mut sent = Sent(Box::new(AsyncBlock {
            queue: std::ptr::null(),
            context: std::ptr::null_mut(),
            callback: None,
            internal: [0; 4],
        }));
        assert_eq!(submit_update_async(none, update, &raw mut *sent.0), S_OK);
        super::super::update::close_update(none, update);
        close_container(none, container);
        sent
    }

    fn save(&self, name: &str, display: &str, blobs: &[(&str, Option<&[u8]>)]) {
        assert_eq!(self.send(name, display, blobs).done(), S_OK);
    }
}

type Listed = Vec<(String, String, u32, u64, i64)>;

fn list(root: &Path) -> Listed {
    extern "system" fn one(info: *const XGameSaveContainerInfo, out: *mut c_void) -> bool {
        let (info, out) = unsafe { (&*info, &mut *out.cast::<Listed>()) };
        let text = |at: *const c_char| super::super::text(at).unwrap();
        let line = (text(info.name), text(info.display_name), info.blob_count, info.total_size, info.last_modified);
        out.push(line);
        true
    }
    let mut out = Listed::new();
    report(root, |_| true, (&raw mut out).cast(), one);
    out
}

fn blob_list(root: &Path, name: &str) -> Vec<(String, u32)> {
    extern "system" fn one(info: *const XGameSaveBlobInfo, out: *mut c_void) -> bool {
        let (info, out) = unsafe { (&*info, &mut *out.cast::<Vec<(String, u32)>>()) };
        out.push((super::super::text(info.name).unwrap(), info.size));
        true
    }
    let container = Container { name: name.to_owned(), dir: locate_container(root, name) };
    let mut out: Vec<(String, u32)> = Vec::new();
    let hr = enumerate_blob_info_by_name(std::ptr::null(), &container, std::ptr::null(), (&raw mut out).cast(), Some(one));
    assert_eq!(hr, S_OK);
    out
}

fn whole(root: &Path, name: &str) -> Result<Blobs, HRESULT> {
    super::super::read(&Container { name: name.to_owned(), dir: locate_container(root, name) }, None)
}

fn on_the_disk(root: &Path, name: &str) -> Option<(u64, String, Blobs)> {
    let _saves = hold_save_lock();
    let version = load_named_version(&locate_container(root, name), name).unwrap()?;
    let blobs = version.blobs.iter().enumerate();
    let read = blobs.map(|(i, n)| (n.clone(), std::fs::read(version.blob(i)).unwrap())).collect();
    Some((version.number, version.display.clone(), read))
}

fn from_the_disk(root: &Path) -> (Vec<(String, String, u32, u64)>, u64, Vec<(String, Blobs)>) {
    let names: Vec<String> = {
        let _saves = hold_save_lock();
        containers(root).into_iter().map(|(name, _)| name).collect()
    };
    let read: Vec<_> = names.into_iter().filter_map(|n| on_the_disk(root, &n).map(|(_, d, b)| (n, d, b))).collect();
    let line = |(n, d, b): &(String, String, Blobs)| {
        (n.clone(), d.clone(), b.len() as u32, b.iter().map(|(_, data)| data.len() as u64).sum())
    };
    let lines = read.iter().map(line).collect();
    let left = {
        let _saves = hold_save_lock();
        remaining_on_disk(root)
    };
    (lines, left, read.into_iter().map(|(n, _, b)| (n, b)).collect())
}

fn at_once<T: Send + 'static>(what: &str, ask: impl FnOnce() -> T + Send + 'static) -> T {
    let (told, answer) = mpsc::channel();
    std::thread::spawn(move || told.send(ask()));
    answer.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| panic!("the title waits for the disk: {what}"))
}

fn owned(blobs: &[(&str, &[u8])]) -> Blobs {
    blobs.iter().map(|(name, data)| ((*name).to_owned(), data.to_vec())).collect()
}

#[test]
fn what_the_title_asks_never_waits_for_a_disk_that_stands() {
    let game = game("stands");
    let root = game.root();
    let (first, second) = (bytes(467_264, 1), bytes(470_001, 2));
    let (head, new_head) = (bytes(296, 3), bytes(296, 4));
    game.save("SARC0015", "Chapter 1", &[(HEAD, Some(&head)), (DATA, Some(&first))]);
    game.save("Player", "", &[(HEAD, Some(&head)), (DATA, Some(&head))]);
    settled(&root);
    let left = game.provider.remaining();

    let disk = lock_storage();
    let mut sent = game.send("SARC0015", "Chapter 2", &[(HEAD, Some(&new_head)), (DATA, Some(&second))]);
    let at = root.clone();
    let listed = at_once("the list of the saves", move || list(&at));
    let lines: Vec<_> = listed.iter().map(|(n, d, blobs, size, _)| (n.as_str(), d.as_str(), *blobs, *size)).collect();
    assert_eq!(lines, [("Player", "", 2, 592), ("SARC0015", "Chapter 2", 2, 296 + 470_001)]);
    let now = seconds(Some(SystemTime::now()));
    assert!((now - 60..=now).contains(&listed[1].4), "the date of what was just sent");
    let at = root.clone();
    let sizes = at_once("the parts of a save", move || blob_list(&at, "SARC0015"));
    assert_eq!(sizes, [(DATA.to_owned(), 470_001), (HEAD.to_owned(), 296)]);
    let at = root.clone();
    let read = at_once("a save being written", move || whole(&at, "SARC0015")).unwrap();
    assert!(read == owned(&[(DATA, &second), (HEAD, &new_head)]), "the save just sent, to the byte");
    let at = root.clone();
    let other = at_once("another save", move || whole(&at, "Player")).unwrap();
    assert!(other == owned(&[(DATA, &head), (HEAD, &head)]));
    let at = root.clone();
    let less = at_once("the room left", move || Provider { root: at }.remaining());
    assert_eq!(less, left - (470_001 - 467_264));
    assert_eq!(sent.status(), PENDING, "the title is not told a save is written while it is not");
    drop(disk);
    assert_eq!(sent.done(), S_OK);

    let (number, display, blobs) = on_the_disk(&root, "SARC0015").unwrap();
    assert_eq!((number, display.as_str()), (2, "Chapter 2"));
    assert!(blobs == read, "the disk holds what the title was given, to the byte");
    settled(&root);
    shelves().remove(&root);
    assert!(whole(&root, "SARC0015").unwrap() == read, "a new start reads the same");
}

#[test]
fn two_saves_in_a_row_leave_the_second() {
    let game = game("two");
    let root = game.root();
    let (one, two, three) = (bytes(9_000, 1), bytes(9_000, 2), bytes(9_000, 3));
    game.save("SARC0000", "1", &[(HEAD, Some(&one)), (DATA, Some(&one))]);
    let disk = lock_storage();
    let mut sent = [
        game.send("SARC0000", "2", &[(DATA, Some(&two))]),
        game.send("SARC0000", "3", &[(DATA, Some(&three)), ("more", Some(&two))]),
        game.send("SARC0000", "4", &[("more", None)]),
    ];
    let at = root.clone();
    let read = at_once("two saves being written", move || whole(&at, "SARC0000")).unwrap();
    assert!(read == owned(&[(DATA, &three), (HEAD, &one)]));
    assert!(sent.iter_mut().all(|s| s.status() == PENDING));
    drop(disk);
    assert!(sent.iter_mut().all(|s| s.done() == S_OK));
    settled(&root);
    let (number, display, blobs) = on_the_disk(&root, "SARC0000").unwrap();
    assert_eq!((number, display.as_str()), (4, "4"));
    assert!(blobs == read);
    assert!(at_once("the same, written", move || whole(&root, "SARC0000")).unwrap() == read);
}

#[test]
fn a_save_that_cannot_be_written_gives_the_one_before_back() {
    let game = game("refused");
    let root = game.root();
    let (old, new) = (bytes(5_000, 1), bytes(6_000, 2));
    game.save("SARC0000", "old", &[(DATA, Some(&old))]);
    let in_the_way = locate_container(&root, "SARC0000").join("v2");
    let refuse = |full: bool| {
        if full {
            FULL.lock().unwrap().insert(root.clone());
        } else {
            FULL.lock().unwrap().remove(&root);
        }
    };
    refuse(true);
    let mut sent = game.send("SARC0000", "new", &[(DATA, Some(&new))]);
    assert_eq!(sent.done(), super::super::E_GS_OUT_OF_LOCAL_STORAGE, "a full disk is told as it was");
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &old)]), "the save before is given back");
    assert_eq!(list(&root)[0].1, "old");
    assert_eq!(game.send("SARC0001", "new", &[(DATA, Some(&new))]).done(), super::super::E_GS_OUT_OF_LOCAL_STORAGE);
    assert_eq!(list(&root).len(), 1, "a first save that was not written is not there");
    assert_eq!(whole(&root, "SARC0001").err(), Some(E_GS_BLOB_NOT_FOUND));
    refuse(false);
    game.save("SARC0000", "new", &[(DATA, Some(&new))]);
    assert!(in_the_way.is_dir());
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &new)]));
    assert!(on_the_disk(&root, "SARC0000").unwrap().2 == owned(&[(DATA, &new)]));
}

#[test]
fn a_failure_followed_by_a_save_is_asked_of_the_disk() {
    let game = game("doubt");
    let root = game.root();
    let (old, lost, kept) = (bytes(700, 1), bytes(700, 2), bytes(700, 3));
    game.save("SARC0000", "", &[(HEAD, Some(&old)), (DATA, Some(&old))]);
    let dir = locate_container(&root, "SARC0000");
    let disk = lock_storage();
    let block = |name: &str, data: &[u8]| Update::of_test(&dir, "SARC0000", vec![(name.to_owned(), Some(data.to_vec()))]);
    let (first, second) = (block(HEAD, &lost), block(DATA, &kept));
    sent(&first);
    sent(&second);
    assert!(read(&root, "SARC0000", None).unwrap().unwrap() == owned(&[(DATA, &kept), (HEAD, &lost)]));
    written(&dir, "SARC0000", false);
    assert!(read(&root, "SARC0000", None).is_none() && infos(&root).is_none() && remaining(&root).is_none());
    drop(disk);
    assert!(second.written_now().is_ok());
    written(&dir, "SARC0000", true);
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &kept), (HEAD, &old)]), "what was lost is not given");
}

#[test]
fn a_folder_taken_away_during_the_game_is_seen_and_the_next_save_is_whole() {
    let game = game("removed");
    let root = game.root();
    let (one, two) = (bytes(4_000, 1), bytes(4_000, 2));
    for name in ["SARC0000", "SARC0001"] {
        game.save(name, name, &[(HEAD, Some(&one)), (DATA, Some(&one))]);
    }
    settled(&root);
    std::fs::remove_dir_all(locate_container(&root, "SARC0000")).unwrap();
    look(&root, false);
    assert_eq!(list(&root).iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["SARC0001"]);
    std::fs::remove_dir_all(&root).unwrap();
    game.save("SARC0001", "again", &[(HEAD, Some(&two)), (DATA, Some(&two))]);
    settled(&root);
    assert!(on_the_disk(&root, "SARC0001").unwrap().2 == owned(&[(DATA, &two), (HEAD, &two)]));
    assert!(whole(&root, "SARC0001").unwrap() == owned(&[(DATA, &two), (HEAD, &two)]));
    std::fs::remove_dir_all(&root).unwrap();
    game.save("SARC0001", "a part", &[(HEAD, Some(&one))]);
    settled(&root);
    assert!(on_the_disk(&root, "SARC0001").unwrap().2 == owned(&[(HEAD, &one)]));
    assert!(whole(&root, "SARC0001").unwrap() == owned(&[(HEAD, &one)]), "the answer is what the disk really holds");
}

#[test]
fn a_save_put_back_by_the_player_during_the_game_is_the_one_given() {
    let game = game("put-back");
    let root = game.root();
    let (one, two) = (bytes(4_000, 1), bytes(4_000, 2));
    game.save("SARC0000", "", &[(DATA, Some(&one))]);
    settled(&root);
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &one)]));
    let version = locate_container(&root, "SARC0000").join("v1");
    std::fs::write(version.join("0"), &two).unwrap();
    let date = SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options().write(true).open(version.join(MANIFEST)).unwrap().set_modified(date).unwrap();
    look(&root, false);
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &two)]));
}

#[test]
fn a_save_that_cannot_be_read_is_told_as_before_and_comes_back() {
    let game = game("unreadable");
    let root = game.root();
    let (one, two) = (bytes(400, 1), bytes(400, 2));
    game.save("SARC0000", "", &[(DATA, Some(&one))]);
    game.save("SARC0001", "", &[(DATA, Some(&two))]);
    settled(&root);
    let manifest = locate_container(&root, "SARC0001").join("v1").join(MANIFEST);
    let names = std::fs::read(&manifest).unwrap();
    std::fs::write(&manifest, b"cut").unwrap();
    shelves().remove(&root);
    let _again = Provider::open(&game.saves, None).unwrap();
    settled(&root);
    for _ in 0..2 {
        assert_eq!(whole(&root, "SARC0001").err(), Some(super::super::NO_ACCESS), "it is there, and cannot be read");
        assert_eq!(list(&root).len(), 1);
        look(&root, false);
    }
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &one)]));
    std::fs::write(&manifest, names).unwrap();
    assert_eq!(list(&root).len(), 2);
    look(&root, false);
    assert!(whole(&root, "SARC0001").unwrap() == owned(&[(DATA, &two)]));
}

fn held(file: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(0).open(file).unwrap()
}

fn names_of(root: &Path) -> Vec<String> {
    list(root).into_iter().map(|line| line.0).collect()
}

#[test]
fn a_save_held_by_another_program_as_the_game_opens_is_never_told_as_absent() {
    let game = game("held");
    let root = game.root();
    let (one, two) = (bytes(400, 1), bytes(400, 2));
    game.save("SARC0000", "", &[(DATA, Some(&one))]);
    game.save("SARC0001", "", &[(DATA, Some(&two))]);
    settled(&root);
    let manifest = locate_container(&root, "SARC0001").join("v1").join(MANIFEST);
    for held_ms in [2_000, 3_600] {
        shelves().remove(&root);
        let other_program = held(&manifest);
        let ends = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(held_ms));
            drop(other_program);
        });
        if held_ms == 2_000 {
            let _saves = lock_storage();
            fill(&root);
        } else {
            drop(Provider::open(&game.saves, None).unwrap());
        }
        assert_eq!(names_of(&root), ["SARC0000", "SARC0001"], "held for {held_ms} ms");
        assert!(whole(&root, "SARC0001").unwrap() == owned(&[(DATA, &two)]));
        ends.join().unwrap();
        settled(&root);
        look(&root, false);
        assert_eq!(infos(&root).unwrap().len(), 2, "the next look answers from memory again");
    }
}

#[test]
fn a_folder_of_saves_that_cannot_be_listed_is_not_an_empty_one() {
    let game = game("listed");
    let root = game.root();
    let not_a_folder = root.join("a file");
    std::fs::write(&not_a_folder, b"x").unwrap();
    for cannot in [not_a_folder, root.join("not there")] {
        fill(&cannot);
        assert!(infos(&cannot).is_none() && remaining(&cannot).is_none(), "{}", cannot.display());
        assert!(sizes(&cannot, "SARC0000").is_none() && read(&cannot, "SARC0000", None).is_none());
        shelves().remove(&cannot);
    }
}

#[test]
fn a_save_of_the_old_layout_not_moved_yet_is_asked_of_the_disk() {
    let game = game("old");
    let root = game.root();
    let old = root.join("SARC0000");
    std::fs::create_dir(&old).unwrap();
    std::fs::write(old.join(super::super::OLD_DISPLAY), b"Chapter 1").unwrap();
    std::fs::write(old.join("slot"), b"old").unwrap();
    let other_program = held(&old.join("slot"));
    {
        let _saves = lock_storage();
        fill(&root);
    }
    assert!(infos(&root).is_none() && read(&root, "SARC0000", None).is_none(), "it is there, and not moved yet");
    drop(other_program);
    assert_eq!(names_of(&root), ["SARC0000"]);
    look(&root, false);
    assert_eq!(infos(&root).unwrap().len(), 1);
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[("slot", b"old")]));
}

#[test]
fn an_error_about_a_save_not_known_yet_leaves_nothing_sure() {
    let mut shelf = Shelf { saves: BTreeMap::new(), unreadable: false, free: 0, looked: Instant::now(), queued: false };
    shelf.settle("SARC0000", Ok(None));
    assert!(shelf.sure());
    shelf.settle("SARC0000", Err(std::io::ErrorKind::PermissionDenied.into()));
    assert!(!shelf.sure());
}

#[test]
fn a_save_too_large_for_the_queue_is_the_one_given_too() {
    let game = game("large");
    let root = game.root();
    let (old, new) = (bytes(9 << 20, 1), bytes(9 << 20, 2));
    game.save("SARC0000", "old", &[(DATA, Some(&old))]);
    settled(&root);
    game.save("SARC0000", "new", &[(DATA, Some(&old)), (DATA, Some(&new))]);
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &new)]), "the save just sent, to the byte");
    assert_eq!(list(&root)[0].1, "new");
    let mut refused = game.send("SARC0000", "larger", &[(DATA, Some(&old)), (HEAD, Some(&new))]);
    assert_eq!(refused.done(), super::super::E_GS_UPDATE_TOO_BIG);
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &new)]), "what was refused is not given");
    assert!(on_the_disk(&root, "SARC0000").unwrap().2 == owned(&[(DATA, &new)]));
}

#[test]
fn the_end_of_the_game_waits_for_the_saves_being_written() {
    let game = game("end");
    let root = game.root();
    let data = bytes(300_000, 1);
    let disk = lock_storage();
    let mut sent = game.send("SARC0000", "", &[(DATA, Some(&data))]);
    let at = root.clone();
    assert!(at_once("a first save", move || whole(&at, "SARC0000")).unwrap() == owned(&[(DATA, &data)]));
    assert_eq!(background::drain_for(Duration::from_millis(50)), 1, "the save is still to be written");
    drop(disk);
    assert_eq!(background::drain_for(SOON * 3), 0);
    let at = locate_container(&root, "SARC0000").join("v1");
    assert!(std::fs::read(at.join("0")).unwrap() == data);
    assert_eq!(sent.done(), S_OK);
}

#[test]
fn a_game_cut_short_while_it_saves_finds_the_save_before_whole() {
    let game = game("cut");
    let root = game.root();
    let (old, new) = (bytes(50_000, 1), bytes(50_000, 2));
    game.save("SARC0000", "old", &[(HEAD, Some(&old)), (DATA, Some(&old))]);
    settled(&root);
    let staged = locate_container(&root, "SARC0000").join("v2.new");
    std::fs::create_dir(&staged).unwrap();
    std::fs::write(staged.join("0"), &new[..20_000]).unwrap();
    shelves().remove(&root);
    let again = Provider::open(&game.saves, None).unwrap();
    settled(&root);
    assert_eq!(again.root, root);
    assert!(whole(&root, "SARC0000").unwrap() == owned(&[(DATA, &old), (HEAD, &old)]));
    assert_eq!(list(&root)[0].1, "old");
    assert!(!staged.exists());
}

#[test]
fn memory_and_disk_agree_after_any_run_of_saves() {
    let game = game("agree");
    let root = game.root();
    let names = ["SARC0000", "SARC0001", "Player"];
    let parts = [HEAD, DATA, "Extra"];
    let mut x = 0x1234_5678_9ABC_DEF1_u64;
    let mut roll = move |most: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) % most
    };
    let mut waiting = Vec::new();
    for step in 0..60_u64 {
        let name = names[roll(3) as usize];
        if roll(9) == 0 {
            waiting.clear();
            assert_eq!(delete(&root, name), S_OK);
        } else {
            let data = bytes(1 + roll(3_000) as usize, step + 1);
            let part = parts[roll(3) as usize];
            let gone = roll(6) == 0;
            waiting.push(game.send(name, &format!("step {step}"), &[(part, (!gone).then_some(&data[..]))]));
        }
        let (memory, left) = (infos(&root), remaining(&root));
        let read: Vec<_> = names.iter().map(|n| read(&root, n, None)).collect();
        waiting.iter_mut().for_each(|s: &mut Sent| assert_eq!(s.done(), S_OK));
        let (lines, room, saves) = from_the_disk(&root);
        let memory = memory.unwrap_or_else(|| panic!("step {step}: no answer from memory"));
        let short = |i: &Info| (i.name.clone(), i.display.clone(), i.sizes.len() as u32, i.sizes.iter().map(|s| s.1).sum::<u64>());
        assert_eq!(memory.iter().map(short).collect::<Vec<_>>(), lines, "step {step}");
        assert_eq!(left, Some(room), "step {step}");
        for (name, read) in names.iter().zip(read) {
            let disk = saves.iter().find(|(n, _)| n == name).map(|(_, b)| b.clone());
            if let Some(read) = read {
                assert!(read.ok() == disk, "step {step}: {name}");
            }
        }
    }
    settled(&root);
    assert_eq!(used_bytes(&root), from_the_disk(&root).0.iter().map(|l| l.3).sum::<u64>());
}

#[test]
fn the_answers_are_kept_unless_told_not_to() {
    for kept in [None, Some("1"), Some("")] {
        assert!(asked(kept));
    }
    assert!(!asked(Some(" 0 ")));
    let mut held = Kept { blobs: vec![Blob { name: "a".into(), size: 1, data: None }], ..Kept::default() };
    assert!(held.read(None).is_none(), "what is not in memory is read from the disk");
    assert_eq!(held.read(Some(&["b".into()])), Some(Err(E_GS_BLOB_NOT_FOUND)));
    held.blobs[0].data = Some([7].into());
    assert_eq!(held.read(None), Some(Ok(vec![("a".into(), vec![7])])));
}
