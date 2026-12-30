// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define NUDGE 0.001953125
#define FARTHEST 3.402823466e+38
#define ACROSS 0x16428
#define UPWARD 0x1190A

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer FrameCb : register(b128, space1) { float4 frameCb[4096]; };
cbuffer AirCb : register(b129, space1) { float4 airCb[4096]; };
ByteAddressBuffer passBuf : register(t128, space1);
ByteAddressBuffer glowBuf : register(t129, space1);
ByteAddressBuffer layerBuf : register(t130, space1);
ByteAddressBuffer screenBuf : register(t131, space1);
ByteAddressBuffer kindBuf : register(t0, space4);
ByteAddressBuffer thingBuf : register(t1, space4);
Texture2D<float4> throughTex : register(t2, space4);
Texture2D<float4> lightTex : register(t3, space4);
Texture2D<float4> farTex : register(t4, space4);
Texture2DArray<float4> noiseTex : register(t5, space4);
Texture2D<uint4> otherTex : register(t6, space4);
Texture3D<float4> deepThroughTex : register(t7, space4);
Texture2D<float4> nameTex : register(t8, space4);
Texture3D<float4> deepLightTex : register(t9, space4);
Texture2D<uint4> holeTex : register(t10, space4);
Texture2D<float4> depthTex : register(t11, space4);
Texture2D<float4> innerTex : register(t12, space4);
RWTexture2D<float4> pictureTex : register(u0, space4);
SamplerState softSamp : register(s0, space0);
SamplerState nearSamp : register(s1, space0);

struct Air
{
    float3 light;
    float3 through;
};

float Times(float a, float b) { return or(a == 0.0, b == 0.0) ? 0.0 : a * b; }

float Away(float2 lens, float depth) { return lens.x * rcp(lens.y + 1.0 - depth); }

float Far(float2 place) { return farTex.SampleLevel(nearSamp, place, 0.0).x; }

bool Near(float there, float away) { return 0.25 > min(abs(there - away), FARTHEST) * rcp(max(1e-5, there)); }

float2 Tap(float2 uv, uint n) { return mad(frameCb[27].xy, float2((uint2(ACROSS, UPWARD) >> (2 * n)) & 3) - 1.0, uv); }

void Add(inout Air air, float2 place, float counted)
{
    air.light = mad(lightTex.SampleLevel(nearSamp, place, 0.0).xyz, counted, air.light);
    air.through = mad(throughTex.SampleLevel(nearSamp, place, 0.0).xyz, counted, air.through);
}

float EdgeOfAir(float2 uv, uint shift)
{
    float3 a = asfloat(passBuf.Load3(16 + shift));
    float3 b = asfloat(passBuf.Load3(28 + shift));
    float3 c = asfloat(passBuf.Load3(40 + shift));
    float radius = frameCb[145].w;
    float height = airCb[12].z;
    float2 place = float2(mad(uv.x, 2.0, -1.0), mad(uv.y, -2.0, 1.0));
    float3 way = float3(mad(a.x, place.x, mad(place.y, a.y, a.z)), mad(b.x, place.x, mad(place.y, b.y, b.z)),
        mad(c.x, place.x, mad(place.y, c.y, c.z)));
    float from = radius + 1.0 + max(height, 0.0) - height;
    float beyond = mad(from, from, -(radius * radius));
    float along = mad(from, way.z, Times(from, way.z));
    float square = mad(way.z, way.z, mad(way.x, way.x, way.y * way.y));
    float inside = mad(along, along, Times(-4.0 * square, beyond));
    float2 ends = -1.0;
    if (and(0.0 <= inside, square != 0.0))
    {
        float root = sqrt(inside);
        float per = rcp(square + square);
        ends = float2(Times(-along - root, per), Times(root - along, per));
    }
    return all(ends < 0.0) ? radius + radius : min(min(radius + radius, ends.x), ends.y);
}

Air Deep(float2 uv, float away, uint word)
{
    uint shift = (word >> 2) & 12;
    float reach = asfloat(layerBuf.Load(576 + shift));
    float2 curve = asfloat(layerBuf.Load2(592 + shift));
    float slice = curve.x == 0.0 ? 0.0 : curve.x * log2(mad(saturate(away * rcp(reach)), curve.y, 1.0));
    float3 size;
    float3 other;
    deepLightTex.GetDimensions(size.x, size.y, size.z);
    deepThroughTex.GetDimensions(other.x, other.y, other.z);
    Air air;
    float3 place = float3(uv, slice);
    air.light = deepLightTex.SampleLevel(nearSamp, place + NUDGE / max(size, 1.0), 0.0).xyz;
    air.light *= asfloat(glowBuf.Load(4 + (word & 12)));
    air.through = deepThroughTex.SampleLevel(nearSamp, place + NUDGE / max(other, 1.0), 0.0).xyz;
    return air;
}

Air Around(float2 uv, float away, uint word)
{
    uint close = 0;
    [unroll] for (uint n = 0; n < 9; ++n)
        close |= Near(Far(Tap(uv, n)), away) ? 1u << n : 0;
    if (close == 0)
        return Deep(uv, away, word);
    float share = rcp(float(min(countbits(close), 4)));
    Air air = (Air)0;
    [unroll] for (uint k = 0; k < 4; ++k)
    {
        Add(air, Tap(uv, firstbitlow(close) & 15), close != 0 ? 1.0 : 0.0);
        close &= close - 1;
    }
    air.light *= share;
    air.through *= share;
    return air;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 at = id.xy;
    uint word = ud[1].z;
    uint onPass = (word & 3) << 2;
    uint onScreen = (word >> 4) & 12;
    float limit = asfloat(passBuf.Load(56 + onPass));
    float2 uv = asfloat(passBuf.Load2(76 + onPass)) * (float2(at) + 0.5);
    uint2 most = screenBuf.Load2(900 + onScreen) - 1;
    float turn = float(screenBuf.Load(1520 + onScreen) & 15);
    uint3 cell = uint3(min(most, uint2(at.x, at.y >> 4)), 0);
    uint bit = 1u << (at.y & 15);
    float depth = depthTex.Load(uint3(at, 0)).x;
    bool holed = (holeTex.Load(cell).x & bit) != 0;
    float4 softness = mad(3.0, throughTex.GatherAlpha(softSamp, uv), 1.0);
    float2 noise = float2(noiseTex.Load(uint4(at & 63, 0, 0)).x, noiseTex.Load(uint4(at.yx & 63, 0, 0)).x);
    float4 was = pictureTex[at];

    float far = Away(frameCb[26].zw, depth);
    bool empty = 0.0 >= depth;
    bool shown = !holed;
    if (holed)
        shown = !(Away(asfloat(passBuf.Load2(8 + onPass)), innerTex.Load(uint3(at, 0)).x) > far);
    Air air;
    air.light = 0.0;
    air.through = 1.0;
    if (shown)
    {
        float4 jitter = frameCb[80];
        float2 wide = frameCb[79].xy;
        float softest = max(max(max(softness.x, softness.y), softness.z), softness.w);
        float soft = mad(-1.0 / 3.0, min(3.0, softest - 1.0), 1.0);
        float widest = mad(jitter.x - wide.y, saturate(mad(far, jitter.y, jitter.z)), wide.y - wide.x);
        float spread = mad(widest, soft, wide.x);
        float2 aside = frameCb[27].xy * (frac(mad(0.618034, turn, noise)) * spread);
        float4 ends = mad(float4(-0.5, 0.5, 0.5, -0.5), aside.xxyy, uv.xxyy);
        float2 corners[4] = { ends.xz, ends.yz, ends.yw, ends.xw };
        float away = far;
        if (empty)
            away = EdgeOfAir(uv, onPass);

        float4 there = float4(Far(corners[0]), Far(corners[1]), Far(corners[2]), Far(corners[3]));
        float4 counted;
        [unroll] for (uint n = 0; n < 4; ++n)
            counted[n] = or(Near(there[n], away), and(limit < away, !(limit >= there[n]))) ? 1.0 : 0.0;
        float count = counted.x + counted.y + counted.z + counted.w;
        if (count != 0.0)
        {
            air = (Air)0;
            [unroll] for (uint k = 0; k < 4; ++k)
                Add(air, corners[k], counted[k]);
            air.light *= rcp(count);
            air.through *= rcp(count);
        }
        else
            air = Around(uv, away, word);

        float2 glow = asfloat(glowBuf.Load2(word & 12));
        air.light = glow.y * (glow.x * air.light);

        float4 veil = frameCb[184];
        if (and(veil.x > 0.0, !empty))
        {
            uint2 names = uint2(255.0 * nameTex.Load(uint3(at, 0)).zw);
            uint thing = names.y << 8 | names.x;
            if (thing != 0xffff)
            {
                uint kind = thingBuf.Load(thing * 48 + 12 + ((word >> 26) & 12)) >> 16;
                bool thin = (kindBuf.Load(kind * 32 + 4 + ((word >> 28) & 12)) & 0x8004) == 4;
                if (and(thin, ((otherTex.Load(cell).x & bit) != 0) == holed))
                {
                    float part = mad(veil.y - 1.0, saturate((far - veil.z) * rcp(max(1e-4, veil.w - veil.z))), 1.0);
                    air.light *= mad(-part, veil.x, 1.0);
                    air.through = mad(veil.x * part, 1.0 - air.through, air.through);
                }
            }
        }
    }

    float bright = mad(0.0721, air.light.z, mad(0.2125, air.light.x, 0.7154 * air.light.y));
    float clear = max(max(air.through.x, air.through.y), air.through.z);
    pictureTex[at] = float4(mad(was.xyz, air.through, air.light), mad(was.w, clear, bright));
}
