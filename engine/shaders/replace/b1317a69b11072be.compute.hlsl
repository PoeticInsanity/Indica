// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#include "counted.hlsli"

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };

ByteAddressBuffer table_lists : register(t252, space1);

static const uint NULL_SLOT = 999999u;
static const uint MAX_ELEMENT = 134217727u;

groupshared uint bins[256];
groupshared uint block_totals[16];

uint table_slot(uint b) { return min(table_lists.Load(((ud[1].y + b) >> 5u) << 2u), NULL_SLOT); }

[numthreads(256, 1, 1)]
void main(uint3 group : SV_GroupID, uint t : SV_GroupIndex)
{
    uint g = group.x + ud[2].z;
    if (g != 0u)
        return;

    bins[t] = 0u;
    GroupMemoryBarrierWithGroupSync();

    RWBuffer<float4> lengths = ResourceDescriptorHeap[table_slot(0x40u)];
    uint n = counted(asuint(lengths[min(ud[1].z, MAX_ELEMENT)].x), 256u);
    Buffer<float4> words = ResourceDescriptorHeap[table_slot(0x0u)];

    for (uint j = t; j < n; j += 256u)
    {
        uint w = asuint(words[min(j, MAX_ELEMENT)].x);
        InterlockedAdd(bins[w >> 24u], 1u);
    }
    GroupMemoryBarrierWithGroupSync();

    if (t < 16u)
    {
        uint sum = 0u;
        for (uint k = 0u; k < 16u; ++k)
        {
            uint count = bins[(t << 4u) + k];
            bins[(t << 4u) + k] = sum;
            sum += count;
        }
        block_totals[t] = sum;
    }
    GroupMemoryBarrierWithGroupSync();
    uint before = 0u;
    for (uint b = 0u; b < (t >> 4u); ++b)
        before += block_totals[b];
    bins[t] += before;
    GroupMemoryBarrierWithGroupSync();

    RWBuffer<float4> sorted = ResourceDescriptorHeap[table_slot(0x20u)];
    for (uint i = t; i < n; i += 256u)
    {
        float x = words[min(i, MAX_ELEMENT)].x;
        uint place;
        InterlockedAdd(bins[asuint(x) >> 24u], 1u, place);
        sorted[min(place, MAX_ELEMENT)] = float4(x, x, x, x);
    }
}
