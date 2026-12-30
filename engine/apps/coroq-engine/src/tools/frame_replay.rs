// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

mod turns;

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use coroq_hle::device::console::Console;
use coroq_hle::modules::graphics::d3d12x;
use coroq_hle::tape::{self, Apart, Compared, Difference, Likeness, OnTheCard, Picture, Played, Player, Reads, Surroundings};

#[derive(clap::Args, Default)]
pub(crate) struct Asked {
    #[arg(help = "The folder of the recording")]
    recording: PathBuf,
    #[arg(help = "On Windows' software card (WARP) instead of this PC's. It stops at the first mesh drawn without a pixel \
        program: COROQ_D3D12_WARP_DLL=<file> takes a newer one, which does not")]
    #[arg(long)]
    warp: bool,
    #[arg(help = "On this graphics card of the PC, by its number (1002:73ff), and on no other")]
    #[arg(long, value_name = "NUMBER", conflicts_with = "warp")]
    card: Option<String>,
    #[arg(help = "Play only the first frames")]
    #[arg(long, value_name = "HOW MANY")]
    frames: Option<usize>,
    #[arg(help = "Only make the pipelines the frames need and keep them for the next replay on this card: nothing is drawn")]
    #[arg(long)]
    pipelines: bool,
    #[arg(help = "Send the card short pieces, one at a time, and stop at the first that runs longer than this (in milliseconds)")]
    #[arg(long, value_name = "MS")]
    short: Option<u64>,
    #[arg(help = "Make the title's lists and send the card none of them: the processor's time alone, and no picture")]
    #[arg(long, conflicts_with_all = ["short", "against", "deep", "whole", "passes", "tables", "pipelines"])]
    unsent: bool,
    #[arg(help = "Write each frame's picture to this folder: as a PNG file to look at, and as it is for --against")]
    #[arg(long, value_name = "FOLDER")]
    out: Option<PathBuf>,
    #[arg(help = "Compare each frame's picture with the one of an earlier replay, in the folder its --out named")]
    #[arg(long, value_name = "FOLDER")]
    against: Option<PathBuf>,
    #[arg(help = "With --out and --against, or --turns: compare what only the card holds after each frame, not the picture alone")]
    #[arg(long)]
    deep: bool,
    #[arg(help = "Play the frames this many times more, for their times alone")]
    #[arg(long, value_name = "TIMES", default_value_t = 0)]
    loops: u32,
    #[arg(help = "Compare the frames with this switch of the layer on and off: it takes turns loop by loop (44 of them unless \
        --loops says otherwise), then the pictures are compared. It must be on, and be one that COROQ_TURNS can name")]
    #[arg(long, value_name = "SWITCH", value_delimiter = ',')]
    turns: Vec<String>,
    #[arg(help = "With --turns: begin no other round after this many seconds, and tell what those played say; 0 compares the \
        pictures alone. With --short the one round is always played")]
    #[arg(long = "for", value_name = "SECONDS", requires = "turns")]
    seconds: Option<u64>,
    #[arg(help = "Give the card back all it held at the start of each loop: the same work to the bit, but slower between loops")]
    #[arg(long)]
    whole: bool,
    #[arg(help = "Tell the card's time by pass (COROQ_GPU_PROFILE=pass)")]
    #[arg(long)]
    passes: bool,
    #[arg(help = "Tell the processor's time by call and by phase of the game; with --turns, by phase")]
    #[arg(long)]
    calls: bool,
    #[arg(help = "Compare the title's memory, the layer's own tables and what the card holds with the recording, after each frame")]
    #[arg(long)]
    tables: bool,
    #[arg(help = "Compare each read the layer makes of the title's memory with those it made in the game")]
    #[arg(long)]
    reads: bool,
}

const FILES: &str = "replay";
const SETTINGS: &str = "settings.ini";
const GRAPHICS: &str = "graphics.json";
const WARP: &str = "COROQ_D3D12_WARP";
const PIECE: u32 = 256;

fn set(name: &str, value: impl AsRef<std::ffi::OsStr>) {
    unsafe { std::env::set_var(name, value) };
}

const ONLY_SENT_OR_TOLD_OTHERWISE: [&str; 8] = [
    "COROQ_SENDS_ALONE_MS",
    "COROQ_ARC_COMMANDS",
    "COROQ_ARC_LIST_UNITS",
    "COROQ_GPU_PROFILE",
    "COROQ_GPU_MARKERS",
    "COROQ_D3D12_DRED",
    "COROQ_D3D12_DEBUG",
    "COROQ_SYNC_LOG",
];

fn settings_in(variables: impl Iterator<Item = (OsString, OsString)>) -> String {
    let mut ours: Vec<(String, OsString)> = variables
        .map(|(name, value)| (name.to_string_lossy().to_ascii_uppercase(), value))
        .filter(|(name, _)| name.starts_with("COROQ_") && !ONLY_SENT_OR_TOLD_OTHERWISE.contains(&name.as_str()))
        .collect();
    ours.sort();
    let mut hash = blake3::Hasher::new();
    for (name, value) in ours {
        hash.update(format!("{name}={value:?}\n").as_bytes());
    }
    hash.finalize().to_hex()[..16].to_owned()
}

fn this_engine() -> Result<String> {
    let mut hash = blake3::Hasher::new();
    hash.update_reader(std::fs::File::open(std::env::current_exe()?)?)?;
    Ok(hash.finalize().to_hex().to_string())
}

fn this_work(settings: &str) -> Result<String> {
    Ok(format!("{}-{settings}-{:x}", this_engine()?, tape::driver()))
}

const ONCE: &str = "once";
const BACK: &str = "and-back";

fn proven_in(proofs: &str, work: &str, goes_back: bool) -> usize {
    let its_own = proofs.lines().filter_map(|line| line.strip_prefix(work)?.strip_prefix(' ')?.split_once(' '));
    let enough = its_own.filter(|(_, how)| !goes_back || *how == BACK);
    enough.filter_map(|(frames, _)| frames.parse().ok()).max().unwrap_or_default()
}

impl Asked {
    fn own(&self, name: &str) -> Result<PathBuf> {
        let folder = self.recording.join(FILES).join(name);
        std::fs::create_dir_all(&folder).with_context(|| folder.display().to_string())?;
        Ok(folder)
    }

    fn pipelines(&self) -> Result<PathBuf> {
        match &self.card {
            _ if self.warp && self.unsent => self.own("pipelines-unsent"),
            _ if self.warp && std::env::var_os("COROQ_D3D12_WARP_DLL").is_some() => self.own("pipelines-warp-asked"),
            _ if self.warp => self.own("pipelines-warp"),
            Some(card) => self.own(&format!("pipelines-{}", card.replace(':', "-"))),
            None => self.own("pipelines"),
        }
    }

    fn proof(&self) -> Result<PathBuf> {
        Ok(self.pipelines()?.with_extension("short"))
    }

    fn loops(&self) -> u32 {
        match (self.loops, self.turns.len()) {
            (0, switches @ 1..) => turns::loops(switches, self.short.is_some()),
            (loops, _) => loops,
        }
    }

    fn goes_back(&self) -> bool {
        self.loops() > 0 && !self.whole
    }

    fn time_for_rounds(&self) -> Option<Duration> {
        self.seconds.filter(|_| self.short.is_none()).map(Duration::from_secs)
    }

    fn safe(&self, work: &str, frames: usize) -> Result<()> {
        if self.warp || self.unsent || self.short.is_some() {
            return Ok(());
        }
        let text = std::fs::read_to_string(self.proof()?).unwrap_or_default();
        let proven = proven_in(&text, work, self.goes_back());
        let (gone, once) = match (self.goes_back(), self.turns.len()) {
            (true, 0) => (", gone back to the start and played again", " --loops 1"),
            (true, _) => (", with each switch on and off", " and no --loops"),
            (false, _) => ("", ""),
        };
        ensure!(
            proven >= frames,
            "a list that never ends takes the whole PC with it: with these settings and this driver, this engine has played \
             {proven} of these {frames} frames with --short on this card{gone}, and they must all go that way once first \
             (--short 500{once})"
        );
        Ok(())
    }

    fn proved(&self, work: &str, frames: usize) -> Result<()> {
        if self.warp || self.short.is_none() {
            return Ok(());
        }
        let path = self.proof()?;
        let mut proofs = std::fs::read_to_string(&path).unwrap_or_default();
        proofs.push_str(&format!("{work} {frames} {}\n", if self.goes_back() { BACK } else { ONCE }));
        written(path, proofs.as_bytes())
    }

    fn asked_for(&self) -> Vec<(&'static str, String)> {
        let mut asked = Vec::new();
        if std::env::var_os("COROQ_PIPELINE_WORLD_WAIT_S").is_none() {
            asked.push(("COROQ_PIPELINE_WORLD_WAIT_S", "0".to_owned()));
        }
        if !self.turns.is_empty() {
            asked.push((turns::VARIABLE, turns::all_named(&self.turns)));
        }
        if self.warp {
            asked.push((WARP, "1".to_owned()));
        }
        if let Some(card) = &self.card {
            asked.extend(["COROQ_ADAPTER", "COROQ_PREFERRED_PCI"].map(|name| (name, card.clone())));
            asked.extend(["COROQ_DEDICATED_GPU", "COROQ_RANKED_PROBES"].map(|name| (name, "1".to_owned())));
        }
        if let Some(limit) = self.short {
            asked.push(("COROQ_SENDS_ALONE_MS", limit.to_string()));
            asked.push(("COROQ_ARC_COMMANDS", "1".to_owned()));
            if std::env::var_os("COROQ_ARC_LIST_UNITS").is_none() {
                asked.push(("COROQ_ARC_LIST_UNITS", PIECE.to_string()));
            }
        }
        asked
    }

    pub(crate) fn surround(&self) -> Result<()> {
        ensure!(
            std::env::var_os(turns::VARIABLE).is_none(),
            "{} follows a game's measured flights: in a replay, --turns <SWITCH> compares a switch on and off",
            turns::VARIABLE
        );
        ensure!(
            self.warp || std::env::var(WARP).map_or(true, |asked| asked.trim() != "1"),
            "{WARP}=1 asks for the software card: ask for it with --warp, which keeps its pipelines apart from a true card's"
        );
        turns::possible(&self.turns, self.loops())?;
        let read = Surroundings::read(&self.recording)?;
        self.asked_for().into_iter().for_each(|(name, value)| set(name, value));
        let settings = self.own("settings")?;
        for (name, bytes) in read.files.iter().filter(|(name, _)| [SETTINGS, GRAPHICS].contains(&name.as_str())) {
            std::fs::write(settings.join(name), bytes).with_context(|| settings.join(name).display().to_string())?;
        }
        for (name, value) in read.variables.iter().filter(|(name, _)| std::env::var_os(name).is_none()) {
            set(name, value);
        }
        set("APPDATA", self.own("roaming")?);
        set("LOCALAPPDATA", self.own("local")?);
        set("COROQ_GRAPHICS_FILE", settings.join(GRAPHICS));
        set("COROQ_SETTINGS", settings.join("overlay.toml"));
        if self.passes {
            set("COROQ_GPU_PROFILE", "pass");
        }
        Ok(())
    }

    fn started(&self, read: &Surroundings) -> Result<()> {
        if self.warp {
            tape::on_software_card().map_err(anyhow::Error::msg)?;
        } else if let Some(card) = &self.card {
            tape::on_card(card).map_err(anyhow::Error::msg)?;
        }
        let console = if read.console == Console::SeriesS.name() { Console::SeriesS } else { Console::SeriesX };
        d3d12x::use_shader_cache(self.own("translations")?);
        d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
        coroq_hle::textures::mips::init_stream_diagnostics();
        coroq_hle::settings::select_console(Some(console));
        coroq_hle::settings::configure_display();
        d3d12x::use_pipeline_cache(self.pipelines()?);
        coroq_hle::settings::read_start_settings();
        coroq_hle::modules::system::placement::start();
        coroq_hle::platform::thread_policy::init();
        coroq_hle::heap::start();
        coroq_hle::settings::load(self.own("settings")?.join(SETTINGS));
        Ok(())
    }
}

fn said(difference: Difference) -> String {
    let Difference { pixels, different, most } = difference;
    match (different, most) {
        (0, _) => "the same to the bit".to_owned(),
        (_, u32::MAX) => "of another size or format, or missing".to_owned(),
        _ => format!("{different} of {pixels} pixels differ ({:.3} %), by {most} of 255 at most", different as f64 * 100.0 / pixels as f64),
    }
}

fn likeness(likeness: Option<Likeness>) {
    if let Some(likeness) = likeness.filter(|likeness| likeness.apart > 0.0) {
        println!("  {likeness}");
    }
}

fn sends(when: &str) {
    if let Some(sends) = tape::sends().filter(|sends| sends.lists > 0) {
        println!(
            "{when}: {} lists sent one at a time, {:.1} ms in all, the longest {:.1} ms: {}",
            sends.lists,
            milliseconds(sends.time),
            milliseconds(sends.longest),
            sends.of
        );
    }
}

fn went_without(before: &mut u64, when: &str) {
    let without = tape::without_their_program();
    if without > *before {
        println!("{when}: {} draws or dispatches went without their program, refused or not made in time: the picture is not the game's", without - *before);
    }
    *before = without;
}

fn left_out(player: &Player) {
    for (name, count) in player.skipped() {
        println!("left out: {name}, {count} times");
    }
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

const TIMES: [&str; 3] = ["processor", "card", "to the card's end"];
const UNSENT: [(usize, &str); 2] = [(0, "processor"), (2, "until every list is made")];

impl Asked {
    fn times(&self) -> Vec<(usize, &'static str)> {
        if self.unsent { UNSENT.to_vec() } else { TIMES.into_iter().enumerate().collect() }
    }

    fn in_words(&self, of: impl Fn(usize) -> f64) -> String {
        let each: Vec<String> = self.times().into_iter().map(|(at, name)| format!("{name} {:.2} ms", of(at))).collect();
        each.join(", ")
    }
}

fn times_of(frame: &Played) -> [f64; 3] {
    [Some(frame.cpu), frame.card.map(|card| card.busy), Some(frame.whole)].map(|time| time.map_or(f64::NAN, milliseconds))
}

fn written(path: PathBuf, bytes: &[u8]) -> Result<()> {
    std::fs::write(&path, bytes).with_context(|| path.display().to_string())
}

fn pictures(asked: &Asked, frame: &Played) -> Result<()> {
    for plane in &frame.planes {
        let name = format!("frame-{}-{}", frame.frame, plane.number);
        println!("frame {} plane {}: against the recording: {}", frame.frame, plane.number, said(plane.difference()));
        likeness(plane.likeness());
        if let Some(folder) = &asked.out {
            written(folder.join(format!("{name}-recorded.png")), &plane.recorded.png())?;
        }
        let Some(played) = &plane.played else { continue };
        if let Some(folder) = &asked.out {
            written(folder.join(format!("{name}.png")), &played.png())?;
            played.to_file(&folder.join(format!("{name}.picture")))?;
            if let Some(png) = plane.recorded.difference_png(played).filter(|_| plane.difference().different > 0) {
                written(folder.join(format!("{name}-gap.png")), &png)?;
            }
        }
        if let Some(earlier) = &asked.against {
            let path = earlier.join(format!("{name}.picture"));
            let earlier = Picture::from_file(&path).with_context(|| path.display().to_string())?;
            println!("frame {} plane {}: against {}: {}", frame.frame, plane.number, path.display(), said(played.against(earlier.as_ref())));
            likeness(earlier.as_ref().and_then(|earlier| played.likeness(earlier)));
        }
    }
    Ok(())
}

fn table(table: &Compared) {
    println!(
        "  {}: {} rows the same, {} different, {} missing, {} added",
        table.table, table.same, table.different, table.missing, table.added
    );
    table.examples.iter().for_each(|example| println!("    {example}"));
}

fn reads(player: &Player, reads: &Reads) {
    let kb = |bytes: u64| bytes.div_ceil(1024);
    println!(
        "  the title's memory: {} KB read as in the game, {} KB otherwise, {} KB otherwise where the card writes, \
         {} KB not read there, {} KB read there and not here",
        kb(reads.same),
        kb(reads.other),
        kb(reads.by_the_card),
        kb(reads.not_in_the_recording),
        kb(reads.never_read_again)
    );
    for Apart { at, len, step } in &reads.first {
        println!("    otherwise: {len} bytes at {at:#x}, by step {step}, {}", player.name_of(*step));
    }
}

fn tables(asked: &Asked, player: &Player, frame: usize) -> Result<()> {
    if asked.tables {
        player.compared(frame)?.iter().for_each(table);
    }
    Ok(())
}

fn deep(asked: &Asked, player: &Player, frame: u64) -> Result<()> {
    if !asked.deep {
        return Ok(());
    }
    let (name, held) = (format!("frame-{frame}.card"), player.on_the_card()?);
    if let Some(folder) = &asked.out {
        written(folder.join(&name), held.text().as_bytes())?;
    }
    if let Some(earlier) = &asked.against {
        let path = earlier.join(&name);
        let text = std::fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        table(&held.against(&OnTheCard::from_text(&text).with_context(|| format!("{} is damaged", path.display()))?));
    }
    Ok(())
}

fn middle(mut times: Vec<f64>) -> [f64; 3] {
    times.sort_unstable_by(f64::total_cmp);
    let at = |part: f64| times[((times.len() - 1) as f64 * part).round() as usize];
    [at(0.1), at(0.5), at(0.9)]
}

fn told(name: &str, times: Vec<f64>) {
    let [low, middle, high] = middle(times);
    println!("  {name}: {middle:.2} ms in the middle, {low:.2} to {high:.2} without the ends");
}

fn all_told(asked: &Asked, times: &[[f64; 3]]) {
    for (at, name) in asked.times() {
        told(name, times.iter().map(|times| times[at]).collect());
    }
}

fn looped(asked: &Asked, player: &mut Player) -> Result<()> {
    if asked.passes {
        tape::passes_told();
    }
    Player::read_pictures(false);
    player.compare_reads(false);
    player.count_calls(asked.calls);
    let mut times: Vec<Vec<[f64; 3]>> = vec![Vec::new(); player.frames()];
    for turn in 1..=asked.loops {
        let began = std::time::Instant::now();
        let done = player.again(asked.whole)?;
        let back = began.elapsed().as_secs_f64();
        for (n, times) in times.iter_mut().enumerate() {
            times.push(times_of(&player.frame(n)?));
        }
        if turn == 1 {
            println!("back at the start in {back:.2} s: {done:?}");
        }
    }
    println!("over {} loops:", asked.loops);
    for (n, times) in times.iter().enumerate() {
        println!("frame {}", n + 1);
        all_told(asked, times);
    }
    let turns: Vec<[f64; 3]> = (0..asked.loops as usize)
        .map(|turn| std::array::from_fn(|at| times.iter().map(|times| times[turn][at]).sum::<f64>() / times.len() as f64))
        .collect();
    println!("a frame of a loop");
    all_told(asked, &turns);
    Ok(())
}

pub(crate) fn run(asked: &Asked) -> Result<()> {
    let began = std::time::Instant::now();
    let settings = settings_in(std::env::vars_os());
    let read = Surroundings::read(&asked.recording)?;
    tape::send_nothing(asked.unsent);
    Player::read_pictures(!asked.unsent);
    if asked.pipelines {
        let mut player = Player::for_the_pipelines(&asked.recording, asked.frames)?;
        asked.started(&read)?;
        let [pipelines, signatures] = player.pipelines_only()?;
        println!("{pipelines} pipelines and {signatures} signatures made and kept in {:.1} s", began.elapsed().as_secs_f64());
        left_out(&player);
        return Ok(());
    }
    let mut player = Player::open(&asked.recording, asked.frames)?;
    if let Some(folder) = &asked.out {
        std::fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    }
    println!("recorded by {} on {} ({})", read.engine, read.card, read.console);
    asked.started(&read)?;
    let work = this_work(&settings)?;
    asked.safe(&work, player.frames())?;
    player.count_calls(asked.calls);
    player.compare_reads(asked.reads);
    player.textures_to(asked.out.clone().filter(|_| asked.tables));
    player.prepare()?;
    println!("ready in {:.1} s: {} frames", began.elapsed().as_secs_f64(), player.frames());
    sends("before the first frame");
    let mut without = 0;
    went_without(&mut without, "before the first frame");
    tables(asked, &player, 0)?;
    let mut times = Vec::new();
    for n in 0..player.frames() {
        let frame = player.frame(n)?;
        tape::waits_by_origin();
        let all = times_of(&frame);
        let [slots, right] = frame.slots;
        let took = asked.in_words(|at| all[at]);
        println!("frame {}: {} calls, {took}; {right} of {slots} descriptors put right", frame.frame, frame.calls);
        sends(&format!("frame {}", frame.frame));
        if let Some(line) = tape::passes_in_order() {
            println!("frame {}: {line}", frame.frame);
        }
        went_without(&mut without, &format!("frame {}", frame.frame));
        if !asked.unsent {
            pictures(asked, &frame)?;
        }
        frame.reads.iter().for_each(|all| reads(&player, all));
        deep(asked, &player, frame.frame)?;
        tables(asked, &player, n + 1)?;
        times.push(all);
    }
    ensure!(!times.is_empty(), "the recording has no frame");
    let settled = &times[usize::from(times.len() > 1)..];
    let mean = |at: usize| settled.iter().map(|time| time[at]).sum::<f64>() / settled.len() as f64;
    println!("a frame: {}, over {} frames", asked.in_words(mean), settled.len());
    if !asked.turns.is_empty() {
        turns::taken(asked, &mut player)?;
    } else if asked.loops > 0 {
        looped(asked, &mut player)?;
    }
    asked.proved(&work, times.len())?;
    for (by, costs) in [("call", player.costs()), ("phase of the game", player.costs_by_phase())] {
        if !costs.is_empty() {
            println!("the processor's time by {by}:");
        }
        for cost in costs.iter().take(40) {
            let of = player.frames() as f64 * f64::from(asked.loops.max(1));
            println!("  {:>9.3} ms a frame, {:>8.1} calls: {}", milliseconds(cost.time) / of, cost.calls as f64 / of, cost.name);
        }
    }
    left_out(&player);
    if asked.passes && asked.turns.is_empty() {
        tape::passes_told();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_difference_is_said_in_words() {
        let difference = |different, most| said(Difference { pixels: 1000, different, most });
        assert_eq!(difference(0, 0), "the same to the bit");
        assert_eq!(difference(25, 3), "25 of 1000 pixels differ (2.500 %), by 3 of 255 at most");
        assert_eq!(difference(1000, u32::MAX), "of another size or format, or missing");
    }

    #[test]
    fn a_true_card_plays_freely_only_what_it_has_played_in_short_pieces() {
        let recording = std::env::temp_dir().join(format!("coroq-frame-replay-{}", std::process::id()));
        let asked = |card: Option<&str>, short: Option<u64>| Asked {
            recording: recording.clone(),
            card: card.map(str::to_owned),
            short,
            ..Asked::default()
        };
        assert!(asked(None, None).safe("a", 1).is_err());
        assert!(asked(None, Some(500)).safe("a", 12).is_ok());
        asked(None, None).proved("a", 12).expect("nothing to write");
        assert!(asked(None, None).safe("a", 1).is_err(), "a free replay proves nothing");
        asked(None, Some(500)).proved("a", 4).expect("written");
        asked(None, Some(500)).proved("a", 1).expect("written");
        assert!(asked(None, None).safe("a", 4).is_ok() && asked(None, None).safe("a", 5).is_err());
        let looped = |short: Option<u64>, whole: bool| Asked { loops: 3, whole, ..asked(None, short) };
        assert!(looped(None, true).safe("a", 4).is_ok(), "every loop begins from the same state");
        assert!(looped(None, false).safe("a", 1).is_err(), "a loop goes back another way than the start");
        looped(Some(500), false).proved("a", 2).expect("written");
        assert!(looped(None, false).safe("a", 2).is_ok() && looped(None, false).safe("a", 3).is_err());
        let by_turns = |short: Option<u64>| Asked { turns: vec!["COROQ_A".to_owned()], ..asked(None, short) };
        assert_eq!([by_turns(Some(500)).loops(), by_turns(None).loops()], [4, 44]);
        assert!(by_turns(None).safe("c", 1).is_err_and(|error| error.to_string().contains("on and off")));
        by_turns(Some(500)).proved("c", 4).expect("written");
        assert!(by_turns(None).safe("c", 4).is_ok());
        let timed = [Some(500), None].map(|short| Asked { seconds: Some(0), ..by_turns(short) }.time_for_rounds());
        assert_eq!(timed, [None, Some(Duration::ZERO)], "the round that proves is played whatever the time given");
        assert_eq!(by_turns(None).asked_for().iter().find(|(name, _)| *name == "COROQ_TURNS").expect("asked").1, "COROQ_A:1f");
        assert!(asked(None, None).safe("a", 4).is_ok());
        assert!(asked(None, None).safe("b", 1).is_err(), "each engine, its settings and the driver have their own proof");
        assert!(asked(Some("1002:73ff"), None).safe("a", 1).is_err(), "each card has its own proof");
        assert!(Asked { warp: true, ..asked(None, None) }.safe("b", 12).is_ok());
        assert!(Asked { unsent: true, ..looped(None, false) }.safe("b", 12).is_ok(), "the card is sent nothing");
        assert_eq!(this_engine().expect("read").len(), 64);
        std::fs::remove_dir_all(&recording).expect("taken away");
    }

    #[test]
    fn a_setting_that_changes_the_work_changes_its_name() {
        let named = |all: &[(&str, &str)]| settings_in(all.iter().map(|(name, value)| (OsString::from(name), OsString::from(value))));
        let plain = named(&[("COROQ_A", "1"), ("COROQ_B", "0"), ("PATH", "here")]);
        assert_eq!(plain.len(), 16);
        assert_eq!(plain, named(&[("PATH", "there"), ("Coroq_B", "0"), ("COROQ_A", "1")]));
        assert_eq!(plain, named(&[("COROQ_A", "1"), ("COROQ_B", "0"), ("COROQ_SENDS_ALONE_MS", "500"), ("COROQ_ARC_COMMANDS", "1")]));
        assert_ne!(plain, named(&[("COROQ_A", "1"), ("COROQ_B", "1")]));
        assert_ne!(plain, named(&[("COROQ_A", "1")]));
        assert_ne!(plain, named(&[("COROQ_A", "1"), ("COROQ_B", "0"), ("COROQ_C", "")]));
    }

    #[test]
    fn the_middle_of_the_times_leaves_the_ends_out() {
        assert_eq!(middle(vec![9.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 100.0, 0.0]), [1.0, 5.0, 9.0]);
        assert_eq!(middle(vec![4.0]), [4.0; 3]);
    }
}
