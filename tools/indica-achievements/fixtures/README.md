# Synthetic fixtures

Files in this directory are deterministic, invented test inputs for the
standalone Indica offline-achievements harness. They are not live game data,
not copied from LMB or any installed profile, and do not name real catalog
entries. The `SYNTHETIC_*` sentinel values, `.invalid` request location and
synthetic raw `reported_at_utc`/`sequence` fields exist only to prove that raw
payload fields are never copied into normalized events or error output.
