// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define SIDE 10
#define CELLS (SIDE * SIDE)
#define FARTHEST -3.40282347e+38
#define NOWHERE 0xffff
#define SHOWN 1
#define HELD 4
#define PLAIN 8
#define LENS_AT (((ud[1].z & 3) << 2) + 8)

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer SizeCb : register(b128, space1) { float4 sizeCb[4096]; };
ByteAddressBuffer eyeBuf : register(t128, space1);
Texture2D<float4> depthTex : register(t0, space4);
Texture2D<uint4> markTex : register(t1, space4);
Texture2D<uint4> oldKindTex : register(t2, space4);
Texture2D<float4> motionTex : register(t3, space4);
Texture2D<uint4> oldDepthTex : register(t4, space4);
RWTexture2D<uint4> kindTex : register(u0, space4);
RWTexture2D<float4> shareTex : register(u1, space4);
SamplerState pointSamp : register(s0, space0);

groupshared uint cells[2 * CELLS];
groupshared float2 oldTexels[2];

void KeepDepth(int2 cell, int2 pixel, float depth)
{
    bool inside = all(pixel >= 0) && !any(sizeCb[0].xy <= float2(pixel));
    cells[2 * (cell.y * SIDE + cell.x)] = asuint(select(inside, depth, FARTHEST));
}

uint KindOf(uint mark)
{
    return select((mark & 3) == 1, SHOWN, select((mark & 7) == 2, HELD, PLAIN));
}

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 thread : SV_GroupThreadID, uint lane : SV_GroupIndex)
{
    int2 corner = int2(group.xy << 3) - 1;
    if (lane < CELLS / 4)
    {
        uint2 size;
        depthTex.GetDimensions(size.x, size.y);
        int2 cell = int2(lane % (SIDE / 2), lane / (SIDE / 2)) << 1;
        int2 pixel = corner + cell;
        float4 four = depthTex.Gather(pointSamp, float2(pixel + 1) / float2(size));
        KeepDepth(cell + int2(0, 1), pixel + int2(0, 1), four.x);
        KeepDepth(cell + int2(1, 1), pixel + int2(1, 1), four.y);
        KeepDepth(cell + int2(1, 0), pixel + int2(1, 0), four.z);
        KeepDepth(cell, pixel, four.w);
    }
    if (lane == 0)
    {
        uint2 size;
        oldKindTex.GetDimensions(size.x, size.y);
        oldTexels[0] = 1.0 / float2(size);
        oldDepthTex.GetDimensions(size.x, size.y);
        oldTexels[1] = 1.0 / float2(size);
    }
    for (uint i = lane; i < CELLS; i += 64)
        cells[2 * i + 1] = KindOf(markTex.Load(int3(corner + int2(i % SIDE, i / SIDE), 0)).y);
    GroupMemoryBarrierWithGroupSync();

    uint first = 2 * (thread.y * SIDE + thread.x);
    float nearest = FARTHEST;
    uint place = NOWHERE;
    uint kinds = 0;
    [unroll]
    for (uint x = 0; x < 3; x++)
    {
        [unroll]
        for (uint y = 0; y < 3; y++)
        {
            uint cell = first + 2 * (y * SIDE + x);
            float depth = asfloat(cells[cell]);
            kinds |= cells[cell + 1];
            place = select(depth > nearest, x | y << 8, place);
            nearest = max(depth, nearest);
        }
    }

    uint2 pixel = (group.xy << 3) + thread.xy;
    int2 from = select(place == NOWHERE, int2(0, 0), int2(pixel) - 1 + int2(place & 0xff, place >> 8));
    precise float2 motion = motionTex.Load(int3(from, 0)).xy;
    motion *= select(any(abs(motion) > 0.01), 1.0, 0.0);
    precise float2 spot = (sizeCb[0].zw * motion + sizeCb[0].zw * (float2(pixel) + 0.5)) * sizeCb[0].xy - 0.5;
    int2 old = int2(floor(spot));
    precise float2 far = frac(spot);
    far = select(far >= 1.0, asfloat(0x3f7fffff), far);
    precise float2 close = 1.0 - far;

    float2 corners = float2(old + 1);
    uint4 oldKinds = oldKindTex.GatherRed(pointSamp, corners * oldTexels[0]);
    float4 oldDepths = asfloat(oldDepthTex.GatherRed(pointSamp, corners * oldTexels[1]));
    float2 lens = asfloat(eyeBuf.Load2(LENS_AT));
    precise float eye = lens.y + 1.0;
    precise float now = lens.x * (1.0 / (eye - nearest));
    precise float4 behind = saturate(mad(-lens.x, 1.0 / (eye - oldDepths), now));
    float4 same = select(or((oldKinds & kinds) == 0, sizeCb[1].y < behind), 1.0, 0.0);

    precise float4 weights = float4(close.x * far.y, far.x * far.y, far.x * close.y, close.x * close.y);
    precise float share = same.w * weights.w;
    share = mad(same.z, weights.z, share);
    share = mad(same.x, weights.x, share);
    share = mad(same.y, weights.y, share);
    precise float whole = weights.y + (weights.x + (weights.z + weights.w));
    share *= 1.0 / whole;
    kindTex[pixel] = kinds;
    shareTex[pixel] = share;
}
