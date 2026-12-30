// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! println {
    () => {
        ::coroq_base::out::stdout(format_args!(""))
    };
    ($($line:tt)*) => {
        ::coroq_base::out::stdout(format_args!($($line)*))
    };
}
#[cfg(not(test))]
#[allow(unused_macros)]
macro_rules! eprintln {
    () => {
        ::coroq_base::out::stderr(format_args!(""))
    };
    ($($line:tt)*) => {
        ::coroq_base::out::stderr(format_args!($($line)*))
    };
}

mod agility;
mod aslr;
#[cfg(test)]
#[path = "../build_files.rs"]
mod build_files;
#[cfg(test)]
#[path = "../../../crates/coroq-gpu/release.rs"]
mod release;
#[cfg(all(windows, target_arch = "x86_64", target_feature = "avx2"))]
mod cpu_guard;
mod crash_test;
mod engine_process;
mod hooks;
mod tools;
mod host_dlls;
mod intro;
mod mfg_unlocker;
mod mods;
mod precompile;
mod preflight;
mod prepare;
#[cfg(test)]
mod release_tests;
mod run;
mod shared_store;
mod title_opt;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use coroq_hle::diag::exit_origin;
use coroq_hle::platform::processors::{cpu_as, few_cores};
use coroq_hle::platform::processors::power::{self, Phase};

#[derive(Parser)]
#[command(
    name = "coroq-engine",
    version,
    about = "Indica's engine: an Xbox Series title running natively on Windows"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Describe one PE image: its headers, sections, imports, TLS and build id")]
    Inspect {
        file: PathBuf,
        #[arg(help = "Show each imported function")]
        #[arg(long)]
        imports: bool,
        #[arg(help = "Show each exported function")]
        #[arg(long)]
        exports: bool,
    },
    #[command(about = "Gather the imports of all PE images under the paths given and tell which of them \
        Indica's runtime answers. Without paths: the game folder (`COROQ_GAME_DIR`)")]
    Census {
        paths: Vec<PathBuf>,
        #[arg(help = "Count imports left to Windows as not covered")]
        #[arg(long)]
        strict: bool,
        #[arg(help = "Show each `dll!function` still missing, the most used first")]
        #[arg(long)]
        missing: bool,
    },
    #[command(about = "Show the `dll!export` pairs an import library holds")]
    LibExports {
        lib: PathBuf,
        #[arg(help = "Show each export, not only the count per DLL")]
        #[arg(long)]
        list: bool,
    },
    #[command(about = "Look for shader containers in files or folders (inside the title's archives too, when \
        stored uncompressed) and describe how they are laid out")]
    ShaderInfo {
        paths: Vec<PathBuf>,
        #[arg(help = "One line for each container found")]
        #[arg(long)]
        verbose: bool,
        #[arg(help = "Show the decoded native instructions as well (turns on --verbose)")]
        #[arg(long)]
        disasm: bool,
    },
    #[command(about = "Pass each shader found (containers, SGD5 files) to the translator and tell what it does \
        not handle yet, as for a card of the release profile `COROQ_OFFLINE_PROFILE` names. With \
        `COROQ_OFFLINE_PLUGIN` (the compiler NVIDIA, AMD or Intel gives out for shaders made ahead) and \
        `COROQ_OFFLINE_COMPILER` (`D3D12StateObjectCompiler.dll` of the Agility SDK), each translation goes through \
        that compiler instead, on the CPU and without the card: `COROQ_OFFLINE_FAMILY` names the chip (left out, the \
        chips are listed), `COROQ_OFFLINE_NO_RAYS=1` a card without ray queries, and `COROQ_OFFLINE_OUT` the folder \
        of the table: program, stage, milliseconds, bytes in and out, made or why not, features asked of the card. A \
        program in the table is not done again, and `COROQ_OFFLINE_SECONDS` ends the run early")]
    Translate {
        paths: Vec<PathBuf>,
        #[arg(help = "Measure the plain translations of one release profile (`--profile`) into this file, \
            without a cache, a device or a replacement: a line per program and form, with the digest of its \
            cache body (`shader-manifest` runs it as its independent measurement)")]
        #[arg(long, requires = "profile", conflicts_with_all = ["pipelines", "list", "exact"])]
        digests: Option<PathBuf>,
        #[arg(help = "The release profile `--digests` measures: nvidia, amd-rdna2, amd-rdna3, amd-rdna4, \
            intel or intel-xe2")]
        #[arg(long, requires = "digests", conflicts_with_all = ["pipelines", "list", "exact"])]
        profile: Option<String>,
        #[arg(help = "Measure only what the release tables hold: each program's plain and quad-masked translation")]
        #[arg(long, requires = "digests")]
        covered: bool,
        #[arg(help = "Measure the programs from the last to the first (the second measurement of `shader-manifest`)")]
        #[arg(long, requires = "digests", hide = true)]
        reversed: bool,
        #[arg(help = "Run dxil.dll's validator over each module made (the DLL that `COROQ_DXIL` names, or \
            else the latest Windows SDK's)")]
        #[arg(long)]
        validate: bool,
        #[arg(help = "Also make a D3D12 pipeline on this PC from each translated shader")]
        #[arg(long)]
        pipelines: bool,
        #[arg(help = "One line for each program, with what came of it")]
        #[arg(long)]
        list: bool,
        #[arg(help = "Each program translated again with the exact lot off (`COROQ_EXACT`), and both \
            translations run on the CPU and compared, bit for bit, over `COROQ_EXACT_SEEDS` seeds (16 by \
            default). With `COROQ_EXACT_OF=flow`, again without the passes over the branches \
            (`COROQ_SHADER_FLOW`) instead; with `COROQ_EXACT_OF=mesh`, again with every mesh output stored \
            at its export (`COROQ_MESH_EARLY_OUTPUTS`); with `COROQ_EXACT_OF=wide_tiles`, translated whole \
            without the widened tile word (`COROQ_WIDE_TILES`), and a change proven on the program's patched \
            ranges; with `COROQ_EXACT_OF=meetings`, nothing is run: each sync of a group is proven to be met by \
            every wave of the group; with `COROQ_EXACT_OF=halves`, nothing is run either: each place that may be \
            read and written, or written twice, with no barrier between the two is listed; \
            with `COROQ_EXACT_OF=nests`, again without the joins put inside one another (`COROQ_NEST_JOINS`); \
            with `COROQ_EXACT_OF=reductions`, again without the passes that are asked for one by one \
            (`COROQ_SHADER_GUARDED_VALUES`, `COROQ_SHADER_HEAP_SIGN`, `COROQ_SHADER_TABLE_BASE`, \
            `COROQ_SHADER_WIDE_READS`); \
            with `COROQ_EXACT_OF=zeros` and `COROQ_HOST_VENDOR=nvidia`, for a card that orders the zeros of \
            a maximum and a minimum and for one that does not; with `COROQ_EXACT_OF=asks`, again with the \
            tables and the sizes of pictures asked where they are used (`COROQ_TABLES_EARLY`, `COROQ_SIZES_ONCE`); \
            with `COROQ_EXACT_OF=products`, again with every factor tested for zero (`COROQ_ZERO_TESTS_PROVED`), \
            where only the sign of a zero that stays in the program may differ; with `COROQ_EXACT_OF=since`, \
            again as the version before made it (`COROQ_SHADER_GENERATION`); \
            with `COROQ_EXACT_OF=ranges`, again without what is known of the bits of a value (`COROQ_RANGES_BY_BITS`); \
            with `COROQ_EXACT_OF=own-lights`, again with every lane of a wave walking the lights of all of them \
            (`COROQ_OWN_LIGHTS`); with `COROQ_EXACT_OF=relief`, again with the steps of a surface's relief written in \
            the program instead of read from the engine (`COROQ_SURFACE_RELIEF`); with `COROQ_EXACT_OF=leaf-kills`, \
            translated whole with the leaves' pixels thrown away at the end (`COROQ_EARLY_LEAF_KILLS`), where only \
            what a pixel thrown away wrote may differ; with `COROQ_EXACT_OF=lane-reads`, again with the half words \
            read from a lane as they are (`COROQ_AMD_WHOLE_LANE_READS`); with \
            `COROQ_EXACT_OF=shifts`, with the shift of a view read from its table and with the one written in the word \
            of the list that names it (`COROQ_TABLE_SLOT_SHIFTS`), over lists whose words say what the table does; with \
            `COROQ_EXACT_OF=listed-shifts`, the same where every view is read through a list, with \
            `COROQ_PROMOTE_BINDINGS=0` (`COROQ_LISTED_SHIFTS`); with \
            `COROQ_EXACT_OF=helper-lists`, again with the helper pixels waiting for the others of their wave at the \
            end of a list (`COROQ_HELPER_OWN_VALUES`), over quads where only what a helper pixel wrote may differ")]
        #[arg(long)]
        exact: bool,
        #[arg(help = "How many threads work (by default, one per logical core)")]
        #[arg(long)]
        jobs: Option<usize>,
    },
    #[command(about = "Make the release tables of translation digests: every release profile measured and \
        checked in a process of its own, one after the other, then the tables written together into `--out` \
        (`crates/coroq-shader/translation`). A release tool: it translates every program of the title's \
        executable and shader archive on the CPU, without a device. Without paths: the game folder")]
    ShaderManifest {
        paths: Vec<PathBuf>,
        #[arg(help = "The folder the tables are written to")]
        #[arg(long)]
        out: PathBuf,
        #[arg(help = "The folder of the checked measurements (by default, a new one among the temporary files): \
            a run that was cut short goes on from the profiles already there")]
        #[arg(long)]
        scratch: Option<PathBuf>,
        #[arg(help = "Required: every profile is measured with the DXIL validator, then once more by a separate \
            `translate --digests` process, on one thread less and in the reverse order, and the two must agree")]
        #[arg(long)]
        check: bool,
        #[arg(help = "How many threads work in all (by default, one per logical core)")]
        #[arg(long)]
        jobs: Option<usize>,
        #[arg(help = "The profile of a worker process (given by the command itself)")]
        #[arg(long, hide = true)]
        worker: Option<String>,
    },
    #[command(about = "Check the release tables built into this engine (present, and taken from exactly its \
        translator's sources); with --diff, what changed against an earlier set of tables")]
    ShaderKey {
        #[arg(help = "Print one digest of all that makes the shaders and pipelines another build prepared useless to \
            this one, and nothing else: the translator, the code that makes pipelines, the formats of the cache, the \
            replacement shaders and engine-switches.txt beside this program. A package carries it in native/build.json")]
        #[arg(long, conflicts_with_all = ["diff", "require_equal"])]
        print: bool,
        #[arg(help = "With --print, the digest of this very engine and these files, also when most of the programs \
            another version prepared are kept (shader-generation.txt)")]
        #[arg(long, requires = "print")]
        exact: bool,
        #[arg(help = "With --print, one line for the cards of each maker instead (nvidia, amd, intel): what serves one \
            maker's cards alone counts in its line only. A package carries them in native/build.json too")]
        #[arg(long, requires = "print")]
        by_maker: bool,
        #[arg(help = "A folder of earlier tables to compare with")]
        #[arg(long)]
        diff: Option<PathBuf>,
        #[arg(help = "Fail when the tables differ from the --diff ones")]
        #[arg(long, requires = "diff")]
        require_equal: bool,
    },
    #[command(subcommand)]
    #[command(about = "Release tools: a version that changes a few shaders keeps the programs its players prepared with \
        the version before, and has only those few made again")]
    ShaderGeneration(tools::shader_generation::Asked),
    #[command(about = "Load a title's executable and bind its imports; run it with --execute")]
    Run {
        #[command(flatten)]
        launch: Launch,
        #[arg(help = "Start the title for real; without it, the command ends once imports are bound")]
        #[arg(long)]
        execute: bool,
        #[arg(help = "What follows `--` goes to the title as its arguments")]
        #[arg(last = true)]
        title_args: Vec<String>,
    },
    #[command(about = "Start a title by hand; the launcher calls `run <image> --execute`")]
    Play {
        #[command(flatten)]
        launch: Launch,
        #[arg(help = "Taken and ignored, for launch scripts written for the run command too")]
        #[arg(long, hide = true)]
        execute: bool,
        #[arg(long)]
        experimental_render: bool,
        #[arg(help = "The title's own arguments")]
        title_args: Vec<String>,
    },
    #[command(about = "The launcher's prepare pass, before a first game: the title runs hidden through its \
        first-launch screens and its load, with scripted keys and a throwaway profile, so that it creates its \
        pipelines and the cache keeps their records and shader containers for the precompile. Exit codes: as a \
        run's, and 7 when the cap came before the world batch, 8 when the records could not be saved")]
    Prepare {
        #[command(flatten)]
        launch: Launch,
        #[arg(help = "The route: the keys that take the title to its world, and what each waits for (a step a \
            line: `<key> [<hold s> [<after s>]]`, `wait <s>`, `until <signal> [max <s>]`)")]
        #[arg(long, value_name = "FILE")]
        route: Option<PathBuf>,
        #[arg(help = "A pipeline key manifest of the console: the pass ends once 99.9 % of its records are \
            created")]
        #[arg(long, value_name = "FILE")]
        manifest: Option<PathBuf>,
        #[arg(help = "`record-only`: the pipelines recorded, none made but compute ones at their first dispatch; \
            `normal`: made as a normal start makes them")]
        #[arg(long, value_enum, default_value_t = prepare::Mode::RecordOnly)]
        mode: prepare::Mode,
        #[arg(help = "`world`: the pass ends once the world batch's creations go quiet; `menu`: once the title's \
            first batch is created (none new for 1 s once 60,600 are, for 10 s under that), with no key \
            pressed (no route)")]
        #[arg(long, value_enum, default_value_t = prepare::Stop::World)]
        stop: prepare::Stop,
        #[arg(help = "The pass ends when its standard input does (the launcher closes it, or ends): the run of \
            the title saves what it has and ends")]
        #[arg(long)]
        follow_stdin: bool,
        #[arg(help = "What follows `--` goes to the title as its arguments")]
        #[arg(last = true)]
        title_args: Vec<String>,
    },
    #[command(about = "Print and check the folders set by the environment (`COROQ_GAME_DIR`, \
        `COROQ_CACHE_DIR`, `COROQ_DATA_DIR`)")]
    Config,
    #[command(about = "Build ahead of play the pipelines the cache has recorded for one console, and those of \
        the pipeline key manifest shipped for it")]
    Precompile {
        #[arg(help = "The cache folder (by default, the one a run would use)")]
        #[arg(long)]
        cache: Option<PathBuf>,
        #[arg(help = "Print how many pipelines have no compiled blob in the cache yet")]
        #[arg(long)]
        check: bool,
        #[arg(help = "Which console's pipelines to build (each console keeps its own folder)")]
        #[arg(long, value_enum, default_value_t = Console::SeriesX)]
        console: Console,
        #[arg(help = "The console's pipeline key manifest (`pipelines-<console>.cqm`; by default \
            `COROQ_PIPELINE_MANIFEST`, else the packaged one). With --check, a second line: \
            `precompile-manifest <records> <buildable> <waiting>`")]
        #[arg(long)]
        manifest: Option<PathBuf>,
        #[arg(help = "The most threads that make pipelines (by default `COROQ_PRECOMPILE_THREADS`, else every \
            worker the PC allows): the driver compiles on the calling thread, so this caps its load")]
        #[arg(long)]
        threads: Option<usize>,
        #[arg(help = "Run in the background (below-normal priority and Windows' background mode: low I/O and \
            memory priority), so the PC stays usable while it works (also `COROQ_PRECOMPILE_BACKGROUND=1`)")]
        #[arg(long)]
        background: bool,
    },
    #[command(about = "Make the pipeline key manifest of one console from pipeline caches: the union of their \
        records, each kept once, with the title's build (a development tool; it reads the caches only)")]
    PipelinesManifest {
        #[arg(help = "Which console's pipelines")]
        #[arg(long, value_enum)]
        console: Console,
        #[arg(help = "The manifest to write (`pipelines-<console>.cqm`), outside the repository")]
        #[arg(long)]
        out: PathBuf,
        #[arg(help = "The title's executable: the build is its package's version (`MicrosoftGame.config` beside \
            it) and its CodeView GUID and age")]
        #[arg(long)]
        title: Option<PathBuf>,
        #[arg(help = "The manifest this one follows (the version shipped before): what is new against it and \
            what it lost are said, nothing more")]
        #[arg(long)]
        against: Option<PathBuf>,
        #[arg(help = "The players' sent deltas (the service's export): manifests (`.cqm`) or folders of them, \
            taken as sources too. Their records, held by none of the cache folders, are the `shared` count of \
            `pipelines-<console>.json`, written beside `--out`")]
        #[arg(long)]
        shared: Vec<PathBuf>,
        #[arg(help = "Pipelines folders, folders holding caches (`<dir>/pipelines/<console>`, \
            `<dir>/*/pipelines/<console>`, `<dir>/*/<console>/pipelines/<console>`), or manifests (`.cqm`: an \
            earlier one, the PCs' deltas), in the order their records are taken. The other console's folders \
            found there give their drawn, quad mask and slow keys too")]
        #[arg(required = true)]
        sources: Vec<PathBuf>,
    },
    #[command(about = "The collection's delta of this PC, for the launcher (with the player's consent): the \
        pipelines this cache's runs met that the shipped manifest and the deltas sent before do not say, as a \
        manifest (shader hashes and D3D12 values only, audited). Prints `pipelines-delta <records> <marks>`; \
        writes `--out` only when there is something (and `pipelines-delta 0 0 <why>` when there is nothing)")]
    PipelinesDelta {
        #[arg(help = "Which console's pipelines")]
        #[arg(long, value_enum, default_value_t = Console::SeriesX)]
        console: Console,
        #[arg(help = "The cache folder (by default, the one a run would use)")]
        #[arg(long)]
        cache: Option<PathBuf>,
        #[arg(help = "The shipped manifest (by default `COROQ_PIPELINE_MANIFEST`, else the packaged one)")]
        #[arg(long)]
        manifest: Option<PathBuf>,
        #[arg(help = "A folder of the deltas sent before (`*.cqm`): what they say is not sent again")]
        #[arg(long)]
        sent: Option<PathBuf>,
        #[arg(help = "The card's family: nvidia, amd or intel (by default, the host adapter's)")]
        #[arg(long)]
        family: Option<String>,
        #[arg(help = "The delta to write, outside the repository")]
        #[arg(long)]
        out: PathBuf,
    },
    #[command(about = "Play again, without the title, the frames a run recorded (`COROQ_FRAME_RECORD=<folder>`): the \
        title's calls go through the layer once more, then each frame's times are told and its picture is \
        compared with the recording's (a development tool)")]
    FrameReplay(tools::frame_replay::Asked),
    #[command(about = "For the measurement harness: the library line of a run, from its words as given (each \
        switch counts in the pipeline cache's identity)")]
    LibraryLine {
        #[arg(help = "The run's switches as the harness exports them, one `NAME=value` word each")]
        line: Vec<String>,
    },
}

#[derive(clap::Args)]
struct Launch {
    exe: PathBuf,
    #[arg(help = "What happens when the title calls an import Indica does not implement")]
    #[arg(long, value_enum, default_value_t = Unimplemented::Trap)]
    unimplemented: Unimplemented,
    #[arg(help = "Leave nothing to Windows: every import must have Indica's own implementation")]
    #[arg(long)]
    strict: bool,
    #[arg(help = "Which console the title believes it runs on (device type, memory). By default, the one picked \
        in the menu for the next launch, or Series X")]
    #[arg(long, value_enum)]
    console: Option<Console>,
    #[arg(help = "Replaces, in MB, the memory budget the title sets itself for streamed data (texture levels, \
        geometry) on the console it sees, for a card with less memory than that console. It can only lower the \
        budget; the title then drops levels to stay within it")]
    #[arg(long, value_name = "MB")]
    stream_budget: Option<u64>,
    #[arg(help = "The share of the card's memory Indica allows itself, in MB, used instead of what the system \
        reports when it is lower: for a card shared with other programs, or to behave like a smaller card")]
    #[arg(long, value_name = "MB")]
    card_budget: Option<u64>,
}

impl Launch {
    fn start(self, execute: bool, title_args: &[String]) -> Result<()> {
        run::run(&self.exe, self.unimplemented, self.strict, execute, self.console,
                 self.stream_budget, self.card_budget, title_args)
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Unimplemented {
    Trap,
    Zero,
}

#[derive(Clone, Copy, ValueEnum)]
enum Console {
    SeriesX,
    SeriesS,
}

impl Console {
    fn pipeline_subdir(self) -> &'static str {
        match self {
            Self::SeriesX => "pipelines/series-x",
            Self::SeriesS => "pipelines/series-s",
        }
    }
}

impl From<Console> for coroq_hle::modules::graphics::d3d12x::manifest::Console {
    fn from(console: Console) -> Self {
        match console { Console::SeriesX => Self::SeriesX, Console::SeriesS => Self::SeriesS }
    }
}

impl From<Console> for coroq_hle::device::console::Console {
    fn from(console: Console) -> Self {
        match console { Console::SeriesX => Self::SeriesX, Console::SeriesS => Self::SeriesS }
    }
}

impl Command {
    fn text_code(&self) -> (&'static str, &'static str) {
        match self {
            Command::Play { .. } | Command::Run { .. } => (
                "start.failed",
                "Read engine.log for the cause, then start the game again from the launcher.",
            ),
            Command::Prepare { .. } => ("prepare.failed", "Prepare the shaders again from the launcher."),
            Command::Precompile { .. } | Command::PipelinesManifest { .. } | Command::PipelinesDelta { .. } => (
                "prepare.pipeline-failed",
                "Prepare the shaders again; engine-precompile.log lists the pipelines that failed.",
            ),
            _ => ("failed.command", "Check the command and its options with coroq-engine --help."),
        }
    }

    fn runs_title(&self) -> bool {
        matches!(self, Command::Play { .. } | Command::Run { execute: true, .. })
            || (matches!(self, Command::Prepare { .. }) && prepare::is_child())
    }

    fn makes_shaders(&self) -> bool {
        self.runs_title() || matches!(self, Command::Prepare { .. } | Command::Precompile { .. })
    }
}

struct LogFlushGuard;

impl Drop for LogFlushGuard {
    fn drop(&mut self) {
        coroq_base::logging::flush();
    }
}

fn main() -> ExitCode {
    #[cfg(feature = "overlay-shot")]
    if std::env::args_os().nth(1).is_some_and(|s| s == "overlay-shot") {
        return tools::overlay_shot::main();
    }
    let _log_flush = LogFlushGuard;
    coroq_hle::modules::system::lifecycle::shutdown::guard_profile_at_exit();
    if std::env::args_os().nth(1).is_some_and(|s| s == "--watch-shutdown") {
        return match coroq_hle::modules::system::lifecycle::shutdown::watch_parent() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                problem("start.failed", &format!("the shutdown watcher stopped: {e}"), "Start the game again from the launcher.", 1);
                ExitCode::from(1)
            }
        };
    }
    if std::env::args_os().nth(1).is_some_and(|s| s == "--try-other-screen") {
        let words = std::env::args_os().skip(2).map(|word| word.to_string_lossy().into_owned());
        return if coroq_hle::plays_on_the_other_screen(words) { ExitCode::SUCCESS } else { ExitCode::from(3) };
    }
    if std::env::args_os().nth(1).is_some_and(|s| s == "--signal-quit") {
        let pid = std::env::args_os().nth(2).and_then(|s| s.to_str()?.trim().parse::<u32>().ok());
        let Some(pid) = pid else {
            problem("usage.bad-argument", "--signal-quit takes the engine's process number", USAGE_FIX, 1);
            return ExitCode::from(1);
        };
        return match coroq_hle::modules::system::lifecycle::shutdown::signal(pid) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::from(2),
            Err(e) => {
                problem("failed.command", &format!("the engine could not be asked to quit: {e}"), SIGNAL_FIX, 1);
                ExitCode::from(1)
            }
        };
    }
    if std::env::args_os().nth(1).is_some_and(|s| s == "--signal-skip-shaders") {
        let pid = std::env::args_os().nth(2).and_then(|s| s.to_str()?.trim().parse::<u32>().ok());
        let Some(pid) = pid else {
            problem("usage.bad-argument", "--signal-skip-shaders takes the engine's process number", USAGE_FIX, 1);
            return ExitCode::from(1);
        };
        return match coroq_hle::skip_shaders::signal(pid) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::from(2),
            Err(e) => {
                problem("failed.command", &format!("the engine could not be asked to skip the shaders: {e}"), SIGNAL_FIX, 1);
                ExitCode::from(1)
            }
        };
    }
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if e.use_stderr() => {
            problem("usage.bad-argument", &coroq_base::problem::usage(&e.render().to_string()), USAGE_FIX, 1);
            return ExitCode::from(1);
        }
        Err(e) => {
            let _ = e.print();
            return ExitCode::SUCCESS;
        }
    };
    if let Some(said) = coroq_base::profile_dir::refused() {
        use coroq_base::profile_dir::{CODE, FIX, SAID};
        coroq_base::problem::Problem { code: CODE, said: SAID, place: Some(&said), fix: FIX, exit: 1 }.say();
        return ExitCode::from(1);
    }
    if let Command::FrameReplay(asked) = &cli.command
        && let Err(e) = asked.surround()
    {
        problem("failed.command", &format!("{e:#}"), "Check the recording's folder, then try again.", 1);
        return ExitCode::from(1);
    }
    let session = cli.command.runs_title();
    let preparing = matches!(cli.command, Command::Prepare { .. });
    let mut simulated = Ok(());
    if matches!(cli.command, Command::Precompile { check: true, .. }) {
        precompile::note_variables();
    }
    if cli.command.makes_shaders() {
        coroq_hle::settings::export_switches();
        simulated = cpu_as::pose();
        few_cores::choose();
    }
    if session {
        start_session(preparing);
    } else if preparing {
        prepare::start_log();
    } else if matches!(cli.command, Command::Precompile { check: false, .. }) {
        precompile::start_log();
    } else {
        coroq_base::logging::init();
    }
    if !session && matches!(cli.command, Command::Prepare { .. } | Command::Precompile { .. }) {
        aslr::report();
    }
    if !session && matches!(cli.command, Command::Precompile { check: false, .. } | Command::FrameReplay(_)) {
        coroq_hle::memory::census::begin(Some(std::process::id()));
    }
    coroq_hle::settings::report_switches();
    if matches!(cli.command, Command::Precompile { .. }) {
        coroq_hle::settings::ray_tracing_ahead();
    }
    if let Err(why) = simulated {
        tracing::error!("{why}");
        problem("usage.bad-argument", &why, CPU_AS_FIX, 1);
        return ExitCode::from(1);
    }
    cpu_as::report();
    few_cores::report();
    coroq_hle::platform::ram::report();
    coroq_telemetry::thread_name("coroq-main");
    coroq_telemetry::wait_for_profiler();
    let (code, fix) = cli.command.text_code();
    match command(cli.command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            problem(code, &format!("{e:#}"), fix, 1);
            if session {
                let cause = coroq_loader::report::Cause::StartUp;
                exit_origin::record(exit_origin::Event::CommandError(cause.exit_code()));
                tracing::error!("start-up: {e:#} [{code}]");
                coroq_loader::report::stop(
                    cause,
                    0,
                    &format!("The engine could not start: {e:#}"),
                    &format!("start-up error: {e:?}"),
                );
            }
            ExitCode::from(1)
        }
    }
}

fn start_session(prepare: bool) {
    let log = if prepare { coroq_base::logging::init_prepare(false) } else { coroq_base::logging::init_session() };
    coroq_hle::modules::system::xmem::hold_low_memory_before_device();
    aslr::report();
    if !prepare {
        exit_origin::start();
        coroq_hle::memory::commit::page_file_for_session();
    }
    coroq_hle::diag::start_memory::start();
    coroq_hle::memory::census::begin(None);
    coroq_hle::settings::watch_driver_cache(if prepare { prepare::player_capabilities() } else { None }, false);
    let engine = format!("Indica {} {}", coroq_base::DISPLAY_VERSION, env!("COROQ_COMMIT"));
    match &log {
        Ok(path) => tracing::info!("session: {engine}, log {}", path.display()),
        Err(e) => tracing::warn!("session: {engine}; no session log ({e}): the run logs to stderr alone and writes no crash report"),
    }
    coroq_loader::report::set_engine(engine);
    coroq_loader::report::install();
}

fn command(command: Command) -> Result<()> {
    match command {
        Command::Inspect {
            file,
            imports,
            exports,
        } => tools::inspect::run(&file, imports, exports),
        Command::Census {
            paths,
            strict,
            missing,
        } => tools::census::run(paths, strict, missing),
        Command::LibExports { lib, list } => tools::inspect::lib_exports(&lib, list),
        Command::ShaderInfo {
            paths,
            verbose,
            disasm,
        } => tools::shader::run(paths, verbose || disasm, disasm),
        Command::Translate {
            paths,
            digests,
            profile,
            covered,
            reversed,
            validate,
            pipelines,
            list,
            exact,
            jobs,
        } => {
            if let (Some(out), Some(profile)) = (digests, profile) {
                let jobs = jobs.unwrap_or_else(tools::translate::every_core);
                let plan = tools::translate::digests::Plan { validate, covered, reversed, as_before: false, share: None, jobs };
                return tools::translate::digests::run(paths, &out, &profile, None, plan);
            }
            if let Some(n) = std::env::var("COROQ_VIEW_LIMIT").ok().and_then(|v| v.parse().ok()) {
                coroq_hle::translate_as_host(n);
            }
            tools::translate::run(paths, validate, pipelines, list, exact, jobs)
        }
        Command::ShaderManifest { paths, out, scratch, check, jobs, worker } => {
            if let Some(profile) = worker {
                anyhow::ensure!(check, "a worker requires --check");
                return tools::shader_manifest::check_profile(&paths, &profile, jobs.unwrap_or(2), &out);
            }
            tools::shader_manifest::run(paths, &out, scratch, check, jobs)
        }
        Command::ShaderKey { print: true, exact, by_maker: true, .. } => {
            use coroq_hle::modules::graphics::d3d12x::offline;
            for (maker, key) in offline::keys_by_maker(exact).map_err(anyhow::Error::msg)? {
                println!("{maker} {key}");
            }
            Ok(())
        }
        Command::ShaderKey { print: true, exact, .. } => {
            use coroq_hle::modules::graphics::d3d12x::offline;
            let key = if exact { offline::exact_key() } else { offline::build_key() };
            println!("{}", key.map_err(anyhow::Error::msg)?);
            Ok(())
        }
        Command::ShaderKey { diff, require_equal, .. } => tools::shader_manifest::key(diff, require_equal),
        Command::ShaderGeneration(asked) => tools::shader_generation::run(asked),
        Command::Run { launch, execute, title_args } => {
            let title_args = if execute { intro::title_args(intro::Command::Run, title_args) } else { title_args };
            launch.start(execute, &title_args)
        }
        Command::Play { launch, experimental_render, title_args, .. } => {
            if experimental_render {
                tracing::info!("launcher: --experimental-render has no separate renderer preset in this engine");
            }
            launch.start(true, &intro::title_args(intro::Command::Play, title_args))
        }
        Command::Prepare { launch, route, manifest, mode, stop, follow_stdin, title_args } => {
            let background_requested = precompile::lower(None, false);
            let args = prepare::Args { route, manifest, mode, stop, follow_stdin };
            if prepare::is_child() {
                power::record(Phase::Prepare {
                    background_requested,
                });
                prepare::child(args, || launch.start(true, &title_args))
            } else {
                coroq_hle::modules::system::lifecycle::stay_awake_to_prepare();
                prepare::run(&args)
            }
        }
        Command::Config => show_config(),
        Command::Precompile { cache, check, console, manifest, threads, background } => {
            let background_requested = precompile::lower(threads, background);
            if !check {
                precompile::behind_the_others();
                let quiet = precompile::quiet::start(background_requested);
                power::record(Phase::Precompile {
                    background_requested: background_requested || quiet,
                });
            }
            precompile::run(cache, check, console, manifest)
        }
        Command::PipelinesManifest { console, out, title, against, shared, sources } => {
            tools::manifest::run(console.into(), &out, title.as_deref(), against.as_deref(), &shared, &sources)
        }
        Command::PipelinesDelta { console, cache, manifest, sent, family, out } => tools::manifest::delta(
            console,
            cache,
            manifest.as_deref(),
            sent.as_deref(),
            family.as_deref(),
            &out,
        ),
        Command::FrameReplay(asked) => tools::frame_replay::run(&asked),
        Command::LibraryLine { line } => {
            println!("{}", line.join(" "));
            Ok(())
        }
    }
}

const USAGE_FIX: &str = "Run coroq-engine --help for the commands and their options.";

const SIGNAL_FIX: &str = "Check that the engine still runs with that process number, then try again.";

const CPU_AS_FIX: &str = "Give COROQ_CPU_AS a processor no larger than this PC's, 4c8t for one, or remove it.";

fn problem(code: &str, said: &str, fix: &str, exit: u32) {
    coroq_base::problem::Problem { code, said, place: None, fix, exit }.say();
}

fn show_config() -> Result<()> {
    let cfg = coroq_base::Config::load()?;
    let game = match &cfg.game_dir {
        Some(p) if p.exists() => format!("{}", p.display()),
        Some(p) => format!("{}  (does not exist)", p.display()),
        None => "(not set)".to_owned(),
    };
    println!("game_dir    : {game}");
    println!("cache_dir   : {}", cfg.cache_dir.display());
    println!("data_dir    : {}", cfg.data_dir.display());
    for p in cfg.game_dir.iter().chain([&cfg.cache_dir, &cfg.data_dir]) {
        if let Err(e) = coroq_base::ensure_outside_repo(p) {
            println!("POLICY VIOLATION: {e}");
        }
    }
    Ok(())
}

pub(crate) fn default_paths(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    if !paths.is_empty() {
        return Ok(paths);
    }
    let game = coroq_base::Config::load()?.game_dir;
    anyhow::ensure!(game.is_some(), "no paths given and COROQ_GAME_DIR is not set");
    Ok(game.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_key_is_asked_alone_or_the_tables_are_compared() {
        let asked = |rest: &[&str]| Cli::try_parse_from([&["coroq-engine", "shader-key"], rest].concat()).map(|cli| cli.command);
        assert!(matches!(
            asked(&["--print"]),
            Ok(Command::ShaderKey { print: true, exact: false, by_maker: false, diff: None, require_equal: false })
        ));
        assert!(matches!(asked(&["--print", "--exact"]), Ok(Command::ShaderKey { print: true, exact: true, .. })));
        assert!(matches!(asked(&["--print", "--by-maker"]), Ok(Command::ShaderKey { print: true, by_maker: true, .. })));
        assert!(asked(&["--by-maker"]).is_err());
        assert!(asked(&["--exact"]).is_err());
        assert!(matches!(asked(&[]), Ok(Command::ShaderKey { print: false, diff: None, require_equal: false, .. })));
        assert!(matches!(
            asked(&["--diff", "tables", "--require-equal"]),
            Ok(Command::ShaderKey { print: false, diff: Some(_), require_equal: true, .. })
        ));
        assert!(asked(&["--print", "--diff", "tables"]).is_err());
    }

    #[test]
    fn the_game_its_preparation_the_check_and_the_workers_choose_the_form_of_the_shaders() {
        let makes = |line: &str| {
            let words = std::iter::once("coroq-engine").chain(line.split(' '));
            Cli::try_parse_from(words).unwrap_or_else(|e| panic!("{line}: {e}")).command.makes_shaders()
        };
        for line in [
            "play --console series-x -- game.exe",
            "run --execute game.exe",
            "prepare --console series-s game.exe",
            "precompile --console series-s --manifest list.cqm",
            "precompile --check --console series-x --manifest list.cqm",
            "precompile --console series-x --manifest list.cqm --threads 4",
        ] {
            assert!(makes(line), "{line}");
        }
        assert!(!makes("shader-key"));
    }
}
