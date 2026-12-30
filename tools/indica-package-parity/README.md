# Indica distribution parity verifier

Fail-closed offline packaging checks for isolated Indica packages, including the
0.4.0 RC.1 (Coroq 1.6.1 base, frozen optimized engine) portable layout. It does not trust the package's
own `indica-files.json`:

1. Verifies the package manifest lists exactly the tree with matching SHA-256.
2. Compares every path against the verified shipped Indica 0.3.3 manifest
   (`f12ff09d772adfeddd017df7e506bc4f884af978807906a9ff9d0e67b2c473b3`):
   every stable role must exist; only explicitly declared changed/added files
   in the expected build receipt are allowed.
3. Rejects stock Coroq/first-preview traps (`Coroq.exe`, stock
   `coroq-cli.exe`/`coroq_simd.dll`/desktop/nvprofile/engine), private or
   installer-state paths, and wrong PE product/version resources. Version checks
   default to `0.4.0-rc.1` / `0.4.0 RC.1` for launcher roles (the frozen engine
   and watch retain internal `0.4.0-alpha.1` metadata) and take exact per-role
   values from `pins` or `versions` in the expected receipt when present.
4. Verifies `native/build.json` (accepting the upstream 1.6.1 `cache_digests`
   per-maker map and checking every native hash it lists).
5. Verifies the pinned 262-file Indica 0.3.1 QoL tree with
   `tools/indica-qol/qol_payload.py` (including component defaults and absence
   of personal state).
6. Verifies `native/source.zip` exists, is safe, and optionally matches the
   expected commit's tracked non-`bin/` git files and blobs, including the new
   `docs/skills/coroq-mods/SKILL.md` shipped role.

## Usage

```powershell
python tools/indica-package-parity/verify_distribution.py `
  --package <isolated-package-dir> `
  --baseline <protected-0.3.3-install>\indica-files.json `
  --expected <build-expected-receipt.json> `
  --report <parity-report.json>
```

The baseline must hash to the pinned stable 0.3.3 manifest; a different
baseline is refused. The expected receipt pins the source commit, binary
hashes/versions, QoL digest and exact changed/added deltas for that build.

Negative fixtures (hardlink mirror; source package untouched):

```powershell
python tools/indica-package-parity/test_verify_distribution.py `
  --package <isolated-package-dir> `
  --baseline <protected-0.3.3-install>\indica-files.json `
  --expected <build-expected-receipt.json>
```

Cases include missing/tampered/wrong QoL, stock CLI/SIMD/bootstrap, wrong
desktop/setup versions, missing README/source archive/setup, extra stock
`Coroq.exe`, manifest corruption and build-metadata tampering. The fixture
default paths are placeholders; pass the package, baseline and expected receipt
explicitly.
