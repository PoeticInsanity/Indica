Indica — Copyright (C) 2026 the Indica contributors. Indica is an Indica-branded fork derived from Coroq 1.6.1 (commit 169824f2a324403f9921888d823331c2b6419e31; canonical Radicle project https://oak.radicle.garden/z4UZCHMaBaq3yLXwHoG1q5DXVQL5U); the upstream Coroq copyright, trademark terms and third-party licence notices below are preserved.

Coroq — © the Coroq contributors. Portions are derived from other open-source projects: see NOTICE.

# Third-party components

Copyright (C) 2026 the Coroq contributors.

Coroq is licensed under the GNU General Public License v3.0 or later (text in `licenses/GPL-3.0.txt`).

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

## Components shipped with the engine

Third-party components shipped with the engine, each under its own licence; their texts are in `licenses/`, one file
per component.

| Component | Licence | Text |
|---|---|---|
| SDL3 (`SDL3.dll`) | zlib | `licenses/SDL3-zlib.txt` |
| AMD Radeon Anti-Lag 2 SDK (DirectX 12) | MIT | `licenses/AMD-Anti-Lag-2-MIT.txt` |
| AMD FidelityFX SDK, FSR (`fsr\`) | MIT | `licenses/FidelityFX-SDK-MIT.txt` |
| Intel XeSS SDK 3.0.2: super resolution, frame generation and Xe Low Latency (`xess\libxess.dll`, `xess\libxess_fg.dll`, `xess\libxell.dll`, unmodified binaries) | Intel Simplified Software License (October 2022) | `licenses/Intel-XeSS-SDK.txt`, `licenses/Intel-XeSS-SDK-third-party-programs.txt` |
| NVIDIA DLSS, DLSS Ray Reconstruction, DLSS frame generation, DLSS 5 neural rendering 310.9.16 (experimental, RTX 50, unofficial on RTX 40) and Reflex Frame Warp (`streamline\`) | NVIDIA RTX SDK | `licenses/NVIDIA-DLSS.txt`, `licenses/NVIDIA-Reflex.txt` |
| NVIDIA Streamline 2.14.16 (`streamline\sl.*.dll`: DLSS frame generation on RTX 20 and 30, unofficial) | MIT | `licenses/NVIDIA-Streamline-MIT.txt` |
| Microsoft DirectX 12 Agility SDK (`D3D12\`) | Microsoft (licence terms) | `licenses/D3D12-Agility-SDK-Microsoft.txt` |
| Microsoft Visual C++ runtime 14.51 (`msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`, unmodified) | Microsoft (licence terms) | `licenses/Microsoft-Visual-Cpp-Runtime.txt` |
| D3D12 Memory Allocator (in the engine; its TLSF search carries a fix from VulkanMemoryAllocator, also MIT, Advanced Micro Devices) | MIT | `licenses/D3D12MA-MIT.txt`, `licenses/D3D12MA-NOTICES.txt` |
| mimalloc 3.3.2 and `libmimalloc-sys` 0.1.49 (in the engine) | MIT | `licenses/mimalloc-MIT.txt`, `licenses/libmimalloc-sys-MIT.txt` |
| NVIDIA Image Scaling SDK (in the engine) | MIT | `licenses/NIS-MIT.txt` |
| AMD FidelityFX CAS 1.20190610 (in the engine) | MIT | `licenses/FidelityFX-CAS-MIT.txt` |
| RCAS of the AMD FidelityFX SDK 2.4.0 (in the engine) | MIT | `licenses/FidelityFX-SDK-MIT.txt` |
| AMD texture addressing tables (in the engine) | MIT | `licenses/AMD-addrlib-MIT.txt` |
| libdeflate 1.27 (zlib decoder, statically linked) | MIT | `licenses/libdeflate-MIT.txt` |
| libopus 1.5.2 (Opus decoder, statically linked) | BSD-3-Clause | `licenses/opus-BSD-3-Clause.txt` |
| smallvec 1.16.6 (in the engine) | MIT OR Apache-2.0, used under MIT | `licenses/smallvec-MIT.txt` |
| fast-bcpack 0.2.0 (BCPack decoder, in the engine) | MIT OR Apache-2.0, used under MIT | `licenses/fast-bcpack-MIT.txt`, `licenses/fast-bcpack-NOTICES.md` |
| Mesa ACO opcode list (GFX10 tables, in the engine) | MIT | `licenses/GFX10-Opcode-Tables-MIT.txt` |
| AMD machine-readable RDNA 2 ISA (GFX10 tables, in the engine) | MIT | `licenses/AMD-Machine-Readable-ISA-MIT.txt` |
| FFmpeg WMA Pro tables (XMA2 decoder, in the engine) | LGPL-2.1-or-later, used under GPL-3.0-or-later (section 3 of the LGPL-2.1) | `licenses/FFmpeg-LGPL-2.1.txt` |
| Larp-Universal-Rain-Fix, by KetcappDev and its contributors (base of the rain fix, in the engine) | MIT | `licenses/Universal-Rain-Fix-MIT.txt` |
| DLSS kernels in INT8 for RTX 20 and 30, by sdli1995 (dlssg_for_sm86 0.4.3), unofficial (`dlss-int8\kernels.bin`) | derived from NVIDIA's DLSS, in binary form only | `licenses/DLSS-INT8-NOTICE.md`, `licenses/NVIDIA-DLSS.txt` |
| MFG Unlocker 1.7.3 (`mfg-unlocker\`) and 1.8.1 (`mfg-unlocker-1.8.1\`) | MIT | `licenses/MFG-Unlocker-MIT.txt`, `licenses/MFG-Unlocker-NOTICE.md` |
| Dear ImGui, in MFG Unlocker | MIT | `licenses/MFG-Unlocker-ImGui-MIT.txt` |
| MinHook, in MFG Unlocker | BSD-2-Clause | `licenses/MFG-Unlocker-MinHook-BSD-2-Clause.txt` |
| Ultimate ASI Loader, in MFG Unlocker | MIT | `licenses/MFG-Unlocker-Ultimate-ASI-Loader-MIT.txt` |
| Archivo 2.001 fonts, Expanded ExtraBold and SemiExpanded Bold (in the engine's overlay and launch window), by the Archivo Project Authors | OFL-1.1 | `licenses/OFL-1.1-archivo.txt` |
| IBM Plex Sans 3.006 and IBM Plex Mono 2.005 fonts, Regular, Medium and SemiBold (in the engine's overlay and launch window), by IBM Corp., Reserved Font Name "Plex" | OFL-1.1 | `licenses/OFL-1.1-ibm-plex.txt` |
| Lucide 1.94.0 icons (in the engine's overlay) | ISC | `licenses/ISC-lucide.txt` |
| Rust crates in the engine and the Rust standard library | per crate (MIT, Apache-2.0, BSD-3-Clause, Zlib…) | `licenses/rust/` |
| Coroq | GPL-3.0-or-later | `licenses/GPL-3.0.txt` |

`licenses/rust/iced-x86-1.22.0/LICENSE.txt` is the standard MIT text, with the copyright line taken from the files of
iced-x86.

The headers of the third-party files kept in the source tree (`crates/coroq-gpu/d3d12ma/`,
`crates/coroq-gpu/native/amd/`, `crates/coroq-gpu/src/presentation/upscale/cas/`, `rcas/` and `nis/`, the GFX10 opcode
and ISA tables) carry their own copyright and licence notices, which apply to those files.
