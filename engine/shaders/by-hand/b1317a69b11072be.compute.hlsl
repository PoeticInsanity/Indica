// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };

Buffer<uint4> jobBuf : register(t0, space4);

RWBuffer<uint4> lengthBuf : register(u0, space4);
RWBuffer<uint4> sortedOut : register(u1, space4);

#include "bins.hlsli"

#define EACH 4
#define KIND_SHIFT 24
#define MOST (4096 * BINS)

groupshared uint places[BINS];

uint4 Jobs(uint first)
{
    return uint4(jobBuf[first].x, jobBuf[first + 1].x, jobBuf[first + 2].x, jobBuf[first + 3].x);
}

[numthreads(BINS, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex)
{
    if (group.x + ud[2].z != 0)
        return;

    bins[lane] = 0;
    GroupMemoryBarrierWithGroupSync();

    uint length = min(lengthBuf[ud[1].z].x, MOST);
    uint first, i;
    for (first = lane * EACH; first < length; first += BINS * EACH)
    {
        uint4 jobs = Jobs(first);
        [unroll] for (i = 0; i < EACH; ++i)
        {
            if (first + i < length)
                InterlockedAdd(bins[jobs[i] >> KIND_SHIFT], 1);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    SumBlock(lane);
    GroupMemoryBarrierWithGroupSync();
    places[lane] = BeforeBin(lane);
    GroupMemoryBarrierWithGroupSync();

    for (first = lane * EACH; first < length; first += BINS * EACH)
    {
        uint4 jobs = Jobs(first);
        [unroll] for (i = 0; i < EACH; ++i)
        {
            if (first + i < length)
            {
                uint place;
                InterlockedAdd(places[jobs[i] >> KIND_SHIFT], 1, place);
                sortedOut[place] = jobs[i];
            }
        }
    }
}
