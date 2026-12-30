# Indica VIrage stock-vs-Indica comparison automation (0.4.0)

Repeatable, standard-library-only Python 3.11+ helper for the permanent
pre-release VIrage comparison policy (plan section 8 / checklist v1.4 section 9).
It wraps the existing `coroq-cli bench` and `coroq-cli mods list` commands and
the existing VIrage benchmark; it does not add a second benchmark runner.

**Status:** automation and tests are prepared with dry-run and synthetic report
fixtures only. No benchmark, game launch, engine run, PGO recording, network
access, live profile/save access or release action was performed to prepare or
test this tool. Running the four measured commands (`run --execute`) remains a
separately gated action requiring an approved PC-free window under the normal
safety gates.

## Files

- `indica_virage_compare.py` - planner, guarded runner and report validator.
- `test_indica_virage_compare.py` - synthetic-fixture tests, including a fake
  runner for orchestration/failure paths; it launches no real process.

## Comparison contract

- Exactly two builds: `stock` (matching upstream Coroq) and `indica` (the frozen
  optimized candidate). Each records an explicit `build_id`, `launcher_version`,
  install folder, `coroq-cli` path and optional artifact-identity file hashes.
- Exactly **two measured runs per build = four measured runs total**, in strict
  alternating order: start with `stock` (`stock, indica, stock, indica`) or
  `indica` (`indica, stock, indica, stock`). There is no repeat option and no
  automatic retry.
- Fixed route, zones, console, frame-generation state, resolution and the other
  declared settings must match every run. The currently supported fixed route is
  `virage-reference` (six-zone bundled track); the built-in `virage-reference-1`
  fallback and picker-gated `varied-weather-1` route are rejected. Warm-up lap
  (`--warm`) is required for
  comparable warmed caches, and every run must record prepared shaders and
  `pipelines_waiting == 0`.
- Counting method is explicit: `engine_presents` (default launcher preference,
  `pure=false`, engine presents) or `hook` (`pure=true`, "No panel"/hook frame
  file). Both builds must use the same method. If the launcher preference does
  not match, the report rejects the artifacts instead of mixing counts.
- Mods must be off. Before each slot the runner calls `coroq-cli mods list
  --json` and requires `enabled == 0`; that preflight output is retained as
  per-run evidence. `coroq-cli bench` itself sets user mods, script hooks and QoL
  add-ons aside for the benchmark run.
- The runner starts from a cleaned environment (product, benchmark, VIrage, C++
  runtime and .NET runtime override variables are removed) and adds only the
  planned route override (`COROQ_BENCH_ROUTE`). Both builds must report the same
  GPU and driver fields.
- A run is accepted only when it is complete, `quiet=true`, `contaminated=false`,
  has no failure, no throwaway/busy/override/prep-incomplete marks, no
  `bench-prep.json`, and matches the planned route/plan/settings/launcher.
  `results.json`, `bench-settings.json`, `bench-plan.json` and `cli-marks.json`
  must each be JSON objects; malformed JSON or any non-object value (`null`,
  array, string) fails closed. Invalid runs are rejected with all detected
  errors; they are never replaced by an automatic repeat.
- Inconsistent results (the two stock and two Indica FPS ranges overlap, so the
  ordering is not consistent across runs) or a negative mean delta (possible
  regression vs stock) are **flagged for explicit review**. No pass/fail
  threshold is invented; rounding is presentation only and the four raw per-run
  FPS values remain in `report.runs`.

## Spec schema (`indica-virage-comparison-spec` version 1)

Write a JSON spec outside the repository; paths below are placeholders.

```json
{
  "format": "indica-virage-comparison-spec",
  "version": 1,
  "label": "0.4.0 pre-release stock vs frozen Indica",
  "builds": {
    "stock": {
      "build_id": "upstream-coroq-1.5.1-build-id",
      "launcher_version": "1.5.1",
      "install_dir": "<absolute path to stock Coroq install>",
      "profile_dir": "<absolute path to stock build's isolated test profile>",
      "cli": "coroq-cli.exe",
      "identity_files": ["Coroq.exe", "native/coroq-engine.exe", "native/benchmark/virage/virage.dll", "coroq-files.json"]
    },
    "indica": {
      "build_id": "indica-0.4.0-frozen-candidate-build-id",
      "launcher_version": "0.4.0",
      "install_dir": "<absolute path to frozen Indica candidate install>",
      "profile_dir": "<absolute path to Indica build's isolated test profile>",
      "cli": "coroq-cli.exe",
      "identity_files": ["coroq-desktop.exe", "native/coroq-engine.exe", "native/benchmark/virage/virage.dll", "coroq-files.json"]
    }
  },
  "conditions": {
    "game": "Grand Theft Auto VI",
    "route": "virage-reference",
    "zones": [1, 2, 3, 4, 5, 6],
    "console": "series-x",
    "warmup_pass": true,
    "counting_method": "engine_presents",
    "mods": "off",
    "cache": "prepared shaders, warmed caches on both builds, warm-up lap in every run",
    "load": "PC free of competing load; quiet=true and contaminated=false for every run",
    "start": "stock",
    "expected_settings": {
      "resolution": "2560x1440",
      "upscaler": "dlss",
      "upscaler_mode": "quality",
      "frame_generation": "2x",
      "frame_multiplier": 2,
      "frame_generator": "dlss",
      "ray_tracing": "default",
      "reflex": "on",
      "frame_rate_cap": null
    }
  }
}
```

`expected_settings` must include the keys shown (frame generator is required
when FG is on and must be null/omitted when FG is off; upscaler mode must be null
when the upscaler is off). `conditions.console`, `route`, `zones`, `pure` and
`warmup_pass` are derived and compared automatically; `route` must be the
supported fixed route `virage-reference`. `start` may be `stock` (default) or
`indica`. An optional `track_sha256` (64 lower-case hex) pins the route track
digest. A plan is accepted only with canonical per-slot bench/preflight
commands, the single route environment override, and expected settings equal to
the declared settings plus the derived fields.

The plan records the exact CLI SHA-256/byte size and every listed identity file's
SHA-256/byte size. At execution time the runner re-checks those files before each
slot and refuses if a build changed since the plan was made.

Each build also requires its own existing `profile_dir`: two distinct absolute
isolated launcher profiles (normally `.../Roaming` + `.../Local` roots), never
the user's real `%APPDATA%\Indica` or `%LOCALAPPDATA%\Indica` folders. The plan
records each build's profile directory and a canonical per-run `isolation_env`
(`COROQ_PROFILE_DIR` for that build, `COROQ_LAUNCHER_UPDATES=0`,
`COROQ_LAUNCHER_NVPROFILE=0`). `execute --execute` removes inherited `COROQ_*`
variables, applies that validated isolation environment plus the route override
for both the preflight and benchmark commands, and refuses if either isolated
profile directory has gone missing. This keeps stock and Indica shader/prep
state, benchmark history and saves separate and leaves the user's personal
profile and driver settings untouched.

## Commands

Use the project Python with TEMP/TMP/TMPDIR on the approved D: temp root and
capture output to bounded files.

### 1. Plan / dry-run

```powershell
& $py -B "<worktree>/tools/indica-virage-compare/indica_virage_compare.py" `
  plan --spec "<spec.json>" --out "<plan.json>" --json
```

Validates the spec and existing build files, records build identity hashes,
builds the four strict-alternating `coroq-cli bench` commands and preflight
commands, and starts nothing. Missing/unsafe spec fields fail with a structured
`error[CODE]` message.

### 2. Run (dry-run by default)

```powershell
# Dry run: prints the four commands and writes nothing.
& $py -B "<tool>" run --plan "<plan.json>"

# Gated later, only in an approved PC-free window:
& $py -B "<tool>" run --plan "<plan.json>" --execute `
  --work-dir "<empty D: evidence folder>" --timeout-s 3600
```

`--execute` requires an empty/absent work folder, verifies each build identity,
captures per-slot `mods list` preflight output, runs each of the four commands
once with a bounded timeout, stops immediately on any failure (no repeat), writes
bounded command logs, and writes `run-manifest.json` only after all four runs
succeed. Build stdout logs remain alongside the manifest. The manifest binds the
plan SHA-256, each raw run folder, the mods preflight file hashes and the raw
`results.json` SHA-256.

`--execute` was not run while preparing this tool. The orchestration path is
covered by tests using an injected fake runner; the real subprocess launcher is
the thin `_default_runner` wrapper around `subprocess.run`.

### 3. Report

```powershell
& $py -B "<tool>" report --plan "<plan.json>" --manifest "<run-manifest.json>" `
  --json-out "<report.json>" --text-out "<report.txt>"
```

The report validates all four raw run folders and writes:

- exact build IDs, launcher versions and recorded artifact identity hashes;
- route, zones, order, timestamps, counting method, controlled and full observed
  settings, GPU/driver, cache/load conditions and raw evidence paths;
- all four per-run FPS means, arithmetic mean FPS per build, spread per build,
  FPS delta and percentage difference vs stock;
- `review_flags` (`inconsistent_results` and/or `possible_regression_vs_stock`),
  `requires_explicit_review`, and a disposition text of
  `READY_FOR_EXPLICIT_REVIEW` or `HOLD_FOR_EXPLICIT_REVIEW`.

Any invalid artifact raises `error[report_invalid]` with every detected error in
the details (for example `results_sha_mismatch`, `setting_mismatch`,
`settings_inconsistent`, `route_mismatch`, `track_invalid`, `origin_invalid`,
`results_invalid`, `bench_settings_invalid`, `bench_plan_format`, `marks_invalid`,
`manifest_mods_sha_missing`, `counting_method_mismatch`,
`competing_load_unverified`, `contaminated`, `warmup_missing`, `mods_not_off`,
`prep_incomplete`, `mark_env_overrides`, `run_order`, `build_id_mismatch`,
`manifest_run_count`) and exits 1. No report file is written on validation
failure.

Exit codes: `0` success, `1` invalid/refused comparison artifact, `2` command
usage errors.

## Tests

```powershell
$env:TEMP='<approved D: temp root>'; $env:TMP=$env:TEMP; $env:TMPDIR=$env:TEMP
& $py -B "<worktree>/tools/indica-virage-compare/test_indica_virage_compare.py"
```

The synthetic suite covers plan validation/alternation, tampered plan
command/env/expected-settings rejection, dry-run output, valid
consistent/inconsistent/regression reports, both counting methods, invalid
artifacts and marks, non-object/null JSON fail-closed cases, manifest/plan hash
tampering, missing/non-string mods hashes, timestamp order, and fake-runner
execution/failure/no-repeat/environment-cleaning behavior. All fixture files are
disposable temp files; no live data, network, process launch of a real
launcher/game, or PGO is involved.

## Boundaries

- Keep this benchmark separate from PGO training; PGO does not satisfy or
  replace this comparison.
- Reuse unchanged evidence only when build IDs and all recorded conditions are
  unchanged.
- No automatic repeats; any repeat needs an explicit recorded decision/reason.
- No stable 0.3.3/public/release changes, no community catalog work, no mod
  update UI visibility changes, and no live data paths in tracked files.
