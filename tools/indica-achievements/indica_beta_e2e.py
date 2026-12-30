#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Synthetic E2E for the Indica 0.4.0 achievements pipeline.

Drives the real slices over disposable temp directories only:
  capture_to_bridge (raw progressUpdate JSON -> pending event files)
  AchievementsBridge.Pump via the launcher's achievements test harness
     (pending -> verified per-profile store + ack ledger, 60s quiet initial sync)
  achievement_notice selection/showed ledger via its test-only probe
     (ack ledger -> localized toast offers, one per genuine persisted unlock)
  Launcher store/snapshot/completion readback through the same harness.

No live game, launcher UI, network, personal data, or production paths are used.
Fixtures are synthetic sentinel payloads under the test fixtures directory.
"""
import argparse
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

TITLE = "7952987A"


def die(message):
    raise AssertionError(message)


def run(cmd, cwd=None, env=None, timeout=600):
    merged = os.environ.copy()
    if env:
        merged.update(env)
    merged.setdefault("CARGO_NET_OFFLINE", "true")
    proc = subprocess.run(cmd, cwd=str(cwd) if cwd else None, env=merged,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
    out = proc.stdout.decode("utf-8", "replace")
    err = proc.stderr.decode("utf-8", "replace")
    return proc.returncode, out, err


def _find_marker(out, prefix):
    for line in out.splitlines():
        idx = line.find(prefix)
        if idx >= 0:
            return line[idx + len(prefix):].strip()
    die("missing output marker %r in:\n%s" % (prefix, out[-4000:]))


def parse_json_after(out, prefix):
    return json.loads(_find_marker(out, prefix))


def parse_kv_after(out, prefix):
    found = {}
    for token in _find_marker(out, prefix).split():
        if "=" in token:
            k, v = token.split("=", 1)
            found[k] = v
    return found


def parse_line_after(out, prefix):
    return _find_marker(out, prefix)


def parse_entries(out):
    entries = {}
    for line in out.splitlines():
        line = line.strip()
        if line.startswith("BETA_E2E_ENTRY "):
            kv = {}
            for token in line[len("BETA_E2E_ENTRY "):].split():
                if "=" in token:
                    k, v = token.split("=", 1)
                    kv[k] = v
            entries[int(kv["id"])] = {
                "percent": int(kv["percent"]),
                "unlocked": None if kv["unlocked"] == "-" else kv["unlocked"],
                "last": None if kv["last"] == "-" else kv["last"],
            }
    return entries


class E2E:
    def __init__(self, root, launcher, fixtures, work, target):
        self.root = pathlib.Path(root).resolve()
        self.worktree = self.root / "source"
        self.engine = self.worktree / "engine"
        self.launcher = pathlib.Path(launcher).resolve()
        self.fixtures = pathlib.Path(fixtures).resolve()
        self.work = pathlib.Path(work).resolve()
        self.target = pathlib.Path(target).resolve() if target else (self.root / "target")
        self.checks = 0

    def check(self, ok, message):
        self.checks += 1
        if not ok:
            die(message)

    def cargo_env(self, extra=None):
        env = {"CARGO_TARGET_DIR": str(self.target), "CARGO_NET_OFFLINE": "true"}
        if extra:
            env.update(extra)
        return env

    def capture(self, fixture_name, bridge, session, observed, fixture2=None, observed2=None):
        env = self.cargo_env({
            "INDICA_BETA_E2E_FIXTURE": str(self.fixtures / fixture_name),
            "INDICA_BETA_E2E_BRIDGE": str(bridge),
            "INDICA_BETA_E2E_SESSION": session,
            "INDICA_BETA_E2E_OBSERVED": observed,
        })
        if fixture2:
            env["INDICA_BETA_E2E_FIXTURE2"] = str(self.fixtures / fixture2)
            env["INDICA_BETA_E2E_OBSERVED2"] = observed2
        code, out, err = run(["cargo", "test", "--locked", "--offline", "-p", "coroq-hle",
                              "--test", "indica_beta_e2e_probe", "indica_beta_e2e_capture_probe",
                              "--", "--nocapture", "--test-threads=1"],
                             cwd=self.engine, env=env)
        if code != 0:
            die("capture probe failed (%s):\n%s\n%s" % (fixture_name, out[-3000:], err[-3000:]))
        kv = parse_kv_after(out, "INDICA_BETA_E2E_CAPTURE ")
        return int(kv["written"]), int(kv.get("written_first", kv["written"])), int(kv.get("written_second", "0"))

    def toasts(self, bridge, session, label):
        env = self.cargo_env({
            "INDICA_BETA_E2E_BRIDGE": str(bridge),
            "INDICA_BETA_E2E_SESSION": session,
            "INDICA_BETA_E2E_LABEL": label,
        })
        code, out, err = run(["cargo", "test", "--locked", "--offline", "-p", "coroq-hle",
                              "--lib", "indica_beta_e2e_toast_probe", "--", "--nocapture", "--test-threads=1"],
                             cwd=self.engine, env=env)
        if code != 0:
            die("toast probe failed (%s):\n%s\n%s" % (label, out[-3000:], err[-3000:]))
        payload = parse_json_after(out, "INDICA_BETA_E2E_TOASTS ")
        if payload.get("label") != label:
            die("toast probe label mismatch: %r != %r" % (payload.get("label"), label))
        return payload["toasts"]

    def harness(self, e2e_dir, now, profile_folder=None, profile_id=None):
        profile = self.work / "selftest-profiles" / ("p-" + uuid_name(now, e2e_dir, profile_id))
        profile.mkdir(parents=True, exist_ok=True)
        env = os.environ.copy()
        env.update({
            "COROQ_PROFILE_DIR": str(profile),
            "COROQ_TEST_HEADLESS": "1",
            "COROQ_LAUNCHER_UPDATES": "0",
            "INDICA_BETA_E2E_DIR": str(e2e_dir),
            "INDICA_BETA_E2E_NOW": now,
        })
        if profile_folder:
            env["INDICA_BETA_E2E_PROFILE_FOLDER"] = str(profile_folder)
        if profile_id:
            env["INDICA_BETA_E2E_PROFILE_ID"] = profile_id
        proc = subprocess.run([str(self.launcher), "--self-test", "achievementsBetaE2E"],
                              cwd=str(self.worktree / "launcher"), env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=180)
        out = proc.stdout.decode("utf-8", "replace")
        err = proc.stderr.decode("utf-8", "replace")
        if proc.returncode != 0 or err.strip():
            die("launcher E2E harness failed (%s):\n%s\n%s" % (now, out[-3000:], err[-3000:]))
        return {
            "pump": parse_kv_after(out, "BETA_E2E_PUMP "),
            "snapshot": parse_kv_after(out, "BETA_E2E_SNAPSHOT "),
            "completion": parse_kv_after(out, "BETA_E2E_COMPLETION "),
            "entries": parse_entries(out),
            "bridge": parse_line_after(out, "BETA_E2E_BRIDGE "),
            "store": parse_line_after(out, "BETA_E2E_STORE "),
        }

    def read_acks(self, bridge):
        path = pathlib.Path(bridge) / "acks" / "acks.json"
        if not path.exists():
            return []
        return json.loads(path.read_text(encoding="utf-8"))["acks"]

    def read_store(self, path):
        return json.loads(pathlib.Path(path).read_text(encoding="utf-8"))

    def acks_of(self, acks, session):
        return [a for a in acks if a["session_id"] == session]

    def scenario_main(self):
        main = self.work / "main"
        main.mkdir(parents=True)
        bridge = main / "data" / "achievements-bridge"
        store_path = main / "home" / "achievements" / "achievements.json"
        s1 = "11111111111111111111111111111111"
        written, _, _ = self.capture("raw_progress.json", bridge, s1, "2026-12-27T20:00:00Z")
        self.check(written == 5, "capture parses/writes 5 initial events (got %d)" % written)
        pending = sorted((bridge / "pending").glob("*.json"))
        self.check(len(pending) == 5, "5 pending files written")
        for p in pending:
            raw = p.read_text(encoding="utf-8")
            self.check(p.name.startswith(s1 + "-"), "pending event filename session-sequence: " + p.name)
            self.check("SYNTHETIC" not in raw and "RAW_URL" not in raw and "authorization" not in raw
                       and "request_url" not in raw and "reported_at_utc" not in raw and "9999" not in raw,
                       "pending event contains no raw payload/URL/header/host fields")
            doc = json.loads(raw)
            self.check(set(doc.keys()) == {"schema", "event_id", "session_id", "title_id", "achievement_id",
                                           "percent", "observed_at_utc", "sequence", "source"},
                       "pending event has exactly nine normalized fields")
            self.check(doc["title_id"] == TITLE and doc["source"] == "engine_local", "pending title/source")
        # 1. Initial mixed batch at clock T0 starts quiet window (T0 = pump clock, first accepted event).
        r1 = self.harness(main, "2026-12-27T20:00:01Z")
        p = r1["pump"]
        self.check(p["seen"] == "5" and p["persisted"] == "5" and p["ignored"] == "0" and p["rejected"] == "0" and p["acks"] == "5",
                   "initial quiet pump: %r" % p)
        e = r1["entries"]
        self.check(e[1] == {"percent": 25, "unlocked": None, "last": "2026-12-27T20:00:00Z"}, "quiet id1 25 null: %r" % e.get(1))
        self.check(e[2]["percent"] == 42 and e[2]["unlocked"] is None, "quiet id2 floor 42 null: %r" % e.get(2))
        self.check(e[3]["percent"] == 100 and e[3]["unlocked"] is None, "quiet first-seen 100 id3 null: %r" % e.get(3))
        self.check(e[4]["percent"] == 0 and e[4]["unlocked"] is None, "quiet clamp 0 id4 null: %r" % e.get(4))
        self.check(e[5]["percent"] == 100 and e[5]["unlocked"] is None, "quiet clamp 100 id5 null: %r" % e.get(5))
        self.check(r1["completion"]["unlocked"] == "0" and r1["completion"]["base"] == "2" and r1["completion"]["at"] == "-",
                   "quiet completion: %r" % r1["completion"])
        self.check(pathlib.Path(r1["store"]).resolve() == store_path.resolve(), "main store path")
        st = self.read_store(store_path)
        self.check(st["seeded_quiet_import"] is False and st["quiet_window_started_at_utc"] == "2026-12-27T20:00:01Z",
                   "initial quiet state persisted: %r/%r" % (st.get("seeded_quiet_import"), st.get("quiet_window_started_at_utc")))
        self.check(all(v["unlocked_at_utc"] is None for v in st["entries"].values()), "no quiet unlock dates invented")
        acks = self.acks_of(self.read_acks(bridge), s1)
        self.check(len(acks) == 5 and all(a["status"] == "persisted" and a["unlock"] is False and a["unlocked_at_utc"] is None for a in acks),
                   "quiet acks persisted unlock=false/null: %r" % acks)
        self.check(self.toasts(bridge, s1, "initial") == [], "zero toasts for quiet initial batch")
        print("SCENARIO initial_quiet_batch PASS checks=%d" % self.checks)

        # 2. Inside quiet window (elapsed 30s): fresh 100 and partial stay quiet.
        s2 = "22222222222222222222222222222222"
        written, _, _ = self.capture("raw_mid.json", bridge, s2, "2026-12-27T20:00:30Z")
        self.check(written == 2, "mid quiet capture writes 2")
        r2 = self.harness(main, "2026-12-27T20:00:31Z")
        self.check(r2["pump"]["seen"] == "2" and r2["pump"]["persisted"] == "2" and r2["pump"]["acks"] == "2", "mid quiet pump: %r" % r2["pump"])
        self.check(r2["entries"][7]["percent"] == 100 and r2["entries"][7]["unlocked"] is None, "id7 quiet 100 null")
        self.check(r2["entries"][8]["percent"] == 30 and r2["entries"][8]["unlocked"] is None, "id8 quiet 30 null")
        st = self.read_store(store_path)
        self.check(st["seeded_quiet_import"] is False and st["quiet_window_started_at_utc"] == "2026-12-27T20:00:01Z", "anchor unchanged mid-window")
        acks = self.acks_of(self.read_acks(bridge), s2)
        self.check(len(acks) == 2 and all(a["status"] == "persisted" and not a["unlock"] and a["unlocked_at_utc"] is None for a in acks),
                   "mid quiet acks unlock false/null")
        self.check(self.toasts(bridge, s2, "quiet_mid") == [], "no toast mid quiet window")
        print("SCENARIO inside_quiet_window PASS checks=%d" % self.checks)

        # 3. Boundary: T0+59s quiet; exactly T0+60s (20:01:01Z) after window -> fresh first-seen 100 unlocks observed UTC + one toast.
        s3 = "33333333333333333333333333333333"
        self.check(self.capture("raw_fresh9.json", bridge, s3, "2026-12-27T20:01:00Z")[0] == 1, "capture fresh id9")
        r3 = self.harness(main, "2026-12-27T20:01:00Z")
        self.check(r3["entries"][9]["percent"] == 100 and r3["entries"][9]["unlocked"] is None, "T0+59s still quiet")
        self.check(self.read_store(store_path)["seeded_quiet_import"] is False, "seeded false at T0+59s")
        acks3 = self.acks_of(self.read_acks(bridge), s3)
        self.check(len(acks3) == 1 and acks3[0]["status"] == "persisted" and not acks3[0]["unlock"], "T0+59s ack unlock false")
        self.check(self.toasts(bridge, s3, "boundary_before") == [], "no toast T0+59s")

        s4 = "44444444444444444444444444444444"
        self.check(self.capture("raw_fresh10.json", bridge, s4, "2026-12-27T20:01:01Z")[0] == 1, "capture fresh id10")
        r4 = self.harness(main, "2026-12-27T20:01:01Z")
        self.check(r4["pump"]["persisted"] == "1" and r4["pump"]["acks"] == "1", "boundary pump persists fresh 100")
        self.check(r4["entries"][10]["percent"] == 100 and r4["entries"][10]["unlocked"] == "2026-12-27T20:01:01Z",
                   "T0+60s fresh first-seen 100 gets observed UTC: %r" % r4["entries"].get(10))
        st = self.read_store(store_path)
        self.check(st["seeded_quiet_import"] is True and st["quiet_window_started_at_utc"] == "2026-12-27T20:00:01Z",
                   "seeded true persisted, original anchor kept")
        acks4 = self.acks_of(self.read_acks(bridge), s4)
        self.check(len(acks4) == 1 and acks4[0]["status"] == "persisted" and acks4[0]["unlock"] is True
                   and acks4[0]["unlocked_at_utc"] == "2026-12-27T20:01:01Z" and acks4[0]["observed_at_utc"] == "2026-12-27T20:01:01Z",
                   "T0+60s unlock ack: %r" % acks4)
        toasts = self.toasts(bridge, s4, "boundary_after")
        self.check(len(toasts) == 1 and toasts[0]["id"] == "ach-unlock-" + acks4[0]["event_id"] and toasts[0]["version"] == "1" and len(toasts[0]["texts"]) == 9,
                   "one localized toast for fresh post-window 100: %r" % toasts)
        self.check(all(v.strip() and "{" not in v for _, v in toasts[0]["texts"]), "localized toast texts filled")
        self.check(self.toasts(bridge, s4, "boundary_replay") == [], "shown ledger prevents second toast")
        print("SCENARIO boundary_59_60 PASS checks=%d" % self.checks)

        # 4. Replay initial batch after seeded: ignored, byte-identical store, no backfill/toast.
        before = store_path.read_bytes()
        s5 = "55555555555555555555555555555555"
        self.check(self.capture("raw_progress.json", bridge, s5, "2026-12-27T20:02:00Z")[0] == 5, "replay capture")
        r5 = self.harness(main, "2026-12-27T20:02:01Z")
        self.check(r5["pump"]["seen"] == "5" and r5["pump"]["persisted"] == "0" and r5["pump"]["ignored"] == "5"
                   and r5["pump"]["acks"] == "5", "replay ignored: %r" % r5["pump"])
        self.check(store_path.read_bytes() == before, "replay leaves store byte-identical")
        self.check(self.read_store(store_path)["seeded_quiet_import"] is True, "replay keeps seeded true")
        self.check(all(not a["unlock"] for a in self.acks_of(self.read_acks(bridge), s5)), "replay acks unlock false")
        self.check(self.toasts(bridge, s5, "replay") == [], "no replay toast")
        print("SCENARIO replay_no_backfill PASS checks=%d" % self.checks)

        # 5. After window: fresh first-seen 100 and stored partial->100 each get observed UTC + one notice; observed != pump clock proves timestamp honesty.
        s6 = "66666666666666666666666666666666"
        self.check(self.capture("raw_fresh6.json", bridge, s6, "2026-12-27T20:05:00Z")[0] == 1, "capture fresh id6")
        r6 = self.harness(main, "2026-12-27T20:08:30Z")
        self.check(r6["entries"][6]["percent"] == 100 and r6["entries"][6]["unlocked"] == "2026-12-27T20:05:00Z",
                   "post-seeded fresh 100 uses observed UTC not pump clock: %r" % r6["entries"].get(6))
        acks6 = self.acks_of(self.read_acks(bridge), s6)
        self.check(len(acks6) == 1 and acks6[0]["unlock"] is True and acks6[0]["unlocked_at_utc"] == "2026-12-27T20:05:00Z", "fresh 100 unlock ack")
        t6 = self.toasts(bridge, s6, "fresh_after_window")
        self.check(len(t6) == 1 and t6[0]["id"] == "ach-unlock-" + acks6[0]["event_id"], "one notice for post-window fresh 100")

        s7 = "77777777777777777777777777777777"
        self.check(self.capture("raw_order_b.json", bridge, s7, "2026-12-27T20:06:00Z")[0] == 1, "capture partial id1->100")
        r7 = self.harness(main, "2026-12-27T20:06:01Z")
        self.check(r7["entries"][1]["percent"] == 100 and r7["entries"][1]["unlocked"] == "2026-12-27T20:06:00Z",
                   "post-window partial->100 date observed: %r" % r7["entries"].get(1))
        acks7 = self.acks_of(self.read_acks(bridge), s7)
        self.check(len(acks7) == 1 and acks7[0]["unlock"] is True and acks7[0]["event_id"] == s7 + "-1", "partial->100 unlock ack")
        t7 = self.toasts(bridge, s7, "partial_after_window")
        self.check(len(t7) == 1 and t7[0]["id"] == "ach-unlock-" + acks7[0]["event_id"], "one notice for post-window partial->100")
        print("SCENARIO post_window_fresh_and_partial PASS checks=%d" % self.checks)

        # 6. Restart with seeded true: no new window, delayed pump clock keeps event observed date.
        before_restart = store_path.read_bytes()
        r8 = self.harness(main, "2026-12-27T20:07:00Z")
        self.check(r8["pump"]["seen"] == "0" and r8["pump"]["persisted"] == "0" and r8["pump"]["acks"] == "0", "restart no pending is no-op")
        self.check(store_path.read_bytes() == before_restart, "restart leaves store byte-identical")
        s8 = "88888888888888888888888888888888"
        self.check(self.capture("raw_fresh11.json", bridge, s8, "2026-12-27T20:09:00Z")[0] == 1, "capture fresh id11")
        r9 = self.harness(main, "2026-12-27T20:10:00Z")
        self.check(r9["entries"][11]["unlocked"] == "2026-12-27T20:09:00Z", "seeded restart fresh 100 observed UTC: %r" % r9["entries"].get(11))
        acks8 = self.acks_of(self.read_acks(bridge), s8)
        self.check(len(acks8) == 1 and acks8[0]["unlock"] is True, "seeded restart unlock ack")
        self.check(len(self.toasts(bridge, s8, "restart_fresh")) == 1, "seeded restart one toast")
        print("SCENARIO seeded_restart PASS checks=%d" % self.checks)

    def scenario_restart_window(self):
        restart = self.work / "restart"
        restart.mkdir(parents=True)
        bridge = restart / "data" / "achievements-bridge"
        store_path = restart / "home" / "achievements" / "achievements.json"
        s = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        self.check(self.capture("raw_progress.json", bridge, s, "2026-12-27T20:00:00Z")[0] == 5, "restart initial capture")
        self.harness(restart, "2026-12-27T20:00:01Z")
        st = self.read_store(store_path)
        self.check(st["seeded_quiet_import"] is False and st["quiet_window_started_at_utc"] == "2026-12-27T20:00:01Z", "window started")
        b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        self.check(self.capture("raw_fresh7.json", bridge, b, "2026-12-27T20:00:30Z")[0] == 1, "restart before-boundary capture")
        r = self.harness(restart, "2026-12-27T20:00:31Z")
        self.check(r["entries"][7]["unlocked"] is None and self.read_store(store_path)["seeded_quiet_import"] is False,
                   "restart before boundary continues window quiet")
        c = "cccccccccccccccccccccccccccccccc"
        self.check(self.capture("raw_fresh8.json", bridge, c, "2026-12-27T20:01:00Z")[0] == 1, "capture T0+59s")
        r = self.harness(restart, "2026-12-27T20:01:00Z")
        self.check(r["entries"][8]["unlocked"] is None and self.read_store(store_path)["seeded_quiet_import"] is False,
                   "restart at T0+59s still quiet")
        d = "dddddddddddddddddddddddddddddddd"
        self.check(self.capture("raw_fresh9.json", bridge, d, "2026-12-27T20:01:01Z")[0] == 1, "capture exact boundary")
        r = self.harness(restart, "2026-12-27T20:01:01Z")
        self.check(r["entries"][9]["unlocked"] == "2026-12-27T20:01:01Z", "exact T0+60s across restart unlocks")
        st = self.read_store(store_path)
        self.check(st["seeded_quiet_import"] is True and st["quiet_window_started_at_utc"] == "2026-12-27T20:00:01Z",
                   "seeded persisted with original anchor")
        acks = self.acks_of(self.read_acks(bridge), d)
        self.check(len(acks) == 1 and acks[0]["unlock"] is True and acks[0]["unlocked_at_utc"] == "2026-12-27T20:01:01Z", "boundary unlock ack")
        self.check(len(self.toasts(bridge, d, "restart_boundary")) == 1, "one toast at boundary after restart")
        e = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"
        self.check(self.capture("raw_fresh10.json", bridge, e, "2026-12-27T20:02:00Z")[0] == 1, "capture later fresh after seeded")
        r = self.harness(restart, "2026-12-27T20:02:01Z")
        self.check(r["entries"][10]["unlocked"] == "2026-12-27T20:02:00Z", "later fresh unlocks with observed UTC")
        self.check(len(self.toasts(bridge, e, "restart_later")) == 1, "one later toast")
        print("SCENARIO restart_before_at_after_boundary PASS checks=%d" % self.checks)

    def scenario_all54(self):
        complete = self.work / "complete"
        complete.mkdir(parents=True)
        bridge = complete / "data" / "achievements-bridge"
        store_path = complete / "home" / "achievements" / "achievements.json"
        s = "f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0"
        self.check(self.capture("raw_complete54.json", bridge, s, "2026-12-27T21:00:00Z")[0] == 54, "all-54 capture")
        r = self.harness(complete, "2026-12-27T21:00:01Z")
        p = r["pump"]
        self.check(p["seen"] == "54" and p["persisted"] == "54" and p["acks"] == "54", "all-54 quiet pump: %r" % p)
        self.check(len(r["entries"]) == 54 and all(v["percent"] == 100 and v["unlocked"] is None for v in r["entries"].values()),
                   "all-54 quiet stores 100/null dates")
        self.check(r["completion"]["unlocked"] == "1" and r["completion"]["base"] == "54" and r["completion"]["total"] == "54"
                   and r["completion"]["trophy"] == "1000" and r["completion"]["counted_base"] == "0" and r["completion"]["at"] == "-",
                   "all-54 derived trophy separate/null date: %r" % r["completion"])
        st = self.read_store(store_path)
        self.check(len(st["entries"]) == 54 and "1000" not in st["entries"] and st["seeded_quiet_import"] is False, "all-54 store shape")
        acks = self.read_acks(bridge)
        self.check(len(acks) == 54 and all(a["status"] == "persisted" and a["unlock"] is False and a["unlocked_at_utc"] is None for a in acks),
                   "all-54 zero unlock acks")
        self.check(self.toasts(bridge, s, "all54") == [], "all-54 zero toast flood")
        print("SCENARIO all54_quiet_trophy PASS checks=%d" % self.checks)

    def scenario_negative(self):
        negative = self.work / "negative"
        negative.mkdir(parents=True)
        bridge = negative / "data" / "achievements-bridge"
        for name in ["raw_malformed.json", "raw_bad_action.json", "raw_wrong_title.json", "raw_oversize.json"]:
            self.check(self.capture(name, bridge, "99999999999999999999999999999999", "2026-12-27T22:00:00Z")[0] == 0,
                       "negative raw rejected by capture: " + name)
        self.check(not list(bridge.glob("pending/*.json")), "no pending written for rejected raw")
        pending = bridge / "pending"
        pending.mkdir(parents=True, exist_ok=True)
        (pending / "bad-1.json").write_text('{"not":"a normalized event"}', encoding="utf-8")
        r = self.harness(negative, "2026-12-27T22:00:01Z")
        self.check(r["pump"]["seen"] == "1" and r["pump"]["rejected"] == "1" and r["pump"]["persisted"] == "0", "malformed pending rejected")
        acks = self.read_acks(bridge)
        self.check(len(acks) == 1 and acks[0]["status"] == "rejected" and not acks[0]["unlock"], "rejected ack unlock false")
        self.check(not list(pending.glob("*.json")), "malformed pending removed")
        self.check(self.toasts(bridge, "99999999999999999999999999999999", "negative") == [], "no toast for rejected pending")
        print("SCENARIO negative_payloads PASS checks=%d" % self.checks)

    def scenario_ordering(self):
        # Quiet ordering: seq 9 partial + seq 10 100 pending in first quiet sweep stay null/unlock false.
        quiet = self.work / "order-quiet"
        quiet.mkdir(parents=True)
        qbridge = quiet / "data" / "achievements-bridge"
        qs = "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a"
        written, w1, w2 = self.capture("raw_order_a.json", qbridge, qs, "2026-12-27T20:09:00Z",
                                       fixture2="raw_order_b.json", observed2="2026-12-27T20:10:00Z")
        self.check(written == 10 and w1 == 9 and w2 == 1, "capture writes 9+1 ordering events: %d/%d/%d" % (written, w1, w2))
        r = self.harness(quiet, "2026-12-27T20:00:01Z")
        self.check(r["pump"]["seen"] == "10" and r["pump"]["persisted"] == "10" and r["pump"]["acks"] == "10", "quiet ordering pump: %r" % r["pump"])
        self.check(r["entries"][1]["percent"] == 100 and r["entries"][1]["unlocked"] is None, "quiet ordering seq10 stays null date")
        qacks = self.acks_of(self.read_acks(qbridge), qs)
        q9 = [a for a in qacks if a["event_id"] == qs + "-9"][0]
        q10 = [a for a in qacks if a["event_id"] == qs + "-10"][0]
        self.check(q9["status"] == "persisted" and q9["percent"] == 50 and not q9["unlock"], "quiet seq9 persisted partial")
        self.check(q10["status"] == "persisted" and q10["percent"] == 100 and not q10["unlock"] and q10["unlocked_at_utc"] is None,
                   "quiet seq10 first 100 persisted unlock false/null")
        self.check(not any(a["unlock"] for a in qacks), "quiet ordering zero unlock acks")
        self.check(self.toasts(qbridge, qs, "order_quiet") == [], "quiet ordering zero toasts")

        # Seeded ordering: window started earlier, boundary elapsed; numeric order processes seq9 partial then seq10 100 -> one unlock/date/toast.
        seeded = self.work / "order-seeded"
        seeded.mkdir(parents=True)
        sbridge = seeded / "data" / "achievements-bridge"
        start_s = "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b"
        self.check(self.capture("raw_fresh6.json", sbridge, start_s, "2026-12-27T20:00:00Z")[0] == 1, "seed event capture")
        self.harness(seeded, "2026-12-27T20:00:01Z")
        os_ = "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c"
        written, w1, w2 = self.capture("raw_order_a.json", sbridge, os_, "2026-12-27T20:09:00Z",
                                       fixture2="raw_order_b.json", observed2="2026-12-27T20:10:00Z")
        self.check(written == 10 and w1 == 9 and w2 == 1, "seeded ordering capture")
        r = self.harness(seeded, "2026-12-27T20:10:02Z")
        self.check(r["pump"]["seen"] == "10" and r["pump"]["persisted"] == "10" and r["pump"]["acks"] == "10", "seeded ordering pump: %r" % r["pump"])
        self.check(r["entries"][1]["percent"] == 100 and r["entries"][1]["unlocked"] == "2026-12-27T20:10:00Z",
                   "seeded ordering seq10 unlock date observed: %r" % r["entries"].get(1))
        st = self.read_store(r["store"])
        self.check(st["seeded_quiet_import"] is True and st["quiet_window_started_at_utc"] == "2026-12-27T20:00:01Z", "seeded state persisted")
        oacks = self.acks_of(self.read_acks(sbridge), os_)
        o9 = [a for a in oacks if a["event_id"] == os_ + "-9"][0]
        o10 = [a for a in oacks if a["event_id"] == os_ + "-10"][0]
        self.check(o9["status"] == "persisted" and o9["percent"] == 50 and not o9["unlock"], "seeded seq9 partial persisted before seq10")
        self.check(o10["status"] == "persisted" and o10["percent"] == 100 and o10["unlock"] is True
                   and o10["unlocked_at_utc"] == "2026-12-27T20:10:00Z", "seeded seq10 unlock true/date observed")
        self.check(len([a for a in oacks if a["unlock"]]) == 1, "seeded ordering one unlock ack")
        ot = self.toasts(sbridge, os_, "order_seeded")
        self.check(len(ot) == 1 and ot[0]["id"] == "ach-unlock-" + os_ + "-10", "seeded ordering one toast for seq10: %r" % ot)
        print("SCENARIO numeric_ordering_quiet_and_seeded PASS checks=%d" % self.checks)

    def scenario_profiles(self):
        profiles = self.work / "profiles"
        profiles.mkdir(parents=True)
        fa, fb = profiles / "aaaaaaaaaaaa", profiles / "bbbbbbbbbbbb"
        fa.mkdir(); fb.mkdir()
        ida, idb = "aaaaaaaaaaaa", "bbbbbbbbbbbb"
        ba, bb = fa / "data" / "achievements-bridge", fb / "data" / "achievements-bridge"
        sa1, sa2 = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1", "a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2"
        sb1, sb2, sb3 = "b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1b1", "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2", "b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3b3"
        self.check(self.capture("raw_progress.json", ba, sa1, "2026-12-27T23:00:00Z")[0] == 5, "profile A capture")
        ra = self.harness(profiles, "2026-12-27T23:00:01Z", fa, ida)
        store_a = fa / "achievements" / "achievements.json"
        self.check(pathlib.Path(ra["store"]).resolve() == store_a.resolve() and pathlib.Path(ra["bridge"]).resolve() == ba.resolve()
                   and ra["snapshot"]["profile"] == ida, "profile A paths/profile")
        self.check(ra["entries"][1]["percent"] == 25 and ra["entries"][3]["unlocked"] is None, "profile A initial quiet")
        sa = self.read_store(store_a)
        self.check(sa["seeded_quiet_import"] is False and sa["quiet_window_started_at_utc"] == "2026-12-27T23:00:01Z", "profile A window anchor")
        self.check(not (fb / "achievements").exists(), "profile B store untouched by A")
        a_before = store_a.read_bytes()
        self.check(self.capture("raw_progress.json", bb, sb1, "2026-12-27T23:00:05Z")[0] == 5, "profile B capture")
        rb = self.harness(profiles, "2026-12-27T23:00:06Z", fb, idb)
        store_b = fb / "achievements" / "achievements.json"
        self.check(pathlib.Path(rb["store"]).resolve() == store_b.resolve() and pathlib.Path(rb["bridge"]).resolve() == bb.resolve()
                   and rb["snapshot"]["profile"] == idb, "profile B paths/profile")
        sb = self.read_store(store_b)
        self.check(sb["seeded_quiet_import"] is False and sb["quiet_window_started_at_utc"] == "2026-12-27T23:00:06Z", "profile B independent anchor")
        self.check(store_a.read_bytes() == a_before, "profile B pump leaves profile A store byte-identical")
        b_initial = store_b.read_bytes()
        # Advance profile A past its boundary: fresh 100 unlocks observed date; B remains byte-identical and quiet.
        self.check(self.capture("raw_fresh6.json", ba, sa2, "2026-12-27T23:01:01Z")[0] == 1, "profile A post-boundary capture")
        ra2 = self.harness(profiles, "2026-12-27T23:01:02Z", fa, ida)
        self.check(ra2["entries"][6]["unlocked"] == "2026-12-27T23:01:01Z" and self.read_store(store_a)["seeded_quiet_import"] is True,
                   "profile A seeded unlock")
        self.check(store_b.read_bytes() == b_initial, "profile B unchanged by profile A advance")
        self.check(self.capture("raw_fresh7.json", bb, sb2, "2026-12-27T23:01:00Z")[0] == 1, "profile B still-quiet capture")
        rb2 = self.harness(profiles, "2026-12-27T23:01:00Z", fb, idb)
        self.check(rb2["entries"][7]["unlocked"] is None and self.read_store(store_b)["seeded_quiet_import"] is False,
                   "profile B still quiet at its T0+54s")
        self.check(self.toasts(bb, sb2, "profile_b_quiet") == [], "no profile B toast during quiet")
        self.check(self.capture("raw_fresh8.json", bb, sb3, "2026-12-27T23:01:06Z")[0] == 1, "profile B boundary capture")
        rb3 = self.harness(profiles, "2026-12-27T23:01:06Z", fb, idb)
        self.check(rb3["entries"][8]["unlocked"] == "2026-12-27T23:01:06Z" and self.read_store(store_b)["seeded_quiet_import"] is True,
                   "profile B exact boundary unlock")
        aa = self.read_acks(ba)
        ab = self.read_acks(bb)
        self.check(any(a["unlock"] and a["session_id"] == sa2 for a in aa) and any(a["unlock"] and a["session_id"] == sb3 for a in ab),
                   "profile acks isolated")
        self.check(not any(a["session_id"].startswith("b") for a in aa) and not any(a["session_id"].startswith("a") for a in ab),
                   "no cross-profile ack leakage")
        self.check(not any(a["unlock"] and a["session_id"] == sb1 for a in ab), "profile B initial session no unlock")
        ta = self.toasts(ba, sa2, "profile_a_later")
        tb = self.toasts(bb, sb3, "profile_b_boundary")
        self.check(len(ta) == 1 and len(tb) == 1 and ta[0]["id"] != tb[0]["id"], "profile toasts isolated")
        print("SCENARIO profile_isolation PASS checks=%d" % self.checks)

    def run_all(self):
        self.scenario_main()
        self.scenario_restart_window()
        self.scenario_all54()
        self.scenario_negative()
        self.scenario_ordering()
        self.scenario_profiles()
        print("INDICA_BETA_E2E_ALL_PASS checks=%d" % self.checks)


def uuid_name(now, e2e_dir, profile_id):
    import hashlib
    h = hashlib.sha256(("%s|%s|%s" % (now, e2e_dir, profile_id)).encode("utf-8")).hexdigest()
    return h[:12]


def main(argv=None):
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default=".")
    parser.add_argument("--launcher", default=None)
    parser.add_argument("--fixtures", default=None)
    parser.add_argument("--work", default=None)
    parser.add_argument("--target", default=None)
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args(argv)
    root = pathlib.Path(args.root)
    launcher = args.launcher or (root / "coroq-desktop.exe")
    fixtures = args.fixtures or (root / "e2e" / "fixtures")
    work = args.work or tempfile.mkdtemp(prefix="indica-beta-e2e-")
    e2e = E2E(root, launcher, fixtures, work, args.target)
    try:
        e2e.run_all()
        return 0
    except Exception as exc:
        print("INDICA_BETA_E2E_FAIL: %s" % exc, file=sys.stderr)
        return 1
    finally:
        if not args.keep and not args.work:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
