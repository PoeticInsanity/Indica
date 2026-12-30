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
#define TILES_BITS 6
#define TILE_MASK ((1u << TILES_BITS) - 1)
#define LISTS (BINS << TILES_BITS)
#define ROW_BITS 5
#define ROW (1u << ROW_BITS)
#define TEAMS 32
#define LANES (TEAMS << ROW_BITS)

groupshared uint rays[LISTS];
groupshared uint firsts[LISTS];
groupshared uint2 ends[LISTS];
groupshared uint used;

uint PacketsOf(uint list)
{
    return (rays[list] + RAYS - 1) >> RAYS_BITS;
}

uint RowsOf(uint packets)
{
    return (min(packets, MOST) + ROW - 1) >> ROW_BITS;
}

uint ListOf(uint row)
{
    uint list = 0;
    [unroll] for (uint jump = LISTS >> 1; jump != 0; jump >>= 1)
        list += ends[list + jump - 1].y <= row ? jump : 0;
    return list;
}

[numthreads(LANES, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex)
{
    bool lists = lane < LISTS;
    uint column = lane & TILE_MASK;
    uint bin = lane >> TILES_BITS;
    uint tile = ((group.x + GROUP_BASE) << TILES_BITS) + column;
    bool here = lists && tile < TILES;

    if (lists)
        rays[lane] = here ? raysBuf[(tile << 3) + bin].x : 0;
    GroupMemoryBarrierWithGroupSync();

    if (lists)
    {
        uint start = 0;
        [unroll] for (uint b = 0; b < BINS - 1; ++b)
            start += b < bin ? rays[(b << TILES_BITS) + column] : 0;
        if (here)
            startOut[(tile << 3) + bin] = start;
        firsts[lane] = FIRST_RAY(tile) + start;
        uint packets = PacketsOf(lane);
        ends[lane] = uint2(packets, RowsOf(packets));
    }

    [unroll] for (uint span = 1; span < LISTS; span <<= 1)
    {
        GroupMemoryBarrierWithGroupSync();
        if (lists && (lane & span) != 0)
            ends[lane] += ends[(lane & ~(span - 1)) - 1];
    }
    GroupMemoryBarrierWithGroupSync();

    uint2 all = ends[LISTS - 1];
    if (lane == 0)
    {
        uint before = 0;
        if (all.x != 0)
            usedOut.InterlockedAdd(USED_SHIFT, all.x, before);
        used = before;
    }
    GroupMemoryBarrierWithGroupSync();

    uint share = (all.y + TEAMS - 1) / TEAMS;
    uint row = (lane >> ROW_BITS) * share;
    uint stop = min(row + share, all.y);
    if (row >= stop)
        return;
    for (uint list = ListOf(row); list < LISTS && row < stop; ++list)
    {
        uint packets = PacketsOf(list);
        uint kept = min(packets, MOST);
        uint2 end = ends[list];
        uint at = used + end.x - packets;
        uint first = firsts[list];
        uint rest = rays[list] << REST_SHIFT;
        uint packet = ((row + RowsOf(packets) - end.y) << ROW_BITS) + (lane & (ROW - 1));
        for (uint until = min(stop, end.y); row < until; ++row)
        {
            if (packet < kept)
                packetOut[at + packet] = ((first + (packet << RAYS_BITS)) & FIRST_MASK) | (packet == packets - 1 ? rest : 0);
            packet += ROW;
        }
    }
}
