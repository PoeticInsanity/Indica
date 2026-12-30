# DLSS kernels in INT8 (`dlss-int8/kernels.bin`)

The compute kernels and the network weights in this file are the work of sdli1995. They come from release 0.4.3
(3 December 2026) of dlssg_for_sm86, https://github.com/sdli1995/dlssg_for_sm86, out of two of its files:

| File of the release | Bytes | SHA-256 |
| --- | --- | --- |
| `dlssg_sm86/sr/sr_kernels.dll` | 24,449,776 | `eff57889e9f1a0a8a689c9d42f9d38c1ae6e978952eed04169d0c4da23ea6816` |
| `dlssg_sm86/rr/rr_kernels.dll` | 7,882,480 | `8e4695b6c80ebd3bf647c0fe8e5ecbef09fe660ca20e0e45a5d49b3a99088364` |

Coroq keeps the kernels made for RTX 20 and 30 cards, with their weights, of the networks it can run there: model F of
Ray Reconstruction, and models L and M of DLSS. Their bytes are unchanged; only the container is Coroq's own. No other
part of that project is in Coroq, and none of its programs or libraries runs.

| File of Coroq | Bytes | SHA-256 |
| --- | --- | --- |
| `dlss-int8/kernels.bin` | 13,948,932 | `1ca82eb22bc25ed87a872d60e58a392cafa02d81338f196ba62f4233cd4f2421` |

The source repository of Coroq does not hold this file. The packages of Coroq do, once its size and SHA-256 are checked,
and a build without it does not show the setting it is for.

Its author describes them as quantizations of the weights of NVIDIA's own networks, derived from NVIDIA's DLSS and given
in binary form only. Neither the MIT License of dlssg_for_sm86 nor the licence of Coroq (GPL-3.0-or-later) covers them.
NVIDIA's work stays under NVIDIA's terms, in `NVIDIA-DLSS.txt`. Coroq reads them as data, beside NVIDIA's own files,
which it ships unmodified.

NVIDIA, GeForce and DLSS are trademarks of NVIDIA Corporation.
