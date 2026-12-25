Indica — Copyright (C) 2026 the Indica contributors. Indica is an Indica-branded fork derived from Coroq 1.5.0 (commit 1310262253fb54141a884a5586e1d89a81fd2211; canonical Radicle project https://oak.radicle.garden/z4UZCHMaBaq3yLXwHoG1q5DXVQL5U); the upstream Coroq copyright, trademark terms and third-party licence notices below are preserved.

Coroq — © the Coroq contributors. Portions are derived from other open-source projects: see NOTICE.

# Third-party components

Copyright (C) 2026 the Coroq contributors.

Coroq is licensed under the GNU General Public License v3.0 or later (text in `licenses/GPL-3.0.txt`).

## Derived works and additional terms

Coroq is a fork of Kelvaroq (GPL-3.0-or-later), by the Kelvaroq contributors. Parts of Coroq are also derived from
other free software projects. Those projects, their licences and their copyright notices are listed in `NOTICE`.
`NOTICE` also states the additional terms under section 7(e) of the GPL-3.0 that apply to the Coroq name, logo and
visual identity.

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
| AMD texture addressing tables (in the engine) | MIT | `licenses/AMD-addrlib-MIT.txt` |
| libdeflate 1.27 (zlib decoder, statically linked) | MIT | `licenses/libdeflate-MIT.txt` |
| libopus 1.5.2 (Opus decoder, statically linked) | BSD-3-Clause | `licenses/opus-BSD-3-Clause.txt` |
| smallvec 1.16.6 (in the engine) | MIT OR Apache-2.0, used under MIT | `licenses/smallvec-MIT.txt` |
| fast-bcpack 0.2.0 (BCPack decoder, in the engine) | MIT OR Apache-2.0, used under MIT | `licenses/fast-bcpack-MIT.txt`, `licenses/fast-bcpack-NOTICES.md` |
| Mesa ACO opcode list (GFX10 tables, in the engine) | MIT | `licenses/GFX10-Opcode-Tables-MIT.txt` |
| AMD machine-readable RDNA 2 ISA (GFX10 tables, in the engine) | MIT | `licenses/AMD-Machine-Readable-ISA-MIT.txt` |
| FFmpeg WMA Pro tables (XMA2 decoder, in the engine) | LGPL-2.1-or-later, used under GPL-3.0-or-later (section 3 of the LGPL-2.1) | `licenses/FFmpeg-LGPL-2.1.txt` |
| Larp-Universal-Rain-Fix, by KetcappDev and its contributors (base of the rain fix, in the engine) | MIT | `licenses/Universal-Rain-Fix-MIT.txt` |
| MFG Unlocker (`mfg-unlocker\`) | MIT | `licenses/MFG-Unlocker-MIT.txt`, `licenses/MFG-Unlocker-NOTICE.md` |
| Dear ImGui, in MFG Unlocker | MIT | `licenses/MFG-Unlocker-ImGui-MIT.txt` |
| MinHook, in MFG Unlocker | BSD-2-Clause | `licenses/MFG-Unlocker-MinHook-BSD-2-Clause.txt` |
| Ultimate ASI Loader, in MFG Unlocker | MIT | `licenses/MFG-Unlocker-Ultimate-ASI-Loader-MIT.txt` |
| Archivo 2.001 fonts, Expanded ExtraBold and SemiExpanded Bold (in the engine's overlay and launch window), by the Archivo Project Authors | OFL-1.1 | `licenses/OFL-1.1-archivo.txt` |
| IBM Plex Sans 3.006 and IBM Plex Mono 2.005 fonts, Regular, Medium and SemiBold (in the engine's overlay and launch window), by IBM Corp., Reserved Font Name "Plex" | OFL-1.1 | `licenses/OFL-1.1-ibm-plex.txt` |
| Lucide 1.94.0 icons (in the engine's overlay) | ISC | `licenses/ISC-lucide.txt` |
| Coroq | GPL-3.0-or-later | `licenses/GPL-3.0.txt` |

The headers of the third-party files kept in the source tree (`crates/coroq-gpu/d3d12ma/`,
`crates/coroq-gpu/native/amd/`, `crates/coroq-gpu/src/presentation/upscale/cas/` and `nis/`, the GFX10 opcode
and ISA tables) carry their own copyright and licence notices, which apply to those files.
