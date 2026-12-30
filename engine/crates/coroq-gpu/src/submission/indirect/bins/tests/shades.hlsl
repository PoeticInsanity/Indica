// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Launched : register(b0) {
    uint program;
    uint cases;
    uint wave;
};
RWByteAddressBuffer Firsts : register(u0);
RWByteAddressBuffer Lists : register(u1);
RWByteAddressBuffer Counts : register(u2);
RWByteAddressBuffer Points : register(u3);
RWByteAddressBuffer Shaded : register(u4);

groupshared uint g_seen[POINTS];

[numthreads(POINTS, 1, 1)]
void main(uint3 group : SV_GroupID, uint thread : SV_GroupIndex) {
    uint row = group.x * POINTS + thread;
    uint at = program * cases + group.y;
    uint listed = (Lists.Load((at >> 1) * 4) >> ((at & 1) * 16)) & 0xffff;
    bool lit = Counts.Load(listed * 4) > row;
    uint seen = lit ? Points.Load((Firsts.Load(listed * 4) + row) * 4) : 0xffffffff;
    g_seen[thread] = seen;
    GroupMemoryBarrierWithGroupSync();
    uint first = thread & ~(wave - 1);
    uint together = 2166136261u;
    [loop]
    for (uint lane = first; lane < min(first + wave, POINTS); lane++) {
        together = (together ^ g_seen[lane]) * 16777619u;
    }
    uint was;
    if (thread == 0) {
        Shaded.InterlockedAdd(0, 1, was);
    }
    if (lit) {
        uint said = (seen + 1) * 2654435761u ^ together ^ (program + 1) * 2246822519u ^ (thread + 1) * 3266489917u;
        Shaded.InterlockedAdd(8 + seen * 8, 1, was);
        Shaded.InterlockedAdd(12 + seen * 8, said, was);
    }
}
