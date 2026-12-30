// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define REACH 6
#define LINES 8
#define RED 0.212500006
#define GREEN 0.715399981
#define BLUE 0.0720999986
#define LEAST 0.000100016594h

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer BlurCb : register(b128, space1) { float4 blurCb[4096]; };
ByteAddressBuffer exposureBuf : register(t128, space1);
ByteAddressBuffer sizeBuf : register(t0, space4);
Texture2D<float4> lightTex : register(t1, space4);
Texture2D<float4> keyTex : register(t2, space4);
RWTexture2D<float4> blurTex : register(u0, space4);

static const float16_t shares[REACH + 1] =
    { 0.182495117h, 0.164428711h, 0.120117188h, 0.0711669922h, 0.0342102051h, 0.0133361816h, 0.00421905518h };

groupshared uint2 cells[(2 * REACH + LINES) * LINES];

uint2 Weighed(int2 at, float2 scale, float key)
{
    float3 light = scale.x * lightTex.Load(int3(at, 0)).xyz;
    float luma = mad(BLUE, light.z, mad(RED, light.x, GREEN * light.y));
    float weight = rcp(mad(luma, key, 1.0));
    float3 part = select(or(light == 0.0, (weight == 0.0).xxx), 0.0, light * weight);
    float16_t4 cell = float16_t4(scale.y * part, any(abs(light) > 0.0) ? weight : 0.0);
    uint4 bits = asuint16(cell);
    return bits.xz | bits.yw << 16;
}

float16_t4 Cell(uint at)
{
    uint2 words = cells[at];
    return asfloat16(uint16_t4(uint4(words.x, words.x >> 16, words.y, words.y >> 16)));
}

[numthreads(LINES, LINES, 1)]
void main(uint2 id : SV_DispatchThreadID, uint2 inGroup : SV_GroupThreadID)
{
    int2 size = int2(sizeBuf.Load2(32 * ud[1].z + (ud[1].w >> 30 << 2)));
    float2 scale = asfloat(exposureBuf.Load2((ud[1].w & 3) << 2));
    float key = asuint(blurCb[3].z) != 0 ? keyTex.Load(int3(0, 0, 0)).x : 0.0;

    uint along = dot(inGroup, ALONG);
    uint cell = along * LINES + dot(inGroup, uint2(1, 1) - ALONG);
    int2 from = int2(id) - REACH * int2(ALONG);
    int2 last = size - 1;
    cells[cell] = Weighed(clamp(from, 0, last), scale, key);
    cells[cell + LINES * LINES] = Weighed(clamp(from + LINES * int2(ALONG), 0, last), scale, key);
    if (along < 2 * REACH - LINES)
        cells[cell + 2 * LINES * LINES] = Weighed(clamp(from + 2 * LINES * int2(ALONG), 0, last), scale, key);
    GroupMemoryBarrierWithGroupSync();

    if (any(id >= uint2(size)))
        return;

    uint mid = cell + REACH * LINES;
    float16_t4 sum = shares[0] * Cell(mid);
    [unroll] for (uint n = 1; n <= REACH; ++n)
    {
        sum = mad(shares[n].xxxx, Cell(mid + LINES * n), sum);
        sum = mad(shares[n].xxxx, Cell(mid - LINES * n), sum);
    }
    float16_t per = float16_t(rcp(float(max(sum.w, LEAST))));
    blurTex[id] = float4(float2(sum.xy * per), float(sum.z) * float(per), 1.0);
}
