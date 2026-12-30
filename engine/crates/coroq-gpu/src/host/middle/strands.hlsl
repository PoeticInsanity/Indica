// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Of : register(b0)
{
    float3 on;
    float since;
    float widest;
    uint many;
    uint limbs;
    float ahead;
    float3 low;
    float whole;
    float3 cell;
};
struct Limb
{
    float3 from;
    float wide;
    float3 to;
    float unused;
    float4 halfway[3];
    float4 back[3];
};
ByteAddressBuffer drawn : register(t0);
StructuredBuffer<Limb> body : register(t1);
RWByteAddressBuffer points : register(u0);

static const float SOFT = 0.01;

float3 by(float4 rows[3], float4 at)
{
    return float3(dot(rows[0], at), dot(rows[1], at), dot(rows[2], at));
}

float3 carried(float3 at, float3 step, float ahead)
{
    float3 sum = 0.0;
    float all = 0.0;
    float least = 1e6;
    for (uint n = 0; n < limbs; n++)
    {
        Limb limb = body[n];
        float3 along = limb.to - limb.from;
        float part = saturate(dot(at - limb.from, along) / max(dot(along, along), 1e-6));
        float beside = max(length(at - limb.from - part * along) - limb.wide, 0.0);
        float3 back = by(limb.back, float4(at, 1.0));
        float off = beside + (ahead != 0.0 ? length(step + back) : 0.0);
        float fades = exp(min(off - least, 0.0) / SOFT);
        least = min(least, off);
        float weight = exp((least - off) / SOFT);
        sum = sum * fades + weight * (by(limb.halfway, float4(at, 1.0)) + ahead * back);
        all = all * fades + weight;
    }
    return all > 0.0 ? sum / all : 0.0;
}

[numthreads(64, 1, 1)]
void main(uint n : SV_DispatchThreadID)
{
    if (n >= many)
        return;
    uint3 point3 = drawn.Load3(16 * n);
    uint3 halves = point3 >> 16;
    float3 step = whole * f16tof32(halves);
    bool stays = any((halves & 0x7c00) == 0x7c00) || dot(step, step) > widest * widest;
    float3 from = point3 & 0xffff;
    float3 along = carried(low + cell * from, step, stays ? 0.0 : ahead);
    float3 place = clamp(round(from + (stays ? 0.0 : on * step) + along / cell), 0.0, 65535.0);
    points.Store3(16 * n, uint3(place) | (stays ? halves : f32tof16(since * step + along)) << 16);
}
