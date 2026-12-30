// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define THREADS 64
#define WORDS_AT_ONCE 8
#define ROW (THREADS * 16)
#define LAST_BYTE 0x7fffffc0
#define NOWHERE 0xffffffff

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer HeapCb : register(b128, space1) { uint4 heapCb[4096]; };

RWByteAddressBuffer heapBuf : register(u0, space4);
RWByteAddressBuffer lowestBuf : register(u1, space4);
RWByteAddressBuffer movesBuf : register(u2, space4);
RWByteAddressBuffer startsBuf : register(u3, space4);

groupshared uint from;
groupshared uint to;
groupshared uint size;

uint In(uint at, uint i) { return min(max(at, at + ((ud[1].w >> (30 - 2 * i) & 3) << 2)), LAST_BYTE); }

uint Bytes(uint head) { return (head & 0xffffff) << (heapCb[0].w & 31); }

void Lowest(uint block)
{
    uint page = (block - heapCb[1].z) / heapCb[2].z;
    if (page < heapCb[2].y) lowestBuf.InterlockedMin(In(page << 2, 1), block);
}

void Unlock(uint block)
{
    uint at = In(block, 0);
    heapBuf.Store(at, heapBuf.Load(at) & 0x7fffffff);
}

void Settle(uint move)
{
    uint2 way = uint2(movesBuf.Load(In(move * 8, 2)), movesBuf.Load(In(move * 8 + 4, 2)));
    uint old = way.x - heapCb[1].y;
    Unlock(old);
    Unlock(way.x + Bytes(heapBuf.Load(In(old, 0))));
    Lowest(old);
    uint2 head = heapBuf.Load2(In(old, 0));
    startsBuf.Store(In(head.y, 3), way.y >> 1);
    uint now = way.y - heapCb[1].y;
    heapBuf.Store(In(now + 4, 0), head.y);
    if (way.y != NOWHERE) Lowest(way.y + heapCb[1].y + Bytes(heapBuf.Load(In(now, 0))));
    from = way.x;
    to = way.y;
    size = Bytes(head.x);
}

[numthreads(THREADS, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupThreadID)
{
    if (lane == 0) Settle(group.x + ud[1].z);
    GroupMemoryBarrierWithGroupSync();
    uint bytes = size, a = from, b = to;
    [loop] for (uint at = lane * 16, turn = 0; at < bytes && turn < 4096 / WORDS_AT_ONCE; at += ROW * WORDS_AT_ONCE, turn++)
    {
        uint i;
        [branch] if (at + (WORDS_AT_ONCE - 1) * ROW < bytes)
        {
            uint4 held[WORDS_AT_ONCE];
            [unroll] for (i = 0; i < WORDS_AT_ONCE; i++) held[i] = heapBuf.Load4(In(a + at + i * ROW, 0));
            [unroll] for (i = 0; i < WORDS_AT_ONCE; i++) heapBuf.Store4(In(b + at + i * ROW, 0), held[i]);
        }
        else
        {
            [loop] for (i = at; i < bytes; i += ROW) heapBuf.Store4(In(b + i, 0), heapBuf.Load4(In(a + i, 0)));
        }
    }
}
