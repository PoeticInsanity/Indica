// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define CACHE 1
#define SHIFTS ud[2].y

#include "probe_rays.hlsli"
#include "probe_search.hlsli"
#include "probe_lamps.hlsli"
#include "probe_air.hlsli"
#include "probe_pond.hlsli"
#include "probe_surface.hlsli"
#include "probe_shading.hlsli"

RWTexture2D<float4> lightOut : register(u0, space4);
RWBuffer<uint> usedOut : register(u1, space4);

groupshared uint parts[64];

[numthreads(64, 1, 1)]
void main(uint3 gid : SV_GroupID, uint t : SV_GroupIndex)
{
    Clear(t);
    uint2 entry = listBuf[gid.x + ud[2].x].xy, cell = uint2(t & 7, t >> 3);
    uint tier = entry.x >> 29, index = entry.x & 0xfffffff, place = entry.y;
    uint home = probeBuf[tier * asuint(passCb[1].y) + index].x & 0x1ffe0000;
    uint2 tile = uint2(place & 127, place >> 7) * 10;

    Ray r = Fetch((place << 6) + t);
    float far = Reach(int3(tile + cell + 1, 0));
    float3 kept = Kept(r.word), light = 0.0;
    bool alive = Alive(r.word, kept), fresh = and(alive, !Known(r.word, far));
    Shot s = (Shot)0;
    [branch] if (and(alive, Busy(fresh, 64)))
    {
        float4 o = asfloat(gridBuf.Load4(GRID(1428 + (tier << 4))));
        float3 from = Place(gridBuf.Load2(GRID(1420)), index, o.xyz, o.w, asfloat(gridBuf.Load(GRID(1520 + (tier << 4)))));
        float level = f16tof32(levelBuf[place].x & 65535);
        level = or(-1000.0 < level, -1000.0 > level) ? level : passCb[19].w;
        float2 slant;
        float3 way = Direction(from, t, cell, 8.0, slant);
        s = Aim(from, way, slant, far, r, level);
    }
    Gather(s);
    uint more = 0;
    [branch] if (alive)
    {
        more = Notable(r, kept, home);
        light = kept;
        [branch] if (fresh) light = s.some ? Shaded(s, home) : 0.0;
    }

    float4 c = float4(Z(asfloat(sceneBuf.Load(SCENE(12))), light), 0.0);
    uint2 back = 8 - cell;
    bool4 rim = bool4(cell.x == 0, cell.y == 0, cell.x == 7, cell.y == 7);
    lightOut[tile + cell + 1] = c;
    if (rim.x) lightOut[tile + uint2(0, back.y)] = c;
    if (rim.y) lightOut[tile + uint2(back.x, 0)] = c;
    if (rim.z) lightOut[tile + uint2(9, back.y)] = c;
    if (rim.w) lightOut[tile + uint2(back.x, 9)] = c;
    if (and(or(rim.x, rim.z), or(rim.y, rim.w))) lightOut[tile + select(rim.xy, 9, 0)] = c;

    parts[t] = more;
    GroupMemoryBarrierWithGroupSync();
    if (t == 0)
    {
        [loop] for (uint i = 1; i < 64; i++) more += parts[i];
        usedOut[place] = alive ? uint(255.0 * saturate(0.0625 * float(more))) : 0;
    }
}
