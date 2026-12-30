# Indica offline preflight and build-reuse checks (0.4.0)

Reusable, standard-library-only checks for isolated Indica 0.4.0 development and
later release gates. The tool is **offline** (no network), performs **no builds**
and makes **no destructive Git changes**. It is read-only unless `--json-out` is
given; write reports only into the operator's approved evidence/output root,
and pass `--allowed-out-root ROOT` so `--json-out` is checked by the same raw
lexical/reparse guard before any write.

- Script: `indica_preflight.py` (Python 3.11+; tested with the project Python).
- Tests: `test_indica_preflight.py` (synthetic temp fixtures only; run with `TEMP`/`TMP`/`TMPDIR` under an isolated temp root).
- Version: `0.4.0`.

No user-specific or machine-specific absolute paths are required; use placeholders
below (or environment variables) when invoking the tool.

## Subcommands

| Command | What it verifies | Exit codes |
|---|---|---|
| `guarded --target PATH --allowed-root ROOT [...] [--denied-root ROOT]` | Validates the raw lexical path/components BEFORE resolution: rejects `..` segments, UNC/device paths, symlinks/junctions/reparse points in the raw target path or allowed roots, path resolution changes, root-equal targets and denied roots; then requires containment inside an allowed root. Fails closed. | 0 pass / 1 fail |
| `offline-deps --cargo-config FILE --vendor-dir DIR` | `CARGO_NET_OFFLINE=true` (unless `--no-env-requirement`), cargo `source.crates-io.replace-with` resolves to the given vendor directory, each vendored crate has a valid `.cargo-checksum.json` (`files`, `package`), vendor non-empty. | 0 pass / 1 fail |
| `remaps --guarded ROOT [...] --remap PREFIX=TO [...]` | Every guarded source/vendor root is covered by at least one absolute remap prefix (longest prefix reported); remap target must be normalized/absolute such as `/build`. Catches an uncovered vendor root. | 0 pass / 1 fail |
| `leak-scan --root PATH [...] [--exclude GLOB] [--allow-json FILE]` | Streams files (including binaries via mmap) for local-path tokens (user-profile path, build-root path and doubled-backslash variants) in UTF-8 and UTF-16LE. Optional allowlist entries `{glob, token, max}` cover documented pre-existing source-only examples. | 0 pass / 1 fail |
| `build-reuse --manifest FILE --component NAME --input PATH [...] --artifact NAME=PATH [...]` | Computes a deterministic content signature (path labels + file bytes) and compares it to a recorded manifest entry; verifies existing artifact sizes/SHA-256. Reports `REUSE_OK` only on exact input + artifact match, otherwise `REBUILD_REQUIRED`; malformed manifest is `FAIL`. | 0 pass / 1 fail |
| `upstream --repo DIR --pinned-version X.Y.Z --pinned-commit SHA [--refs-snapshot FILE]` | Read-only local Git state (`HEAD`, tree, branches, annotated/lightweight tags resolved to commit + tree, local/snapshot PR refs), optional offline `ls-remote` snapshot. Reports highest stable tag, pinned tag/commit/tree identity, snapshot ref counts/heads, newer stable tags, open PR refs and snapshot-vs-local head drift. No fetch/network. | 0 up-to-date/OK, 2 attention (newer stable tag, open PR refs, or snapshot/local head drift), 1 identity/validation failure |
| `run --config FILE` | Runs a combined config (`guarded_paths`, `offline_deps`, `remaps`, `leak_scan`, `build_reuse`, `upstream`) and emits one report. | 0 pass / 2 attention / 1 fail |

## Examples (placeholders)

```powershell
$py = '<project-python>'
$root = '<source-tree>'
$out = '<evidence-dir>'

# Guarded output path (approved root only; real symlink/junction segments fail closed)
& $py -B "$root/tools/indica-preflight/indica_preflight.py" --allowed-out-root "$out" `
  --json-out "$out/guarded.json" guarded --target "$out/handoff.json" --allowed-root "$out"

# Offline dependencies / remaps
& $py -B "$root/tools/indica-preflight/indica_preflight.py" `
  offline-deps --cargo-config '<cargo-home>/config.toml' --vendor-dir '<vendor-dir>'
& $py -B "$root/tools/indica-preflight/indica_preflight.py" `
  remaps --guarded '<workspace>/src/engine' --guarded '<workspace>/v' `
         --remap '<workspace>=/build'

# Early path-leak scan on a staging root (allowlist only documented frozen-source examples)
& $py -B "$root/tools/indica-preflight/indica_preflight.py" leak-scan --root '<stage-root>'

# Upstream release/PR check (offline; optional saved ls-remote snapshot)
& $py -B "$root/tools/indica-preflight/indica_preflight.py" --allowed-out-root "$out" `
  --json-out "$out/upstream-check.json" upstream --repo '<upstream-git-repo>' --pinned-version 1.5.1 `
  --pinned-commit ebbf1040cf86d8baf5f2939ad4a3d0d52b8e62bd --refs-snapshot "$out/upstream-ls-remote.txt"
```

Tests (9 tests; includes a real junction/symlink refusal fixture and a guarded `--json-out` root acceptance/refusal test):

```powershell
$env:TEMP='<temp-root>'; $env:TMP=$env:TEMP; $env:TMPDIR=$env:TEMP
& $py -B "$root/tools/indica-preflight/test_indica_preflight.py"
```

## Build-reuse manifest schema (`indica-preflight-reuse-v1`, draft)

```json
{
  "schema": "indica-preflight-reuse-v1",
  "components": {
    "component-name": {
      "input_signature": "<hex from collect_input_signature()>",
      "artifacts": [
        {"name": "output.bin", "bytes": 123, "sha256": "<hex>"}
      ]
    }
  }
}
```

The checker does not build or rewrite manifests. A release build pipeline records
the signature when a component is built; a later preflight reports `REUSE_OK` only
when the current input signature and every recorded artifact match, otherwise
`REBUILD_REQUIRED` (record why before rebuilding; never reuse uncertain outputs).

## Notes / limits

- This is development infrastructure; it is not wired into existing release wrapper
  scripts yet and does not run any build, installer, launcher, game or network action.
- `guarded` checks raw lexical components before any realpath resolution; a target
  whose raw path traverses a symlink/junction/reparse point is refused even if the
  resolved location would fall inside an allowed root.
- `leak-scan` is a byte-token detector for the known workspace/user path tokens, not
  a general secret scanner. Use it as an early preflight in addition to the release
  distribution scan. Token constants and synthetic test samples are assembled from
  character codes at runtime, so the tracked tool/test source contains no literal
  local-path token; the scanner still detects the configured spellings in UTF-8
  and UTF-16LE.
- `upstream` does not fetch remote refs. Provide a saved read-only `git ls-remote`
  snapshot if remote tags/PR refs are needed offline. Non-empty PR refs or a
  snapshot/local head difference intentionally return attention (exit 2).
- `--json-out` callers must pass an approved evidence/output path; pass
  `--allowed-out-root ROOT` to enforce raw lexical/reparse containment before the
  report is written (without the flag the caller is responsible for the approved
  root). Keep reports and temp artifacts in an isolated directory with bounded output.
