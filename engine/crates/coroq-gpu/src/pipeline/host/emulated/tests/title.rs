// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::sync::Mutex;

use coroq_shader::dxbc::{Container, FourCC};
use coroq_shader::emit::emulated::shared::{self, Copies, Reads};
use coroq_shader::emit::emulated::{self as forms, Form, drawable, probe};
use coroq_shader::emit::validator::Validator;
use coroq_shader::emit::{self, Vendor};
use coroq_shader::HwStage;

use crate::host::card_as::tests::{has_doubles, has_typed_atomics, missing, that_are};
use crate::host::vendor_profile::{AMD, INTEL, NVIDIA};

pub(super) const PROGRAMS: &str = "COROQ_TEST_PROGRAMS";
const SLICE: &str = "COROQ_TEST_SLICE";
const CARD: &str = "COROQ_TEST_CARD";
const SEEDS: &str = "COROQ_TEST_SEEDS";
const THREADS_TRIED: u32 = 6;
const PIXELS_TRIED: u32 = 2;

pub(super) fn as_the_card_asked_for() -> u32 {
    let asked = std::env::var(CARD).unwrap_or_else(|_| "nvidia".to_owned());
    let (id, vendor, lanes, doubles, halves) = match asked.as_str() {
        "nvidia" => (NVIDIA, Vendor::Nvidia, 32, true, false),
        "amd" => (AMD, Vendor::Amd, 64, true, true),
        "intel" => (INTEL, Vendor::Intel, 32, false, false),
        word => return as_on(word),
    };
    emit::set_host_vendor(vendor);
    emit::set_host_max_wave(lanes);
    emit::set_host_doubles(doubles);
    emit::set_host_native_half(halves);
    println!("as on a card of {asked}");
    id
}

fn as_on(word: &str) -> u32 {
    let Some(sheet) = that_are(|sheet| sheet.word == word).pop() else {
        panic!("{CARD}={word} is none of nvidia, amd, intel, nor a card with a sheet");
    };
    let [least, most] = sheet.offer.waves;
    assert!(crate::host::without_device());
    crate::host::vendor_profile::settle((sheet.vendor, sheet.device));
    emit::set_host_max_wave(most);
    crate::pipeline::amd::set_wave_lanes(least, most);
    emit::set_host_doubles(has_doubles(sheet));
    emit::set_host_vendor(Vendor::from_pci(sheet.vendor));
    crate::pipeline::amd::configure(sheet.vendor, sheet.device);
    crate::pipeline::intel::configure(sheet.vendor, has_typed_atomics(sheet));
    emit::set_host_native_half(sheet.vendor == AMD);
    println!("as on a {word}: AMD profile {:?}", emit::amd_profile());
    sheet.vendor
}

fn cards_without(form: Form) -> &'static [&'static str] {
    match form {
        Form::Weights => &["gtx1060", "gtx1080ti", "rx5700xt", "a380", "a750"],
        _ => &["gtx1060", "gtx1080ti", "rx5700xt"],
    }
}

fn asked_in_vain(vendor: u32, form: Form, code: &[u8]) -> Vec<(&'static str, String)> {
    that_are(|sheet| sheet.vendor == vendor && cards_without(form).contains(&sheet.word))
        .into_iter()
        .filter_map(|sheet| Some((sheet.word, missing(sheet, code)?)))
        .collect()
}

fn weights_not_asked_for(code: &[u8]) -> Vec<u8> {
    let mut code = code.to_vec();
    let start = code.as_ptr() as usize;
    let flags = Container::parse(&code).ok().and_then(|c| c.part(FourCC::SFI0).map(|part| part.data.as_ptr() as usize - start));
    if let Some(at) = flags {
        code[at + 2] &= !2;
    }
    code
}

pub(super) fn seeds_asked_for() -> u32 {
    std::env::var(SEEDS).map_or(3, |n| n.parse().expect("a number of seeds"))
}

pub(super) fn slice_asked_for() -> (usize, usize) {
    let asked = std::env::var(SLICE).unwrap_or_else(|_| "0/1".to_owned());
    let (which, of) = asked.split_once('/').expect("a slice such as 0/12");
    (which.parse().expect("a slice's number"), of.parse().expect("a number of slices"))
}

pub(super) struct Programs {
    pub(super) file: BufReader<File>,
    pub(super) next: usize,
    pub(super) slice: (usize, usize),
}

impl Iterator for Programs {
    type Item = Vec<u8>;

    fn next(&mut self) -> Option<Vec<u8>> {
        loop {
            let mut whole = vec![0; 28];
            self.file.read_exact(&mut whole).ok()?;
            assert_eq!(&whole[..4], b"DXBC");
            let size = u32::from_le_bytes(whole[24..].try_into().expect("four bytes")) as usize;
            self.next += 1;
            if (self.next - 1) % self.slice.1 != self.slice.0 {
                self.file.seek(SeekFrom::Current(size as i64 - 28)).expect("a whole container");
                continue;
            }
            whole.resize(size, 0);
            self.file.read_exact(&mut whole[28..]).expect("a whole container");
            return Some(whole);
        }
    }
}

#[derive(Default)]
struct Told(Mutex<BTreeMap<String, (u64, String)>>);

impl Told {
    fn add(&self, what: impl Into<String>, name: &str, more: u64) {
        self.0.lock().expect("counts").entry(what.into()).or_insert_with(|| (0, name.to_owned())).0 += more;
    }

    fn count(&self, what: &str) -> u64 {
        self.0.lock().expect("counts").iter().filter(|(k, _)| k.starts_with(what)).map(|(_, v)| v.0).sum()
    }
}

struct Check<'a> {
    seeds: u32,
    told: &'a Told,
    validator: &'a mut Validator,
    vendor: u32,
    container: &'a [u8],
    native: &'a [u8],
    name: String,
}

impl Check<'_> {
    fn add(&self, what: impl Into<String>) {
        self.told.add(what, &self.name, 1);
    }

    fn wrong(&self, what: &str, why: &str) {
        self.add(format!("WRONG {what}"));
        println!("{}\t{what}\t{}", self.name, why.replace('\n', " | "));
    }

    fn form(&mut self, form: Form) -> Option<Vec<u8>> {
        let made = match forms::translate(self.container, form) {
            Ok(made) => made,
            Err(why) => {
                self.wrong(&format!("no {} form", form.name()), &why.to_string());
                return None;
            }
        };
        match self.validator.validate(&mut made.dxil.clone()) {
            Ok(()) => self.add(format!("{} form, valid", form.name())),
            Err(why) => self.wrong(&format!("{} form", form.name()), &why),
        }
        let own = asked_in_vain(self.vendor, form, &weights_not_asked_for(self.native));
        for asked in asked_in_vain(self.vendor, form, &made.dxil) {
            let (card, why) = &asked;
            if own.contains(&asked) {
                self.add(format!("{} form, asks a {card} for what its program asks for too: {why}", form.name()));
            } else {
                self.wrong(&format!("{} form on a {card}", form.name()), why);
            }
        }
        Some(made.dxil)
    }

    fn pixel(&mut self) {
        self.add("pixel programs that ask for barycentric weights");
        let Some(form) = self.form(Form::Weights) else { return };
        self.add(if forms::wants_corners(&form) { "weights form, from the corners" } else { "weights form, nothing left to ask for" });
        if self.seeds == 0 {
            return;
        }
        match probe::same_pixels(self.container, self.seeds) {
            Ok(same) => {
                for (what, more) in [
                    ("pixels", same.pixels),
                    ("pixels thrown away", same.thrown),
                    ("values of the pixels kept", same.outputs),
                    ("pixels without an end", same.unfinished),
                ] {
                    self.told.add(format!("compared: {what}"), &self.name, more.into());
                }
            }
            Err(why) => self.wrong("other pixels", &why),
        }
    }

    fn mesh(&mut self) {
        let groups = forms::groups(self.container).expect("a mesh program's groups");
        self.add(format!("groups of {} threads, {} primitives at most", groups.threads, groups.primitives));
        let Some(corner) = self.form(Form::Corner) else { return };
        self.told.add("bytes of the native programs", &self.name, self.native.len() as u64);
        self.told.add("bytes of the corner programs", &self.name, corner.len() as u64);
        if self.seeds == 0 {
            return;
        }
        match probe::votes_agree(self.container, self.seeds, THREADS_TRIED) {
            Ok(None) => {}
            Ok(Some(voted)) if voted.threads == 0 => self.add("a vote, never run to its end"),
            Ok(Some(_)) => self.add("a vote, both ways alike"),
            Err(why) => self.wrong("the two ways of a vote", &why),
        }
        match probe::same(self.container, self.seeds, THREADS_TRIED) {
            Ok(same) => {
                self.add(if same.threads == 0 { "never run to its end" } else { "run alike" });
                for (what, more) in [
                    ("threads", same.threads),
                    ("outputs", same.outputs),
                    ("corners", same.corners),
                    ("corners of no primitive", same.left_out),
                    ("runs without an end", same.unfinished),
                ] {
                    self.told.add(format!("compared: {what}"), &self.name, more.into());
                }
            }
            Err(why) => self.wrong("other values", &why),
        }
    }

    fn pixel_by_itself(&mut self) {
        for seed in 0..self.seeds {
            if !self.valid([false, true].map(|without_weights| Ok(drawable::pixel(self.container, without_weights, seed)?.dxil))) {
                return;
            }
            match probe::same_pixels_by_themselves(self.container, seed, PIXELS_TRIED) {
                Ok(same) => {
                    self.told.add("compared: pixels", &self.name, same.pixels.into());
                    self.told.add("compared: pixels thrown away", &self.name, same.thrown.into());
                    self.told.add("compared: values of the pixels kept", &self.name, same.outputs.into());
                    self.told.add("compared: pixels without an end", &self.name, same.unfinished.into());
                }
                Err(why) => self.wrong("other pixels", &why),
            }
        }
    }

    fn mesh_by_itself(&mut self) {
        if !self.valid([false, true].map(|as_vertices| Ok(drawable::mesh(self.container, as_vertices)?.dxil))) {
            return;
        }
        match probe::same_by_themselves(self.container, self.seeds, THREADS_TRIED) {
            Ok(same) => {
                self.add(format!("{} triangle", if same.corners > 0 { "with a" } else { "without any" }));
                self.told.add("compared: corners", &self.name, same.corners.into());
                self.told.add("compared: corners of no primitive", &self.name, same.left_out.into());
                self.told.add("compared: outputs", &self.name, same.outputs.into());
                self.told.add("compared: runs without an end", &self.name, same.unfinished.into());
            }
            Err(why) => self.wrong("other values", &why),
        }
    }

    fn valid(&mut self, both: [Result<Vec<u8>, String>; 2]) -> bool {
        if let [Err(why), Err(_)] = &both {
            self.add(format!("left out: {why}"));
            return false;
        }
        for (made, what) in both.into_iter().zip(["own", "emulated"]) {
            match made.and_then(|mut dxil| self.validator.validate(&mut dxil)) {
                Ok(()) => self.add(format!("{what} form by itself, valid")),
                Err(why) if what == "own" && self.validator.validate(&mut self.native.to_vec()).as_ref() == Err(&why) => {
                    self.add("own form, that the validator refuses in the title's program too".to_owned());
                }
                Err(why) => self.wrong(&format!("{what} form by itself"), &why),
            }
        }
        true
    }
}

#[test]
#[ignore = "runs the console programs of the file named by COROQ_TEST_PROGRAMS, one container after the other, in an interpreter"]
fn every_program_of_a_file_takes_its_form_and_keeps_its_values() {
    each_program_of_the_file(|mut check, stage, dxil| {
        check.add(format!("{stage:?} programs"));
        match stage {
            HwStage::Ms => check.mesh(),
            HwStage::Ps if forms::reads_barycentrics(dxil) => check.pixel(),
            _ => {}
        }
    });
}

#[test]
#[ignore = "as the other, on the programs that a card can draw by themselves, without anything of the title's"]
fn every_program_of_a_file_keeps_its_values_by_itself() {
    each_program_of_the_file(|mut check, stage, dxil| match stage {
        HwStage::Ms => check.mesh_by_itself(),
        HwStage::Ps if forms::reads_barycentrics(dxil) => check.pixel_by_itself(),
        _ => {}
    });
}

fn shape(reads: &Reads) -> String {
    let none = if reads.skips_names { "names it never looks at" } else { "no names" };
    let names = reads.names.map_or(none.to_owned(), |n| {
        format!("names of {:?} read as {:?}", n.user, n.kind)
    });
    let counted = reads.counted.map_or("no count".to_owned(), |c| {
        format!("counts at {}:{:#x}, their list at {:?}", c.words.user, c.words.entry * 32, c.list)
    });
    let word = reads.word.map_or("no word".to_owned(), |w| format!("word {w}"));
    let copies = match reads.copies {
        Copies::None => "no copies",
        Copies::Any => "copies",
        Copies::Bounded => "copies that are always counted",
        Copies::BoundedAndNamed => "copies that are always counted and named",
    };
    format!("mesh of user {}, {word}, {copies}, {names}, {counted}", reads.mesh.user)
}

#[test]
#[ignore = "as the first, for the programs that a card draws from the lists it writes"]
fn every_mesh_program_of_a_file_shares_its_vertices() {
    each_program_of_the_file(|check, stage, dxil| {
        if stage != HwStage::Ms {
            return;
        }
        check.add("mesh programs");
        match shared::translate_shared(check.container) {
            Err(why) => check.add(format!("no lists: {why}")),
            Ok((made, reads)) => {
                check.add("lists");
                check.add(format!("lists: {}", shape(&reads)));
                let named = check.container.len();
                check.told.add("bytes of the native programs", &check.name, dxil.len() as u64);
                check.told.add("bytes of the shared programs", &check.name, made.dxil.len() as u64);
                check.told.add("bytes of the title's programs", &check.name, named as u64);
                match check.validator.validate(&mut made.dxil.clone()) {
                    Ok(()) => check.add("valid"),
                    Err(why) => check.wrong("shared form", &why),
                }
                if check.seeds == 0 {
                    return;
                }
                match probe::same_shared(check.container, check.seeds, THREADS_TRIED) {
                    Ok(same) => {
                        check.add(if same.outputs == 0 { "never run to a vertex" } else { "run alike" });
                        for (what, more) in [
                            ("threads", same.threads),
                            ("threads without a vertex", same.left_out),
                            ("outputs", same.outputs),
                            ("runs without an end", same.unfinished),
                        ] {
                            check.told.add(format!("compared: {what}"), &check.name, more.into());
                        }
                    }
                    Err(why) => check.wrong("other values", &why),
                }
                let tried = [(check.seeds, THREADS_TRIED), (8, 2), (32, 2), (128, 2)].into_iter();
                let mut tried = tried.map(|(seeds, threads)| probe::same_unlisted(check.container, seeds, threads));
                let met = |same: &Result<probe::Compared, String>| same.as_ref().is_ok_and(|same| same.corners == 0);
                match tried.by_ref().find(|same| !met(same)).unwrap_or_else(|| Ok(probe::Compared::default())) {
                    Ok(same) => {
                        check.add(if same.corners == 0 { "without a list: no corner met" } else { "without a list: drawn alike" });
                        check.told.add("compared without a list: corners", &check.name, same.corners.into());
                    }
                    Err(why) => check.wrong("without a list", &why),
                }
            }
        }
    });
}

fn each_program_of_the_file(look: impl Fn(Check, HwStage, &[u8]) + Sync) {
    let file = File::open(std::env::var_os(PROGRAMS).expect(PROGRAMS)).expect("the programs");
    let vendor = as_the_card_asked_for();
    let slice = slice_asked_for();
    let seeds = seeds_asked_for();
    let programs = Mutex::new(Programs { file: BufReader::new(file), next: 0, slice });
    let told = Told::default();
    let one = || {
        let mut validator = Validator::load(Validator::default_path().as_deref()).expect("a validator");
        loop {
            let Some(container) = programs.lock().expect("the programs").next() else { return };
            let name = crate::pipeline::containers::short_hash(blake3::hash(&container)).to_string();
            match emit::mesh_fold::without(|| emit::translate(&container)) {
                Err(why) => told.add(format!("not translated: {why}"), &name, 1),
                Ok(native) => {
                    let (validator, container, dxil) = (&mut validator, &container[..], &native.dxil[..]);
                    look(Check { seeds, told: &told, validator, vendor, container, native: dxil, name }, native.stage, dxil);
                }
            }
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(4));
    std::thread::scope(|scope| (0..threads).for_each(|_| drop(scope.spawn(one))));
    for (what, (many, name)) in told.0.lock().expect("counts").iter() {
        println!("{many:9}  {what}   [{name}]");
    }
    assert_eq!(told.count("WRONG"), 0);
}
