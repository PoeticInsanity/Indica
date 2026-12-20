// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Legend[FAC] (FiXaFAiL)
// Provenance: LEGEND-FAC-ORIG-2026
// Repository: https://github.com/fixafail/Legend
// Community:  https://fluxer.fixafail.dev/
// Original Legend[FAC] source file. Reuse under GPL-3.0-or-later;
// please preserve attribution to Legend[FAC] (FiXaFAiL) in derived works.

#ifndef HIGH_PRODUCT_HLSLI
#define HIGH_PRODUCT_HLSLI

uint high_product(uint a, uint b)
{
    uint a0 = a & 0xffffu, a1 = a >> 16u;
    uint b0 = b & 0xffffu, b1 = b >> 16u;
    uint low = a1 * b0 + ((a0 * b0) >> 16u);
    uint mid = a0 * b1 + (low & 0xffffu);
    return a1 * b1 + (low >> 16u) + (mid >> 16u);
}

#endif
