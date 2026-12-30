# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build and test the portable x64 Windows distribution. Run with Python 3.11+.

Every Indica 0.4.0 package also bundles the pinned qol/ folder from the external
payload cache (--qol-cache, $INDICA_QOL_CACHE or ../payload-cache/indica-0.3.1-qol).
The cache is verified by size/SHA-256 before packaging. 0.4.0 RC.1 is a private
release-candidate build on the Coroq 1.6.1 base using the frozen verified optimized
engine and watch from Alpha 1; packaging never records or reuses a profdata profile.
"""

import argparse
import contextlib
import hashlib
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.request
import zipfile
from pathlib import Path, PurePosixPath


ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"
QOL_PAYLOAD = ROOT.parent / "tools" / "indica-qol" / "qol_payload.py"
PLATFORM = "x86_64-pc-windows-msvc"
PYTHON = "python-3.14.10-embed-amd64.zip"
CAPSTONE = "capstone-5.0.7-py3-none-win_amd64.whl"
UNICORN = "unicorn-2.1.4-cp37-abi3-win_amd64.whl"
UNICORN_SOURCE = "unicorn-2.1.4-upstream.tar.gz"
CAPSTONE_SOURCE = "capstone-5.0.7.tar.gz"
PYTHON_SBOM = PYTHON + ".spdx.json"

ARTIFACTS = {
    PYTHON: (
        f"https://www.python.org/ftp/python/3.14.10/{PYTHON}",
        "90905e64a840557d8c1bc4f5b74db3d7ee85e3ffb217611cac1c7813acea4159",
    ),
    PYTHON_SBOM: (
        f"https://www.python.org/ftp/python/3.14.10/{PYTHON_SBOM}",
        "d448c78f5fae170303d3b022d61507155e4d30e541c32bff3a4edd2b1e8dbf47",
    ),
    "python-license.html": (
        "https://docs.python.org/release/3.14.10/license.html",
        "a264986fb67db8f5e9eb890a1e82d7983ae1059ecd2fd5eb3209edee68849d78",
    ),
    CAPSTONE: (
        f"https://files.pythonhosted.org/packages/70/39/2138d890a8e827636b9de9924fbc8527fe83e38b6d26605b30ac55e30ebe/{CAPSTONE}",
        "4ab8bcb7da8f221ff45926ca168ca33e76f7237d06fbf3c10780002faa2670e1",
    ),
    CAPSTONE_SOURCE: (
        f"https://files.pythonhosted.org/packages/dd/9c/28b11f64e2425774efb21c206a6e952cfce6e3e2ef3e4b63cdae32ccd8a5/{CAPSTONE_SOURCE}",
        "796bdd69b05fa124fc2aa2e74b9a0b3d4c4e7f3e02add5e583cf2f3bca282ede",
    ),
    UNICORN: (
        f"https://files.pythonhosted.org/packages/70/3d/de7be9bd1addabe6d8a1369381f8a080400c349850e978689c5e18287957/{UNICORN}",
        "d7107500c64ce5c168fbff6bef9485b5db1350050036f4cea568650cf8bdbdf5",
    ),
    UNICORN_SOURCE: (
        "https://codeload.github.com/unicorn-engine/unicorn/tar.gz/8028ec436f2d9376525352dd38ed9ed6b9f6be10",
        "9d2a2003f0307d0fc239af439654564fe6ef17b67f7c5a39b45fad4c69d6aec2",
    ),
}


STREAMLINE = {
    "nvngx_dlss.dll": "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e",
    "nvngx_dlss.license.txt": "3027f23ca5a46dd9cb8183fbd522983a86f64d7daac5982912bf9f214671f294",
    "nvngx_dlssd.dll": "b49435ae346f227feafe7bbe937d88277ea0ee7323975ec06488f377fdb46cee",
    "nvngx_dlssnr.dll": "2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f",
    "nvngx_dlssg.dll": "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7",
    "nvngx_latewarp.dll": "4cd075c1602458f731480db39c8c84965fb15c36e77c5ecc3304a6c199a893d2",
    "reflex.license.txt": "ebf83c07fb3b2939908c3795d887afde3161c89a28ba391724efc784ce1bdabe",
    "sl.common.dll": "38eea3b4209afc455636ea372b5933d65fcc13becec6c84d101dcfc4d8648f75",
    "sl.dlss_g.dll": "3ed9538df724993bea8a050195a6a78b9c8c8a566d5b05ade477aab3c390e90f",
    "sl.interposer.dll": "b1d7395aebd7b9722841d64dcf7433680020b6a8e421f851c16d5ba0c2182edf",
    "sl.pcl.dll": "5698c38e722318681f215c9fe68e45b9bedd51378acc699d8eee26e961e57770",
    "sl.reflex.dll": "443577e869352436ff7ec8f4d9c90418d3e95368436ce219261e0f4f07a38122",
    "streamline.license.txt": "7b6f23e7d6f3ad6292f9308d2b42cdc3d82ae4e9b2abb55f230279d83bedd43d",
}
ENGINE_SWITCHES = "native/engine-switches.txt"
ENGINE_SWITCH_LINE = re.compile(r"^COROQ_[A-Z0-9_]+=0$")
SHADER_GENERATION = "shader-generation.txt"
SHADER_KEY_MAKERS = ("nvidia", "amd", "intel")


def engine_switches(path=None):
    path = path or os.environ.get("COROQ_ENGINE_SWITCHES_FILE")
    if not path:
        return b""
    data = Path(path).read_bytes()
    for line in data.decode("utf-8").splitlines():
        if line and not ENGINE_SWITCH_LINE.match(line):
            raise ValueError(f"engine switches: line refused: {line!r}")
    return data


STREAMLINE_ROUTE = ("sl.interposer.dll", "sl.common.dll", "sl.dlss_g.dll", "sl.reflex.dll", "sl.pcl.dll")
RAY_RECONSTRUCTION = "nvngx_dlssd.dll"


AGILITY = {
    "D3D12Core.dll": "70a6d47d335b4a15180544c01a35b84474522a369dc582d85fe057313a3aeaa0",
    "d3d12SDKLayers.dll": "3140822f550003d322b0a0681e0c40af7364c561296a1d7eeb96b3258c9cd32d",
}


VC_RUNTIME = {
    "msvcp140.dll": "7c26614e1d733892c2deac7e245ce115504b1d80592dd0a01b08e3e5a55f89ca",
    "vcruntime140.dll": "d1f4225df2cd877dbf130d5668a021dce3f94118455ff5ec952061c30afc9ce7",
    "vcruntime140_1.dll": "a7146c08f89fe5b04541ab507cdb59ff7b44534d4ba3c668a426c6450a03434e",
}
VC_RUNTIME_BUNDLE = ROOT.parent / "bin/native"


def vc_runtime_files():
    files = {name: (VC_RUNTIME_BUNDLE / name).read_bytes() for name in VC_RUNTIME}
    for name, data in files.items():
        if hashlib.sha256(data).hexdigest() != VC_RUNTIME[name]:
            raise ValueError(f"SHA-256 mismatch for bin/native/{name}")
    return files


FSR = {
    "amd_fidelityfx_denoiser_dx12.dll": "4ca5182d5c8a855441e0c82673716e4776f9afcfadfdb4225d2fc6113b0f853c",
    "LICENSE-FidelityFX.txt": "32357259b965d6a8001e9e508ba60eda6034027c5923a7d226ffbaff813c2bfb",
    "SOURCE.txt": "495576c4a4efcfa6d211b7bd4687839619fe5af7c76cde217399887408e4f61c",
    "amd_fidelityfx_framegeneration_dx12.dll": "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
    "amd_fidelityfx_loader_dx12.dll": "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
    "amd_fidelityfx_upscaler_dx12.dll": "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
}


XESS = {
    "LICENSE.txt": "784be42c39a4a4d03cf85d88e15e59d75828fca773ce45b8dbfffbd7eaf208df",
    "SOURCE.txt": "8794e275a497e23820de1bd39c5c19164039a3f21f52b2d32955fd4344a9c5ae",
    "libxess.dll": "251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7",
    "third-party-programs.txt": "e8d8899dbfc4de0e8ca25560be9358e03c1405d7c956d20a1838c3c709b9b51c",
}
XESS_OPTIONAL = {
    "libxess_fg.dll": "ec5e0c65e075570c6ede72618bb666d0be0c2e10b2ea9762c0fe8cb8e375ab27",
    "libxell.dll": "d2030dcd694fda8f2ec7e044b13e6db8f0b56d4ba9113a5efad334e3f3ded8c7",
}
XESS_LICENCES = {
    "LICENSE.txt": "Intel-XeSS-SDK.txt",
    "third-party-programs.txt": "Intel-XeSS-SDK-third-party-programs.txt",
}


def xess_files(folder):
    xess = folder / "xess"
    if not xess.is_dir():
        return {}
    found = {}
    for path in sorted(p for p in xess.iterdir() if p.is_file()):
        expected = XESS.get(path.name) or XESS_OPTIONAL.get(path.name)
        if expected is None:
            raise ValueError(f"xess/{path.name} is pinned nowhere (package_windows.XESS)")
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"SHA-256 mismatch for xess/{path.name}")
        found["xess/" + path.name] = data
    missing = sorted(set(XESS) - {n[len("xess/"):] for n in found})
    if missing:
        raise ValueError("xess/ is missing " + ", ".join(missing))
    return found


VIRAGE_VERSION = "0.7.2"
VIRAGE_COMMIT = "18d6a998f0f63286424ff59c19e451301256f6d9"
VIRAGE_PATCH = "launcher/scripts/virage-0.7.2.patch"
VIRAGE_DLL = "cc62529df90b02be45dfd3ca439cbf1c16a5b84a32a63879b25fef887aa3be52"
VIRAGE_NOTICES = {
    "licenses/VIrage.txt": "230184f60bae2feaf244f10a8bac053c8ff33a183bcc365b4d8b876d2b7f4809",
    "licenses/windows-sys.txt": "9906940f61b1f0b533fa7d99baf55178b2808fbe113ea51dfbfad8572ccd5f2b",
}
VIRAGE_LICENCES = {
    "licenses/VIrage.txt": "VIrage-GPL-3.0.txt",
    "licenses/windows-sys.txt": "VIrage-windows-sys-MIT.txt",
}
VIRAGE_NATIVES = ("ScriptHookVI-Natives-CC-BY-4.0.txt", "9ba9550ad48438d0836ddab3da480b3b69ffa0aac7b7878b5a0039e7ab429411")
VIRAGE_BUNDLE = ROOT.parent / "bin/native/benchmark/virage"

THIRD_PARTY_HEAD = ('Indica — Copyright (C) 2026 the Indica contributors. Indica is an Indica-branded fork derived from Coroq 1.6.1 (commit 169824f2a324403f9921888d823331c2b6419e31; canonical Radicle project https://oak.radicle.garden/z4UZCHMaBaq3yLXwHoG1q5DXVQL5U); the upstream Coroq copyright, trademark terms and third-party licence notices below are preserved.')
GPL_OFFER = (
    "\n----------------------------------------------------------------------------\n\n"
    "La source correspondante est fournie aux destinataires de ce logiciel sur demande ou via leur espace de "
    "téléchargement.\n\n"
    "The corresponding source is provided to the recipients of this software on request or through their "
    "download space.\n"
)
STREAMLINE_LICENCES = {
    "nvngx_dlss.license.txt": "NVIDIA-DLSS.txt",
    "reflex.license.txt": "NVIDIA-Reflex.txt",
    "streamline.license.txt": "NVIDIA-Streamline-MIT.txt",
}
MODS_DOCS = ("docs/mods.md", "docs/mods.fr.md")
SETTINGS_DOCS = ("docs/settings.md", "docs/settings.fr.md")
MIGRATION_DOCS = ("docs/manual-migration.md",)
CLI_DOC = "docs/cli.md"
COROQ_161_FILES = (
    "src/launcher/TrueKeys.cs",
    "src/launcher/EmptiedCache.cs",
    "src/launcher/contract/graphics-contract.json",
    "src/launcher/contract/vram-model.json",
    "docs/f10-controls.md",
    "docs/f10-controls.fr.md",
    "docs/f10-quick.md",
    "docs/f10-quick.fr.md",
    "docs/skills/coroq-mods/SKILL.md",
)
COROQ_161_KEYS = (
    "display.color_filter",
    "display.hdr_look",
    "dlss_int8",
    "gi_hold",
    "mfg_unlocker_version",
    "middle_image",
    "middle_image_steps",
    "rr_grain_filter",
)


def check_coroq_161(root=ROOT):
    """Require the upstream 1.6.1 base assets, contracts and TrueKeys docs."""
    root = Path(root)
    for name in COROQ_161_FILES:
        if not (root / name).is_file():
            raise ValueError(f"upstream 1.6.1 base file is missing: {name}")
    contract = json.loads((root / "src/launcher/contract/graphics-contract.json").read_text(encoding="utf-8"))
    if contract.get("format") != "coroq-graphics-contract":
        raise ValueError("graphics-contract.json is not the graphics contract")
    keys = contract.get("keys")
    if not isinstance(keys, dict):
        raise ValueError("graphics-contract.json has no keys")
    missing_keys = [key for key in COROQ_161_KEYS if key not in keys]
    if missing_keys:
        raise ValueError("graphics-contract.json lacks upstream 1.6.1 keys: " + ", ".join(missing_keys))
    if "rr_hit_water" in keys:
        raise ValueError("graphics-contract.json still has rr_hit_water removed by upstream 1.6.1")
    if "sun_shadow_full" not in keys:
        raise ValueError("graphics-contract.json lacks sun_shadow_full retained by Classic decision")
    truekeys = keys.get("truekeys")
    if not isinstance(truekeys, dict) or "truekeys" not in (truekeys.get("values") or []):
        raise ValueError("graphics-contract.json has no TrueKeys setting")
    cap = keys.get("frame_rate_cap")
    if not isinstance(cap, dict) or [0, 20, 30, 40, 60, 75, 80, 90, 120, 144] != list(cap.get("values") or []):
        raise ValueError("graphics-contract.json does not have the upstream 1.6.1 frame-rate limits (with 80)")
    if keys["mfg_unlocker"].get("default") is not False or keys["xefg_mfg"].get("default") is not False:
        raise ValueError("graphics-contract.json does not default its unofficial MFG settings to off")
    if "sharp" not in (keys.get("rr_reflections") or {}).get("values", []):
        raise ValueError("graphics-contract.json has no Sharp Ray Reconstruction reflections")
    if "rcas" not in (keys.get("dlss_sharpener") or {}).get("values", []):
        raise ValueError("graphics-contract.json has no RCAS sharpening")
    if "16:10" not in (keys.get("display.shape") or {}).get("values", []):
        raise ValueError("graphics-contract.json has no 16:10 display aspect")
    pages = (contract.get("menu") or {}).get("pages") if isinstance(contract.get("menu"), dict) else None
    rows = [row for page in pages or [] if isinstance(page, dict) and page.get("page") == "controls"
            for group in page.get("groups") or [] if isinstance(group, dict) for row in group.get("rows") or []]
    if "truekeys" not in rows:
        raise ValueError("graphics-contract.json has no TrueKeys Controls row")
    for name in ("docs/f10-controls.md", "docs/f10-controls.fr.md"):
        if "TrueKeys" not in (root / name).read_text(encoding="utf-8"):
            raise ValueError(f"{name} does not document TrueKeys")
    for name in ("docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/recommendations.md", "docs/recommendations.fr.md"):
        if "Series S" not in (root / name).read_text(encoding="utf-8"):
            raise ValueError(f"{name} does not document the curated presets")
    launcher_vram = (root / "src/launcher/contract/vram-model.json").read_bytes()
    engine_vram = root.parent / "engine/assets/vram-model.json"
    if not engine_vram.is_file():
        raise ValueError("upstream 1.6.1 base file is missing: engine/assets/vram-model.json")
    if engine_vram.read_bytes() != launcher_vram:
        raise ValueError("launcher and engine vram-model.json copies differ (upstream 1.6.1 contract)")
    vram = json.loads(launcher_vram)
    if (vram.get("series_s") != [5980, 6150] or vram.get("series_x") != [6780, 7200]
            or vram.get("rays_s") != 610 or vram.get("rays_x") != 780 or vram.get("internal_rate") != 950):
        raise ValueError("vram-model.json is not the upstream 1.6.1 model")

def guide_docs(root=ROOT):
    found = re.search(r"\bTopics = \{([^}]*)\}", (root / "src/launcher/Guides.cs").read_text(encoding="utf-8"))
    if not found:
        raise ValueError("src/launcher/Guides.cs: its Topics list was not found")
    topics = re.findall(r'"([a-z0-9-]+)"', found.group(1))
    if not topics:
        raise ValueError("src/launcher/Guides.cs: no topic")
    return tuple(f"docs/{topic}{suffix}" for topic in topics for suffix in (".md", ".fr.md"))


def mods_docs(root=ROOT, names=MODS_DOCS):
    found = {}
    for name in names:
        path = root / name
        if not path.is_file():
            raise ValueError(f"{name} is missing: the mods guide ships with the launcher")
        data = path.read_bytes()
        if not data.startswith(b"# "):
            raise ValueError(f"{name} does not start with its title")
        found[name] = data
    return found


VIRAGE_TRACKS = "03793a9baf391e09c90510bd7d0eaa04deddf09a1e38cce13acb5c5b4ebc2a74"


def virage_tracks(folder, tracks=None):
    import importlib.util

    source = Path(tracks) if tracks is not None else Path(folder) / "tracks"
    if not source.is_dir():
        if tracks is not None:
            raise ValueError(f"--virage-tracks: no folder {source}")
        return None
    spec = importlib.util.spec_from_file_location("virage_tracks", Path(__file__).resolve().with_name("virage_tracks.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    data = module.dumps(module.convert(module.Folder(source), module.DEFAULT_ROUTES, module.bundle_commit(folder))).encode("ascii")
    if hashlib.sha256(data).hexdigest() != VIRAGE_TRACKS:
        raise ValueError("SHA-256 mismatch for tracks.json made from the VIrage release's tracks (update VIRAGE_TRACKS with the VIrage commit)")
    return data


def virage_files(folder):
    manifest = json.loads((folder / "manifest.json").read_text(encoding="utf-8"))
    if manifest.get("version") != VIRAGE_VERSION or manifest.get("commit") != VIRAGE_COMMIT:
        raise ValueError(f"the VIrage release is not {VIRAGE_VERSION} ({VIRAGE_COMMIT[:7]}): update VIRAGE_VERSION and VIRAGE_COMMIT")
    files = {}
    for name, expected in VIRAGE_NOTICES.items():
        data = (folder / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != expected or manifest.get("files", {}).get(name) != expected:
            raise ValueError(f"SHA-256 mismatch for the VIrage release's {name}")
        files[name] = data
    files["virage.dll"] = (VIRAGE_BUNDLE / "virage.dll").read_bytes()
    if hashlib.sha256(files["virage.dll"]).hexdigest() != VIRAGE_DLL:
        raise ValueError(f"SHA-256 mismatch for virage.dll, built from VIrage's source with {VIRAGE_PATCH}")
    natives = (ROOT.parent / "bin/licenses" / VIRAGE_NATIVES[0]).read_bytes()
    if hashlib.sha256(natives).hexdigest() != VIRAGE_NATIVES[1]:
        raise ValueError(f"SHA-256 mismatch for licenses/{VIRAGE_NATIVES[0]}")
    files["natives"] = natives
    revision = (VIRAGE_BUNDLE / "revision.json").read_bytes()
    said = json.loads(revision)
    if said.get("virage") != VIRAGE_VERSION or said.get("commit") != VIRAGE_COMMIT \
            or said.get("patch") != VIRAGE_PATCH or said.get("files", {}).get("virage.dll") != VIRAGE_DLL:
        raise ValueError(f"revision.json does not describe VIrage {VIRAGE_VERSION} with {VIRAGE_PATCH}")
    files["revision"] = revision
    return files


def cli_doc(root=ROOT):
    path = root / CLI_DOC
    if not path.is_file():
        raise ValueError(f"{CLI_DOC} is missing: the command line's documentation ships with the launcher")
    data = path.read_bytes()
    text = data.decode("utf-8")
    found = re.search(r"\b(?:All)?Commands = \{([^}]*)\}", (root / "src/launcher/Cli.cs").read_text(encoding="utf-8"))
    if found is None:
        raise ValueError("src/launcher/Cli.cs: its Commands list was not found")
    commands = [c for c in re.findall(r'"([a-z]+)"', found.group(1)) if c != "help"]
    missing = [c for c in commands if f"coroq-cli {c}" not in text]
    if not commands or missing:
        raise ValueError(f"{CLI_DOC} does not document: {', '.join(missing) or 'any command'}")
    codes = [str(code) for code in range(9) if f"| {code} |" not in text]
    if codes:
        raise ValueError(f"{CLI_DOC} does not say the exit codes {', '.join(codes)}")
    reasons = re.search(r"Reasons = \{([^}]*)\}", (root / "src/launcher/Cli.cs").read_text(encoding="utf-8"))
    unsaid = [r for r in re.findall(r'"([a-z_]+)"', reasons.group(1)) if f"`{r}`" not in text] if reasons else []
    if unsaid:
        raise ValueError(f"{CLI_DOC} does not say the reasons {', '.join(unsaid)}")
    return data


MCP_DOCS = ("docs/mcp.md", "docs/mcp.fr.md")
MODS_SKILL = "docs/skills/coroq-mods/SKILL.md"


def mods_skill(root=ROOT):
    path = root / MODS_SKILL
    if not path.is_file():
        raise ValueError(f"{MODS_SKILL} is missing: the skill for mods ships with the MCP server's guide")
    data = path.read_bytes()
    if not data.startswith(b"---\nname: coroq-mods\ndescription: "):
        raise ValueError(f"{MODS_SKILL} does not start with its name and description")
    unsaid = [w for w in ("check_mod", "install_mod", "get_mods_status", "coroq_on_title_mapped") if w.encode() not in data]
    if unsaid:
        raise ValueError(f"{MODS_SKILL} does not say {', '.join(unsaid)}")
    return data


def mcp_docs(root=ROOT):
    if os.environ.get("COROQ_MCP") == "0":
        return {}
    found = {}
    for name in MCP_DOCS:
        path = root / name
        if not path.is_file():
            raise ValueError(f"{name} is missing: the MCP server's guide ships with the launcher")
        data = path.read_bytes()
        if b"coroq-cli mcp" not in data or b"--print-config" not in data:
            raise ValueError(f"{name} does not say coroq-cli mcp and --print-config")
        found[name] = data
    found[MODS_SKILL] = mods_skill(root)
    return found


WATCH = ("coroq-watch.exe",)
SDL3 = ("SDL3.dll", "LICENSE-SDL3.txt", "gamecontrollerdb.txt")
MFG_UNLOCKER = {
    "mfg-unlocker/MFGUnlocker.dll": "ae31d1d40ad47c017e7a61c94b40ee828475ebc544bf4a84711c70b7fa46db7c",
    "RTX40MFG-UI.ini": "b9fc6ab0cdea7c4d7d96abef16b237706a18d9516b342952ea803f003cd6f4d1",
    "mfg-unlocker/RTX40MFG-UI.ini": "808e8dbbbf9671af466fa640d23153d60da63d0ed3b2491b9504ad466e2276fa",
}
MFG_UNLOCKER_FOR_RTX_20_AND_30 = "mfg-unlocker-1.8.1/MFGUnlocker.dll"
MFG_UNLOCKER_LICENCES = (
    "MFG-Unlocker-MIT.txt",
    "MFG-Unlocker-NOTICE.md",
    "MFG-Unlocker-ImGui-MIT.txt",
    "MFG-Unlocker-MinHook-BSD-2-Clause.txt",
    "MFG-Unlocker-Ultimate-ASI-Loader-MIT.txt",
)


DLSS_INT8 = "dlss-int8/kernels.bin"
DLSS_INT8_LICENCES = ("DLSS-INT8-NOTICE.md", "NVIDIA-DLSS.txt")


def outside_files(folder, name):
    import importlib.util

    spec = importlib.util.spec_from_file_location("release_tree", Path(__file__).resolve().with_name("release_tree.py"))
    tree = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(tree)
    data = tree.outside_file(folder / name, "native/" + name)
    return {} if data is None else {name: data}


def mfg_unlocker_files(folder):
    files = {}
    if not (folder / "mfg-unlocker").is_dir():
        return files
    for name, expected in MFG_UNLOCKER.items():
        path = folder / name
        if not path.is_file():
            raise ValueError(f"{name} is missing in {folder}: MFG Unlocker goes with its settings file")
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"SHA-256 mismatch for {name}: pinned {expected[:12]}")
        files[name] = data
    return files


def engine_sums(folder):
    path = folder / "SHA256.txt"
    if not path.is_file():
        raise ValueError(f"no SHA256.txt in {folder}: the engine's build writes it beside the exe")
    sums = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.strip().split(None, 1)
        if len(parts) == 2 and len(parts[0]) == 64:
            sums[parts[1].strip().lstrip("*")] = parts[0].lower()
    return sums


def pinned(folder, sums, name):
    path = folder / name
    if not path.is_file():
        raise ValueError(f"{name} is missing beside the engine in {folder}")
    expected = sums.get(name)
    if expected is None:
        raise ValueError(f"{name} is not listed in {folder / 'SHA256.txt'}")
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(f"SHA-256 mismatch for {name}: the engine's SHA256.txt pins {expected[:12]}")
    return data


@contextlib.contextmanager
def shader_files(files):
    with tempfile.TemporaryDirectory(prefix="coroq-key-") as folder:
        native = Path(folder)
        for name, data in {**files, PurePosixPath(ENGINE_SWITCHES).name: engine_switches()}.items():
            if name in ("coroq-engine.exe", "engine-switches.txt", SHADER_GENERATION) or name.startswith("shader-replace/"):
                path = native / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
        yield native


def plain_environment(**settings):
    return {**{name: value for name, value in os.environ.items() if not name.upper().startswith("COROQ_")}, **settings}


def said_key(native, lines, *more, **settings):
    said = subprocess.run([str(native / "coroq-engine.exe"), "shader-key", "--print", *more], cwd=native,
                          env=plain_environment(**settings), capture_output=True, text=True)
    if said.returncode != 0 or not re.fullmatch(lines, said.stdout.strip()):
        asked = " ".join(("shader-key --print", *more))
        raise ValueError(f"coroq-engine.exe does not say the key of its shaders ({asked}): {said.stderr.strip()[-400:]}")
    return said.stdout.split()


def printed_key(native, **settings):
    return said_key(native, r"[0-9a-f]{64}", **settings)[0]


def printed_keys(native, **settings):
    words = said_key(native, r"\s+".join(maker + " [0-9a-f]{64}" for maker in SHADER_KEY_MAKERS), "--by-maker", **settings)
    return dict(zip(words[::2], words[1::2]))


def shader_keys(files):
    with shader_files(files) as native:
        return {"cache_digest": printed_key(native), "cache_digests": printed_keys(native)}


def kept_shaders(files, kept, measured, caches, title):
    with shader_files(files) as native:
        command = [str(native / "coroq-engine.exe"), "shader-generation", "write", "--kept", str(kept.resolve()),
                   "--measured", str(measured.resolve())]
        for cache in caches:
            command += ["--cache", str(cache.resolve())]
        said = subprocess.run([*command, "--", str(title.resolve())], cwd=native, env=plain_environment())
        if said.returncode != 0:
            raise ValueError("the shaders of the version before cannot be kept (shader-generation write)")
        written = [native / SHADER_GENERATION, *sorted((native / "shader-replace/before").rglob("*"))]
        return {path.relative_to(native).as_posix(): path.read_bytes() for path in written if path.is_file()}


def check_shader_key(native):
    recorded = json.loads((native / "build.json").read_text(encoding="utf-8"))
    for name, printed in {"cache_digest": printed_key, "cache_digests": printed_keys}.items():
        if recorded.get(name) is not None and printed(native) != recorded[name]:
            raise ValueError(f"the package's shaders are not those of its build.json ({name})")
    if (native / SHADER_GENERATION).is_file():
        lines = (native / SHADER_GENERATION).read_text(encoding="utf-8").splitlines()
        before = next(line.split(" ", 1)[1] for line in lines if line.startswith("base "))
        if printed_key(native, COROQ_SHADER_GENERATION="1") != before:
            raise ValueError(f"{SHADER_GENERATION} is not in force: a file it speaks for moved after it was written")


def engine_files(folder, kept=None):
    shaders = folder / "shader-replace"
    sums = engine_sums(folder)
    files = {
        "coroq-engine.exe": pinned(folder, sums, "coroq-engine.exe"),
    }
    replacements = sorted(p for p in shaders.iterdir() if p.is_file()) if shaders.is_dir() else []
    if not any(p.suffix == ".dxil" for p in replacements):
        raise ValueError(f"no replacement shaders in {shaders}")
    if os.environ.get("COROQ_PACKAGE_SHADER_VARIANTS") != "0":
        for directory in sorted(shaders.iterdir()):
            if directory.is_dir() and directory.name != "diagnostics":
                replacements.extend(sorted(path for path in directory.rglob("*")
                                           if path.is_file() and path.suffix in {".dxil", ".interface", ".views"}))
    for path in replacements:
        files["shader-replace/" + path.relative_to(shaders).as_posix()] = path.read_bytes()
    for name, expected in FSR.items():
        data = (folder / "fsr" / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"SHA-256 mismatch for fsr/{name}")
        files["fsr/" + name] = data
    files["fsr/RayRegeneration.txt"] = (
        "Supplement to SOURCE.txt. This package also includes the AMD-signed "
        "amd_fidelityfx_denoiser_dx12.dll 1.2.1.4555 from the same SDK 2.4.0 signedbin folder. "
        "See the MIT section of LICENSE-FidelityFX.txt.\n"
    ).encode("ascii")
    for name in WATCH:
        files[name] = pinned(folder, sums, name)
    for name in SDL3:
        if (folder / name).is_file():
            files[name] = pinned(folder, sums, name)
    files.update(vc_runtime_files())
    files.update(mfg_unlocker_files(folder))
    files.update(outside_files(folder, MFG_UNLOCKER_FOR_RTX_20_AND_30))
    files.update(outside_files(folder, DLSS_INT8))
    files.update(xess_files(folder))
    manifests = folder / "manifest"
    if manifests.is_dir():
        found = sorted(p.name for p in manifests.iterdir() if p.is_file() and p.suffix == ".cqm")
        if not found:
            raise ValueError(f"no .cqm manifest in {manifests}")
        for name in found:
            files["manifest/" + name] = pinned(folder, sums, "manifest/" + name)
    for name, expected in AGILITY.items():
        data = (folder / "D3D12" / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"SHA-256 mismatch for D3D12/{name}")
        files["D3D12/" + name] = data
    source = folder / "source.zip"
    if not source.is_file():
        raise ValueError(
            f"{source} is missing: the engine's complete source goes with it (GPL-3.0-or-later)"
        )
    with zipfile.ZipFile(source) as archive:
        names = archive.namelist()
        for notice_name in ("LICENSE", "NOTICE", "THIRD_PARTY.md"):
            path = folder / notice_name
            if path.is_file():
                files[notice_name] = path.read_bytes()
                continue
            inside = [n for n in names if n == notice_name or (n.count("/") == 1 and n.endswith("/" + notice_name))]
            if not inside:
                raise ValueError(f"{notice_name} is in neither {folder} nor its source.zip")
            files[notice_name] = archive.read(inside[0])
    if THIRD_PARTY_HEAD not in files["THIRD_PARTY.md"].decode("utf-8", "replace"):
        raise ValueError("the engine's THIRD_PARTY.md is out of date: build the engine from a trunk whose "
                         "THIRD_PARTY.md starts with THIRD_PARTY_HEAD and whose licenses/ holds the license texts")
    licences = {}
    if (folder / "licenses").is_dir():
        for path in sorted(p for p in (folder / "licenses").iterdir() if p.is_file()):
            licences[path.name] = path.read_bytes()
    else:
        with zipfile.ZipFile(source) as archive:
            for entry in archive.namelist():
                parts = entry.split("/")
                if entry.endswith("/") or len(parts) not in (2, 3) or parts[-2] != "licenses":
                    continue
                licences[parts[-1]] = archive.read(entry)
    if "GPL-3.0.txt" not in licences:
        raise ValueError(f"no licenses/GPL-3.0.txt in {folder} nor in its source.zip: the engine's licence texts go with it")
    if "mfg-unlocker/MFGUnlocker.dll" in files:
        missing = [name for name in MFG_UNLOCKER_LICENCES if name not in licences]
        if missing:
            raise ValueError(f"MFG Unlocker's licence texts are missing from the engine's licenses/: {', '.join(missing)}")
    if kept is not None:
        files.update(kept_shaders(files, *kept))
    if DLSS_INT8 in files:
        missing = [name for name in DLSS_INT8_LICENCES if name not in licences]
        if missing:
            raise ValueError(f"The notices of the lighter DLSS are missing from the engine's licenses/: {', '.join(missing)}")
    revision = None
    for note in ("COMMIT.txt", "BUILD.txt"):
        if (folder / note).is_file():
            words = (folder / note).read_text(encoding="utf-8", errors="replace").split()
            if words and len(words[0]) == 40 and all(c in "0123456789abcdef" for c in words[0]):
                revision = words[0]
                break
    name = None
    if (folder / "COMMIT.txt").is_file():
        words = (folder / "COMMIT.txt").read_text(encoding="utf-8", errors="replace").split()
        if len(words) > 1 and words[1][:2] == "kv" and words[1][2:].rstrip("abcdefghijklmnopqrstuvwxyz").isdigit():
            name = words[1]
    receipt = {
        "revision": revision,
        "name": name,
        "patched_tree": hashlib.sha256(files["coroq-engine.exe"]).hexdigest(),
        "patches": [],
        "sha256": {name: hashlib.sha256(data).hexdigest() for name, data in sorted(files.items())},
    }
    receipt.update(shader_keys(files))
    return files, source.read_bytes(), json.dumps(receipt, indent=2).encode(), streamline_files(folder / "streamline"), licences


def streamline_files(folder):
    files = {}
    for name, expected in STREAMLINE.items():
        path = folder / name
        if not path.is_file():
            if name in STREAMLINE_ROUTE:
                raise ValueError(f"streamline/{name} is missing: DLSS frame generation on an RTX 20 or 30 needs "
                                 "the five Streamline modules")
            if name == RAY_RECONSTRUCTION:
                raise ValueError(f"streamline/{name} is missing: DLSS Ray Reconstruction needs NVIDIA's model")
            raise ValueError(f"streamline/{name} is missing")
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"SHA-256 mismatch for streamline/{name}")
        files[name] = data
    return files


def fetch_inputs():
    cache = TARGET / "package-inputs"
    cache.mkdir(parents=True, exist_ok=True)
    for name, (url, expected) in ARTIFACTS.items():
        dest = cache / name
        if dest.is_file():
            with dest.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() == expected:
                    continue
        request = urllib.request.Request(
            url, headers={"User-Agent": "Indica packager"}
        )
        with urllib.request.urlopen(request, timeout=90) as response:
            content = response.read()
        if hashlib.sha256(content).hexdigest() != expected:
            raise ValueError(f"SHA-256 mismatch for {name}")
        dest.write_bytes(content)
    return cache


def cargo_metadata():
    return json.loads(
        subprocess.check_output(
            [
                "cargo",
                "+stable",
                "metadata",
                "--locked",
                "--format-version",
                "1",
                "--filter-platform",
                PLATFORM,
            ],
            cwd=ROOT,
        )
    )


def check_launcher_build(version):
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        out = root / "build/pkg/out"
        out.mkdir(parents=True)
        subprocess.run(
            [sys.executable, "-I", "-B", ROOT / "scripts/build_desktop.py", out, version],
            check=True,
            env=os.environ.copy(),
        )
        with (root / "coroq-desktop.exe").open("rb") as image:
            if image.read(2) != b"MZ":
                raise ValueError("invalid desktop launcher")


def release_build():
    build = TARGET / "package-build"
    env = os.environ.copy()
    flags = [
        f"--remap-path-prefix={ROOT}=project",
        f"--remap-path-prefix={Path.home()}=builder",
        f"--remap-path-prefix={Path(os.getenv('CARGO_HOME', Path.home() / '.cargo'))}=cargo",
        "-Clink-arg=/PDBALTPATH:%_PDB%",
    ]
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    env["CC_SHELL_ESCAPED_FLAGS"] = "1"
    subprocess.run(
        [
            "cargo",
            "+stable",
            "build",
            "--release",
            "--locked",
            "--target",
            PLATFORM,
            "--target-dir",
            str(build),
        ],
        check=True,
        cwd=ROOT,
        env=env,
    )
    return build / PLATFORM / "release"


CHANGELOG = "changelog.json"
CHANGELOG_GROUPS = ("new", "improved", "fixed", "known")
CHANGELOG_MOST = 2 * 1024 * 1024


def interface_languages():
    text = (ROOT / "src/launcher/InterfaceLanguages.cs").read_text(encoding="utf-8")
    match = re.search(r"Bundled\s*=\s*\{([^}]*)\}", text)
    if not match:
        raise ValueError("no Bundled languages in InterfaceLanguages.cs")
    return re.findall(r'"([^"]+)"', match.group(1))


def changelog(version):
    data = (ROOT / CHANGELOG).read_bytes()
    if len(data) > CHANGELOG_MOST:
        raise ValueError(f"{CHANGELOG} is larger than {CHANGELOG_MOST} bytes")
    doc = json.loads(data.decode("utf-8"))
    if (
        doc.get("format") != "coroq-changelog"
        or doc.get("version") != 1
        or doc.get("product") != "indica"
        or doc.get("channel") not in ("stable", "beta")
    ):
        raise ValueError(f"{CHANGELOG} is not a coroq-changelog version 1 file of Indica (product indica) on a stable or beta channel")
    releases = doc.get("releases")
    if not isinstance(releases, list) or not releases or releases[0].get("version") != version:
        raise ValueError(f"{CHANGELOG} does not start with the notes of {version}")
    languages = interface_languages()
    for release in releases:
        notes = release.get("notes")
        if not isinstance(notes, dict):
            raise ValueError(f"{CHANGELOG}: {release.get('version')} has no notes")
        missing = [code for code in languages if not isinstance(notes.get(code), dict) or not any(notes[code].get(g) for g in CHANGELOG_GROUPS)]
        if missing:
            raise ValueError(f"{CHANGELOG}: {release.get('version')} has no notes in {', '.join(missing)}")
        for code, groups in notes.items():
            for group in CHANGELOG_GROUPS:
                for line in groups.get(group) or []:
                    if not isinstance(line, str) or not line.strip() or "/" in line or "\\" in line or len(line) > 400:
                        raise ValueError(f"{CHANGELOG}: {release.get('version')} {code}.{group}: a line the launcher would not show: {line!r}")
    return data


def put(archive, name, content):
    path = PurePosixPath(name)
    if path.suffix.casefold() == ".pdb":
        raise ValueError(f"private symbols in public package: {name}")
    if path.is_absolute() or ".." in path.parts or "\\" in name or ":" in name:
        raise ValueError(f"unsafe package entry {name}")
    if name in archive.NameToInfo:
        raise ValueError(f"duplicate package entry {name}")
    archive.writestr(zipfile.ZipInfo(name), content, compress_type=zipfile.ZIP_DEFLATED)


def notice(path):
    return path.name.upper().startswith(
        ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE", "AUTHORS")
    )


def rust_notices(archive, metadata):
    for pkg in metadata["packages"]:
        if pkg["source"] is None:
            continue
        base = Path(pkg["manifest_path"]).parent
        names = [p for p in base.iterdir() if p.is_file() and notice(p)]
        for directory in ("licenses", "LICENSES"):
            folder = base / directory
            if folder.is_dir():
                names.extend(p for p in folder.rglob("*") if p.is_file())
                break
        if not names:
            raise ValueError(f"no packaged license file for {pkg['name']}")
        for p in sorted(set(names)):
            put(
                archive,
                f"licenses/rust/{pkg['name']}-{pkg['version']}/{p.relative_to(base).as_posix()}",
                p.read_bytes(),
            )
    sysroot = subprocess.check_output(
        ["rustc", "+stable", "--print", "sysroot"], text=True
    ).strip()
    std_notice = Path(sysroot) / "share/doc/rust/COPYRIGHT-library.html"
    put(
        archive,
        "licenses/rust/standard-library/COPYRIGHT-library.html",
        std_notice.read_bytes(),
    )


def qol_payload_tool():
    import importlib.util

    if not QOL_PAYLOAD.is_file():
        raise ValueError(f"QoL payload helper is missing: {QOL_PAYLOAD}")
    spec = importlib.util.spec_from_file_location("indica_qol_payload", QOL_PAYLOAD)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def qol_package_files(cache=None):
    """Verified qol/ release-tree files that every 0.4.0 portable package carries."""
    module = qol_payload_tool()
    root = Path(cache) if cache is not None else module.default_cache_root()
    try:
        return module.portable_entries(root)
    except Exception as exc:
        raise ValueError(f"pinned QoL payload cache is missing or invalid ({root}): {exc}") from exc


def package(archive, release, cache, metadata, native, streamline, engine=None, virage=None, qol=None):
    import importlib.util

    check_coroq_161(ROOT)
    spec = importlib.util.spec_from_file_location("check_shipped_text", Path(__file__).resolve().with_name("check_shipped_text.py"))
    checker = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(checker)
    found = checker.findings(ROOT)
    if found:
        raise ValueError("shipped text checks failed: " + "; ".join(found[:5]))
    mapping = {
        "coroq-launcher.exe": "Indica.exe",
        "coroq-desktop.exe": "coroq-desktop.exe",
        "coroq-nvprofile.exe": "coroq-nvprofile.exe",
        "coroq-cli.exe": "coroq-cli.exe",
        "coroq_simd.dll": "coroq_simd.dll",
    }
    for src, dest in mapping.items():
        data = (release / src).read_bytes()
        for directory in (ROOT, Path.home()):
            for encoding in ("utf-8", "utf-16-le"):
                if str(directory).lower().encode(encoding) in data.lower():
                    raise ValueError(f"local build path in {src}")
        put(archive, dest, data)
    written = {}

    def licence(name, data):
        if name in written:
            if written[name] != data:
                raise ValueError(f"two different texts for licenses/{name}")
            return
        written[name] = data
        put(archive, "licenses/" + name, data)

    if virage:
        put(archive, "native/benchmark/virage/virage.dll", virage["virage.dll"])
        for name, target in VIRAGE_LICENCES.items():
            licence(target, virage[name])
        licence(VIRAGE_NATIVES[0], virage["natives"])
        if virage.get("tracks") is not None:
            if json.loads(virage["revision"]).get("files", {}).get("tracks.json") != hashlib.sha256(virage["tracks"]).hexdigest():
                raise ValueError("revision.json does not pin the tracks.json made from the VIrage release")
            put(archive, "native/benchmark/virage/tracks.json", virage["tracks"])
        put(archive, "native/benchmark/virage/revision.json", virage["revision"])
    if engine is not None:
        files, _, receipt, _, licences = engine
        for name, data in files.items():
            put(archive, "native/" + name, data)
        for name, data in sorted(licences.items()):
            licence(name, data)
        for name, target in XESS_LICENCES.items():
            if "xess/" + name in files:
                licence(target, files["xess/" + name])
    else:
        receipt = (native / "build.json").read_bytes()
        recorded = json.loads(receipt)["sha256"]
        for source in ("coroq-engine.exe", "LICENSE"):
            if source not in recorded:
                raise ValueError(f"{source} is not in the native build receipt")
            data = (native / source).read_bytes()
            if hashlib.sha256(data).hexdigest() != recorded[source]:
                raise ValueError(f"native build receipt mismatch for {source}")
            put(archive, "native/" + source, data)
        licence("GPL-3.0.txt", (ROOT / "LICENSE").read_bytes() + GPL_OFFER.encode("utf-8"))
    put(archive, "native/build.json", receipt)
    put(archive, ENGINE_SWITCHES, engine_switches())
    for name, data in streamline.items():
        put(archive, "native/streamline/" + name, data)
        if name in STREAMLINE_LICENCES:
            licence(STREAMLINE_LICENCES[name], data)
    guide_shipped = tuple(n for n in guide_docs() if n not in (CLI_DOC, *MCP_DOCS))
    for name, data in {**mods_docs(), **mods_docs(names=SETTINGS_DOCS), **mods_docs(names=guide_shipped), **mods_docs(names=MIGRATION_DOCS)}.items():
        put(archive, name, data)
    put(archive, "LICENSE.txt", (ROOT / "LICENSE").read_bytes())
    put(archive, "NOTICE", (ROOT / "NOTICE").read_bytes())
    third_party = (ROOT / "THIRD_PARTY.md").read_bytes()
    if THIRD_PARTY_HEAD not in third_party.decode("utf-8", "replace"):
        raise ValueError("THIRD_PARTY.md must start with THIRD_PARTY_HEAD")
    put(archive, "THIRD_PARTY.md", third_party)
    put(archive, "RELEASE_NOTES.md", (ROOT / "RELEASE_NOTES.md").read_bytes())
    put(archive, CHANGELOG, changelog(next(p["version"] for p in metadata["packages"] if p["id"] == metadata["resolve"]["root"])))
    put(archive, CLI_DOC, cli_doc())
    for name, data in mcp_docs().items():
        put(archive, name, data)
    for path in sorted((ROOT / "licenses").glob("*.txt")):
        licence(path.name, path.read_bytes().replace(b"\r\n", b"\n"))
    licence("GPL-2.0.txt", (ROOT / "research/LICENSE").read_bytes())
    for module in sorted((ROOT / "research/coroq_reference").glob("*.py")):
        put(archive, "runtime/coroq_reference/" + module.name, module.read_bytes())
    with zipfile.ZipFile(cache / PYTHON) as python:
        for member in python.namelist():
            put(archive, "runtime/" + member, python.read(member))
        put(archive, "vcruntime140.dll", python.read("vcruntime140.dll"))
    for wheel in (CAPSTONE, UNICORN):
        with zipfile.ZipFile(cache / wheel) as deps:
            for member in deps.namelist():
                path = PurePosixPath(member)
                if path.suffix in (".py", ".dll") or notice(path):
                    put(archive, "runtime/" + member, deps.read(member))
    licence("Python-PSF-License.html", (cache / "python-license.html").read_bytes())
    for name, component in ((CAPSTONE_SOURCE, "Capstone"), (UNICORN_SOURCE, "Unicorn")):
        with tarfile.open(cache / name) as source:
            for member in source:
                path = PurePosixPath(member.name)
                if member.isfile() and notice(path):
                    put(
                        archive,
                        f"licenses/{component}/" + "/".join(path.parts[1:]),
                        source.extractfile(member).read(),
                    )
    rust_notices(archive, metadata)
    if qol is None:
        raise ValueError("QoL payload entries were not supplied: every 0.4.0 package bundles qol/")
    for name, data in sorted(qol.items()):
        put(archive, name, data)


def verify(path):
    with tempfile.TemporaryDirectory(prefix="coroq-portable-") as tmp:
        copied = Path(tmp) / "application"
        with zipfile.ZipFile(path) as archive:
            archive.extractall(copied)
        qol_payload_tool().verify_tree(copied)
        env = {
            k: os.environ[k]
            for k in ("SystemRoot", "WINDIR", "TEMP", "TMP")
            if k in os.environ
        }
        env["PATH"] = str(Path(env["SystemRoot"]) / "System32")
        env["COROQ_PROFILE_DIR"] = str(Path(tmp) / "profile")
        env["COROQ_TEST_HEADLESS"] = "1"
        worker = [str(copied / "runtime/python.exe"), "-I", "-X", "utf8"]
        subprocess.run(
            [*worker, "-m", "coroq_reference", "--help"],
            check=True,
            cwd=tmp,
            env=env,
        )
        check = (
            "import pathlib, sys, capstone, unicorn, coroq_reference;"
            "base=pathlib.Path(sys.executable).parent;"
            "assert all(pathlib.Path(p).is_relative_to(base) for p in sys.path);"
            "assert all(pathlib.Path(m.__file__).is_relative_to(base) for m in "
            "(capstone, unicorn, coroq_reference));"
            "uc=unicorn.Uc(unicorn.UC_ARCH_X86,unicorn.UC_MODE_64);"
            "cs=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_64);"
            "assert next(cs.disasm_lite(bytes([0xc3]),0))[2]=='ret';"
            "import ctypes; ctypes.CDLL(str(base.parent/'coroq_simd.dll')).coroq_vex_filter"
        )
        subprocess.run([*worker, "-c", check], check=True, cwd=tmp, env=env)
        if not (copied / CLI_DOC).is_file():
            raise ValueError(f"the package has no {CLI_DOC}")
        for name in MIGRATION_DOCS:
            if not (copied / name).is_file():
                raise ValueError(f"the package has no {name}")
        subprocess.run(
            [str(copied / "coroq-cli.exe"), "--version"],
            check=True,
            cwd=tmp,
            env=env,
        )
        if os.environ.get("COROQ_SKIP_UI_CAPTURE") == "1":
            print("ui capture: skipped (COROQ_SKIP_UI_CAPTURE=1)", flush=True)
        else:
            subprocess.run(
                [str(copied / "Indica.exe"), "--ui-demo", "--capture", str(Path(tmp) / "screens")],
                check=True, cwd=tmp, env=env,
            )
        for name in MODS_DOCS + SETTINGS_DOCS + guide_docs() + tuple(mcp_docs()):
            if not (copied / name).is_file():
                raise ValueError(f"the package has no {name}")
        for name in ("docs/f10-controls.md", "docs/f10-controls.fr.md"):
            if b"TrueKeys" not in (copied / name).read_bytes():
                raise ValueError(f"the package's {name} does not document TrueKeys")
        subprocess.run(
            [str(copied / "native/coroq-engine.exe"), "run", "--help"],
            check=True,
            cwd=tmp,
            env=env,
            stdout=subprocess.DEVNULL,
        )
        check_shader_key(copied / "native")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--streamline",
        type=Path,
        default=os.environ.get("COROQ_PACKAGE_STREAMLINE"),
        help="folder with the pinned DLSS files (never in the repository)",
    )
    parser.add_argument(
        "--no-streamline",
        action="store_true",
        help="package without DLSS and frame generation (a test package)",
    )
    parser.add_argument(
        "--prebuilt",
        type=Path,
        help="a folder with the release binaries built elsewhere (coroq-launcher.exe, "
        "coroq-desktop.exe, coroq-nvprofile.exe, coroq-cli.exe, coroq_simd.dll), in "
        "place of a release build on this PC",
    )
    parser.add_argument(
        "--engine-dir",
        type=Path,
        default=os.environ.get("COROQ_PACKAGE_ENGINE"),
        help="the engine's release folder: coroq-engine.exe, shader-replace, D3D12, "
        "streamline and source.zip (mfg-unlocker, mfg-unlocker-1.8.1 and RTX40MFG-UI.ini when it has MFG Unlocker)",
    )
    parser.add_argument(
        "--virage-dir",
        type=Path,
        default=os.environ.get("COROQ_PACKAGE_VIRAGE"),
        help="VIrage's release archive for Windows, unpacked (manifest.json, tools/virage.dll, licenses/, "
        "tracks/), every file used pinned; without it the package has no benchmark",
    )
    parser.add_argument(
        "--virage-tracks",
        type=Path,
        default=os.environ.get("COROQ_PACKAGE_VIRAGE_TRACKS"),
        help="VIrage's tracks/ at the release's commit (default: the release's own tracks/), made into "
        "native/benchmark/virage/tracks.json (pinned); without either, no tracks.json",
    )
    parser.add_argument(
        "--shaders-kept",
        type=Path,
        default=os.environ.get("COROQ_PACKAGE_SHADERS_KEPT"),
        help="what `coroq-engine shader-generation keep` wrote for the version whose shaders players keep; without it, "
        "a new shader key has them prepare every shader again",
    )
    parser.add_argument(
        "--shaders-measured",
        type=Path,
        default=os.environ.get("COROQ_PACKAGE_SHADERS_MEASURED"),
        help="what `coroq-engine shader-generation measure` wrote with this very engine",
    )
    parser.add_argument(
        "--shaders-cache",
        type=Path,
        action="append",
        default=[],
        help="the launcher's folder of a console's shaders, as given to `shader-generation keep` (only read)",
    )
    parser.add_argument(
        "--title",
        type=Path,
        default=os.environ.get("COROQ_PACKAGE_TITLE"),
        help="the game's folder, whose shaders are compared with those of the version kept (only read)",
    )
    parser.add_argument(
        "--qol-cache",
        type=Path,
        default=os.environ.get("INDICA_QOL_CACHE"),
        help="pinned Indica 0.3.1 QoL payload cache (default: $INDICA_QOL_CACHE or "
        "../payload-cache/indica-0.3.1-qol); required and verified by hash before packaging",
    )
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("the package build and portable smoke test require Windows")
    try:
        check_coroq_161(ROOT)
        qol = qol_package_files(args.qol_cache)
    except Exception as exc:
        parser.error(str(exc))
    native = TARGET / "release/native"
    kept = None
    if args.shaders_kept is not None:
        if args.engine_dir is None or args.shaders_measured is None or args.title is None:
            parser.error("--shaders-kept goes with --engine-dir, --shaders-measured and --title")
        kept = (Path(args.shaders_kept), Path(args.shaders_measured), args.shaders_cache, Path(args.title))
    engine = None
    if args.engine_dir is not None:
        if args.no_streamline or args.streamline is not None:
            parser.error("--engine-dir takes the engine folder's own streamline folder")
        engine = engine_files(Path(args.engine_dir), kept)
    elif not (native / "build.json").is_file():
        parser.error(
            "give the engine's release folder with --engine-dir (or COROQ_PACKAGE_ENGINE)"
        )
    with (ROOT / "research/pyproject.toml").open("rb") as manifest:
        dependencies = tomllib.load(manifest)["project"]["dependencies"]
    if set(dependencies) != {"capstone==5.0.7", "unicorn==2.1.4"}:
        raise ValueError("update pinned packaging inputs for the worker dependencies")
    if engine is not None:
        streamline = engine[3]
    elif args.no_streamline:
        streamline = {}
    elif args.streamline is None:
        parser.error(
            "the player package needs the DLSS folder: --streamline DIR "
            "(or --no-streamline for a package without DLSS)"
        )
    else:
        streamline = streamline_files(Path(args.streamline))
    metadata = cargo_metadata()
    version = next(
        p["version"]
        for p in metadata["packages"]
        if p["id"] == metadata["resolve"]["root"]
    )
    check_launcher_build(version)
    cache = fetch_inputs()
    release = Path(args.prebuilt) if args.prebuilt is not None else release_build()
    out = TARGET / "dist"
    out.mkdir(exist_ok=True)
    target = out / f"Indica-{version}-windows-x64.zip"
    with tempfile.TemporaryDirectory(dir=out) as staging:
        candidate = Path(staging) / target.name
        with zipfile.ZipFile(candidate, "w") as archive:
            virage = virage_files(Path(args.virage_dir)) if args.virage_dir is not None else None
            if virage is not None:
                virage["tracks"] = virage_tracks(Path(args.virage_dir), args.virage_tracks)
            package(archive, release, cache, metadata, native, streamline, engine, virage, qol=qol)
        verify(candidate)
        os.replace(candidate, target)
    with target.open("rb") as stream:
        print(
            f"{target.name}  SHA-256 {hashlib.file_digest(stream, 'sha256').hexdigest()}"
        )


if __name__ == "__main__":
    main()
