Indica — Copyright (C) 2026 the Indica contributors. Indica is an Indica-branded fork derived from Coroq 1.5.0 (commit 1310262253fb54141a884a5586e1d89a81fd2211; canonical Radicle project https://oak.radicle.garden/z4UZCHMaBaq3yLXwHoG1q5DXVQL5U); the upstream Coroq copyright, trademark terms and third-party licence notices below are preserved.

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
| VIrage 0.7.2, by enzo_frnt and the VIrage Team (`native/benchmark/virage`): `virage.dll`, built from its source at commit 18d6a998 with two corrections made by the Coroq contributors on 2026-12-22 (`launcher/scripts/virage-0.7.2.patch` in the source tree); `tracks.json`, made from its tracks by the Coroq contributors | GPL-3.0-or-later | `licenses/VIrage-GPL-3.0.txt` |
| VIrage up to 0.7.0, by enzo_frnt and the VIrage Team: the reference track in `tracks.json`, and the parts of the launcher's benchmark written after its runner | MIT | `licenses/VIrage-0.7.0-MIT.txt` |
| windows-sys, in VIrage's `virage.dll` | MIT | `licenses/VIrage-windows-sys-MIT.txt` |
| ScriptHook VI natives database, the native addresses in VIrage's `virage.dll` | CC BY 4.0 | `licenses/ScriptHookVI-Natives-CC-BY-4.0.txt` |
| Archivo 2.001 fonts, Expanded ExtraBold and SemiExpanded Bold (in the launcher and Indica Setup), by the Archivo Project Authors | OFL-1.1 | `licenses/OFL-1.1-archivo.txt` |
| IBM Plex Sans 3.006 and IBM Plex Mono 2.005 fonts, Regular, Medium and SemiBold (in the launcher and Indica Setup), by IBM Corp., Reserved Font Name "Plex" | OFL-1.1 | `licenses/OFL-1.1-ibm-plex.txt` |
| Lucide icons (in the launcher and Indica Setup) | ISC | `licenses/ISC-lucide.txt` |
| Brand outlines of Windows (Simple Icons 12.4.0), NVIDIA, AMD and Intel (Simple Icons 16.39.0), in the launcher | CC0-1.0 for the outlines; the trademarks remain their owners' | `licenses/CC0-1.0-simple-icons.txt` |
| Tux (Simple Icons 16.40.0 outline), in the launcher: by Larry Ewing (lewing@isc.tamu.edu), made with The GIMP | outline CC0-1.0; "Permission to use and/or modify this image is granted provided you acknowledge me lewing@isc.tamu.edu and The GIMP if someone asks." | `licenses/CC0-1.0-simple-icons.txt` |
| MFG Unlocker 1.7.3, unofficial (`native/mfg-unlocker`) | MIT | `licenses/MFG-Unlocker-MIT.txt`, `licenses/MFG-Unlocker-NOTICE.md` |
| Dear ImGui, in MFG Unlocker | MIT | `licenses/MFG-Unlocker-ImGui-MIT.txt` |
| MinHook, in MFG Unlocker | BSD-2-Clause | `licenses/MFG-Unlocker-MinHook-BSD-2-Clause.txt` |
| Ultimate ASI Loader, in MFG Unlocker | MIT | `licenses/MFG-Unlocker-Ultimate-ASI-Loader-MIT.txt` |
| Engine components | see `native/THIRD_PARTY.md` | `licenses/` |

The paths under `licenses/` are those of the installed package. In the source tree, `licenses/` holds the texts of
the fonts, icons and brand outlines, and of VIrage up to 0.7.0; `scripts/package_windows.py` adds the others when it
builds the package: the GPL-3.0 text from `LICENSE`, the GPL-2.0 text from `research/LICENSE`, the engine's
`licenses/`, the texts shipped with the bundled runtimes, the Rust crates and the benchmark bundle.

Manufacturer and system brands in the launcher: unchanged outlines, in a single colour (that of the text), at icon
size, only to identify the graphics card, the processor or the system (nominative use); no partnership or endorsement
is implied. The Simple Icons CC0 covers the outlines, not the trademarks. Windows is a trademark of the Microsoft group
of companies. NVIDIA is a trademark of NVIDIA Corporation. AMD is a trademark of Advanced Micro Devices, Inc. Intel is
a trademark of Intel Corporation or its subsidiaries. Linux® is the registered trademark of Linus Torvalds in the U.S.
and other countries.
