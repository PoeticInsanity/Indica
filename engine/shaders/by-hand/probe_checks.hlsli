// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef CACHE
Buffer<uint4> seatBuf : register(t50, space4);
#endif
Texture2D<float4> oldTex : register(t51, space4);
RWBuffer<uint> doneOut : register(u0, space4);
RWBuffer<uint4> nextOut : register(u1, space4);
RWBuffer<uint> countOut : register(u2, space4);

static const uint LISTED = KEPT ? 19 : 7, REDONE = KEPT ? 18 : 8;

[numthreads(32, 1, 1)]
void main(uint3 gid : SV_GroupID, uint lane : SV_GroupIndex)
{
    Clear(lane);
    uint turn = ((gid.x + ud[1].w) << 5) + lane;
    uint count = asuint(KEPT ? passCb[1].y : passCb[1].x), source = 0, home = 0;
    uint2 entry = 0;
    int3 texel = 0;
    float3 light = 0.0;
    bool alive = false, fresh = false, more = false;
    Shot s = (Shot)0;
    [branch] if (countOut[LISTED] > turn)
    {
        entry = listBuf[turn].xy;
#ifdef CACHE
        source = probeBuf[entry.x].x;
        uint seat = keptBuf[entry.y].x;
        bool sound = and(and(source != 0xffffffff, seat != 0xffffffff), int(asuint(passCb[5].y)) >= 0);
        home = source & 0x1ffe0000;
#else
        source = tileBuf[entry.x].x;
        uint seat = seatBuf[entry.y].x;
        bool sound = seat != 0xffffffff;
        home = seat & 0x1ffe0000;
#endif
        [branch] if (and(((source | seat) & 0x20000000) == 0, sound))
        {
            uint side = KEPT ? 8 : gridBuf.Load(GRID(1416)), place = seat & 0x1ffff;
            uint a = asuint(passCb[5].z) * 2438952949u + 1013904223u;
            uint b = (a + (source & 0x1ffff)) * 2438952949u + 1013904223u;
            a = b * 2438952949u + a;
            b = ((a >> 16) ^ a) * 2438952949u + ((b >> 16) ^ b);
            b = ((b >> 16) ^ b) & 63;
            uint2 cell = min(uint2(float2(0.015625 * (0.5 + float(b)), 2.32830644e-10 * float(reversebits(b))) * float(side)), side - 1);
            uint2 tile = uint2(seat & 127, (seat >> 7) & 1023);

            Ray r = Fetch(((side * place) * side + cell.x) + side * cell.y);
            texel = int3(cell + (side + 2) * tile + 1, 0);
            float far = Reach(texel);
            light = Kept(r.word);
            alive = Alive(r.word, light);
            fresh = and(alive, !Known(r.word, far));
            [branch] if (and(alive, Busy(fresh, 32)))
            {
                uint tier = entry.y / count, index = entry.y % count;
                float level = f16tof32(levelBuf[place].x & 65535);
                level = level == -1000.0 ? passCb[19].w : level;
#ifdef CACHE
                float4 o = asfloat(gridBuf.Load4(GRID(1508 + (tier << 4))));
                float3 from = Place(gridBuf.Load2(GRID(1420)), index, o.xyz, asfloat(gridBuf.Load(GRID(1440 + (tier << 4)))), o.w);
                uint ray = side * cell.y + cell.x;
#else
                float4 o = asfloat(gridBuf.Load4(GRID(1120 + (tier << 4))));
                float3 from = Place(gridBuf.Load2(GRID(1032)), index, o.xyz, asfloat(gridBuf.Load(GRID(1052 + (tier << 4)))), o.w);
                uint ray = side * cell.x + cell.y;
#endif
                float2 slant;
                float3 way = Direction(from, ray, cell, float(side), slant);
                s = Aim(from, way, slant, far, r, level);
            }
            if (!KEPT) texel = int3(cell + side * tile, 0);
        }
    }
    Gather(s);
    [branch] if (alive)
    {
        [branch] if (fresh) light = s.some ? Shaded(s, home) : 0.0;
        float bright = Brightness(light), dim = dimmerTex.Load(int3(0, 0, 0)).x;
        float held = Brightness(asfloat(sceneBuf.Load(SCENE(8))) * oldTex.Load(texel).xyz);
        more = passCb[33].w <= Z(Z(abs(bright - held), abs(dim)), 1.0 / max(max(0.00999999978, Z(bright, dim)), Z(held, dim)));
    }
    [branch] if (more)
    {
        uint many = WaveActiveCountBits(true), at = 0;
        if (WaveIsFirstLane()) InterlockedAdd(countOut[REDONE], many, at);
        at = WaveReadLaneFirst(at) + WavePrefixCountBits(true);
        uint what = ((entry.x % count) & 0xfffffff) | ((entry.x / count) << 29);
        nextOut[at] = uint4(what, source & 0x1ffff, what, what);
        doneOut[turn] = 0xffffffff;
    }
}
