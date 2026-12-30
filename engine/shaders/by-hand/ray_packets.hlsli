// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[WORDS]; };
cbuffer TileCb : register(b128, space1) { uint4 tileCb[4096]; };

Buffer<uint4> raysBuf : register(t0, space4);

RWByteAddressBuffer usedOut : register(u0, space4);
RWBuffer<uint4> packetOut : register(u1, space4);
RWBuffer<uint4> startOut : register(u2, space4);

#define BINS 8
#define RAYS_BITS 5
#define RAYS (1u << RAYS_BITS)
#define REST_SHIFT 27
#define FIRST_MASK ((1u << REST_SHIFT) - 1)
#define MOST 4096

struct Bin
{
    uint rays;
    uint first;
    uint packets;
    uint at;
};

void Store(Bin bin, uint i)
{
    if (i < bin.packets)
        packetOut[bin.at + i] = ((bin.first + (i << RAYS_BITS)) & FIRST_MASK) | (i == bin.packets - 1 ? bin.rays << REST_SHIFT : 0);
}

[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex)
{
    uint tile = ((group.x + GROUP_BASE) << 6) + lane;
    if (tile >= TILES)
        return;

    Bin bins[BINS];
    uint b;
    [unroll] for (b = 0; b < BINS; ++b)
        bins[b].rays = raysBuf[(tile << 3) + b].x;

    uint start = 0;
    uint all = 0;
    [unroll] for (b = 0; b < BINS; ++b)
    {
        startOut[(tile << 3) + b] = start;
        bins[b].first = FIRST_RAY(tile) + start;
        bins[b].packets = (bins[b].rays + RAYS - 1) >> RAYS_BITS;
        bins[b].at = all + WavePrefixSum(bins[b].packets);
        start += bins[b].rays;
        all += WaveActiveSum(bins[b].packets);
    }
    if (all == 0)
        return;

    uint used = 0;
    if (WaveIsFirstLane())
        usedOut.InterlockedAdd(USED_SHIFT, all, used);
    used = WaveReadLaneFirst(used);

    [unroll] for (b = 0; b < BINS; ++b)
    {
        bins[b].at += used;
        uint most = min(bins[b].packets, MOST);
        for (uint i = 0; i < most; i += BATCH)
        {
            [unroll] for (uint k = 0; k < BATCH; ++k)
                Store(bins[b], i + k);
        }
    }
}
