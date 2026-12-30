// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod again;
mod calls;
mod cards;
mod held;
mod leaves;
mod mesh;
mod parted;
mod prepass;
mod program;
mod rays;
mod shade;
mod starved;
mod stock;
mod threads;
mod title;
mod told;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use super::event::Event;
use super::methods::METHODS;
use super::pack::{Kind, Reader, Writer};
use super::record::{Asked, FILE, LEAST_MB, PHOTOGRAPHED, PRESENTED, Start, begin};
use super::{Hook, Player, on_card, on_software_card};
use crate::device::object::This;
use crate::memory::fed_heap::frame_pages;
use crate::raytracing::structures::recorded::Row;
use title::*;

const ROLE: &str = "COROQ_TEST_TAPE_ROLE";
const FOLDER: &str = "COROQ_TEST_TAPE_FOLDER";
const CARD: &str = "COROQ_TEST_TAPE_CARD";
const CHECKED: &str = "COROQ_D3D12_DEBUG";
const LISTS_NOTED: &str = "COROQ_LISTS_NOTED";

fn role() -> Option<(String, PathBuf)> {
    Some((std::env::var(ROLE).ok()?, std::env::var_os(FOLDER)?.into()))
}

fn played_by_a_process_of_its_own(test: &str, role: &str, folder: &Path) -> String {
    let (status, text) = ended_by_a_process_of_its_own(test, role, folder);
    assert!(status.success() && text.contains("1 passed"), "{role}: {status}");
    again::is_sent_in_groups(role, &text);
    text
}

fn ended_by_a_process_of_its_own(test: &str, role: &str, folder: &Path) -> (ExitStatus, String) {
    let (status, text) = ended_in_time(test, role, folder, Duration::MAX);
    (status.expect("a process left to its end"), text)
}

fn ended_in_time(test: &str, role: &str, folder: &Path, at_most: Duration) -> (Option<ExitStatus>, String) {
    let replacements = folder.join("no-replacement");
    std::fs::create_dir_all(&replacements).expect("an empty folder of replacements");
    let mut child = Command::new(std::env::current_exe().expect("test executable"));
    child.args(["--exact", &format!("tape::tests::{test}"), "--include-ignored", "--nocapture", "--test-threads=1"]);
    child.env(ROLE, role).env(FOLDER, folder).env("COROQ_SHADER_REPLACE", &replacements);
    if std::env::var(CHECKED).is_ok_and(|value| value == "0") {
        child.env_remove(CHECKED);
    } else {
        child.env(CHECKED, "1");
    }
    child.env("COROQ_NV_TARGET_HEAPS", "0");
    rays::compacted::switched(&mut child, role);
    rays::copied::switched(&mut child, role);
    rays::one_lot::switched(&mut child, role);
    rays::two_lists::switched(&mut child, role);
    again::switched(&mut child, role);
    starved::switched(&mut child, role);
    parted::switched(&mut child, role);
    if role == PAGES_IN_CARD {
        child.env("COROQ_SHARED_MEMORY_IN_PLACE", "1").env("COROQ_FRAME_PAGES_IN_CARD", "2");
        child.env("COROQ_TAKEN_DIRECT", "1").env("COROQ_TAKEN_CHANGED_PAGES", "1");
    }
    let noted = noted_in(role).or_else(|| every_list_is_noted().then_some(EVERY_LIST));
    child.env(LISTS_NOTED, noted.as_ref().map_or("0", |noted| noted.lists));
    if noted.is_some() {
        child.env("COROQ_LIST_NOTES_FEW", "0").env("COROQ_LIST_NOTES_EACH", "1");
    }
    if noted_in(role).is_some() {
        child.env("COROQ_TURNS", "COROQ_LISTS_NOTED:1f");
    }
    match std::env::var(CARD) {
        Ok(card) => child.env("COROQ_PREFERRED_PCI", card).env("COROQ_RANKED_PROBES", "1"),
        Err(_) => child.env("COROQ_D3D12_WARP", "1"),
    };
    if role == WITHOUT_MESH_SHADERS {
        child.env("COROQ_MESH_EMULATION", "force");
    }
    let (status, said) = output_in_time(child, at_most);
    let text = said.join("\n");
    println!("{role}: {text}");
    (status, text)
}

fn output_in_time(mut command: Command, at_most: Duration) -> (Option<ExitStatus>, [String; 2]) {
    fn read(pipe: Option<impl std::io::Read + Send + 'static>) -> std::thread::JoinHandle<String> {
        let mut pipe = pipe.expect("what the process says");
        std::thread::spawn(move || {
            let mut said = Vec::new();
            pipe.read_to_end(&mut said).expect("what the process says");
            String::from_utf8_lossy(&said).into_owned()
        })
    }
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let begun = Instant::now();
    let mut child = command.spawn().expect("run the test in a process of its own");
    let said = [read(child.stdout.take()), read(child.stderr.take())];
    let status = loop {
        match child.try_wait().expect("the process") {
            Some(status) => break Some(status),
            None if begun.elapsed() < at_most => std::thread::sleep(Duration::from_millis(5)),
            None => {
                child.kill().and_then(|()| child.wait()).expect("end a process that goes on");
                break None;
            }
        }
    };
    (status, said.map(|said| said.join().expect("what the process says")))
}

const ANOTHER_SOFTWARE_CARD: &str = "COROQ_D3D12_WARP_DLL";
const PAGES_IN_CARD: &str = "play with the title's pages of constants in the card's own memory";

fn on_windows_own_software_card() -> bool {
    [CARD, ANOTHER_SOFTWARE_CARD].into_iter().all(|other| std::env::var_os(other).is_none())
}

const ASTRAY: &str = ": the card itself built a structure astray";
const TRIES_WHERE_THE_CARD_ITSELF_BUILDS_ASTRAY: u32 = 6;

fn tries(has: Has) -> u32 {
    if has == Has::Rays && on_windows_own_software_card() { TRIES_WHERE_THE_CARD_ITSELF_BUILDS_ASTRAY } else { 1 }
}

const WITHOUT_MESH_SHADERS: &str = "play without mesh shaders";
const NOT_DISPATCHED: &str = "its dispatches are dropped";
const GROUPS_ARE_VERTICES: &str = "emulation yes (COROQ_MESH_EMULATION";

#[derive(Debug, Default)]
struct Astray {
    now: BTreeSet<[usize; 2]>,
    never_alike: Option<BTreeSet<[usize; 2]>>,
}

impl Astray {
    fn read(told: &str) -> BTreeSet<[usize; 2]> {
        let of = |line: &str| {
            let (pass, frame) = line.strip_suffix(ASTRAY)?.strip_prefix("pass ")?.split_once(", frame ")?;
            Some([pass.parse().ok()?, frame.parse().ok()?])
        };
        told.lines().filter_map(of).collect()
    }

    fn alike_after(&mut self, told: &str) -> bool {
        self.now = Astray::read(told);
        let left = self.never_alike.take().map_or_else(|| self.now.clone(), |before| &before & &self.now);
        let in_every_pass = |frame: usize| (0..PASSES).all(|pass| self.now.contains(&[pass, frame]));
        let recorded_astray = self.now.iter().any(|&[_, frame]| in_every_pass(frame));
        self.never_alike.insert(left).is_empty() && !recorded_astray
    }
}

#[test]
fn each_frame_of_each_pass_is_alike_once_and_so_is_the_recording() {
    let line = |[pass, frame]: &[usize; 2]| format!("pass {pass}, frame {frame}{ASTRAY}\n");
    let told = |astray: &[[usize; 2]]| astray.iter().map(line).collect::<String>();
    let after = |tries: &[&[[usize; 2]]]| {
        let mut astray = Astray::default();
        tries.iter().map(|one| astray.alike_after(&told(one))).collect::<Vec<bool>>()
    };
    assert_eq!(after(&[&[]]), [true]);
    assert_eq!(after(&[&[[1, 0]], &[[0, 3], [2, 5]]]), [false, true], "another frame of another pass each time");
    assert_eq!(after(&[&[[1, 0]], &[[1, 0], [0, 2]], &[[1, 0]]]), [false; 3], "the same one each time");
    let recorded = [[0, 4], [1, 4], [2, 4]];
    assert_eq!(after(&[&recorded, &recorded, &[[2, 4]], &[]]), [false, false, false, true], "a recording astray proves nothing");
    assert_eq!(after(&[&[[1, 0]], &recorded, &[[2, 7]]]), [false, false, true]);
    let among_others = format!("pass 1, frame 2: alike\r\n{}pass 1, frame 12{ASTRAY}\r\n", told(&[[0, 1]]));
    assert_eq!(Astray::read(&among_others), BTreeSet::from([[0, 1], [1, 12]]));
}

fn alike_once(has: Has, mut told: impl FnMut() -> String) {
    let mut astray = Astray::default();
    let alike = (1..=tries(has)).any(|n| {
        let told = told();
        without_a_fault(&told);
        let alike = astray.alike_after(&told);
        println!("try {n}: {}, {astray:?}", if alike { "alike" } else { "not alike yet" });
        alike
    });
    assert!(alike, "in none of {} tries: {astray:?}", tries(has));
}

fn without_a_fault(text: &str) {
    without_a_fault_but(text, &[]);
}

fn without_a_fault_but(text: &str, known: &[&str]) {
    let faults = faults_but(text, known);
    assert!(faults.is_empty(), "{faults:#?}");
}

const CORRUPTION_OR_ERROR: [&str; 2] = ["severity=0 ", "severity=1 "];

fn faults_but<'a>(text: &'a str, known: &[&str]) -> Vec<&'a str> {
    let has = |line: &str, words: &[&str]| words.iter().any(|word| line.contains(word));
    let let_go = |line: &str| line.contains("require developer mode") || has(line, known);
    let fault = |line: &&str| has(line, &CORRUPTION_OR_ERROR) && !let_go(line);
    text.lines().filter(|line| line.contains("D3D12 debug layer")).filter(fault).collect()
}

#[test]
fn a_fault_is_an_error_or_a_corruption_that_is_not_named() {
    let line = |id: u32, severity: u32| format!("WARN D3D12 debug layer: said id={id} severity={severity} times=1\n");
    let told = [(30, 0), (40, 1), (50, 2), (4, 1)].map(|(id, severity)| line(id, severity)).concat();
    assert_eq!(faults_but(&told, &[]).len(), 3, "a warning is not one");
    assert_eq!(faults_but(&told, &["id=4 "]).len(), 2, "a number is named whole");
    assert_eq!(faults_but(&told, &["id=30 ", "id=40 ", "id=4 "]), [""; 0]);
}

fn all_is_said() {
    crate::host::host().expect("a card").log_messages();
}

static WATCHDOG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn a_card() {
    told::on_stderr();
    if std::env::var_os("COROQ_DEFERRED_SHOWN").is_some() {
        crate::presentation::upscale::dlss::ask_upscaler(Some(crate::presentation::upscale::dlss::OWN));
    }
    std::env::var(CARD).map_or_else(|_| on_software_card(), |card| on_card(&card)).expect("the card");
    crate::pipeline::shader_replace::open().expect("no replacement");
    crate::pipeline::feed_watchdog_at(&raw const WATCHDOG as usize);
}

fn texels(resource: This) -> Vec<u8> {
    let read = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let keep = |part: &super::card::Part, _: u64, bytes: &[u8]| {
        let (_, data) = super::card::Part::read(bytes).expect("a texture");
        read.lock().expect("the texels").insert(part.sub, data.to_vec());
    };
    let copy = crate::textures::resource::host_copy(resource).expect("a texture on the card");
    let taker = super::card::Taker::new(crate::host::host().expect("a card"), 0, &keep).expect("room");
    taker.pictures([&copy].into_iter()).expect("read back");
    read.into_inner().expect("the texels").into_values().flatten().collect()
}

const WITHOUT_THE_CARD: &str = "without what the card held";
const WITHOUT_ITS_TEXTURES: &str = "without the card's textures";
const LEFT_IN_THE_LAYOUT_THEY_ARE_MADE_IN: [&str; 3] = ["id=1334 ", "id=538 ", "id=527 "];
const READ_AFTER_LISTS_NOT_SENT: [&str; 2] = ["id=1319 ", "id=1334 "];

fn known_faults(role: &str) -> &'static [&'static str] {
    match role {
        WITHOUT_THE_CARD | WITHOUT_ITS_TEXTURES => &LEFT_IN_THE_LAYOUT_THEY_ARE_MADE_IN,
        _ if role == NO_LIST_SENT.role => &READ_AFTER_LISTS_NOT_SENT,
        _ => &[],
    }
}

fn played_but_for_known_faults(test: &str, role: &str, folder: &Path) -> String {
    let told = played_by_a_process_of_its_own(test, role, folder);
    without_a_fault_but(&told, known_faults(role));
    told
}

const PASSES: usize = 3;
const TURNED_OFF: usize = 1;

struct Noted {
    role: &'static str,
    lists: &'static str,
    in_a_pass: std::ops::RangeInclusive<u64>,
}

const A_PHASE: Noted = Noted { role: "play with the lists of a phase noted", lists: "1", in_a_pass: 3..=5 };
const EVERY_LIST: Noted = Noted { role: "play with every list noted", lists: "all", in_a_pass: 24..=28 };
const NO_LIST_SENT: Noted = Noted { role: "make every list and send none", ..EVERY_LIST };
const NOTED_LOTS: Noted = Noted { role: rays::one_lot::NOTED, ..EVERY_LIST };

fn every_list_is_noted() -> bool {
    std::env::var(LISTS_NOTED).is_ok_and(|asked| asked == EVERY_LIST.lists)
}

fn noted_in(role: &str) -> Option<Noted> {
    [A_PHASE, EVERY_LIST, NO_LIST_SENT, NOTED_LOTS].into_iter().find(|noted| noted.role == role)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Has {
    Nothing,
    Leaves,
    Streams,
    Rays,
}

fn frames(has: Has) -> u64 {
    if has == Has::Nothing { 4 } else { 8 }
}

fn record(folder: &Path, has: Has, least_mb: [u64; 2]) {
    a_card();
    let frames = frames(has);
    begin(folder, Asked { start: Start::Frame(2), frames, least_mb }).expect("a recording");
    if has != Has::Nothing {
        rooms_of_its_own();
    }
    let scene = Scene::new(has);
    scene.filled();
    assert!(crate::host::idle());
    crate::pipeline::wait_until_all_made();
    scene.recorded(1);
    let before = std::cell::RefCell::new(Vec::new());
    let checked = |frame: u64| {
        let picture = texels(scene.picture);
        let another = picture != *before.borrow() && picture.chunks_exact(4).any(|t| t != &picture[..4]);
        assert!(another, "frame {frame} shows the same again");
        before.replace(picture);
        if let Some(rays) = &scene.rays {
            rays.kept(folder, frame);
        }
    };
    if has == Has::Nothing {
        for frame in 1..=frames + 8 {
            scene.recorded(frame + 1);
            scene.sent(frame);
            scene.presented();
            checked(frame);
        }
    } else {
        threads::side_by_side(&scene, frames + 8, checked);
    }
    crate::host::host().expect("a card").log_messages();
}

fn photographed(folder: &Path) -> [u64; 4] {
    let reader = Reader::open(&folder.join(FILE)).expect("the recording");
    let fact = reader.of(Kind::Facts).find(|chunk| chunk.a == PHOTOGRAPHED).expect("when the photograph was taken");
    let bytes = reader.bytes(fact).expect("a fact");
    std::array::from_fn(|n| u64::from_le_bytes(bytes[n * 8..n * 8 + 8].try_into().expect("a word")))
}

const STRUCTURES: &str = "ray tracing structures";

fn play(folder: &Path, has: Has, frames: u64, alike: bool, noted: std::ops::RangeInclusive<u64>) -> Vec<bool> {
    use crate::submission::list::notes::for_test::begun;
    a_card();
    let mut noted_before = begun();
    let mut player = Player::open(folder, None).expect("a recording");
    player.compare_reads(true);
    player.count_calls(true);
    assert_eq!(player.frames() as u64, frames);
    player.prepare().expect("ready");
    let rays = (has == Has::Rays).then(rays::Again::new);
    let [.., presented] = photographed(folder);
    let mut same = Vec::new();
    let mut apart = Vec::new();
    let mut unlike = Vec::new();
    let mut rows = std::collections::BTreeMap::new();
    let mut held = Vec::new();
    let mut called = 0;
    let mut tables = |player: &Player, when: &str, frame: usize| {
        for table in player.compared(frame).expect("the recorded tables") {
            println!("{when}, tables of frame {frame}: {table:?}");
            *rows.entry(table.table).or_insert(0) += table.same;
            if !table.all_the_same() {
                unlike.push(format!("{when}, frame {frame}: {table:?}"));
            }
        }
    };
    for pass in 0..PASSES {
        if pass > 0 {
            super::turn(u32::from(pass == TURNED_OFF));
            println!("again: {:?}", player.again(true).expect("back at the start"));
        }
        tables(&player, "at the start", 0);
        for frame in 0..player.frames() {
            let played = player.frame(frame).expect("played");
            called += played.calls;
            tables(&player, "played", frame + 1);
            let now = player.on_the_card().expect("all the card holds");
            assert_eq!(super::OnTheCard::from_text(&now.text()).as_ref(), Some(&now));
            match held.get(frame) {
                Some(first) => {
                    let table = now.against(first);
                    println!("pass {pass}, frame {frame}, against the first pass: {table:?}");
                    if table.same == 0 || table.different + table.missing > 0 {
                        apart.push(format!("pass {pass}, frame {frame}, against the first pass: {table:?}"));
                    }
                }
                None => held.push(now),
            }
            assert_eq!(played.planes.len(), 1);
            assert!(played.card.is_some_and(|card| card.busy.as_nanos() > 0 && card.busy <= card.span), "{:?}", played.card);
            let difference = played.planes[0].difference();
            println!("pass {pass}, frame {frame}: {difference:?}, {} calls, slots {:?}, {:?}", played.calls, played.slots, played.card);
            let reads = played.reads.expect("the reads are compared");
            println!("pass {pass}, frame {frame}: {reads:?}");
            reads.first.iter().for_each(|read| println!("    {read:x?} at {}", player.name_of(read.step)));
            if reads.same == 0 || (reads.other, reads.by_the_card) != (0, 0) {
                apart.push(format!("pass {pass}, frame {frame}: {reads:?}"));
            }
            let ends = rays.as_ref().map(|rays| rays.ends(folder, presented + frame as u64 + 1));
            if ends == Some(rays::Ends::Astray) {
                println!("pass {pass}, frame {frame}{ASTRAY}");
            }
            same.push(difference.different == 0 && ends != Some(rays::Ends::Elsewhere));
        }
        let lists = begun() - std::mem::replace(&mut noted_before, begun());
        println!("pass {pass}: {lists} lists noted");
        assert!((if pass == TURNED_OFF { 0..=0 } else { noted.clone() }).contains(&lists), "pass {pass}: {lists} lists noted");
    }
    crate::host::host().expect("a card").log_messages();
    assert!(player.skipped().is_empty(), "{:?}", player.skipped());
    let [by_call, by_phase] = [player.costs(), player.costs_by_phase()];
    println!("{by_phase:?}");
    let [calls, again] = [&by_call, &by_phase].map(|costs| costs.iter().map(|cost| cost.calls).sum::<u64>());
    assert!(calls == again && (1..=called).contains(&calls), "{calls} calls by name, {again} by phase, {called} steps");
    assert_eq!(has == Has::Streams, by_phase.iter().any(|cost| cost.name == "phase 1: sums"));
    if alike {
        assert!(unlike.is_empty() && apart.is_empty(), "{unlike:#?} {apart:#?}");
        let empty: Vec<&str> = rows.iter().filter(|(_, same)| **same == 0).map(|(&name, _)| name).collect();
        assert!(has != Has::Streams || empty == [STRUCTURES], "{empty:?}");
        assert!(has != Has::Rays || !empty.contains(&STRUCTURES), "{empty:?}");
    }
    same
}

const OF_RAYS: [Hook; 3] = [Hook::StructuresBuilt, Hook::StructureCopied, Hook::StructuresEnded];

fn told_while_photographed(folder: &Path) -> Vec<Hook> {
    let [order, ..] = photographed(folder);
    let reader = Reader::open(&folder.join(FILE)).expect("the recording");
    let mut told: std::collections::BTreeMap<u16, Hook> = std::collections::BTreeMap::new();
    for chunk in reader.of(Kind::Events) {
        let events = Event::all(&reader.bytes(chunk).expect("a chunk")).expect("events");
        told.extend(events.iter().filter(|event| event.order > order).filter_map(|event| Some((event.id, Hook::of(event.id)?))));
    }
    told.into_values().collect()
}

fn structures_told(folder: &Path) -> Vec<Vec<u64>> {
    let reader = Reader::open(&folder.join(FILE)).expect("the recording");
    let tables = reader.of(Kind::Tables).filter(|chunk| chunk.a == super::record::STRUCTURES);
    let rows = tables.map(|chunk| {
        let bytes = reader.bytes(chunk).expect("a table");
        let words: Vec<u64> = bytes.as_chunks::<8>().0.iter().map(|word| u64::from_le_bytes(*word)).collect();
        Row::all(&words).expect("whole").iter().map(|row| row.told()[0]).collect()
    });
    rows.collect()
}

const NOT_IN_THIS_SCENE: [&str; 22] = [
    "create queue",
    "create graphics pipeline",
    "create list",
    "create committed resource 1",
    "unordered access view",
    "copy descriptors",
    "sampler x",
    "fence signal",
    "wait",
    "signal x",
    "copy texture region",
    "copy resource",
    "resolve",
    "compute constant",
    "graphics constant",
    "graphics unordered access",
    "copy memory",
    "wait for 32 bits",
    "dispatch x",
    "dispatch mesh x",
    "sync cache",
    "sync wait",
];

fn never_called(folder: &Path) -> Vec<&'static str> {
    let reader = Reader::open(&folder.join(FILE)).expect("the recording");
    let mut called = std::collections::BTreeSet::new();
    for chunk in reader.of(Kind::Events) {
        called.extend(Event::all(&reader.bytes(chunk).expect("a chunk")).expect("events").iter().map(|event| event.id));
    }
    METHODS.iter().filter(|method| !called.contains(&method.id())).map(|method| method.name).collect()
}

fn altered(folder: &Path, name: &str, change: impl Fn(Kind, Vec<u8>) -> Option<Vec<u8>>) -> PathBuf {
    let to = folder.join(name);
    std::fs::create_dir_all(&to).expect("a folder for the altered recording");
    let reader = Reader::open(&folder.join(FILE)).expect("the recording");
    let writer = Writer::create(&to.join(FILE)).expect("an altered recording");
    for chunk in &reader.chunks {
        if let Some(bytes) = change(chunk.kind, reader.bytes(chunk).expect("a chunk")) {
            writer.put(chunk.kind, chunk.a, chunk.b, &bytes);
        }
    }
    writer.flush().expect("written");
    rays::kept_too(folder, &to);
    to
}

const NO_TRIANGLES: &str = "refuse without the structures' triangles";

fn refused(folder: &Path) {
    a_card();
    let mut player = Player::open(folder, None).expect("a recording");
    let why = player.prepare().expect_err("structures without their triangles").to_string();
    println!("refused: {why}");
    all_is_said();
    assert!(why.contains("triangles"), "{why}");
}

const PIPELINES: &str = "make the pipelines and nothing else";

fn made(folder: &Path) {
    a_card();
    let mut player = Player::for_the_pipelines(folder, None).expect("a recording");
    let [pipelines, signatures] = player.pipelines_only().expect("made");
    println!("{pipelines} pipelines and {signatures} signatures made");
    all_is_said();
    assert!(pipelines > 0 && signatures > 0);
}

fn one_buffer_after_another() {
    use windows::Win32::Graphics::Direct3D12::*;
    let host = crate::host::host().expect("a card");
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..crate::memory::alias_pool::buffer_desc(16 << 20) };
    for life in 1..4 {
        let (mut made, mut data) = (None::<ID3D12Resource>, std::ptr::null_mut());
        unsafe {
            let state = D3D12_RESOURCE_STATE_GENERIC_READ;
            host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).expect("a buffer");
            made.as_ref().expect("a buffer").Map(0, None, Some(&mut data)).expect("its memory");
            let word = &mut *data.cast::<u8>().add(life << 21).cast::<usize>();
            *word += life;
            println!("buffer {life} at {data:p}: {word}");
        }
    }
}

fn sent_nothing(folder: &Path) {
    use crate::submission::list::notes::for_test::begun;
    super::send_nothing(true);
    a_card();
    Player::read_pictures(false);
    let mut player = Player::open(folder, None).expect("a recording");
    player.compare_reads(true);
    player.prepare().expect("ready");
    let [offered, taken] = super::play::touched::offered_and_taken_mb();
    println!("{taken} MB touched of {offered}");
    assert!(taken < offered, "nothing was spared");
    one_buffer_after_another();
    let stands_for_another = crate::host::card_as::sheet().is_some();
    let mut calls = Vec::new();
    for pass in 0..PASSES {
        if pass > 0 {
            super::turn(u32::from(pass == TURNED_OFF));
            println!("again: {:?}", player.again(false).expect("back at the start"));
        }
        let before = begun();
        for frame in 0..player.frames() {
            let played = player.frame(frame).expect("played");
            println!("pass {pass}, frame {frame}: {} calls, {:?} of {:?}", played.calls, played.cpu, played.whole);
            assert!(played.card.is_none() && played.planes.is_empty(), "something was sent");
            let reads = played.reads.expect("the reads are compared");
            println!("pass {pass}, frame {frame}: {reads:?}");
            assert!(reads.same > 0 && reads.other == 0, "pass {pass}, frame {frame}: {reads:?}");
            assert!(
                stands_for_another || reads.not_in_the_recording == 0,
                "pass {pass}, frame {frame}: only a program refused while the frames were recorded reads less than here"
            );
            calls.push(played.calls);
        }
        let (lists, expected) = (begun() - before, if pass == TURNED_OFF { 0..=0 } else { NO_LIST_SENT.in_a_pass });
        assert!(expected.contains(&lists), "pass {pass}: {lists} lists noted");
    }
    let a_pass = player.frames();
    assert!(calls[0] > 0 && calls.chunks(a_pass).all(|pass| pass == &calls[..a_pass]), "{calls:?}");
    assert!(player.skipped().is_empty(), "{:?}", player.skipped());
    super::send_nothing(false);
    let tables = player.compared(a_pass).expect("the recorded tables");
    let textures = tables.iter().find(|table| table.table == "textures on the card").expect("the textures");
    println!("nothing was sent: {textures:?}");
    all_is_said();
    assert!(textures.different > textures.same, "{textures:?}");
}

const SHORT_OF_MEMORY: [(&str, [u64; 2]); 2] =
    [("record with no memory for the photograph", [u64::MAX, 0]), ("record with no memory for a frame", [0, u64::MAX])];
const CUT_SHORT: &str = "play what was cut short";
const CUT_AFTER: u64 = 2;

fn cut_short(folder: &Path) -> PathBuf {
    let to = folder.join("cut-short");
    std::fs::create_dir_all(&to).expect("a folder for the recording cut short");
    std::fs::copy(folder.join(FILE), to.join(FILE)).expect("a copy of the recording");
    let reader = Reader::open(&to.join(FILE)).expect("the recording");
    let last = reader.of(Kind::Facts).find(|fact| (fact.a, fact.b) == (PRESENTED, CUT_AFTER)).expect("a frame");
    let file = std::fs::File::options().write(true).open(to.join(FILE)).expect("the copy");
    file.set_len(last.end() + 57).expect("cut inside the next frame");
    to
}

fn without(folder: &Path, name: &str, gone: impl Fn(&Event) -> bool) -> PathBuf {
    altered(folder, name, |kind, bytes| {
        if kind != Kind::Events {
            return Some(bytes);
        }
        let mut kept = Vec::new();
        let events = Event::all(&bytes).expect("events");
        events.iter().filter(|event| !gone(event)).for_each(|event| event.write(&mut kept));
        Some(kept)
    })
}

fn recorded_and_played(test: &str, has: Has, but: impl FnOnce(&Path)) {
    match role() {
        Some((role, folder)) if role == "record" => record(&folder, has, LEAST_MB),
        Some((role, folder)) if role.starts_with("record") => {
            let (_, least_mb) = SHORT_OF_MEMORY.into_iter().find(|(name, _)| *name == role).expect("a known way to be short");
            record(&folder, has, least_mb);
        }
        Some((role, folder)) if role == NO_TRIANGLES => refused(&folder),
        Some((role, folder)) if role == PIPELINES => made(&folder),
        Some((role, folder)) if role == NO_LIST_SENT.role => sent_nothing(&folder),
        Some((role, folder)) => {
            let alike = role.starts_with("play");
            let noted = noted_in(&role).map_or(0..=0, |noted| noted.in_a_pass);
            let same = play(&folder, has, if role == CUT_SHORT { CUT_AFTER } else { frames(has) }, alike, noted);
            assert_eq!(same.iter().all(|&same| same), alike, "{role}: {same:?}");
            if role == PAGES_IN_CARD {
                let told = frame_pages::told_for_test();
                let without = crate::host::card_as::lacks_upload_heaps();
                assert_eq!(told.is_none(), without, "without Resizable BAR nothing is handed over");
                if let Some(told) = told {
                    println!("{told:?}");
                    assert!(told.given > 0 && told.compared > 0, "{told:?}");
                    assert_eq!((told.astray, told.differing), (0, 0), "{told:?}");
                }
            }
        }
        None => {
            let folder = std::env::temp_dir().join(format!("coroq-tape-{}-{has:?}", std::process::id()));
            alike_once(has, || {
                assert!(!folder.exists() || std::fs::remove_dir_all(&folder).is_ok(), "the recording before is still there");
                std::fs::create_dir_all(&folder).expect("a folder for the recording");
                let told = played_by_a_process_of_its_own(test, "record", &folder);
                assert!(told.contains("everything is there") && told.contains("DONE"), "the recorder's own check");
                without_a_fault(&told);
                played_by_a_process_of_its_own(test, "play", &folder)
            });
            but(&folder);
            std::fs::remove_dir_all(&folder).expect("the recording's folder");
        }
    }
}

#[test]
fn recorded_frames_are_played_again_to_the_pixel() {
    const TEST: &str = "recorded_frames_are_played_again_to_the_pixel";
    recorded_and_played(TEST, Has::Nothing, |folder| {
        let no_card = altered(folder, "without-the-card", |kind, bytes| (kind != Kind::Card).then_some(bytes));
        played_but_for_known_faults(TEST, WITHOUT_THE_CARD, &no_card);
        let not_seen = without(folder, "without-reads", |event| event.id == Hook::Seen as u16);
        played_but_for_known_faults(TEST, "without what was read of memory used twice", &not_seen);
        played_but_for_known_faults(TEST, CUT_SHORT, &cut_short(folder));
        for (role, _) in SHORT_OF_MEMORY {
            let given_up = folder.join(role);
            let told = played_but_for_known_faults(TEST, role, &given_up);
            assert!(told.contains("NOT TAKEN") && !told.contains("DONE"), "{role}");
            assert_eq!(std::fs::metadata(given_up.join(FILE)).expect("the file").len(), 0, "{role}");
        }
    });
}

#[test]
fn what_the_title_streams_is_played_again_to_the_pixel() {
    const TEST: &str = "what_the_title_streams_is_played_again_to_the_pixel";
    recorded_and_played(TEST, Has::Streams, |folder| {
        let told = told_while_photographed(folder);
        let not_told: Vec<Hook> = Hook::ALL.into_iter().filter(|hook| !told.contains(hook) && !OF_RAYS.contains(hook)).collect();
        assert_eq!(not_told, [Hook::Reserved], "what the recorder is told is not all in the scene");
        assert_eq!(never_called(folder), NOT_IN_THIS_SCENE, "what the title calls is not all in the scene");
        let all_dispatched = !played_but_for_known_faults(TEST, PIPELINES, folder).contains(NOT_DISPATCHED);
        for noted in [A_PHASE, EVERY_LIST] {
            without_a_fault(&played_by_a_process_of_its_own(TEST, noted.role, folder));
        }
        played_but_for_known_faults(TEST, NO_LIST_SENT.role, folder);
        without_a_fault(&played_by_a_process_of_its_own(TEST, PAGES_IN_CARD, folder));
        let read_by_a_dispatch = [(Kind::Held, "buffers")].into_iter().filter(|_| all_dispatched);
        for (kind, name) in read_by_a_dispatch.chain([(Kind::Pieces, "geometry"), (Kind::Card, "textures")]) {
            let without = altered(folder, name, |of, bytes| (of != kind).then_some(bytes));
            played_but_for_known_faults(TEST, &format!("without the card's {name}"), &without);
        }
        let direct = without(folder, "direct", |event| event.id == mesh::DIRECT);
        played_but_for_known_faults(TEST, "without the direct mesh draws", &direct);
        let indirect = without(folder, "indirect", |event| event.id == mesh::INDIRECT && event.words[4] == MESHES);
        played_but_for_known_faults(TEST, "without the indirect mesh draws", &indirect);
        let told = played_but_for_known_faults(TEST, WITHOUT_MESH_SHADERS, folder);
        assert!(told.contains(GROUPS_ARE_VERTICES), "its groups are not drawn as vertices");
    });
}

#[test]
#[ignore = "for a graphics card of this PC, whose number COROQ_TEST_TAPE_CARD gives (Windows' software card without it)"]
fn a_card_of_this_pc_draws_the_same_whichever_thread_records() {
    const TEST: &str = "a_card_of_this_pc_draws_the_same_whichever_thread_records";
    recorded_and_played(TEST, Has::Streams, |folder| {
        for noted in [A_PHASE, EVERY_LIST] {
            without_a_fault(&played_by_a_process_of_its_own(TEST, noted.role, folder));
        }
    });
}

fn the_card_traces() -> bool {
    let tier = crate::host::card_as::sheet().map(|sheet| sheet.offer.ray_tracing);
    let below = tier.is_some_and(|tier| tier < windows::Win32::Graphics::Direct3D12::D3D12_RAYTRACING_TIER_1_1.0);
    if below {
        println!("nothing to trace: a card without inline ray tracing holds no structure");
    }
    !below
}

#[test]
fn what_the_title_traces_is_traced_again() {
    const TEST: &str = "what_the_title_traces_is_traced_again";
    if !the_card_traces() {
        return;
    }
    recorded_and_played(TEST, Has::Rays, |folder| {
        let told = told_while_photographed(folder);
        assert!(OF_RAYS.iter().all(|hook| told.contains(hook)), "{told:?}");
        let (structures, top) = (structures_told(folder), rays::top_of(folder, photographed(folder)[3] + 1));
        assert_eq!(structures.len() as u64, 1 + frames(Has::Rays));
        assert!(structures.iter().all(|names| names.len() >= rays::STANDING && names.contains(&top)), "{top:x} of {structures:x?}");
        alike_once(Has::Rays, || played_by_a_process_of_its_own(TEST, EVERY_LIST.role, folder));
        played_but_for_known_faults(TEST, NO_LIST_SENT.role, folder);
        let without = altered(folder, "triangles", |of, bytes| (of != Kind::Positions).then_some(bytes));
        played_but_for_known_faults(TEST, NO_TRIANGLES, &without);
    });
}
