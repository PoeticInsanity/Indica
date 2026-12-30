# Indica offline achievements — standalone development harness

This directory is **standalone development tooling** for the frozen Indica
0.4.0 offline achievements specification.
It is not linked into `engine/`, does not hook Coroq, does not read live game
data, and does not perform network, installer, launcher or UI work.

## What it does

`indica_achievements.py` provides a bounded, strict adapter from a raw XSAPI
`progressUpdate` JSON body (the shape documented by the LMB v0.9.1 reference)
to the normalized event boundary in contract section 1.3:

```json
{"schema":1,"title_id":"7952987A","achievement_id":1,"percent":25,"observed_at_utc":"2026-12-26T20:00:00Z","sequence":1,"source":"engine_local"}
```

It also provides a stateful in-memory adapter that suppresses equal or lower
progress, assigns strictly increasing sequence numbers only to emitted events,
and a validator for normalized JSON/JSONL streams.

## Boundaries and security properties

- Offline-only, standard-library Python. No network, socket, HTTP, logging,
  subprocess, registry, game or filesystem-writing code in the module.
- Strict parser: UTF-8 without BOM, strict JSON (no `NaN`/`Infinity`, no
  duplicate keys, no trailing data), exact `"progressUpdate"` action, and no
  partial success for a malformed payload. A payload is rejected as a whole on
  an invalid/missing entry field or duplicate achievement ID.
- Bounds: raw payload 64 KiB; 256 entries per payload; JSON nesting depth 16;
  normalized input 1 MiB / 4096 events; normalized output bounded by those.
- Achievement IDs: positive 32-bit integer `1..2147483647` per contract.
  Verified catalog membership is enforced later by the catalog provider, not here.
- Only `action`, optional title binding (`titleId` / `title_id`, when present
  must identify `7952987A` as integer, hex or decimal string) and each entry's
  `id` / `percentComplete` are read. All other raw fields — URLs, headers,
  tokens, raw report timestamps, notes — are ignored and never appear in
  events, summaries or errors. Errors are stable generic codes such as
  `error: invalid_json`.
- Percent normalization mirrors the safe reference semantics: clamp `0..100`,
  floor fractional values below 100 so `99.9` cannot claim completion.
- No timestamp/sequence is invented from the raw body: the caller supplies
  canonical UTC `YYYY-MM-DDTHH:MM:SSZ` with ASCII digits only (or `null`) and
  sequence start. Raw `reported_at_utc` / `sequence` fields, if any, are ignored.
- No LMB/Darner/other-launcher file importer exists. LMB payload files were
  read only as reference evidence for the research report; this harness does
  not read or copy them.

### Deliberate differences from the LMB v0.9.1 reference

- LMB's `parse_progress_update` skips malformed entries and IDs `0` or
  `> 4096`. This harness rejects the whole payload on malformed/duplicate IDs
  and allows the contract's positive 32-bit ID range so later catalog
  validation can reject unknown IDs explicitly.
- LMB's `achievements.txt`, persistence document, `seeded_quiet_import` quiet
  window and unlock-date handling are not implemented here. This tool only maps
  a raw `progressUpdate` request body to normalized progress events.

## API

```python
from indica_achievements import (
    AchievementEventAdapter,
    parse_progress_payload,
    validate_normalized_events,
    events_to_jsonl,
)

events = parse_progress_payload(raw_bytes, observed_at_utc="2026-12-26T20:00:00Z")
jsonl = events_to_jsonl(events)

adapter = AchievementEventAdapter()
later = adapter.feed(raw_bytes, observed_at_utc="2026-12-26T20:00:01Z")
```

## CLI

```powershell
python -B tools/indica-achievements/indica_achievements.py parse-progress `
  --input tools/indica-achievements/fixtures/valid-progress-update.json `
  --observed-at-utc 2026-12-26T20:00:00Z --sequence-start 1

python -B tools/indica-achievements/indica_achievements.py validate-events `
  --input normalized.jsonl
```

`--input -` (default) reads stdin. `parse-progress` emits one compact normalized
event per line on stdout; `validate-events` emits
`{"schema":1,"valid":true,"events":N}`. Exit `0` is valid; exit `2` is rejected
with one generic error code on stderr and no stdout. No raw input is echoed.

## Tests

PowerShell from the worktree root:

```powershell
python -B -m unittest discover -s tools/indica-achievements -p "test_*.py" -v
```

Tests are offline, bounded and use only deterministic synthetic fixtures and
in-memory/temporary inputs. They do not launch Indica, Coroq or the game and
do not read installed profiles or LMB files.

## Catalog evidence tool (read-only)

`catalog_evidence.py` parses the audited Suspect 2.0.0 Rust catalog tables by
explicit path (or synthetic in-memory inputs in tests), validates 54 contiguous
base IDs `1..54` plus separate synthetic completion ID `1000`, field parity
between the engine/launcher copies, FNV-1a parity, tier/gamerscore counts/sums
and non-empty names/descriptions/targets, and hashes supporting static sources.
It is stdlib-only and read-only: no network, subprocess, logging, raw secret
echo, file writes or production catalog/provider data. It emits deterministic
JSON evidence to stdout:

```powershell
python -B tools/indica-achievements/catalog_evidence.py `
  --engine-catalog <path-to-engine-catalog.rs> `
  --launcher-catalog <path-to-launcher-catalog.rs> `
  --achievements-rs <path-to-achievements.rs> `
  --support root_readme=<path> --support root_license=<path> `
  --support engine_notice=<path> --support launcher_notice=<path>
```

Evidence entries record `name`/`title`, `description`, `target`/`max_value`,
`hidden`, `tier`, `gamerscore`, `source_ref` and explicit per-entry
`provenance_status`, `original_game_localized_text: false`, `held`; ID `1000`
is reported separately under `local_completion_entry` and never counted in
base 54. The tool prints its JSON evidence to stdout; the production catalog
provider is maintained in the launcher source.

## Reference evidence (not imported)

- The reference notes are design history only and are not part of this repository.
- Coroq `xuser.rs` current offline token path and debug URL-logging risk are
  recorded in the report for later reviewed engine work; `engine/` is untouched.
- LMB v0.9.1 `crates/larp-hle/src/achievements.rs` was inspected only as public
  reference for raw payload shape and bounded parser behavior. No LMB state is
  imported and no production catalog data is authored here.
