// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define LEAST 9.99999993922529e-09
#define LEVELS 32
#define UNITS 512.0

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer LookCb : register(b128, space1) { float4 lookCb[4096]; };
ByteAddressBuffer exposureBuf : register(t128, space1);
Texture2D<float4> meterTex : register(t0, space4);
Texture2D<float4> pictureTex : register(t1, space4);
Texture2D<float4> veilTex : register(t2, space4);
RWTexture3D<float4> levelTex : register(u0, space4);
SamplerState softSamp : register(s0, space0);

groupshared uint levels[64 * LEVELS + 1];

struct Ramp
{
    float3 first;
    float3 middle;
    float3 last;
};

float3 Tint(float scale, float amount, float3 base)
{
    return max(lookCb[14].x, mad(scale, amount, base));
}

Ramp Joined(float3 first, float3 middle, float3 last, float lean)
{
    Ramp ramp;
    ramp.first = first;
    ramp.middle = mad(lean, mad(last + first, 0.5, -middle), middle);
    ramp.last = last;
    return ramp;
}

float3 Along(Ramp ramp, float at, float early, float late)
{
    float3 low = mad(ramp.middle - ramp.first, early, ramp.first);
    float3 high = mad(ramp.last - ramp.middle, late, ramp.middle);
    return mad(high - low, at, low);
}

float Early(float at, float slope, float start)
{
    return saturate(start + saturate(slope * at));
}

float Late(float place, float per, float from, float slope, float start)
{
    return saturate(saturate(slope * saturate(mad(per, place, -from))) - start);
}

float Veiled(float across, float down)
{
    float part = 0.0;
    [branch] if (asuint(lookCb[2].w) != 0)
    {
        float2 turned = lookCb[1].zw * mad(lookCb[3].yw, down, lookCb[3].xz * across);
        float away = max(0.0, lookCb[4].w * mad(turned.x, turned.x, mad(turned.y, turned.y, -lookCb[4].x)));
        float inside = 1.0 - exp2(-10.0 * away);
        float outside = 0.9980499744415283 + (0.0 < away - 1.0 ? exp2(10.0 * (away - 2.0)) : 0.0);
        part = lookCb[2].w * (1.0 > away ? inside : outside);
    }
    return saturate(mad(saturate(part), lookCb[0].y, lookCb[0].x));
}

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID, uint index : SV_GroupIndex)
{
    uint own = (local.x * 8 + local.y) * LEVELS;
    for (uint level = 0; level < LEVELS; ++level)
        levels[own + level] = 0;
    uint2 corner = group.xy * 64 + local.xy;
    uint2 size = asuint(lookCb[15].zw);
    float exposure = asfloat(exposureBuf.Load(ud[1].z << 2 & 12));
    float3 amounts = meterTex.Load(uint3(2, 0, 0)).xyz;
    float3 sides = meterTex.Load(uint3(3, 0, 0)).xyz;
    float2 range = meterTex.Load(uint3(4, 0, 0)).yz;
    Ramp down = Joined(Tint(lookCb[8].z, amounts.x, lookCb[5].xyz), Tint(lookCb[8].w, amounts.y, lookCb[6].xyz), Tint(lookCb[9].x, amounts.z, lookCb[7].xyz), lookCb[13].z);
    Ramp across = Joined(Tint(lookCb[12].w, sides.x, lookCb[9].yzw), Tint(lookCb[13].x, sides.y, lookCb[10].yzw), Tint(lookCb[13].y, sides.z, lookCb[11].yzw), lookCb[13].w);
    float darkest = log2(LEAST + range.x);
    float per = 1.0 / max(LEAST, log2(LEAST + range.y) - darkest);
    bool veiled = asuint(lookCb[0].x) != 0;
    uint n;
    float at[8];
    float3 column[8];
    [unroll]
    for (n = 0; n < 8; ++n)
    {
        float place = 0.5 + float(corner.x + n * 8);
        at[n] = lookCb[15].x * place;
        column[n] = Along(across, at[n], Early(at[n], lookCb[12].z, lookCb[10].x), Late(place, lookCb[15].x, lookCb[11].x, lookCb[12].y, lookCb[12].x));
    }
    [loop]
    for (uint row = corner.y; row < min(corner.y + 64, size.y); row += 8)
    {
        float place = 0.5 + float(row);
        float high = lookCb[15].y * place;
        float3 band = Along(down, high, Early(high, lookCb[8].y, lookCb[5].w), Late(place, lookCb[15].y, lookCb[6].w, lookCb[8].x, lookCb[7].w));
        float3 color[8];
        [unroll]
        for (n = 0; n < 8; ++n)
            color[n] = band * pictureTex.SampleLevel(softSamp, float2(at[n], high), 0).xyz * column[n];
        [branch] if (veiled)
        {
            float under = mad(lookCb[15].y, place, -lookCb[1].y);
            [unroll]
            for (n = 0; n < 8; ++n)
                color[n] = mad(veilTex.SampleLevel(softSamp, float2(at[n], high), 0).xyz - color[n], Veiled(at[n] - lookCb[1].x, under), color[n]);
        }
        [unroll]
        for (n = 0; n < 8; ++n)
        {
            float3 lit = exposure * color[n];
            float light = mad(0.0721, lit.z, mad(0.2125, lit.x, 0.7154 * lit.y));
            float level = per * (log2(LEAST + min(max(range.x, light), range.y)) - darkest);
            float spot = 31.0 * saturate(level);
            float2 parts = float2(1.0 - frac(spot), frac(spot));
            uint2 words = uint2(UNITS * level * parts) << 16 | uint2(UNITS * parts);
            words = corner.x + n * 8 < size.x ? words : 0;
            InterlockedAdd(levels[own + uint(spot)], words.x);
            InterlockedAdd(levels[own + uint(spot) + 1], words.y);
        }
    }
    GroupMemoryBarrierWithGroupSync();
    if (index < LEVELS)
    {
        float back = 1.0 / per / UNITS;
        float light = 0.0;
        uint count = 0;
        [unroll]
        for (n = 0; n < 64; ++n)
        {
            uint word = levels[(n / 8 + n % 8 * 8) * LEVELS + index];
            count += word & 0xffff;
            light = mad(mad(float(word & 0xffff) * darkest, per, float(word >> 16)), back, light);
        }
        levelTex[uint3(group.xy, index)] = float4(light, float(count) / UNITS, light, light);
    }
}
