// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

const SWITCH: &str = "COROQ_SKIP_INTRO";
const SKIP: &str = "-skipToIIS";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Play,
    Run,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Asked {
    shown: bool,
    benchmark: bool,
    scripted: bool,
}

fn skipped(args: &[String]) -> bool {
    args.first().is_some_and(|arg| arg.starts_with(SKIP))
}

impl Asked {
    fn here() -> Self {
        let given = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        let is = |name: &str, word: &str| std::env::var(name).is_ok_and(|v| v.trim() == word);
        Self {
            shown: is(SWITCH, "0"),
            benchmark: given("BENCHMARK_RUN_DIR"),
            scripted: given("COROQ_KEYS_FILE") || is("COROQ_INPUT_SCRIPT_ONLY", "1"),
        }
    }

    fn title_args(self, command: Command, mut args: Vec<String>) -> Vec<String> {
        if self.benchmark {
            return args;
        }
        if self.shown {
            args.retain(|arg| !arg.starts_with(SKIP));
        } else if command == Command::Play && !self.scripted && !skipped(&args) {
            args.insert(0, SKIP.to_owned());
        }
        args
    }

    fn why(self, args: &[String]) -> &'static str {
        match (self.benchmark, self.shown, skipped(args)) {
            (true, ..) => "as the benchmark starts the game",
            (false, true, _) => "Skip intro movies is off in the settings",
            (false, false, true) => "Skip intro movies is on in the settings",
            (false, false, false) => "the game is started by hand or by a script, which asks for nothing",
        }
    }
}

pub(crate) fn title_args(command: Command, args: Vec<String>) -> Vec<String> {
    let asked = Asked::here();
    let args = asked.title_args(command, args);
    let skipped = skipped(&args);
    if asked.shown && !asked.benchmark {
        coroq_hle::opening_movies::show();
    }
    tracing::info!(
        skipped,
        "intro movies: {}, {} ({SWITCH}=0 shows them)",
        if skipped { "skipped" } else { "shown" },
        asked.why(&args)
    );
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Asked = Asked { shown: false, benchmark: false, scripted: false };
    const OFF: Asked = Asked { shown: true, ..ON };

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_setting_decides_however_the_game_is_started() {
        for command in [Command::Run, Command::Play] {
            assert_eq!(
                OFF.title_args(command, args(&[SKIP])),
                args(&[]),
                "{command:?}: off shows the movies the launcher skips"
            );
            assert_eq!(OFF.title_args(command, args(&[SKIP, "-other"])), args(&["-other"]), "{command:?}");
            assert_eq!(ON.title_args(command, args(&[SKIP])), args(&[SKIP]), "{command:?}: on skips them");
        }
        assert_eq!(
            ON.title_args(Command::Play, args(&["-other"])),
            args(&[SKIP, "-other"]),
            "the title reads its first argument alone"
        );
        assert_eq!(ON.title_args(Command::Run, args(&[])), args(&[]), "started by hand: nothing is added");
    }

    #[test]
    fn a_benchmark_and_a_script_start_the_game_as_before() {
        for shown in [false, true] {
            let benchmark = Asked { benchmark: true, shown, ..ON };
            for command in [Command::Run, Command::Play] {
                for given in [args(&[]), args(&[SKIP])] {
                    assert_eq!(benchmark.title_args(command, given.clone()), given, "{command:?} {shown}");
                }
            }
        }
        let script = Asked { scripted: true, ..ON };
        assert_eq!(script.title_args(Command::Play, args(&[])), args(&[]));
        assert_eq!(script.title_args(Command::Run, args(&[SKIP])), args(&[SKIP]), "the launcher's own argument stays");
        assert_eq!(Asked { scripted: true, ..OFF }.title_args(Command::Run, args(&[SKIP])), args(&[]));
    }

    #[test]
    fn the_log_says_why() {
        assert_eq!(OFF.why(&args(&[])), "Skip intro movies is off in the settings");
        assert_eq!(ON.why(&args(&[SKIP])), "Skip intro movies is on in the settings");
        assert_eq!(Asked { benchmark: true, ..OFF }.why(&args(&[])), "as the benchmark starts the game");
        assert_eq!(ON.why(&args(&[])), "the game is started by hand or by a script, which asks for nothing");
    }
}
