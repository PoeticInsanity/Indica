# Indica upstream delta and migration conflict report

`migration-report.py` is an offline, read-only report for carrying Indica's changes
onto a newer upstream Coroq tree (Indica 0.4.0 preparation).

It compares three local Git commits/trees:

- `--base`: the upstream snapshot Indica forked from (for the current synthetic
  baseline, `e3dde84e869411335b39ff3c134c8e5242cd9fc3`);
- `--upstream`: the target upstream commit/tree;
- `--indica`: the Indica commit/tree (default `HEAD`).

It reports Indica's delta from the base, upstream's delta from the base, the direct
Indica-vs-upstream tree delta, files changed on both sides (`overlaps`), and the
files/hunks that would conflict when the Indica delta is carried onto upstream. It
does not perform the migration, resolve conflicts, or modify the repository.

## Usage

```powershell
python tools/indica-upstream/migration-report.py --repo <worktree> `
  --base <base-commit> --upstream <upstream-commit> [--indica HEAD] `
  --format json --out <report.json> --tmp-dir <writable-temp-dir>
```

`--format text` (default) prints a summary, overlap files, and conflict files/hunks.
`--format json` emits the complete deterministic report (sorted paths/keys).

Exit codes: `0` no migration conflicts; `1` conflicts reported; `2` invalid arguments
or Git error. JSON conflict entries include file-level kinds (`modify/delete`,
`delete/modify`, `add/add`, `binary`, `entry-type`, `mode`, `content`) and, for line
conflicts, the exact upstream/base/indica hunk lines and `--diff3` marker block.

## Read-only and offline

- Git is only read via `rev-parse`, `show`, `ls-tree`, `cat-file` and plumbing-safe
  `merge-file -p` on temporary copies; `--no-optional-locks` and
  `GIT_NO_LAZY_FETCH=1` are set. No checkout, merge, commit, ref update, fetch, or
  network operation is performed by the tool.
- Temporary merge files are created in a fresh private directory under `--tmp-dir`
  (or the platform temp directory) and removed after each file.
- Output has no timestamps; identical inputs produce identical reports.

## Tests

```powershell
python -m unittest discover -s tools/indica-upstream -p "test_*.py" -v
```

Tests create tiny disposable Git repositories under the platform temp directory
(`INDICA_MIGRATION_TMP` can pin it), cover identity/clean carry, disjoint clean overlaps,
content conflict hunks, modify/delete and add/add conflicts, binary conflicts,
determinism, and read-only repository state.
