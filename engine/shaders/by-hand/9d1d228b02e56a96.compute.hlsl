// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define WORDS 3
#define GROUP_BASE ud[2].z
#define USED_SHIFT ((ud[2].w >> 28) & 12)
#define TILES (tileCb[ud[1].z + 49].z)
#define FIRST_RAY(tile) (tile * tileCb[11].y * tileCb[11].y)
#define BATCH 2
#include "ray_packets.hlsli"
