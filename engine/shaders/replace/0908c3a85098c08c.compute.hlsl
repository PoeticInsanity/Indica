// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };

SamplerState map_sampler : register(s0, space0);
SamplerState lut_sampler : register(s1, space0);

ByteAddressBuffer table_lists : register(t252, space1);

static const uint NULL_SLOT = 999999u;
static const uint HEAP_VIEW_SLOT = 606783u;
static const uint MAX_BYTE = 2147483584u;

static const int2 OFFSETS[4] = { int2(1, 1), int2(-1, 1), int2(-1, -1), int2(1, -1) };

uint table_entry(uint t, uint b) { return table_lists.Load(((t + b) >> 5u) << 2u); }

Texture2D<float4> texture_at(uint b) { return ResourceDescriptorHeap[min(table_entry(ud[1].x, b), NULL_SLOT)]; }

float legacy(float a, float b)
{
    precise float product = a * b;
    precise bool zero = a == 0.0f || b == 0.0f;
    return zero ? 0.0f : product;
}

float clamped(float x) { return saturate(max(x, x)); }

float channel(uint k, float2 uv, float h, bool low)
{
    Texture2D<float4> lut = texture_at(0x7c0u);
    if (k == 3u)
    {
        float b = clamped(texture_at(0x760u).SampleLevel(map_sampler, uv, 0.0f).x);
        return 0.0f < b ? lut.SampleLevel(lut_sampler, float2(b, h), 0.0f).w : 0.0f;
    }
    float4 a = texture_at(0x880u).SampleLevel(map_sampler, uv, 0.0f);
    if (k == 0u)
    {
        float ax = clamped(a.x), ay = clamped(a.y);
        if (!(0.0f < ax || 0.0f < ay))
            return 0.0f;
        return max(lut.SampleLevel(lut_sampler, float2(ax, h), 0.0f).x, lut.SampleLevel(lut_sampler, float2(ay, h), 0.0f).y);
    }
    float c = clamped(k == 1u ? a.z : a.w);
    if (!(0.0f < c))
        return 0.0f;
    float4 l = lut.SampleLevel(lut_sampler, float2(c, h), 0.0f);
    return k == 1u ? l.z : l.w;
}

[numthreads(4, 4, 4)]
void main(uint3 group : SV_GroupID, uint3 t : SV_GroupThreadID)
{
    uint3 p = (group << 2u) + t;

    uint ce = table_entry(ud[1].x, 0xca0u);
    ByteAddressBuffer constants = ResourceDescriptorHeap[min((ce >> 31u) != 0u ? HEAP_VIEW_SLOT : ce, NULL_SLOT)];
    uint cb = (ce >> 31u) != 0u ? ce << 4u : 0u;
    uint3 d = constants.Load4(min(cb + 0x8e0u, MAX_BYTE)).yzw;
    float2 shear = asfloat(constants.Load4(min(cb + 0xb10u, MAX_BYTE)).zw);
    float radius[4] = {
        asfloat(constants.Load4(min(cb + 0xbc0u, MAX_BYTE)).y),
        asfloat(constants.Load4(min(cb + 0xc30u, MAX_BYTE)).y),
        asfloat(constants.Load4(min(cb + 0xca0u, MAX_BYTE)).y),
        asfloat(constants.Load4(min(cb + 0xd10u, MAX_BYTE)).y) };

    precise float pz = 0.5f + float(p.z);
    precise float px = 0.5f + float(p.x);
    precise float py = 0.5f + float(p.y);
    precise float iz = 1.0f / float(d.z);
    precise float ix = 1.0f / float(d.x);
    precise float iy = 1.0f / float(d.y);
    float h = legacy(pz, iz);
    float bu = legacy(px, ix);
    float bv = legacy(py, iy);
    float2 at = float2(mad(shear.x, h, bu), mad(shear.y, h, bv));
    precise bool low = 0.5f > h;

    float value[4];
    [unroll]
    for (uint k = 0u; k < 4u; ++k)
        value[k] = (k == 2u && !low) || (k == 3u && low) ? 0.0f : channel(k, at, h, low);

    [unroll]
    for (uint c = 0u; c < 4u; ++c)
    {
        precise bool flat = 0.0f >= radius[c];
        if (flat || (c == 2u && !low) || (c == 3u && low))
            continue;
        float sum = value[c];
        float one = float(min(WaveGetLaneCount(), 1u));
        [unroll]
        for (uint i = 0u; i < 4u; ++i)
        {
            float ou = legacy(float(OFFSETS[i].x), radius[c]);
            float ov = legacy(float(OFFSETS[i].y), radius[c]);
            float2 place = float2(mad(ou, ix, at.x), mad(ov, iy, at.y));
            sum = mad(channel(c, place, h, low), one, sum);
        }
        float scaled = asfloat(0x3e4ccccdu) * sum;
        value[c] = (asuint(sum) << 1u) == 0u ? 0.0f : scaled;
    }

    RWTexture3D<float4> target = ResourceDescriptorHeap[min(table_entry(ud[1].y, 0x0u), NULL_SLOT)];
    target[p] = float4(value[0], value[1], value[2], value[3]);
}
