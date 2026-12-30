// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(windows)]
mod adapters;
mod completion;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod engine_process;
#[cfg(windows)]
mod gpu;
mod image;
mod mcp;
#[cfg(windows)]
mod native;
mod package;
#[cfg(windows)]
mod preload;
mod problem;
mod profile_dir;
#[cfg(windows)]
mod preload_process;

use anyhow::{Context, Result};
use clap::{ArgAction, CommandFactory, FromArgMatches, Parser, Subcommand};
use problem::coded;
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
};

#[derive(Parser)]
#[command(
    name = "coroq-cli",
    version = concat!(env!("CARGO_PKG_VERSION"), " ? ", env!("COROQ_CHANNEL")),
    about = concat!(
        "Indica ",
        env!("CARGO_PKG_VERSION"),
        " · ",
        env!("COROQ_CHANNEL"),
        "\nConsole compatibility runtime for Windows.\nRuns a game you own, from your own files."
    ),
    override_usage = "coroq-cli <command> [options]",
    after_help = "The engine has its own commands: coroq-engine --help\nAn error names its code: coroq-cli explain <code> says what it means and how to repair it.",
    help_template = "{about}\n\n{usage-heading} {usage}\n\n{all-args}{after-help}",
    disable_help_flag = true,
    disable_version_flag = true,
    disable_help_subcommand = true,
    styles = problem::styles()
)]
struct Args {
    #[command(subcommand)]
    command: Action,
    #[arg(long, global = true, value_name = "auto|always|never", value_parser = ["auto", "always", "never"], hide_possible_values = true)]
    #[arg(help = "Colour in the output. NO_COLOR wins.")]
    color: Option<String>,
    #[arg(short = 'h', long, action = ArgAction::Help, help = "Show this help.")]
    help: Option<bool>,
    #[arg(short = 'V', long, action = ArgAction::Version, help = "Show the version and the channel.")]
    version: Option<bool>,
}

#[derive(Subcommand)]
enum Action {
    #[command(about = "Read a game's executable and say what it needs to start.")]
    Inspect {
        image: PathBuf,
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Run the game's start-up code in the reference processor and stop before the first frame.")]
    Boot(BootOptions),
    #[command(about = "Run the game with the engine, or open the reference debugger.")]
    Play {
        #[command(flatten)]
        options: BootOptions,
        #[arg(help = "Use the instrumented reference CPU even when the native backend is installed")]
        #[arg(long)]
        reference: bool,
    },
    #[command(about = "Say what this PC's graphics cards can do: Direct3D 12 rendering and readback on each.")]
    Gpu {
        #[arg(help = "DXGI adapter index. By default all hardware adapters are tested")]
        #[arg(long)]
        adapter: Option<u32>,
    },
    #[command(about = "List the library's games, for scripts and agents (coroq-cli list --help, in English or \
        French).")]
    #[command(disable_help_flag = true)]
    List {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Prepare a game's shaders: essential or complete (coroq-cli prepare --help).")]
    #[command(disable_help_flag = true)]
    Prepare {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Start a game from the library and wait for its end (coroq-cli launch --help).")]
    #[command(disable_help_flag = true)]
    Launch {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Prepare every shader of a game, as the launcher does (coroq-cli warmup --help).")]
    #[command(disable_help_flag = true)]
    Warmup {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Run the built-in benchmark, or a sweep of one setting's values (coroq-cli bench --help).")]
    #[command(disable_help_flag = true)]
    Bench {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Show the settings and their values, the launcher's and the in-game menu's (coroq-cli \
        settings --help).")]
    #[command(disable_help_flag = true)]
    Settings {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Describe this PC as the engine needs it: cards, processor, memory, Windows, displays, \
        power (coroq-cli config --help).")]
    #[command(disable_help_flag = true)]
    Config {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Say what runs now and the shaders' state; --wait-prep waits while they are being \
        prepared (coroq-cli status --help).")]
    #[command(disable_help_flag = true)]
    Status {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Print the keys of every JSON line, the exit and error codes and the reasons (coroq-cli \
        schema --json).")]
    #[command(disable_help_flag = true)]
    Schema {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Manage the agents' profiles of settings: list, show, save, delete (coroq-cli profile \
        --help).")]
    #[command(disable_help_flag = true)]
    Profile {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Read the benchmarks' results: list, show, compare, frames (coroq-cli results --help).")]
    #[command(disable_help_flag = true)]
    Results {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Read the measured sessions: list, show (coroq-cli sessions --help).")]
    #[command(disable_help_flag = true)]
    Sessions {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Read a run's captures: list, get, pair (coroq-cli shots --help).")]
    #[command(disable_help_flag = true)]
    Shots {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Stop the AI agent's job under way (coroq-cli stop --help).")]
    #[command(disable_help_flag = true)]
    Stop {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Read the game that runs now, live: frame rate, frame times, memory (coroq-cli live --help).")]
    #[command(disable_help_flag = true)]
    Live {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "End the game that runs now (coroq-cli stop-game --help).")]
    #[command(disable_help_flag = true)]
    StopGame {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Say the settings recommended for a game on this PC, or apply them (coroq-cli recommend --help).")]
    #[command(disable_help_flag = true)]
    Recommend {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Estimate the graphics memory a game takes with its settings (coroq-cli vram --help).")]
    #[command(disable_help_flag = true)]
    Vram {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Check this PC as the engine needs it, with the fix of each problem (coroq-cli doctor --help).")]
    #[command(disable_help_flag = true)]
    Doctor {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Read the crash reports: list, show (coroq-cli crash --help).")]
    #[command(disable_help_flag = true)]
    Crash {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Print the last lines of the launcher's or the engine's log (coroq-cli logs --help).")]
    #[command(disable_help_flag = true)]
    Logs {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Keep a game's saves safe: list, snapshot, restore (coroq-cli saves --help).")]
    #[command(disable_help_flag = true)]
    Saves {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Manage the mods: list, check, add, enable, disable, status (coroq-cli mods --help).")]
    #[command(disable_help_flag = true)]
    Mods {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Read or clear the shader caches: status, clear (coroq-cli shaders --help).")]
    #[command(disable_help_flag = true)]
    Shaders {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Export or import the controls' bindings (coroq-cli controls --help).")]
    #[command(disable_help_flag = true)]
    Controls {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Print the versions of Indica and of its engine (coroq-cli version --help).")]
    #[command(disable_help_flag = true)]
    Version {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Open an Indica folder in Explorer: data, logs, captures, saves or shaders (coroq-cli open --help).")]
    #[command(disable_help_flag = true)]
    Open {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "No longer available: results stay on this PC.")]
    #[command(disable_help_flag = true)]
    Send {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Start the local MCP server for AI agents, on the standard input and output only (docs/mcp.md).")]
    Mcp {
        #[arg(help = "Print the configuration to copy into a client instead: claude-desktop, claude-code, cursor, \
            vscode, windsurf, codex, gemini, lmstudio, opencode, zed, continue or generic.")]
        #[arg(long, value_name = "CLIENT", group = "act")]
        print_config: Option<String>,
        #[arg(help = "Add Indica to the client's own configuration, after a backup of it: claude-desktop, claude-code, \
            cursor, vscode, windsurf, codex, gemini, lmstudio or opencode.")]
        #[arg(long, value_name = "CLIENT", group = "act")]
        install: Option<String>,
        #[arg(help = "Remove Indica from the client's configuration, after a backup of it.")]
        #[arg(long, value_name = "CLIENT", group = "act")]
        uninstall: Option<String>,
        #[arg(help = "List the clients: which are on this PC, and which hold Indica.")]
        #[arg(long, group = "act")]
        clients: bool,
        #[arg(help = "Write without a question (--install, --uninstall).")]
        #[arg(long)]
        yes: bool,
        #[arg(help = "One JSON line a client, then the result (--install, --uninstall, --clients).")]
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Explain an error code and how to repair it.")]
    Explain {
        #[arg(help = "The code, as an error names it: start.engine-missing. Without one, the list of codes.")]
        code: Option<String>,
        #[arg(long, help = "The code's entry, or the whole list, as JSON.")]
        json: bool,
    },
    #[command(about = "Show the help of coroq-cli or of one of its commands: coroq-cli help bench --lang fr.")]
    #[command(disable_help_flag = true)]
    Help {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    #[command(about = "Print a tab-completion script for PowerShell, bash or zsh; its first line says how to install it.")]
    Completion {
        #[arg(value_name = "SHELL", value_parser = ["powershell", "bash", "zsh"])]
        shell: String,
    },
}

const LAUNCHER_COMMANDS: &[&str] = &[
    "list", "prepare", "warmup", "launch", "bench", "settings", "config", "status", "schema", "profile", "results", "sessions",
    "shots", "stop", "send", "changelog", "live", "stop-game", "recommend", "vram", "doctor", "crash", "logs", "saves", "mods",
    "shaders", "controls", "version", "open",
];

fn command_line(changelog: bool) -> clap::Command {
    let cli = Args::command();
    if !changelog {
        return cli;
    }
    cli.subcommand(
        clap::Command::new("changelog")
            .about("Read the cached release notes of the installed version, or of the one given.")
            .disable_help_flag(true)
            .arg(clap::Arg::new("args").num_args(0..).trailing_var_arg(true).allow_hyphen_values(true)),
    )
}

fn launcher(command: &str, args: &[String]) -> Result<ExitCode> {
    debug_assert!(LAUNCHER_COMMANDS.contains(&command));
    let launcher = std::env::current_exe()?.with_file_name("coroq-desktop.exe");
    if !launcher.is_file() {
        return Err(coded(
            "start.launcher-missing",
            Some(launcher.display().to_string()),
            anyhow::anyhow!("the launcher is missing"),
        ));
    }
    let reads_input = args.iter().any(|a| a == "-");
    let colour = match problem::chosen() {
        problem::Colour::Always if !args.iter().any(|a| a == "--color") => Some("always"),
        problem::Colour::Never if !args.iter().any(|a| a == "--color") => Some("never"),
        _ => None,
    };
    let status = Command::new(&launcher)
        .arg("--cli")
        .arg(command)
        .args(colour.map(|c| ["--color", c]).into_iter().flatten())
        .args(args)
        .stdin(if reads_input { Stdio::inherit() } else { Stdio::null() })
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("starting {}", launcher.display()))?;
    Ok(ExitCode::from(status.code().map_or(1, |c| u8::try_from(c).unwrap_or(1))))
}

#[derive(clap::Args)]
struct BootOptions {
    image: PathBuf,
    #[arg(help = "Override the interpreter included in the portable package")]
    #[arg(long)]
    python: Option<PathBuf>,
    #[arg(help = "Virtual console profile exposed to the guest")]
    #[arg(long, value_parser = ["series-x", "series-s"], default_value = "series-x")]
    console: String,
    #[arg(help = "Replay a raw x64 GetLogicalProcessorInformation capture")]
    #[arg(long, conflicts_with = "host_topology")]
    processor_info: Option<PathBuf>,
    #[arg(help = "Use the Windows host topology for a diagnostic comparison")]
    #[arg(long)]
    host_topology: bool,
}

fn game_image<T>(selection: &std::path::Path, read: fn(&std::path::Path) -> Result<T>) -> Result<(PathBuf, T)> {
    let missing = |e: anyhow::Error| coded("start.game-not-found", Some(selection.display().to_string()), e);
    let image = package::image_path(selection).map_err(missing)?;
    let plan = read(&image).map_err(missing)?;
    Ok((image, plan))
}

impl BootOptions {
    fn run(self, windowed: bool) -> Result<ExitCode> {
        let (image, plan) = game_image(&self.image, image::inspect)?;
        let program = std::env::current_exe()?;
        let bundled_python = program.with_file_name("runtime").join("python.exe");
        let python = self.python.unwrap_or_else(|| {
            if bundled_python.is_file() {
                bundled_python
            } else {
                PathBuf::from("python")
            }
        });
        let mut command = Command::new(&python);
        command
            .env(
                "COROQ_SIMD_LIB",
                program.with_file_name(format!(
                    "{}coroq_simd{}",
                    std::env::consts::DLL_PREFIX,
                    std::env::consts::DLL_SUFFIX
                )),
            )
            .args(["-I", "-X", "utf8", "-m", "coroq_reference"])
            .arg(&image)
            .arg(self.console)
            .stdin(Stdio::piped());
        if self.image.is_dir() {
            command.arg("--package-root").arg(&self.image);
        }
        if let Some(path) = self.processor_info {
            command.arg("--processor-info").arg(path);
        }
        if self.host_topology {
            command.arg("--host-topology");
        }
        if windowed {
            #[cfg(windows)]
            {
                command.env("COROQ_LIVE_LOG", "1");
                return desktop::run(command, &plan);
            }
            #[cfg(not(windows))]
            anyhow::bail!("the display and log windows require Windows");
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("starting {}", python.display()))?;
        let write = (|| -> Result<()> {
            let mut input = child.stdin.take().context("reference CPU stdin")?;
            serde_json::to_writer(&mut input, &plan)?;
            input.flush()?;
            Ok(())
        })();
        let status = child.wait()?;
        write?;
        match status.code() {
            Some(0) => Ok(ExitCode::SUCCESS),
            Some(2) => Ok(ExitCode::from(2)),
            _ => anyhow::bail!("reference CPU exited with {status}"),
        }
    }
}

fn help(cli: &mut clap::Command, args: &[String]) -> Result<ExitCode> {
    let Some(name) = args.first().filter(|w| !w.starts_with('-')) else {
        cli.print_help()?;
        return Ok(ExitCode::SUCCESS);
    };
    let known = cli.find_subcommand(name).is_some();
    if known && LAUNCHER_COMMANDS.contains(&name.as_str()) {
        let rest: Vec<String> = std::iter::once("--help".to_string()).chain(args[1..].iter().cloned()).collect();
        return launcher(name, &rest);
    }
    if known && completion::NATIVE.contains(&name.as_str()) {
        cli.build();
        if let Some(sub) = cli.find_subcommand_mut(name) {
            sub.print_help()?;
            return Ok(ExitCode::SUCCESS);
        }
    }
    problem::say("usage.unknown-command", &format!("no command is named {name}"), None, 2);
    Ok(ExitCode::from(2))
}

fn run(mut matches: clap::ArgMatches, cli: &mut clap::Command) -> Result<ExitCode> {
    if let Some(("changelog", notes)) = matches.subcommand() {
        let args: Vec<_> = notes.get_many::<String>("args").into_iter().flatten().cloned().collect();
        return launcher("changelog", &args);
    }
    match Args::from_arg_matches_mut(&mut matches)?.command {
        Action::Inspect { image, json } => {
            let plan = image::inspect(&image).map_err(|e| coded("start.game-not-found", Some(image.display().to_string()), e))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            } else {
                println!(
                    "PE32+ x64 | entry RVA {:#x} | {} sections | {} imports | {} TLS callbacks\nSHA-256 {}",
                    plan.entry,
                    plan.sections.len(),
                    plan.imports.len(),
                    plan.callbacks.len(),
                    plan.sha256
                );
            }
        }
        Action::Boot(options) => return options.run(false),
        Action::Play { options, reference } => {
            #[cfg(windows)]
            if !reference
                && options.python.is_none()
                && options.processor_info.is_none()
                && !options.host_topology
            {
                let folder = std::env::current_exe()?.with_file_name("native");
                if let Some(engine) = native::find_engine(&folder) {
                    let (image, ()) = game_image(&options.image, image::check)?;
                    return native::run(&engine, &image, &options.console);
                }
                let runtime = std::env::current_exe()?.with_file_name("runtime").join("python.exe");
                if !reference && options.python.is_none() && !runtime.is_file() {
                    let place = folder.join("coroq-engine.exe").display().to_string();
                    return options
                        .run(true)
                        .map_err(|e| coded("start.engine-missing", Some(place), e.context("the engine is missing")));
                }
            }
            #[cfg(not(windows))]
            let _ = reference;
            return options.run(true);
        }
        Action::List { args } => return launcher("list", &args),
        Action::Prepare { args } => return launcher("prepare", &args),
        Action::Launch { args } => return launcher("launch", &args),
        Action::Warmup { args } => return launcher("warmup", &args),
        Action::Bench { args } => return launcher("bench", &args),
        Action::Settings { args } => return launcher("settings", &args),
        Action::Config { args } => return launcher("config", &args),
        Action::Status { args } => return launcher("status", &args),
        Action::Schema { args } => return launcher("schema", &args),
        Action::Profile { args } => return launcher("profile", &args),
        Action::Results { args } => return launcher("results", &args),
        Action::Sessions { args } => return launcher("sessions", &args),
        Action::Shots { args } => return launcher("shots", &args),
        Action::Stop { args } => return launcher("stop", &args),
        Action::Send { args } => return launcher("send", &args),
        Action::Live { args } => return launcher("live", &args),
        Action::StopGame { args } => return launcher("stop-game", &args),
        Action::Recommend { args } => return launcher("recommend", &args),
        Action::Vram { args } => return launcher("vram", &args),
        Action::Doctor { args } => return launcher("doctor", &args),
        Action::Crash { args } => return launcher("crash", &args),
        Action::Logs { args } => return launcher("logs", &args),
        Action::Saves { args } => return launcher("saves", &args),
        Action::Mods { args } => return launcher("mods", &args),
        Action::Shaders { args } => return launcher("shaders", &args),
        Action::Controls { args } => return launcher("controls", &args),
        Action::Version { args } => return launcher("version", &args),
        Action::Open { args } => return launcher("open", &args),
        Action::Help { args } => return help(cli, &args),
        Action::Completion { shell } => {
            let changelog = cli.find_subcommand("changelog").is_some();
            print!("{}", completion::script(&shell, changelog).unwrap_or_default());
        }
        Action::Mcp { print_config, install, uninstall, clients, yes, json } => {
            if std::env::var("COROQ_MCP").as_deref() == Ok("0") {
                problem::say("refused.mcp-disabled", "the MCP server is turned off (COROQ_MCP=0)", None, 6);
                return Ok(ExitCode::from(6));
            }
            if clients {
                return Ok(ExitCode::from(mcp::clients::list(json)));
            }
            if let Some(id) = install.as_deref().or(uninstall.as_deref()) {
                return Ok(ExitCode::from(mcp::clients::change(id, uninstall.is_some(), yes, json)));
            }
            if (yes || json) && print_config.is_none() {
                problem::say("usage.bad-argument", "--yes and --json go with --install, --uninstall or --clients", None, 2);
                return Ok(ExitCode::from(2));
            }
            if let Some(kind) = print_config {
                match mcp::print_config(&kind) {
                    Ok(text) => println!("{text}"),
                    Err(e) => {
                        problem::say("usage.bad-argument", &e.to_string(), None, 2);
                        return Ok(ExitCode::from(2));
                    }
                }
                return Ok(ExitCode::SUCCESS);
            }
            mcp::serve()?;
        }
        Action::Explain { code, json } => match problem::explain(code.as_deref(), json) {
            Ok(text) => print!("{text}"),
            Err(e) => {
                problem::say("usage.unknown-code", &e, None, 2);
                return Ok(ExitCode::from(2));
            }
        },
        Action::Gpu { adapter } => {
            #[cfg(windows)]
            gpu::probe(adapter)?;
            #[cfg(not(windows))]
            {
                let _ = adapter;
                anyhow::bail!("D3D12 requires Windows");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let words: Vec<std::ffi::OsString> = std::env::args_os().collect();
    problem::choose(colour_said(&words));
    problem::answer_in_json(json_said(&words));
    let changelog = std::env::var("COROQ_CLI_CHANGELOG").as_deref() != Ok("0");
    let terminal = std::io::IsTerminal::is_terminal(&std::io::stdout());
    let mut cli = command_line(changelog).color(if problem::colour(terminal) { clap::ColorChoice::Always } else { clap::ColorChoice::Never });
    let matches = match cli.try_get_matches_from_mut(&words) {
        Ok(matches) => matches,
        Err(e) if e.use_stderr() => {
            let (code, said) = problem::usage(&e);
            problem::say(code, &said, None, 2);
            return ExitCode::from(2);
        }
        Err(e) => {
            let _ = e.print();
            return ExitCode::SUCCESS;
        }
    };
    if opens_the_profile(matches.subcommand_name())
        && let Some(said) = profile_dir::refused()
    {
        problem::say(profile_dir::CODE, profile_dir::SAID, Some(&said), 2);
        return ExitCode::from(2);
    }
    match run(matches, &mut cli) {
        Ok(status) => status,
        Err(e) => {
            problem::report(&e, 1);
            ExitCode::FAILURE
        }
    }
}

fn opens_the_profile(command: Option<&str>) -> bool {
    command.is_some_and(|name| !matches!(name, "inspect" | "gpu" | "explain" | "completion" | "help"))
}

fn json_said(words: &[std::ffi::OsString]) -> bool {
    words.iter().skip(1).any(|w| w == "--json") || words.windows(2).any(|w| w[0] == "--format" && w[1] == "json")
}

fn colour_said(words: &[std::ffi::OsString]) -> Option<&str> {
    let words: Vec<&str> = words.iter().skip(1).map_while(|w| w.to_str()).collect();
    let at = words.iter().position(|w| *w == "--color" || w.starts_with("--color="))?;
    match words[at].strip_prefix("--color=") {
        Some(value) => Some(value),
        None => words.get(at + 1).copied(),
    }
    .filter(|v| matches!(*v, "auto" | "always" | "never"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_that_is_no_full_path_stops_every_command_that_would_open_one() {
        for name in LAUNCHER_COMMANDS.iter().chain(&["boot", "play", "mcp"]) {
            assert!(opens_the_profile(Some(name)), "{name}");
        }
        assert!(!opens_the_profile(Some("explain")) && !opens_the_profile(None));
        assert_eq!(problem::registry()["codes"][profile_dir::CODE]["exit"]["coroq-cli"], 2);
        assert!(problem::text(profile_dir::CODE, profile_dir::SAID, Some("keys\\first"), 2, false, true).contains("  where  keys\\first\n"));
    }

    #[test]
    fn the_command_line_is_well_formed() {
        for changelog in [true, false] {
            let mut cli = command_line(changelog);
            cli.build();
            cli.clone().debug_assert();
            for sub in cli.get_subcommands() {
                let name = sub.get_name();
                assert!(LAUNCHER_COMMANDS.contains(&name) || completion::NATIVE.contains(&name), "{name}");
            }
            for name in LAUNCHER_COMMANDS.iter().chain(completion::NATIVE) {
                assert_eq!(cli.find_subcommand(name).is_some(), changelog || *name != "changelog", "{name}");
            }
        }
    }

    #[test]
    fn launcher_commands_go_to_the_desktop_program_beside_the_tool() {
        let error = launcher("version", &[]).unwrap_err();
        let coded = error.downcast_ref::<problem::Coded>().unwrap();
        let place = coded.place.as_deref().unwrap();
        assert_eq!(coded.code, "start.launcher-missing");
        assert_eq!(std::path::Path::new(place), std::env::current_exe().unwrap().with_file_name("coroq-desktop.exe"));
    }

    #[test]
    fn the_new_commands_pass_their_words_through() {
        let cli = command_line(true);
        let m = cli.clone().try_get_matches_from(["coroq-cli", "stop-game", "--json", "--quiet"]).unwrap();
        assert!(matches!(Args::from_arg_matches(&m).unwrap().command, Action::StopGame { args } if args == ["--json", "--quiet"]));
        let m = cli.clone().try_get_matches_from(["coroq-cli", "help", "bench", "--lang", "fr"]).unwrap();
        assert!(matches!(Args::from_arg_matches(&m).unwrap().command, Action::Help { args } if args == ["bench", "--lang", "fr"]));
        let m = cli.clone().try_get_matches_from(["coroq-cli", "mcp", "--install", "cursor", "--yes", "--json"]).unwrap();
        assert!(matches!(Args::from_arg_matches(&m).unwrap().command, Action::Mcp { install: Some(c), yes: true, json: true, .. } if c == "cursor"));
        assert!(cli.clone().try_get_matches_from(["coroq-cli", "mcp", "--install", "cursor", "--clients"]).is_err());
        assert!(cli.clone().try_get_matches_from(["coroq-cli", "completion", "fish"]).is_err());
        assert!(cli.clone().try_get_matches_from(["coroq-cli", "completion", "zsh"]).is_ok());
    }

    #[test]
    fn an_error_is_json_when_json_is_asked() {
        let asked = |line: &[&str]| json_said(&line.iter().map(|w| std::ffi::OsString::from(*w)).collect::<Vec<_>>());
        assert!(asked(&["coroq-cli", "nosuchcommand", "--json"]) && asked(&["coroq-cli", "config", "--format", "json"]));
        assert!(!asked(&["coroq-cli", "config"]) && !asked(&["coroq-cli", "config", "--format", "text"]));
        assert_eq!(
            problem::line("usage.unknown-command", "unrecognized subcommand 'x'", Some("C:\\Indica")),
            serde_json::json!({ "event": "error", "message": "Unrecognized subcommand 'x' (C:\\Indica)", "error_code": "usage.unknown-command" })
        );
    }
}
