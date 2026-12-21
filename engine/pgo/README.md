# Profile-guided build

`Docs / Engine / Profile-guided build`

How the release engine is built with its profile, and how to record that profile again.

**On this page:** [Tools](#tools) · [Before recording](#before-recording) · [Recording in one go](#recording-in-one-go) · [Scenes](#scenes) · [Step by step](#step-by-step) · [The engine's switches](#the-engines-switches) · [Optimized build and gates](#optimized-build-and-gates) · [Troubleshooting](#troubleshooting)

The release engine is built with profile-guided optimization (PGO): LLVM lays out and inlines the code by what an
instrumented build of the same engine counted while the game was played. A release built without a matching profile
runs 20 to 25 % slower.

> [!IMPORTANT]
> A profile only fits the code it was recorded on: record it again after the last code change of a release.

| File | What |
| --- | --- |
| `coroq.profdata` | The profile the release is built with (versioned). |
| `build.sh` | The optimized builds (x86-64-v3, AMD Zen 5 and AMD Zen 4), with their freshness and size gates. |
| `record.sh` | The recording: instrumented build, scenes, merge, verification. |
| `scenes.txt` | The training scenes, their weights and what to play. |
| `pgo.py` | The checks `build.sh` and `record.sh` run (gates, exports, code size, coverage). |
| `common.sh` | Toolchain, target, shared flags and tools for both scripts. |

## Tools

- Windows, Git Bash, the Visual Studio 2022 Build Tools (MSVC), Python 3.8 or later on `PATH`.
- rustup with the toolchain pinned in `engine/rust-toolchain.toml` (1.98.1, LLVM 22.1.8) and its LLVM tools, for
  `llvm-profdata` of the same LLVM:

  ```bash
  rustup component add llvm-tools --toolchain 1.98.1   # llvm-tools-preview is the same component
  ```

  `LLVM_PROFDATA=<path>` takes another `llvm-profdata`; it must be LLVM 22 like the compiler.
- Optional: `llvm-symbolizer` on `PATH` names the largest functions in the size report.

## Before recording

- The code is final for the release: every change after the recording builds without profile data.
- The crate versions, features and dependencies are final too. They are part of every function's symbol name (a
  crate's hash covers those of the crates it uses), so bumping the version (for example `1.2.6` to `1.2.7`)
  or changing a `Cargo.toml` after recording leaves that crate, and every crate built on it, without a profile.
- A package of the same build (assets, shaders) to play: the scripts swap its two programs for the instrumented ones.
- The game was already started once with this package, so the launcher has nothing to prepare.

## Recording in one go

```bash
cd engine
bash pgo/record.sh all --package "D:/path/to/package"
```

`--package` is the folder with `Coroq.exe` and `native\` (or `COROQ_PGO_PACKAGE`). The script then:

1. **Builds the instrumented engine** (`-Cprofile-generate`, the same toolchain, target CPU, fat LTO, crates and path
   prefix as the release; a target folder of its own, `<target>/pgo-gen`), and checks that both programs carry
   profile counters and that `coroq-engine.exe` exports `__llvm_profile_write_file` and
   `__llvm_profile_reset_counters` (the engine finds them by name to write checkpoints and reset its counters).
2. **Puts the instrumented programs in the package**; its own are kept as `*.pgo-original` and put back at the end,
   on Ctrl+C too (`record.sh restore` otherwise).
3. **Starts the launcher** with:
   - `LLVM_PROFILE_FILE=<run>/current/coroq-%m.profraw`: `%m` makes each write add to the file, which the
     engine's checkpoints need (they write, then reset the counters);
   - `COROQ_PGO_RESET_AFTER_COMPILE=1`: nothing counts before start-up and shader compilation are over;
   - `COROQ_PGO_STOP_FILE=<runs>/STOP`, for `record.sh stop`;
   - `COROQ_LAUNCHER_UPDATES=0`, so no update replaces the programs during the recording;
   - `COROQ_CPU_VARIANT=x86-64-v3`, so a Zen 5 or Zen 4 PC starts the instrumented engine, not the package's build for
     its processor.
4. **Asks for each scene of `scenes.txt`**, in order. For each: press Enter, start the game from the launcher (Play),
   go to the place, wait for the game to be steady, play the scene for about 3 minutes, then quit (F10 > Quit, closing
   the window, or `bash pgo/record.sh stop` in another Git Bash window). The script files the profile under the
   scene's name and checks that at least 1,000 functions ran (`COROQ_PGO_MIN_FUNCTIONS`); a scene that looks empty
   can be played again at once.
5. **Merges** the scenes with their weights (`llvm-profdata merge --weighted-input=<weight>,<scene>`) into
   `<run>/coroq.profdata`, copied over `pgo/coroq.profdata`.
6. **Verifies the coverage**: the functions in the profile, how many ran, and what each scene adds that no other does.
7. **Builds the optimized engine** with `build.sh` and its gates (below).

Then commit `pgo/coroq.profdata`. The raw profiles stay in `<target>/pgo-runs/<run>/` (`<target>` is
`CARGO_TARGET_DIR`, or `engine/target`).

## Scenes

| Scene | Weight | What to play |
| --- | --- | --- |
| `interior` | 1 | Furnished interiors: rooms, doors, stairs, mirrors and lights. |
| `downtown` | 2 | Walking, then slow driving, in the densest downtown streets, with traffic and crowds. |
| `drive180` | 2 | Driving at about 180 km/h through the city and out of it: streaming at speed. |
| `rain` | 1 | Outside in the rain, on foot and driving, at night if possible. |
| `aimzoom` | 1 | Aiming and zooming at near and far scenery. |

The weights assume scenes of about the same length. A line added to `scenes.txt` adds a scene. Paths used only on
other cards (AMD, Intel) get counts only from a scene played on such a card: record it with `record.sh scene <name>`
on that PC, copy its `.profdata` into the run's `scenes/` folder, add its line, and merge again.

## Step by step

```bash
bash pgo/record.sh build                                # instrumented build and its checks
bash pgo/record.sh scene downtown --package "D:/path"   # one scene (again), in the last run
bash pgo/record.sh scene drive180 --package "D:/path" --seconds 300   # ends the game by itself 300 s after it starts
bash pgo/record.sh stop                                 # ends the game being recorded
bash pgo/record.sh merge [<run>]                        # scenes of a run -> pgo/coroq.profdata
bash pgo/record.sh verify                               # coverage, then build.sh and its gates
bash pgo/record.sh restore --package "D:/path"          # the package's own programs back
```

## The engine's switches

They act only in an instrumented build, except the stop file.

| Switch | Default | What |
| --- | --- | --- |
| `COROQ_PGO_CHECKPOINT_S` | 30 | Seconds between checkpoints; 0 writes at the exit only. |
| `COROQ_PGO_RESET_AFTER_COMPILE` | 0 | 1: one reset of the counters once the game is steady (two 5 s reports in a row with at least 500 draws a frame, no draw dropped, at most 4 pipelines being made). Nothing is written before. A process that never gets there (the launcher's precompile passes, the exit watcher, a game quit during loading) writes no counts. |
| `COROQ_PGO_STOP_FILE` | unset | A path: the game ends the clean way, profile written, once the file exists (looked at every 500 ms). A file left from an earlier run is removed at the start. |

`LLVM_PROFILE_FILE` without `%m` makes each write replace the file: the engine then writes the counts so far at each
checkpoint and never resets them after a write.

## Optimized build and gates

```bash
bash pgo/build.sh
```

It makes three engines from the one profile:

- `coroq-engine.exe` (and `coroq-watch.exe`): the target CPU of `.cargo/config.toml` (x86-64-v3), every
  supported processor;
- `coroq-engine-znver5.exe`: the same code with `-Ctarget-cpu=znver5`, built in the `release-znver5` cargo profile
  (its own folder, `<target>/x86_64-pc-windows-msvc/release-znver5/`) and copied beside the other with its PDB. The
  launcher starts it on an AMD Zen 5 (family 1Ah) that runs all its instructions;
- `coroq-engine-znver4.exe`: the same with `-Ctarget-cpu=znver4`, in the `release-znver4` cargo profile
  (`<target>/x86_64-pc-windows-msvc/release-znver4/`). The launcher starts it on an AMD Zen 4 (family 19h, models
  10h to 1Fh and 60h to AFh) that runs all its instructions.

Both check the instructions and the AVX-512 state Windows enables (XCR0). Zen 5 comes first, then Zen 4, then
x86-64-v3. `COROQ_CPU_VARIANT=x86-64-v3`, `znver5` or `znver4` forces one, where its instructions run.

The profile is recorded on the x86-64-v3 build only. The Zen 5 and Zen 4 builds change the target CPU alone, so their
functions keep their names and the profile applies, except to code that depends on the target's features
(`cfg!(target_feature)`, `#[target_feature]`): each has its own freshness gate, which counts what it lacks. `record.sh`
starts the launcher with `COROQ_CPU_VARIANT=x86-64-v3` so that a Zen 5 or Zen 4 PC records the instrumented engine.

The programs land in `<target>/x86_64-pc-windows-msvc/release/` with `PGO-REPORT.txt`, `PGO-REPORT-znver5.txt` and
`PGO-REPORT-znver4.txt` (profile SHA-256, counts, gate verdicts, program SHA-256, sizes) and their `-functions.txt`
(every function counted). A refused build exits with code 3, before the next one, and its programs are renamed
`*.refused`.

Without a profile (a development build, or to check that the Zen 5 and Zen 4 engines compile):

```bash
cargo build --locked --release -p coroq-engine --bin coroq-engine
cargo build --locked --profile release-znver5 --target x86_64-pc-windows-msvc -p coroq-engine --bin coroq-engine \
    --config "target.x86_64-pc-windows-msvc.rustflags=['-Ctarget-cpu=znver5']"
cargo build --locked --profile release-znver4 --target x86_64-pc-windows-msvc -p coroq-engine --bin coroq-engine \
    --config "target.x86_64-pc-windows-msvc.rustflags=['-Ctarget-cpu=znver4']"
```

The second lands in `<target>/x86_64-pc-windows-msvc/release-znver5/coroq-engine.exe`, the third in
`release-znver4/`; their flag comes after the x86-64-v3 of `.cargo/config.toml` and wins. With `--target`, build
scripts and procedural macros are built without it, so any PC can build both; only a Zen 5 runs the first, and a
Zen 4 or Zen 5 the second.

| Switch | Default | What |
| --- | --- | --- |
| `COROQ_PGO_MAX_MISSING` | 499 | Most functions built without profile data. |
| `COROQ_PGO_MAX_MISMATCH` | 5 | Most functions whose profile no longer matches their code. |
| `COROQ_PGO_MAX_FUNCTION_KB` | 1024 | Largest function allowed, in KiB (unwind table of the program). |
| `COROQ_PGO_MAX_TEXT_GROWTH_PCT` | 10 | Most `.text` growth against the build before it in the same folder. |
| `COROQ_PGO_GATE` | 1 | 0: report only, refuse nothing. |
| `COROQ_PGO_PROFILE` | `pgo/coroq.profdata` | Another profile. |
| `COROQ_PGO_EXTTSP` | 1 | ext-TSP block layout (`-enable-ext-tsp-block-placement`) and a hot call site threshold of 1000; 0 builds without them. |
| `COROQ_PGO_VARIANTS` | `x86-64-v3 znver5 znver4` | The engines to build: any of `x86-64-v3`, `znver5` and `znver4`. |

The counts come from LLVM's warnings while each crate of the workspace is compiled
(`-pgo-warn-missing-function`, and hash mismatches including comdat functions). They cover our crates, not the
crates from the registry. Cargo replays the warnings of crates it does not rebuild, so the counts hold for a partial
rebuild too.

Function order across the program (call-graph sorting) needs the LLVM linker; the release links with MSVC's, so only
the block layout inside functions changes with `COROQ_PGO_EXTTSP`.

## Troubleshooting

- *No profile written*: the game was not started from the launcher `record.sh` started, or did not end the clean way
  (a crash keeps only the checkpoints).
- *A scene looks empty*: the game was quit before it was steady; play it again.
- *Refused by the freshness gate*: the code changed since the recording; record again.
- *The package still runs the instrumented programs*: `bash pgo/record.sh restore --package <folder>`.
