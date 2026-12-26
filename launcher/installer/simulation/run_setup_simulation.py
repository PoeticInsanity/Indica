# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Isolated, temp-profile simulation of Indica Setup.

Runs the built IndicaSetup.exe against a fake Inno backend (sim_backend.cs) with
COROQ_PROFILE_DIR, COROQ_SETUP_REGISTRY_DIR, TMP and TEMP all pointing inside a temp
directory. Never touches the real registry, real AppData or Program Files.

  python launcher/installer/simulation/run_setup_simulation.py --setup PATH\\IndicaSetup.exe [--root TEMP_DIR]
"""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
VERSION = "0.3.3"
OWN = "{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}_is1"
DEFAULT_REL = Path("Local") / "Programs" / "Indica"


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def write(path, text):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def tree(root):
    root = Path(root)
    if not root.exists():
        return {}
    return {p.relative_to(root).as_posix(): sha256(p) for p in sorted(root.rglob("*")) if p.is_file()}


def seed_install(folder, version, extra=True):
    folder = Path(folder)
    files = [
        "Indica.exe", "coroq-desktop.exe", "native/coroq-engine.exe", "IndicaSetup.exe",
        "indica-files.json", ".indica-version",
    ]
    write(folder / "Indica.exe", f"launcher {version}\n")
    write(folder / "coroq-desktop.exe", f"desktop {version}\n")
    write(folder / "native" / "coroq-engine.exe", f"engine {version}\n")
    write(folder / "IndicaSetup.exe", f"front-end {version}\n")
    write(folder / ".indica-version", version)
    if extra:
        write(folder / "old-only.bin", "old file")
        files.insert(4, "old-only.bin")
    write(folder / "indica-files.json", json.dumps({"format": 1, "files": files}))


def read_registry(directory, name):
    path = Path(directory) / name
    if not path.is_file():
        return {}
    return json.loads(path.read_text(encoding="utf-8"))


def write_registry(directory, name, entries):
    path = Path(directory) / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(entries), encoding="utf-8")


def entry(folder, shown, version):
    folder = str(folder)
    return {
        "DisplayName": shown, "DisplayVersion": version, "InstallLocation": folder,
        "UninstallString": f'"{folder}\\IndicaSetup.exe" /uninstall /scope=user /target="{folder}"',
    }


def all_registry_entries(registry):
    found = []
    for name in ("user64.json", "user32.json", "machine64.json", "machine32.json"):
        for key, value in read_registry(registry, name).items():
            found.append((name, key, value))
    return found


def seed_common(profile):
    profile = Path(profile)
    for place in (profile / "Roaming", profile / "Local"):
        for name in ("Coroq", "Kelvaroq", "VODKA"):
            write(place / name / "settings", json.dumps({"schema_version": 2, "product": name}))
            write(place / name / "data" / "7952987A" / "saves" / "slot", f"save-{name}")
            write(place / name / "cache" / "pipelines.bin", f"cache-{name}")
    write(profile / "Roaming" / "Indica" / "settings", '{"schema_version":2,"language":"en"}')
    write(profile / "Roaming" / "Indica" / "saves-backup" / "keep", "keep")
    write(profile / "Local" / "Indica" / "data" / "7952987A" / "saves" / "slot", "save-indica")
    write(profile / "Local" / "Indica" / "cache" / "cache-key.txt", "cache")


def decoy_tree(profile):
    profile = Path(profile)
    out = {}
    for place in (profile / "Roaming", profile / "Local"):
        for name in ("Coroq", "Kelvaroq", "VODKA"):
            out[f"{place.name}/{name}"] = tree(place / name)
    return out


def data_files(profile):
    profile = Path(profile)
    return {
        "Roaming/Indica/settings": sha256(profile / "Roaming" / "Indica" / "settings"),
        "Roaming/Indica/saves-backup/keep": sha256(profile / "Roaming" / "Indica" / "saves-backup" / "keep"),
        "Local/Indica/data/7952987A/saves/slot": sha256(profile / "Local" / "Indica" / "data" / "7952987A" / "saves" / "slot"),
        "Local/Indica/cache/cache-key.txt": sha256(profile / "Local" / "Indica" / "cache" / "cache-key.txt"),
    }


class Case:
    def __init__(self, root, name, setup, backend, payload_dir):
        self.name = name
        self.dir = Path(root) / "cases" / name
        self.profile = self.dir / "profile"
        self.registry = self.dir / "registry"
        self.temp = self.dir / "temp"
        for folder in (self.profile, self.registry, self.temp):
            folder.mkdir(parents=True, exist_ok=True)
        self.setup = Path(setup)
        self.backend = Path(backend)
        self.payload = Path(payload_dir) / "Indica-Setup-sim.exe"
        self.payload.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(self.backend, self.payload)
        data = self.payload.read_bytes()
        json_path = self.payload.with_suffix(".json")
        json_path.write_text(json.dumps({
            "version": VERSION, "sha256": hashlib.sha256(data).hexdigest(), "size": len(data), "installed_bytes": 4096,
        }), encoding="utf-8")

    def env(self, mode="install", **extra):
        env = dict(os.environ)
        env.update({
            "COROQ_PROFILE_DIR": str(self.profile),
            "COROQ_SETUP_REGISTRY_DIR": str(self.registry),
            "TMP": str(self.temp), "TEMP": str(self.temp),
            "COROQ_SETUP_SIM_VERSION": VERSION,
            "COROQ_SETUP_SIM_MODE": mode,
            "COROQ_SETUP_DIAGNOSTICS": "1",
            "COROQ_SETUP_QUIET_STATUS": "0",
        })
        env.update(extra)
        return env

    def silent(self, extra=None, mode="install", env=None, setup=None, timeout=120):
        args = [str(setup or self.setup), "/S", "/PAYLOAD=" + str(self.payload), "/LANG=en"]
        if extra:
            args += list(extra)
        merged = self.env(mode)
        if env:
            merged.update(env)
        return subprocess.run(args, env=merged, capture_output=True, text=True, errors="replace", timeout=timeout)

    def default_folder(self):
        return self.profile / DEFAULT_REL

    def leftover_backups(self):
        return sorted(p.name for p in self.temp.glob("Indica-Setup-backup-*"))


def compile_backend(root):
    out = Path(root) / "bin" / "sim_backend.exe"
    out.parent.mkdir(parents=True, exist_ok=True)
    framework = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319"
    csc = framework / "csc.exe"
    command = [str(csc), "/nologo", "/target:exe", "/platform:x64", "/out:" + str(out),
               "/r:" + str(framework / "System.Web.Extensions.dll"), "/r:" + str(framework / "System.Core.dll"),
               str(HERE / "sim_backend.cs")]
    subprocess.run(command, check=True)
    return out


def case_selftest(setup, root):
    target = Path(root) / "selftest"
    if target.exists():
        shutil.rmtree(target)
    target.mkdir(parents=True)
    result = subprocess.run([str(setup), "--self-test", str(target)], timeout=120)
    log = target / "setup-simulation.log"
    text = log.read_text(encoding="utf-8") if log.is_file() else "(no log)"
    return result.returncode == 0 and "setup simulation: OK" in text, text


def case_fresh(c):
    seed_common(c.profile)
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    r = c.silent()
    assert r.returncode == 0, f"fresh exit {r.returncode} {r.stderr}"
    folder = c.default_folder()
    assert (folder / "Indica.exe").is_file() and (folder / "indica-files.json").is_file()
    assert (folder / ".indica-version").read_text(encoding="utf-8").strip() == VERSION
    entries = all_registry_entries(c.registry)
    assert len(entries) == 1 and entries[0][1] == OWN, f"single ARP entry expected: {entries}"
    value = entries[0][2]
    assert value["DisplayName"] == f"Indica {VERSION}" and value["DisplayVersion"] == VERSION
    assert os.path.normcase(value["InstallLocation"]) == os.path.normcase(str(folder))
    assert not (folder / "old-only.bin").exists()
    assert decoy_tree(c.profile) == decoys0, "decoys changed on fresh install"
    assert data_files(c.profile) == data0, "Indica data changed on fresh install"
    assert c.leftover_backups() == [], f"backup folders left: {c.leftover_backups()}"


def case_update_rc1(c):
    seed_common(c.profile)
    folder = c.profile / "Games" / "Indica One"
    seed_install(folder, "0.3.0 RC.1")
    write_registry(c.registry, "user32.json", {OWN: entry(folder, "Indica", "0.3.0 RC.1")})
    update = {"format": 1, "tag": "v0.3.0-test.40", "state": "staged", "install": str(folder), "helper": 0}
    update_path = c.profile / "Local" / "Indica" / "updates" / "update.json"
    write(update_path, json.dumps(update))
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    r = c.silent()
    assert r.returncode == 0, f"update exit {r.returncode} {r.stderr}"
    assert "INDICA-SIM launcher " + VERSION in (folder / "Indica.exe").read_text(encoding="utf-8")
    assert not (folder / "old-only.bin").exists(), "old-only file was not removed"
    assert not c.default_folder().exists(), "second copy created in default folder"
    assert not update_path.exists(), "staged update.json was not retired"
    entries = all_registry_entries(c.registry)
    assert len(entries) == 1 and entries[0][1] == OWN, f"single ARP entry expected: {entries}"
    value = entries[0][2]
    assert value["DisplayName"] == f"Indica {VERSION}" and value["DisplayVersion"] == VERSION
    assert os.path.normcase(value["InstallLocation"]) == os.path.normcase(str(folder))
    assert entries[0][0] == "user32.json", f"view of the existing entry should be kept: {entries[0][0]}"
    assert decoy_tree(c.profile) == decoys0 and data_files(c.profile) == data0
    assert c.leftover_backups() == []


def case_update_rc2(c):
    seed_common(c.profile)
    folder = c.profile / "Games" / "Indica RC2"
    seed_install(folder, "0.3.0 RC.2")
    write_registry(c.registry, "user64.json", {OWN: entry(folder, "Indica 0.3.0 RC.2", "0.3.0 RC.2")})
    update = {"format": 1, "tag": "v0.3.0-test.40", "state": "staged", "install": str(folder), "helper": 0}
    update_path = c.profile / "Local" / "Indica" / "updates" / "update.json"
    write(update_path, json.dumps(update))
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    r = c.silent()
    assert r.returncode == 0, f"RC2 update exit {r.returncode} {r.stderr}"
    assert "INDICA-SIM launcher " + VERSION in (folder / "Indica.exe").read_text(encoding="utf-8")
    assert not (folder / "old-only.bin").exists(), "old-only file was not removed"
    assert not c.default_folder().exists(), "second copy created in default folder"
    assert not update_path.exists(), "staged update.json was not retired"
    entries = all_registry_entries(c.registry)
    assert len(entries) == 1 and entries[0][1] == OWN, f"single ARP entry expected: {entries}"
    value = entries[0][2]
    assert value["DisplayName"] == f"Indica {VERSION}" and value["DisplayVersion"] == VERSION, value
    assert os.path.normcase(value["InstallLocation"]) == os.path.normcase(str(folder))
    assert entries[0][0] == "user64.json", f"view of the existing entry should be kept: {entries[0][0]}"
    assert decoy_tree(c.profile) == decoys0 and data_files(c.profile) == data0
    assert c.leftover_backups() == []


def case_update_views(c):
    for placement in ("user32.json", "user64.json", "machine32.json", "machine64.json"):
        for stale in c.registry.glob("*.json"):
            stale.unlink()
        seed_common(c.profile)
        folder = c.profile / "Games" / ("Indica " + placement.replace(".json", ""))
        if folder.exists():
            shutil.rmtree(folder)
        seed_install(folder, "0.3.0 RC.1")
        write_registry(c.registry, placement, {OWN: entry(folder, "Indica", "0.3.0 RC.1")})
        decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
        r = c.silent()
        assert r.returncode == 0, f"{placement}: update exit {r.returncode} {r.stderr}"
        assert "INDICA-SIM launcher " + VERSION in (folder / "Indica.exe").read_text(encoding="utf-8"), f"{placement}: not updated in place"
        assert not (folder / "old-only.bin").exists(), f"{placement}: old-only file was not removed"
        entries = all_registry_entries(c.registry)
        assert len(entries) == 1 and entries[0][1] == OWN, f"{placement}: single ARP entry expected: {entries}"
        value = entries[0][2]
        assert value["DisplayName"] == f"Indica {VERSION}" and value["DisplayVersion"] == VERSION, f"{placement}: {value}"
        assert os.path.normcase(value["InstallLocation"]) == os.path.normcase(str(folder)), f"{placement}: {value}"
        assert entries[0][0] == placement, f"{placement}: view of the existing entry should be kept: {entries[0][0]}"
        assert not c.default_folder().exists(), f"{placement}: second copy created in default folder"
        assert decoy_tree(c.profile) == decoys0 and data_files(c.profile) == data0, f"{placement}: data changed"
        assert c.leftover_backups() == [], f"{placement}: backup folders left"


def _write_multiview(c, folder, keep, own_files, foreign_folder):
    duplicate = "{33333333-4444-5555-6666-777777777777}_is1"
    foreign = "{99999999-2222-3333-4444-555555555555}_is1"
    keep_key = "{44444444-5555-6666-7777-888888888888}_is1"
    for regname in ("user32.json", "user64.json", "machine32.json", "machine64.json"):
        entries = {
            foreign: {"DisplayName": "Other App", "DisplayVersion": "1.0.0", "InstallLocation": str(foreign_folder),
                      "UninstallString": f'"{foreign_folder}\\Other.exe" /uninstall'},
        }
        if regname in own_files:
            entries[OWN] = entry(folder, "Indica", "0.3.0 RC.1")
            entries[duplicate] = entry(folder, "Indica", "0.3.0 RC.1")
        write_registry(c.registry, regname, entries)
    keep_file = "user32.json" if own_files[0].startswith("user") else "machine32.json"
    reg = read_registry(c.registry, keep_file)
    reg[keep_key] = entry(keep, "Indica 0.3.0 RC.2", "0.3.0 RC.2")
    write_registry(c.registry, keep_file, reg)
    return duplicate, foreign, keep_key, keep_file


def _check_multiview(c, folder, keep, own_files, expected_placement):
    duplicate, foreign, keep_key, keep_file = _write_multiview(c, folder, keep, own_files, folder)
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    r = c.silent()
    assert r.returncode == 0, f"multiview update exit {r.returncode} {r.stderr}"
    assert "INDICA-SIM launcher " + VERSION in (folder / "Indica.exe").read_text(encoding="utf-8")
    assert not (folder / "old-only.bin").exists()
    entries = all_registry_entries(c.registry)
    own = [e for e in entries if e[1] == OWN]
    assert len(own) == 1 and own[0][2]["DisplayName"] == f"Indica {VERSION}" and own[0][2]["DisplayVersion"] == VERSION, f"single own entry expected: {own}"
    assert own[0][0] == expected_placement, f"single own entry should be in {expected_placement}: {own[0][0]}"
    assert os.path.normcase(own[0][2]["InstallLocation"]) == os.path.normcase(str(folder)), own[0]
    for regname in ("user32.json", "user64.json", "machine32.json", "machine64.json"):
        reg = read_registry(c.registry, regname)
        assert duplicate not in reg, f"{regname}: duplicate Indica entry of the folder left: {reg}"
        assert foreign in reg and reg[foreign]["DisplayName"] == "Other App", f"{regname}: foreign ARP entry removed: {reg}"
        if regname != expected_placement:
            assert OWN not in reg, f"{regname}: second own entry left: {reg}"
    assert keep_key in read_registry(c.registry, keep_file), "another Indica folder's entry was removed"
    assert not c.default_folder().exists(), "second copy created in default folder"
    assert decoy_tree(c.profile) == decoys0 and data_files(c.profile) == data0, "data changed"
    assert c.leftover_backups() == [], f"backup folders left: {c.leftover_backups()}"


def case_multiview_cleanup(c):
    seed_common(c.profile)
    folder = c.profile / "Games" / "Indica Multi User"
    keep = c.profile / "Games" / "Indica Keep User"
    seed_install(folder, "0.3.0 RC.1")
    seed_install(keep, "0.3.0 RC.2")
    _check_multiview(c, folder, keep, ("user32.json", "user64.json"), "user64.json")


def case_multiview_machine_cleanup(c):
    seed_common(c.profile)
    folder = c.profile / "Games" / "Indica Multi Machine"
    keep = c.profile / "Games" / "Indica Keep Machine"
    seed_install(folder, "0.3.0 RC.1")
    seed_install(keep, "0.3.0 RC.2")
    _check_multiview(c, folder, keep, ("machine32.json", "machine64.json"), "machine64.json")


def case_same_version_repair(c):
    seed_common(c.profile)
    folder = c.default_folder()
    seed_install(folder, VERSION)
    write_registry(c.registry, "user64.json", {OWN: entry(folder, f"Indica {VERSION}", VERSION)})
    # Damage the installation: reinstall/repair must restore the same version in place.
    write(folder / "Indica.exe", "damaged")
    (folder / "coroq-desktop.exe").unlink()
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    r = c.silent()
    assert r.returncode == 0, f"repair exit {r.returncode} {r.stderr}"
    assert "INDICA-SIM launcher " + VERSION in (folder / "Indica.exe").read_text(encoding="utf-8")
    assert (folder / "coroq-desktop.exe").is_file()
    entries = all_registry_entries(c.registry)
    assert len(entries) == 1 and entries[0][1] == OWN and entries[0][2]["DisplayVersion"] == VERSION
    assert decoy_tree(c.profile) == decoys0 and data_files(c.profile) == data0
    assert c.leftover_backups() == []


def case_numeric_version_update(c):
    seed_common(c.profile)
    folder = c.default_folder()
    seed_install(folder, "0.3.0 RC.1")
    write_registry(c.registry, "user64.json", {OWN: entry(folder, "Indica", "0.3.0.0")})
    r = c.silent()
    assert r.returncode == 0, f"numeric update exit {r.returncode} {r.stderr}"
    assert "INDICA-SIM launcher " + VERSION in (folder / "Indica.exe").read_text(encoding="utf-8")
    assert not (folder / "old-only.bin").exists()
    entries = all_registry_entries(c.registry)
    assert len(entries) == 1 and entries[0][2]["DisplayVersion"] == VERSION
    assert c.leftover_backups() == []


def case_failed_update_rollback(c):
    seed_common(c.profile)
    folder = c.profile / "Games" / "Indica Rollback"
    seed_install(folder, "0.3.0 RC.1")
    write_registry(c.registry, "user64.json", {OWN: entry(folder, "Indica", "0.3.0 RC.1")})
    update_path = c.profile / "Local" / "Indica" / "updates" / "update.json"
    write(update_path, json.dumps({"format": 1, "tag": "v0.3.0-test.40", "state": "staged", "install": str(folder), "helper": 0}))
    before, reg0 = tree(folder), tree(c.registry)
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    r = c.silent(mode="fail")
    assert r.returncode != 0, "failed backend must fail the setup"
    time.sleep(0.3)
    assert tree(folder) == before, "failed update did not restore the previous installation byte for byte"
    assert tree(c.registry) == reg0, "failed update changed the uninstall entry"
    assert update_path.is_file(), "staged update.json must stay after a failed update"
    assert decoy_tree(c.profile) == decoys0 and data_files(c.profile) == data0
    assert c.leftover_backups() == [], f"backup folders left: {c.leftover_backups()}"


def case_failed_update_rollback_rc2(c):
    seed_common(c.profile)
    folder = c.profile / "Games" / "Indica Rollback RC2"
    seed_install(folder, "0.3.0 RC.2")
    write_registry(c.registry, "user64.json", {OWN: entry(folder, "Indica 0.3.0 RC.2", "0.3.0 RC.2")})
    update_path = c.profile / "Local" / "Indica" / "updates" / "update.json"
    write(update_path, json.dumps({"format": 1, "tag": "v0.3.0-test.40", "state": "staged", "install": str(folder), "helper": 0}))
    before, reg0 = tree(folder), tree(c.registry)
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    r = c.silent(mode="fail")
    assert r.returncode != 0, "failed backend must fail the setup"
    time.sleep(0.3)
    assert tree(folder) == before, "failed RC2 update did not restore the previous installation byte for byte"
    assert tree(c.registry) == reg0, "failed RC2 update changed the uninstall entry"
    assert update_path.is_file(), "staged update.json must stay after a failed RC2 update"
    assert decoy_tree(c.profile) == decoys0 and data_files(c.profile) == data0
    assert c.leftover_backups() == [], f"backup folders left: {c.leftover_backups()}"


def case_uncertain_confirm(c):
    seed_common(c.profile)
    folder = c.default_folder()
    seed_install(folder, "0.3.0 RC.1")
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    before = tree(folder)
    r = c.silent()
    assert r.returncode != 0, "uncertain folder must not update without confirmation"
    assert tree(folder) == before and all_registry_entries(c.registry) == []
    assert c.leftover_backups() == []
    r = c.silent(extra=["/confirm"])
    assert r.returncode == 0, f"confirmed update exit {r.returncode} {r.stderr}"
    assert "INDICA-SIM launcher " + VERSION in (folder / "Indica.exe").read_text(encoding="utf-8")
    entries = all_registry_entries(c.registry)
    assert len(entries) == 1 and entries[0][1] == OWN and entries[0][2]["DisplayVersion"] == VERSION
    assert not (folder / "old-only.bin").exists()
    assert decoy_tree(c.profile) == decoys0 and data_files(c.profile) == data0
    assert c.leftover_backups() == []


def case_unknown_folder(c):
    seed_common(c.profile)
    folder = c.default_folder()
    write(folder / "foreign.txt", "keep")
    before = tree(folder)
    r = c.silent()
    assert r.returncode != 0, "unknown non-empty default folder must be refused"
    assert tree(folder) == before and all_registry_entries(c.registry) == []
    custom = c.profile / "Custom Unknown" / "Indica"
    write(custom / "foreign.bin", "keep too")
    before_custom = tree(custom)
    r = c.silent(extra=["/DIR=" + str(custom)])
    assert r.returncode != 0, "unknown non-empty chosen folder must be refused"
    assert tree(custom) == before_custom and all_registry_entries(c.registry) == []
    assert not c.leftover_backups()


def case_uninstall_retention(c):
    seed_common(c.profile)
    folder = c.default_folder()
    keep = c.profile / "Games" / "Indica Keep"
    seed_install(folder, VERSION)
    seed_install(keep, VERSION)
    shutil.copyfile(c.setup, folder / "IndicaSetup.exe")
    shutil.copyfile(c.backend, folder / "unins000.exe")
    duplicate = "{33333333-4444-5555-6666-777777777777}_is1"
    foreign = "{99999999-2222-3333-4444-555555555555}_is1"
    keep_key = "{44444444-5555-6666-7777-888888888888}_is1"
    for regname in ("user32.json", "user64.json", "machine32.json", "machine64.json"):
        entries = {
            foreign: {"DisplayName": "Other App", "DisplayVersion": "1.0.0", "InstallLocation": str(folder),
                      "UninstallString": f'"{folder}\\Other.exe" /uninstall'},
        }
        if regname in ("user32.json", "user64.json"):
            entries[OWN] = entry(folder, f"Indica {VERSION}", VERSION)
            entries[duplicate] = entry(folder, f"Indica {VERSION}", VERSION)
        write_registry(c.registry, regname, entries)
    machine_keep = read_registry(c.registry, "machine32.json")
    machine_keep[keep_key] = entry(keep, f"Indica {VERSION}", VERSION)
    write_registry(c.registry, "machine32.json", machine_keep)
    decoys0, data0 = decoy_tree(c.profile), data_files(c.profile)
    args = [str(folder / "IndicaSetup.exe"), "/S", "/UNINSTALL", "/scope=user", "/TARGET=" + str(folder)]
    r = subprocess.run(args, env=c.env(mode="uninstall"), capture_output=True, text=True, errors="replace", timeout=120)
    assert r.returncode == 0, f"uninstall handoff exit {r.returncode} {r.stderr}"
    deadline = time.time() + 40
    def ours():
        return [e for e in all_registry_entries(c.registry) if e[1] == OWN or e[0] == OWN or
                (e[2].get("DisplayName", "").startswith("Indica") and os.path.normcase(e[2].get("InstallLocation", "").rstrip("\\")) == os.path.normcase(str(folder).rstrip("\\")))]
    entries = ours()
    while time.time() < deadline and (entries or (folder / "Indica.exe").exists()):
        time.sleep(0.25)
        entries = ours()
    assert entries == [], f"uninstall left ARP entries: {entries}"
    assert not (folder / "Indica.exe").exists() and not (folder / "indica-files.json").exists()
    assert not (folder / "coroq-desktop.exe").exists() and not (folder / "native" / "coroq-engine.exe").exists()
    for regname in ("user32.json", "user64.json", "machine32.json", "machine64.json"):
        reg = read_registry(c.registry, regname)
        assert duplicate not in reg and OWN not in reg, f"{regname}: uninstall left entries: {reg}"
        assert foreign in reg and reg[foreign]["DisplayName"] == "Other App", f"{regname}: uninstall removed a foreign entry: {reg}"
    assert keep_key in read_registry(c.registry, "machine32.json"), "uninstall removed another Indica folder's entry"
    # Settings, saves and the Indica cache are kept by an uninstall without remove-data.
    assert data_files(c.profile) == data0, "uninstall changed Indica user data"
    assert decoy_tree(c.profile) == decoys0, "uninstall touched Coroq/Kelvaroq/VODKA data"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--setup", required=True, type=Path)
    parser.add_argument("--root", type=Path, default=Path(os.environ.get("TEMP", ".")) / "indica-setup-simulation")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    setup = args.setup.resolve()
    root = args.root.resolve()
    if not setup.is_file():
        sys.exit(f"missing setup build: {setup}")
    if root.exists() and (root / "cases").exists():
        shutil.rmtree(root / "cases")
    if (root / "selftest").exists():
        shutil.rmtree(root / "selftest")
    root.mkdir(parents=True, exist_ok=True)
    print(f"setup: {setup} ({setup.stat().st_size} bytes sha256 {sha256(setup)})")
    print(f"root:  {root}")
    backend = compile_backend(root)
    ok, log = case_selftest(setup, root)
    print("selftest (in-process):", "OK" if ok else "FAIL")
    for line in log.splitlines():
        print("  " + line)
    if not ok:
        sys.exit(1)
    cases = [
        ("fresh", case_fresh),
        ("update_rc1", case_update_rc1),
        ("update_rc2", case_update_rc2),
        ("update_views", case_update_views),
        ("multiview_cleanup", case_multiview_cleanup),
        ("multiview_machine_cleanup", case_multiview_machine_cleanup),
        ("same_version_repair", case_same_version_repair),
        ("numeric_version_update", case_numeric_version_update),
        ("failed_update_rollback", case_failed_update_rollback),
        ("failed_update_rollback_rc2", case_failed_update_rollback_rc2),
        ("uncertain_confirm", case_uncertain_confirm),
        ("unknown_folder", case_unknown_folder),
        ("uninstall_retention", case_uninstall_retention),
    ]
    payload_dir = root / "payloads"
    for name, fn in cases:
        case = Case(root, name, setup, backend, payload_dir / name)
        try:
            fn(case)
        except AssertionError as error:
            print(f"{name}: FAIL - {error}")
            sys.exit(1)
        print(f"{name}: OK")
    # Static check: Setup sources never reference the launcher's former-folder / Kelvaroq import paths.
    launcher = HERE.parents[1] / "src"
    setup_sources = list((launcher / "setup").glob("*.cs"))
    forbidden = ("KelvaroqImport", "FormerFolders")
    offenders = []
    for path in setup_sources:
        text = path.read_text(encoding="utf-8")
        for token in forbidden:
            if token in text and path.name != "SetupSimulation.cs":
                offenders.append(f"{path.name}:{token}")
    assert not offenders, f"setup references auto-import code: {offenders}"
    print("auto_import_absence: OK")
    print("setup simulation: ALL OK")


if __name__ == "__main__":
    main()
