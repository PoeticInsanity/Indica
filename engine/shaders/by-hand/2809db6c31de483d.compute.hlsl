// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define WORDS 2
#define GROUP_BASE ud[1].z
#define USED_SHIFT ((ud[1].w >> 28) & 12)
#define TILES (tileCb[9].x * tileCb[9].y)
#define FIRST_RAY(tile) ((tile * tileCb[31].y) << 15)
#define BATCH 4
#include "ray_packets.hlsli"
