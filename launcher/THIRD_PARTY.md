Indica — Copyright (C) 2026 the Indica contributors. Indica is an Indica-branded fork derived from Coroq 1.6.1 (commit 169824f2a324403f9921888d823331c2b6419e31; canonical Radicle project https://oak.radicle.garden/z4UZCHMaBaq3yLXwHoG1q5DXVQL5U); the upstream Coroq copyright, trademark terms and third-party licence notices below are preserved.

Coroq — © the Coroq contributors. Portions are derived from other open-source projects: see NOTICE.

# Third-party components

Copyright (C) 2026 the Coroq contributors.

Coroq is licensed under the GNU General Public License v3.0 or later (text in `licenses/GPL-3.0.txt`), except
the reference CPU module (`runtime/coroq_reference`, sources in `research/`), licensed GPL-2.0-or-later.

## Derived works and additional terms

Coroq is a fork of Kelvaroq (GPL-3.0-or-later), by the Kelvaroq contributors. Parts of Coroq are also derived from
other free software projects. Those projects, their licences and their copyright notices are listed in `NOTICE`.
`NOTICE` also states the additional terms under section 7(e) of the GPL-3.0 that apply to the Coroq name, logo and
visual identity.

That two programs for reflections read views that differ between the lanes of a wave without saying so was found by
recompdev for Tequila (GPL-3.0-or-later), commit d3dfe1d3 of <https://github.com/recompdev/tequila>; the correction is
our own.

The wait for the title's frame pools follows QFV (GPL-3.0-or-later), by lewisdoesstuff, commit 64ae0a19 of
<https://github.com/lewisdoesstuff/qfv>, which names EngineHook, LarpSandwich and the forks they credit as the finders
of the faults.

That the helper pixels of the burning ground should go through a list of their own was found by Dagorhir first
(<https://github.com/dagorhir-larpiest/dagorhir>, commit c2516b3), then by Rafx-Nvidia (GPL-3.0), by FaelSemW, commit
5f88fac of <https://github.com/FaelSemW/Rafx-Nvidia>. Only the idea is theirs: no code is taken.

That the title's sorting of the decals' tiles goes wrong on cards with waves of 32 was found by TrustNo1 and the Darner
contributors (GPL-3.0-or-later), commit 637c992 of <https://github.com/tyr0nsur/Darner>, and reached Coroq by way of
Tequila v0.8.0 (GPL-3.0-or-later) by recompdev, <https://github.com/recompdev/tequila>; the rule is our own.

That Windows can list the threads of one program without those of the whole PC, and how to know that such a list is
complete, comes from mayathaim-hue for Tequila (GPL-3.0-or-later), commit 633334d0 of
<https://github.com/recompdev/tequila>.

That the graphics driver's own compiles take the fast cores of an Intel processor with two kinds of cores was reported
by leighstappen and answered by Ememas07 for Tequila (GPL-3.0-or-later), commit 891d8c8f of
<https://github.com/recompdev/tequila>; `COROQ_DRIVER_BG_THREADS=slower` follows its rule.

## Components shipped in this package

Third-party components shipped in this package, each under its own licence; their texts are in `licenses/`, one file
(or one folder) per component. Those of the engine are listed in `native/THIRD_PARTY.md`.

| Component | Licence | Text |
|---|---|---|
| Coroq | GPL-3.0-or-later | `licenses/GPL-3.0.txt` |
| Reference CPU module (`runtime/coroq_reference`) | GPL-2.0-or-later | `licenses/GPL-2.0.txt` |
| CPython 3.14 (`runtime/`) | PSF | `licenses/Python-PSF-License.html` |
| Capstone 5.0.7 (`runtime/`) | BSD-3-Clause | `licenses/Capstone/` |
| Unicorn Engine 2.1.4 (`runtime/`) | GPL-2.0 | `licenses/Unicorn/` |
| Rust crates and the Rust standard library | per crate (MIT, Apache-2.0…) | `licenses/rust/` |
| VIrage 0.7.2, by enzo_frnt and the VIrage Team (`native/benchmark/virage`): `virage.dll`, built from its source at commit 18d6a998 with five corrections made by the Coroq contributors on 2026-12-22, 2026-12-25 and 2026-12-26 (`launcher/scripts/virage-0.7.2.patch` in the source tree); `tracks.json`, made from its tracks by the Coroq contributors | GPL-3.0-or-later | `licenses/VIrage-GPL-3.0.txt` |
| VIrage up to 0.7.0, by enzo_frnt and the VIrage Team: the reference track in `tracks.json`, and the parts of the launcher's benchmark written after its runner | MIT | `licenses/VIrage-0.7.0-MIT.txt` |
| windows-sys, in VIrage's `virage.dll` | MIT | `licenses/VIrage-windows-sys-MIT.txt` |
| ScriptHook VI natives database, the native addresses in VIrage's `virage.dll` | CC BY 4.0 | `licenses/ScriptHookVI-Natives-CC-BY-4.0.txt` |
| Archivo 2.001 fonts, Expanded ExtraBold and SemiExpanded Bold (in the launcher and Indica Setup), by the Archivo Project Authors | OFL-1.1 | `licenses/OFL-1.1-archivo.txt` |
| IBM Plex Sans 3.006 and IBM Plex Mono 2.005 fonts, Regular, Medium and SemiBold (in the launcher and Indica Setup), by IBM Corp., Reserved Font Name "Plex" | OFL-1.1 | `licenses/OFL-1.1-ibm-plex.txt` |
| Lucide icons (in the launcher and Indica Setup) | ISC | `licenses/ISC-lucide.txt` |
| Brand outlines of Windows (Simple Icons 12.4.0), NVIDIA, AMD and Intel (Simple Icons 16.39.0), in the launcher | CC0-1.0 for the outlines; the trademarks remain their owners' | `licenses/CC0-1.0-simple-icons.txt` |
| Tux (Simple Icons 16.40.0 outline), in the launcher: by Larry Ewing (lewing@isc.tamu.edu), made with The GIMP | outline CC0-1.0; "Permission to use and/or modify this image is granted provided you acknowledge me lewing@isc.tamu.edu and The GIMP if someone asks." | `licenses/CC0-1.0-simple-icons.txt` |
| MFG Unlocker 1.7.3 (`native/mfg-unlocker`) and 1.8.1 (`native/mfg-unlocker-1.8.1`), unofficial | MIT | `licenses/MFG-Unlocker-MIT.txt`, `licenses/MFG-Unlocker-NOTICE.md` |
| Dear ImGui, in MFG Unlocker | MIT | `licenses/MFG-Unlocker-ImGui-MIT.txt` |
| MinHook, in MFG Unlocker | BSD-2-Clause | `licenses/MFG-Unlocker-MinHook-BSD-2-Clause.txt` |
| Ultimate ASI Loader, in MFG Unlocker | MIT | `licenses/MFG-Unlocker-Ultimate-ASI-Loader-MIT.txt` |
| DLSS kernels in INT8 for RTX 20 and 30, by sdli1995 (dlssg_for_sm86 0.4.3), unofficial (`native/dlss-int8`) | derived from NVIDIA's DLSS, in binary form only | `licenses/DLSS-INT8-NOTICE.md`, `licenses/NVIDIA-DLSS.txt` |
| Engine components | see `native/THIRD_PARTY.md` | `licenses/` |

The paths under `licenses/` are those of the installed package. In the source tree, `licenses/` holds the texts of
the fonts, icons and brand outlines, and of VIrage up to 0.7.0; `scripts/package_windows.py` adds the others when it
builds the package: the GPL-3.0 text from `LICENSE`, the GPL-2.0 text from `research/LICENSE`, the engine's
`licenses/`, the texts shipped with the bundled runtimes, the Rust crates and the benchmark bundle.

## QoL add-on payloads (0.3.1)

Indica 0.3.1 bundles the approved quality-of-life add-ons offline in `qol/` (installed to `{app}\qol`; the launcher
seeds the managed hidden store from `{app}\qol\live`). Their files, versions, hashes and source provenance are pinned
in `qol/manifest.json` and `tools/indica-qol/qol-manifest.json`; the complete upstream license and notice texts ship
under `qol/licenses/`:

| Component | Licence | Text |
|---|---|---|
| ViceHook 0.33.0 (hook core; NOTICE.md retained with LICENSE) | MIT | `qol/licenses/ViceHook/LICENSE`, `qol/licenses/ViceHook/NOTICE.md` |
| ViceHook 0.33.0 Kelvaroq adapter (`ViceHookKelvaroq.dll`) | MIT | `qol/licenses/ViceHook/LICENSE`, `qol/licenses/ViceHook/NOTICE.md`, `qol/licenses/ViceHook/LOADER.md` |
| Fair Races 0.4.1 | MIT | `qol/licenses/FairRaces/LICENSE`, `qol/licenses/FairRaces/README.md` |
| Kerosene 0.14.1-alpha (SDL3 and third-party notices retained as shipped by Kerosene) | MIT; SDL3 zlib; third-party notices | `qol/licenses/Kerosene/Kerosene-LICENSE.txt`, `qol/licenses/Kerosene/SDL3-LICENSE.txt`, `qol/licenses/Kerosene/THIRD-PARTY.txt`, `qol/licenses/Kerosene/ViceHook-LICENSE.txt`, `qol/licenses/Kerosene/ViceHook-NOTICE.md` |
| Spotify Radio 0.3.3 (`vi_radio.asi`) | MIT | `qol/licenses/Spotify/LICENSE`, `qol/licenses/Spotify/README.md` |

Kerosene's bundled old ViceHook 0.27.0, its XInput proxy loader, SDL3.dll and network/installer scripts are excluded;
Indica supplies signed ViceHook 0.33.0 and the matching 0.33.0 adapter instead.

The 0.4.0 source payload manifest also adds the **Indica Purple Haze** Kerosene theme (GPL-3.0-or-later,
Copyright (C) 2026 the Indica contributors, adapted from the prior Vodka Indica theme) at
`qol/live/Kerosene/themes/indica-purple-haze.ini`, `indica-logo.png`,
`indica-purple-haze-credits.txt` and `qol/licenses/Indica-Purple-Haze/CREDITS.txt`. The 0.4.0 source
manifest pins 262 payload files (249 live, 13 license/notice; 263 release-tree files with the manifest).
Kerosene's MIT license and notice files stay unchanged, its stock KEROSENE logo, kerosene.gg site label
and version remain visible, and no affiliation or endorsement by the Kerosene authors is claimed. The
theme files are delivered copy-if-absent and never selected automatically; existing user themes and
Kerosene settings remain untouched. The stable 0.3.3 release (258 payload files + manifest, 259 tree
files) and its cache are unchanged.

The 0.3.1 catalog also lists two **download-on-toggle only** native mods in `qol/manifest.json` (default OFF, stored
under `%LOCALAPPDATA%\Indica\qol\native`, never in `qol/` or this installer): Leonida Motels 0.8.0 by sjackp (all
rights reserved) and Homestead 0.4.1 by svnvs (personal play/share links only, no mirroring or
passing on; licence link https://git.gtahub.st/seven/homestead/raw/tag/v0.4.1/LICENSE.md;
LICENSE.md is not inside the ZIP and Homestead is not MIT). Both must be downloaded only from
their official releases and are never bundled, mirrored or rehosted; the optional Homestead
Christmas-1.hsp pack is excluded. Garage Homestead Add-on 0.6 is parked/not offered. See
`tools/indica-qol/DOWNLOAD_ONLY.md` for provenance, privacy notes and validation status. The
payloads are not committed as binaries to this repository.

Manufacturer and system brands in the launcher: unchanged outlines, in a single colour (that of the text), at icon
size, only to identify the graphics card, the processor or the system (nominative use); no partnership or endorsement
is implied. The Simple Icons CC0 covers the outlines, not the trademarks. Windows is a trademark of the Microsoft group
of companies. NVIDIA is a trademark of NVIDIA Corporation. AMD is a trademark of Advanced Micro Devices, Inc. Intel is
a trademark of Intel Corporation or its subsidiaries. Linux® is the registered trademark of Linus Torvalds in the U.S.
and other countries.
