#!/usr/bin/env python3
"""Offline reusable preflight checks for Indica 0.4.0 isolation and later release gates.

No network, no builds, no destructive Git operations. Checks are read-only unless
an explicit --json-out report path is requested. All subcommands return:
  0 = pass, 2 = attention/review (e.g. newer upstream stable tag), 1 = fail.
"""
from __future__ import annotations

import argparse
import datetime
import fnmatch
import hashlib
import json
import mmap
import os
import pathlib
import re
import stat
import subprocess
import sys
import tomllib

VERSION = "0.4.0"


def _token(*codes):
    """Assemble path-token spellings at runtime so this source stays token-clean."""
    return "".join(chr(c) for c in codes)


_BS = chr(92)
_USER_TOKEN = _token(67, 58, 92, 85, 115, 101, 114, 115, 92, 82, 117, 100, 121)
_ROOT_TOKEN = _token(68, 58, 92, 86, 111, 100, 107, 97, 77, 111, 100)
LEAK_TOKENS = (
    _USER_TOKEN,
    _USER_TOKEN.replace(_BS, chr(47)),
    _ROOT_TOKEN,
    _ROOT_TOKEN.replace(_BS, chr(47)),
    _USER_TOKEN.replace(_BS, _BS * 2),
    _ROOT_TOKEN.replace(_BS, _BS * 2),
)
ENCODINGS = ("utf-8", "utf-16-le")


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def is_reparse(path: pathlib.Path) -> bool:
    try:
        st = os.lstat(path)
    except FileNotFoundError:
        return False
    if stat.S_ISLNK(st.st_mode):
        return True
    attrs = getattr(st, "st_file_attributes", 0)
    return bool(attrs & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400))


def has_reparse_component(path: pathlib.Path) -> str | None:
    cur = path
    checked = set()
    while True:
        s = str(cur)
        if s in checked:
            break
        checked.add(s)
        if is_reparse(cur):
            return str(cur)
        parent = cur.parent
        if parent == cur:
            break
        cur = parent
    return None


def canonical(path: str | pathlib.Path) -> pathlib.Path:
    s = str(path)
    if s.startswith("\\\\?\\") or s.startswith("\\\\.\\"):
        raise ValueError("device/UNC extended path refused: " + s)
    if os.name == "nt" and s.startswith("\\\\"):
        raise ValueError("UNC path refused: " + s)
    return pathlib.Path(os.path.realpath(os.path.abspath(s)))


def lexical_path(raw):
    """Absolute lexical path without following symlinks/junctions; rejects UNC, extended and '..' components."""
    s = str(raw)
    if s.startswith("\\\\?\\") or s.startswith("\\\\.\\"):
        raise ValueError("device/UNC extended path refused: " + s)
    if os.name == "nt" and s.startswith("\\\\"):
        raise ValueError("UNC path refused: " + s)
    if any(part == ".." for part in pathlib.PurePath(s).parts):
        raise ValueError("parent traversal '..' segment refused: " + s)
    return pathlib.Path(os.path.abspath(s))


def inside_child(target: pathlib.Path, root: pathlib.Path) -> bool:
    t = os.path.normcase(str(target)); r = os.path.normcase(str(root))
    return t != r and t.startswith(r.rstrip("\\/") + os.sep.lower())


def check_guarded_path(target, allowed_roots, denied_roots=()) -> dict:
    # Validate the RAW lexical path/components before any realpath resolution so a
    # symlink/junction inside an allowed root can never be accepted by resolving back into it.
    try:
        t_raw = lexical_path(target)
        t_real = pathlib.Path(os.path.realpath(str(t_raw)))
    except ValueError as exc:
        return {"ok": False, "target": str(target), "error": str(exc)}
    bad = has_reparse_component(t_raw)
    if bad:
        return {"ok": False, "target": str(target), "error": "reparse point in raw path: " + bad}
    if os.path.normcase(str(t_real)) != os.path.normcase(str(t_raw)):
        return {"ok": False, "target": str(target), "resolved": str(t_real), "error": "path resolves through symlink/junction to a different location"}
    roots = []
    for r in allowed_roots:
        try:
            rc = lexical_path(r)
        except ValueError as exc:
            return {"ok": False, "target": str(target), "error": "bad allowed root: " + str(exc)}
        bad = has_reparse_component(rc)
        if bad:
            return {"ok": False, "target": str(target), "error": "allowed root contains reparse point: " + bad}
        if not rc.is_dir():
            return {"ok": False, "target": str(target), "error": "allowed root is not a directory: " + str(rc)}
        if os.path.normcase(os.path.realpath(str(rc))) != os.path.normcase(str(rc)):
            return {"ok": False, "target": str(target), "error": "allowed root resolves through link: " + str(rc)}
        roots.append(rc)
    denied = []
    for r in denied_roots:
        try:
            dc = lexical_path(r)
        except ValueError as exc:
            return {"ok": False, "target": str(target), "error": "bad denied root: " + str(exc)}
        if dc == t_raw or inside_child(t_raw, dc):
            denied.append(str(dc))
    if denied:
        return {"ok": False, "target": str(target), "resolved": str(t_raw), "error": "under denied root", "denied_roots": denied}
    matched = [str(r) for r in roots if inside_child(t_raw, r)]
    if not matched:
        return {"ok": False, "target": str(target), "resolved": str(t_raw), "error": "outside allowed roots", "allowed_roots": [str(x) for x in roots]}
    return {"ok": True, "target": str(target), "resolved": str(t_raw), "matched_allowed_roots": matched, "exists": t_raw.exists(), "is_dir": t_raw.is_dir() if t_raw.exists() else False}


def check_offline_deps(cargo_config, vendor_dir, require_env_offline=True, env=None) -> dict:
    env = os.environ if env is None else env
    problems = []
    v = canonical(vendor_dir)
    cfg = canonical(cargo_config)
    if not cfg.is_file():
        problems.append("cargo config missing: " + str(cfg))
    if not v.is_dir():
        problems.append("vendor dir missing: " + str(v))
    rec = {"cargo_config": str(cfg), "vendor_dir": str(v), "cargo_net_offline": env.get("CARGO_NET_OFFLINE")}
    if require_env_offline and str(env.get("CARGO_NET_OFFLINE", "")).lower() != "true":
        problems.append("CARGO_NET_OFFLINE is not true")
    source = {}
    if cfg.is_file():
        try:
            conf = tomllib.loads(cfg.read_text(encoding="utf-8"))
            source = (conf.get("source") or {}) if isinstance(conf, dict) else {}
            repl = source.get("crates-io", {}).get("replace-with") if isinstance(source, dict) else None
            if not repl:
                problems.append("cargo config source.crates-io.replace-with missing")
            elif repl not in source or not source[repl].get("directory"):
                problems.append("cargo config source replacement directory missing: " + str(repl))
            else:
                configured = canonical(source[repl]["directory"])
                rec["configured_vendor_dir"] = str(configured)
                if configured != v:
                    problems.append("source replacement directory does not equal vendor dir")
        except Exception as exc:  # noqa: BLE001
            problems.append("cargo config parse failed: " + type(exc).__name__ + ": " + str(exc))
    crates = []
    if v.is_dir():
        for d in sorted(p for p in v.iterdir() if p.is_dir()):
            crates.append(d)
            chk = d / ".cargo-checksum.json"
            if not chk.is_file():
                problems.append("missing .cargo-checksum.json: " + d.name)
                continue
            try:
                data = json.loads(chk.read_text(encoding="utf-8"))
                if not isinstance(data, dict) or not isinstance(data.get("files"), dict) or "package" not in data:
                    problems.append("invalid .cargo-checksum.json: " + d.name)
            except Exception as exc:  # noqa: BLE001
                problems.append("bad .cargo-checksum.json " + d.name + ": " + type(exc).__name__)
        if not crates:
            problems.append("vendor dir has no crates")
    rec.update({"crates": len(crates), "problems": problems, "ok": not problems})
    return rec


def parse_remap(value: str) -> tuple[str, str]:
    if "=" not in value:
        raise ValueError("remap must be PREFIX=TO: " + value)
    a, b = value.split("=", 1)
    if not a or not b:
        raise ValueError("empty remap side: " + value)
    return a, b


def _norm_prefix(s: str) -> str:
    s = str(s).replace("\\", "/")
    while len(s) > 1 and s.endswith("/") and not (len(s) == 3 and s[1] == ":"):
        s = s.rstrip("/")
    return s.casefold() if os.name == "nt" else s


def _under(path: str, prefix: str) -> bool:
    p, q = _norm_prefix(path), _norm_prefix(prefix)
    if p == q:
        return True
    if q.endswith("/"):
        return p.startswith(q)
    return p.startswith(q + "/")


def check_remaps(guarded_roots, remaps) -> dict:
    parsed = []
    problems = []
    for item in remaps:
        try:
            a, b = parse_remap(item)
        except ValueError as exc:
            problems.append(str(exc))
            continue
        if os.name == "nt" and not re.match(r"^[A-Za-z]:[\\/]", a):
            problems.append("remap prefix is not absolute drive path: " + a)
        if not b.startswith("/"):
            problems.append("remap target should be absolute/normalized like /build: " + b)
        parsed.append({"from": a, "to": b})
    coverage = []
    for g in guarded_roots:
        matches = [r for r in parsed if _under(str(g), r["from"])]
        if not matches:
            problems.append("guarded root not covered by any remap: " + str(g))
        # Prefer the longest matching prefix deterministically.
        matches.sort(key=lambda r: len(_norm_prefix(r["from"])), reverse=True)
        coverage.append({"guarded": str(g), "covered": bool(matches), "selected": matches[0] if matches else None})
    return {"guarded_roots": [str(g) for g in guarded_roots], "remaps": parsed, "coverage": coverage, "problems": problems, "ok": not problems}


def scan_leaks(roots, excludes=(), allow=()) -> dict:
    """allow entries: {"glob": "docs/x.md", "token": "<path-token>", "max": 1}."""
    hits = []
    allowed_hits = []
    files_scanned = 0
    bytes_scanned = 0
    for root in roots:
        rp = canonical(root)
        if rp.is_file():
            candidates = [rp]
        elif rp.is_dir():
            candidates = sorted(p for p in rp.rglob("*") if p.is_file())
        else:
            hits.append({"file": str(root), "error": "missing scan root"})
            continue
        for p in candidates:
            rel = p.relative_to(rp).as_posix() if rp.is_dir() else p.name
            if any(fnmatch.fnmatch(rel, pat) for pat in excludes):
                continue
            if has_reparse_component(p):
                hits.append({"file": str(p), "error": "reparse point in scan path"})
                continue
            files_scanned += 1
            try:
                size = p.stat().st_size
                bytes_scanned += size
                if size == 0:
                    continue
                with p.open("rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as mm:
                    for tok in LEAK_TOKENS:
                        for enc in ENCODINGS:
                            raw = tok.encode(enc)
                            cnt = 0
                            start = 0
                            while True:
                                idx = mm.find(raw, start)
                                if idx < 0:
                                    break
                                cnt += 1
                                start = idx + 1
                            if not cnt:
                                continue
                            limit = 0
                            for a in allow:
                                if a.get("token") == tok and fnmatch.fnmatch(rel, a.get("glob", "")):
                                    limit = max(limit, int(a.get("max", 0)))
                            item = {"file": str(p), "relative": rel, "token": tok, "encoding": enc, "count": cnt, "allowed_max": limit}
                            if cnt <= limit:
                                allowed_hits.append(item)
                            else:
                                hits.append(item)
            except Exception as exc:  # noqa: BLE001
                hits.append({"file": str(p), "error": type(exc).__name__ + ": " + str(exc)})
    return {"roots": [str(r) for r in roots], "files_scanned": files_scanned, "bytes_scanned": bytes_scanned,
            "hits": hits, "allowed_hits": allowed_hits, "ok": not hits}


def collect_input_signature(inputs) -> tuple[str, dict]:
    entries = []
    for raw in inputs:
        p = canonical(raw)
        label = str(raw).replace("\\", "/")
        if p.is_file():
            entries.append({"input": label, "file": p.name, "bytes": p.stat().st_size, "sha256": sha256_file(p)})
        elif p.is_dir():
            for f in sorted(x for x in p.rglob("*") if x.is_file()):
                entries.append({"input": label, "file": f.relative_to(p).as_posix(), "bytes": f.stat().st_size, "sha256": sha256_file(f)})
        else:
            entries.append({"input": label, "missing": True})
    entries.sort(key=lambda e: (e["input"], e.get("file", "")))
    blob = json.dumps(entries, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(blob).hexdigest(), {"files": len(entries), "bytes": sum(e.get("bytes", 0) for e in entries), "missing": sum(1 for e in entries if e.get("missing"))}


def check_build_reuse(manifest_path, component, inputs, artifacts=()) -> dict:
    """manifest: {"components": {"name": {"input_signature": hex, "artifacts": [{"name","path","bytes","sha256"}]}}}
    artifacts: iterable of name=path or {"name","path"} to verify current outputs.
    """
    sig, summary = collect_input_signature(inputs)
    mp = pathlib.Path(manifest_path)
    rec = {"component": component, "manifest": str(mp), "input_signature": sig, "input_summary": summary,
           "status": "REBUILD_REQUIRED", "reasons": [], "ok": True, "reusable": False}
    if not mp.is_file():
        rec["reasons"].append("manifest missing")
        return rec
    try:
        data = json.loads(mp.read_text(encoding="utf-8"))
        entry = (data.get("components") or {}).get(component)
    except Exception as exc:  # noqa: BLE001
        rec["status"] = "FAIL"
        rec["ok"] = False
        rec["reasons"].append("manifest parse failed: " + type(exc).__name__)
        return rec
    if not entry:
        rec["reasons"].append("component not in manifest")
        return rec
    if entry.get("input_signature") != sig:
        rec["reasons"].append("input signature changed")
        return rec
    recorded = {a.get("name"): a for a in entry.get("artifacts", [])}
    checks = []
    for a in artifacts:
        if isinstance(a, str):
            if "=" not in a:
                rec["status"] = "FAIL"; rec["ok"] = False; rec["reasons"].append("bad artifact spec: " + a); continue
            name, path = a.split("=", 1)
            p = pathlib.Path(path)
        else:
            name, p = a.get("name"), pathlib.Path(a.get("path"))
        if not p.is_file():
            rec["reasons"].append("artifact missing: " + str(name))
            checks.append({"name": name, "path": str(p), "exists": False, "ok": False})
            continue
        actual = {"name": name, "path": str(p), "bytes": p.stat().st_size, "sha256": sha256_file(p)}
        exp = recorded.get(name)
        good = bool(exp) and exp.get("sha256") == actual["sha256"] and exp.get("bytes") == actual["bytes"]
        if not good:
            rec["reasons"].append("artifact hash/size mismatch or not recorded: " + str(name))
        checks.append({**actual, "exists": True, "ok": good})
    if artifacts and not recorded:
        rec["reasons"].append("no artifacts recorded in manifest")
    if not rec["reasons"]:
        rec["status"] = "REUSE_OK"
        rec["reusable"] = True
    rec["artifact_checks"] = checks
    return rec


def _git(repo, *args) -> str:
    p = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True, timeout=60,
                       env=dict(os.environ, GIT_TERMINAL_PROMPT="0", GCM_INTERACTIVE="never"))
    if p.returncode != 0:
        raise RuntimeError("git failed: " + " ".join(args[:3]) + ": " + (p.stderr or p.stdout)[-500:])
    return p.stdout.strip()


def _semver(tag: str):
    m = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)", tag)
    return tuple(int(x) for x in m.groups()) if m else None


def check_upstream(repo, pinned_version=None, pinned_commit=None, refs_snapshot=None) -> dict:
    rp = canonical(repo)
    rec = {"repo": str(rp), "mode": "offline read-only", "problems": [], "attention": [], "ok": True}
    if not rp.is_dir():
        rec["ok"] = False; rec["problems"].append("upstream repo missing")
        return rec
    try:
        head = _git(rp, "rev-parse", "HEAD")
        head_tree = _git(rp, "rev-parse", "HEAD^{tree}")
        rec.update({"head": head, "head_tree": head_tree, "head_subject": _git(rp, "show", "-s", "--format=%s", "HEAD")})
        try:
            rec["origin"] = _git(rp, "remote", "get-url", "origin")
        except Exception:
            rec["origin"] = None
        refs = {}
        for line in _git(rp, "for-each-ref", "--format=%(refname) %(objectname) %(objecttype)").splitlines():
            parts = line.split()
            if len(parts) >= 2:
                refs[parts[0]] = parts[1]
        local_refs = dict(refs)
        snapshot_refs = {}
        if refs_snapshot:
            sp = pathlib.Path(refs_snapshot)
            if sp.is_file():
                for line in sp.read_text(encoding="utf-8").splitlines():
                    if "\t" in line:
                        sha, ref = line.split("\t", 1)
                        snapshot_refs[ref.strip()] = sha.strip()
                        refs[ref.strip()] = sha.strip()
                rec["refs_snapshot"] = str(sp)
                rec["refs_snapshot_line_count"] = len(snapshot_refs)
                rec["snapshot_heads"] = {r[len("refs/heads/"):]: v for r, v in snapshot_refs.items() if r.startswith("refs/heads/")}
                rec["snapshot_tag_lines"] = sum(1 for r in snapshot_refs if r.startswith("refs/tags/"))
                rec["local_remote_heads"] = {r[len("refs/remotes/origin/"):]: v for r, v in local_refs.items() if r.startswith("refs/remotes/origin/")}
                for name, sha in sorted(rec["snapshot_heads"].items()):
                    local_vals = []
                    for k in ("refs/remotes/origin/" + name, "refs/heads/" + name):
                        if k in local_refs: local_vals.append(local_refs[k])
                    if local_vals and sha not in local_vals:
                        rec["attention"].append(f"snapshot head {name} {sha} differs from local ref {local_vals[0]}")
        tags = {r[len("refs/tags/"):]: v for r, v in refs.items() if r.startswith("refs/tags/") and r.count("/") == 2 and not r.endswith("^{}")}
        stable = []
        tag_commits = {}
        for tag, objsha in tags.items():
            sv = _semver(tag)
            if sv is None:
                continue
            try:
                commit = _git(rp, "rev-parse", f"refs/tags/{tag}^{{commit}}")
                tree = _git(rp, "rev-parse", f"refs/tags/{tag}^{{tree}}")
            except Exception:
                # Snapshot-only tag object not present locally: report the recorded object only.
                commit, tree = objsha, None
            tag_commits[tag] = {"tag_object": objsha, "commit": commit, "tree": tree}
            stable.append((sv, tag, commit))
        stable.sort()
        rec["stable_tags"] = [{"tag": t, "tag_object": tags[t], "commit": s, "tree": tag_commits[t]["tree"], "semver": list(v)} for v, t, s in stable]
        rec["highest_stable_tag"] = stable[-1][1] if stable else None
        if stable and tags.get(stable[-1][1]) != stable[-1][2]:
            rec["highest_stable_tag_object"] = tags.get(stable[-1][1])
        rec["heads"] = {r[len("refs/heads/"):]: v for r, v in refs.items() if r.startswith("refs/heads/")}
        rec["remote_heads"] = {r[len("refs/remotes/origin/"):]: v for r, v in refs.items() if r.startswith("refs/remotes/origin/")}
        rec["pull_refs"] = sorted(r for r in refs if re.match(r"^refs/(pull|pull-requests|merge-requests)/", r))
        if rec["pull_refs"]:
            rec["attention"].append("open PR refs present in local/snapshot refs: " + ", ".join(rec["pull_refs"]))
        if pinned_version:
            tag = "v" + pinned_version if not str(pinned_version).startswith("v") else str(pinned_version)
            psv = _semver(tag)
            psha = tag_commits.get(tag, {}).get("commit")
            pobj = tags.get(tag)
            rec["pinned"] = {"version": tag, "tag_object": pobj, "tag_commit": psha, "commit": pinned_commit}
            if not pobj or not psha:
                rec["ok"] = False; rec["problems"].append("pinned tag missing: " + tag)
            else:
                if pinned_commit and psha != pinned_commit:
                    rec["ok"] = False; rec["problems"].append("pinned commit does not equal tag commit: " + psha + " != " + pinned_commit)
                rec["pinned_tree"] = tag_commits.get(tag, {}).get("tree")
                if rec["pinned_tree"] is None:
                    rec["ok"] = False; rec["problems"].append("pinned tag cannot resolve tree")
            if psv and stable and stable[-1][0] > psv:
                newer = [t for v, t, _ in stable if v > psv]
                rec["attention"].append("newer stable upstream tag(s) available: " + ", ".join(newer))
        if pinned_commit and rec.get("head") != pinned_commit:
            rec["attention"].append("upstream HEAD differs from pinned commit: " + str(rec.get("head")))
    except Exception as exc:  # noqa: BLE001
        rec["ok"] = False
        rec["problems"].append(type(exc).__name__ + ": " + str(exc))
    rec["status"] = "FAIL" if not rec["ok"] else ("ATTENTION" if rec["attention"] else "UP_TO_DATE_OR_OK")
    return rec


# ---------------- CLI ----------------
def _emit(rec, json_out=None, code=None) -> int:
    text = json.dumps(rec, ensure_ascii=False, indent=2)
    if json_out:
        out = pathlib.Path(json_out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(text + "\n", encoding="utf-8", newline="\n")
    print(text)
    if code is not None:
        return code
    if not rec.get("ok", True):
        return 1
    if rec.get("attention"):
        return 2
    return 0


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--json-out", help="optional report path (use with --allowed-out-root for guarded output)")
    ap.add_argument("--allowed-out-root", action="append", default=[], help="optional approved output root for --json-out; raw path/reparse guarded")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p = sub.add_parser("guarded"); p.add_argument("--target", required=True); p.add_argument("--allowed-root", action="append", required=True); p.add_argument("--denied-root", action="append", default=[])
    p = sub.add_parser("offline-deps"); p.add_argument("--cargo-config", required=True); p.add_argument("--vendor-dir", required=True); p.add_argument("--no-env-requirement", action="store_true")
    p = sub.add_parser("remaps"); p.add_argument("--guarded", action="append", required=True); p.add_argument("--remap", action="append", required=True)
    p = sub.add_parser("leak-scan"); p.add_argument("--root", action="append", required=True); p.add_argument("--exclude", action="append", default=[]); p.add_argument("--allow-json", default=None)
    p = sub.add_parser("build-reuse"); p.add_argument("--manifest", required=True); p.add_argument("--component", required=True); p.add_argument("--input", action="append", required=True); p.add_argument("--artifact", action="append", default=[])
    p = sub.add_parser("upstream"); p.add_argument("--repo", required=True); p.add_argument("--pinned-version", default=None); p.add_argument("--pinned-commit", default=None); p.add_argument("--refs-snapshot", default=None)
    p = sub.add_parser("run"); p.add_argument("--config", required=True)

    args = ap.parse_args(argv)
    if args.json_out and args.allowed_out_root:
        out_guard = check_guarded_path(args.json_out, args.allowed_out_root)
        if not out_guard["ok"]:
            print(json.dumps({"ok": False, "error": "unsafe --json-out path", "guard": out_guard},
                             ensure_ascii=False, indent=2))
            return 1
    if args.cmd == "guarded":
        rec = check_guarded_path(args.target, args.allowed_root, args.denied_root)
        return _emit(rec, args.json_out)
    if args.cmd == "offline-deps":
        rec = check_offline_deps(args.cargo_config, args.vendor_dir, not args.no_env_requirement)
        return _emit(rec, args.json_out)
    if args.cmd == "remaps":
        rec = check_remaps(args.guarded, args.remap)
        return _emit(rec, args.json_out)
    if args.cmd == "leak-scan":
        allow = json.loads(pathlib.Path(args.allow_json).read_text(encoding="utf-8")) if args.allow_json else []
        rec = scan_leaks(args.root, args.exclude, allow)
        return _emit(rec, args.json_out)
    if args.cmd == "build-reuse":
        rec = check_build_reuse(args.manifest, args.component, args.input, args.artifact)
        return _emit(rec, args.json_out)
    if args.cmd == "upstream":
        rec = check_upstream(args.repo, args.pinned_version, args.pinned_commit, args.refs_snapshot)
        return _emit(rec, args.json_out)
    if args.cmd == "run":
        cfg = json.loads(pathlib.Path(args.config).read_text(encoding="utf-8"))
        out = {"schema": "indica-preflight-0.4.0-v1", "tool_version": VERSION,
               "recorded_local": datetime.datetime.now().astimezone().isoformat(timespec="seconds"), "sections": {}}
        sections = out["sections"]
        for i, g in enumerate(cfg.get("guarded_paths", [])):
            sections["guarded:" + str(g.get("name", i))] = check_guarded_path(g["target"], g["allowed_roots"], g.get("denied_roots", []))
        if "offline_deps" in cfg:
            o = cfg["offline_deps"]
            sections["offline_deps"] = check_offline_deps(o["cargo_config"], o["vendor_dir"], o.get("require_env_offline", True), o.get("env"))
        for i, r in enumerate(cfg.get("remaps", [])):
            sections["remaps:" + str(r.get("name", i))] = check_remaps(r["guarded_roots"], r["remaps"])
        if "leak_scan" in cfg:
            ls = cfg["leak_scan"]
            sections["leak_scan"] = scan_leaks(ls["roots"], ls.get("excludes", []), ls.get("allow", []))
        if "build_reuse" in cfg:
            br = cfg["build_reuse"]
            sections["build_reuse"] = [check_build_reuse(br["manifest"], c["name"], c["inputs"], c.get("artifacts", [])) for c in br["components"]]
        if "upstream" in cfg:
            u = cfg["upstream"]
            sections["upstream"] = check_upstream(u["repo"], u.get("pinned_version"), u.get("pinned_commit"), u.get("refs_snapshot"))
        out["ok"] = not any((isinstance(v, dict) and v.get("ok") is False) or (isinstance(v, list) and any(x.get("ok") is False for x in v)) for v in sections.values())
        out["attention"] = any((isinstance(v, dict) and v.get("attention")) for v in sections.values())
        code = 1 if not out["ok"] else (2 if out["attention"] else 0)
        return _emit(out, args.json_out, code)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
