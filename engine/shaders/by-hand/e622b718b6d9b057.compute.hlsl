// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer PassCb : register(b128, space1) { float4 passCb[4096]; };

Texture2D<float4> rangeTex : register(t0, space4);

RWBuffer<uint4> weightBuf : register(u0, space4);
RWBuffer<uint4> countBuf : register(u1, space4);
RWBuffer<float4> exposureOut : register(u2, space4);
RWTexture2D<float4> levelsOut : register(u3, space4);

#include "bins.hlsli"

#define LOW 0
#define MIDDLE 1
#define HIGH 2
#define SHARES 3

groupshared float parts[2 * SHARES * BINS];
groupshared float sums[2 * SHARES];

float Times(float a, float b) { return select(or(a == 0.0, b == 0.0), 0.0, a * b); }

float Within(float x, float a, float b) { return max(min(x, a), min(max(x, a), b)); }

float Along(float x, float from, float to) { return Times(Within(x, from, to) - from, 1.0 / (to - from)); }

float Mean(uint share)
{
    float weight = sums[SHARES + share];
    return select(0.0 < weight, 1.0 / weight, 0.0) * sums[share];
}

void Share(uint share, uint bin, bool some, float light, float weight, uint pixels)
{
    parts[share * BINS + bin] = select(some, light * float(pixels), 0.0);
    parts[(SHARES + share) * BINS + bin] = select(some, float(pixels) * weight, 0.0);
}

[numthreads(BINS, 1, 1)]
void main(uint3 group : SV_GroupID, uint bin : SV_GroupIndex)
{
    uint count = countBuf[bin].x;
    bins[bin] = count;
    GroupMemoryBarrierWithGroupSync();
    SumBlock(bin);
    GroupMemoryBarrierWithGroupSync();
    uint before = BeforeBin(bin);

    float2 range = rangeTex.Load(int3(0, 0, 0)).yz;
    float octaves = log2(select(asfloat(0x322bcc77) <= range.x, Times(range.y, 1.0 / range.x), 0.0));
    float light = Within(Times(exp2(Times(asfloat(0x3b808081) * float(bin), octaves)), range.x), range.x, range.y);
    float weight = select(count != 0, Times(asfloat(0x38800000) * float(weightBuf[bin].x), 1.0 / float(count)), 1.0);
    light = weight * light;

    float2 size = passCb[2].zw - passCb[2].xy;
    float pixels = (passCb[3].w * (passCb[3].z * size.x)) * size.y;
    uint low = uint(round(passCb[4].y * pixels));
    uint high = uint(round(passCb[4].x * pixels));
    uint upper = uint(round(pixels - float(low + high))) + low;

    bool some = and(low > before, count != 0);
    uint taken = min(low - before, count);
    Share(LOW, bin, some, light, weight, taken);
    count = select(some, uint(float(count) - float(taken)), count);
    before = select(some, low, before);

    some = and(upper > before, count != 0);
    taken = min(upper - before, count);
    Share(MIDDLE, bin, some, light, weight, taken);
    count = select(some, uint(float(count) - float(taken)), count);
    Share(HIGH, bin, count != 0, light, weight, count);
    GroupMemoryBarrierWithGroupSync();

    if (bin < 2 * SHARES)
    {
        precise float sum = 0.0;
        for (uint first = bin * BINS; first < bin * BINS + BINS; first += 8)
        {
            [unroll] for (uint i = first; i < first + 8; ++i)
                sum = sum + parts[i];
        }
        sums[bin] = sum;
    }
    GroupMemoryBarrierWithGroupSync();
    if (bin != 0)
        return;

    float3 levels = float3(Mean(LOW), Mean(MIDDLE), Mean(HIGH));
    float contrast = log2(Times(levels.z, 1.0 / max(asfloat(0x3727c5ac), levels.x)));
    float place = Along(contrast, passCb[5].y, passCb[5].z);
    float curve = saturate(exp2(Times(log2(place), 1.0 / passCb[5].w)));
    levelsOut[group.xy] = float4(levels, 0.0);
    exposureOut[0] = float4(passCb[6].z * Along(curve, passCb[6].x, passCb[6].y),
                            Times(passCb[7].y, Along(curve, passCb[6].w, passCb[7].x)), contrast, place);
}
