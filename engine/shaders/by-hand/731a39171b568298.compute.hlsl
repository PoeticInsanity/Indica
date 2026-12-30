// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define HALF_TURN 3.14159274
#define QUARTER 1.57079637
#define PER_TURN 0.159154937
#define NOTHING 1e-30
#define FAINT 1e-5
#define LAST_TEXEL 134217727

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer FrameCb : register(b128, space1) { float4 frameCb[4096]; };
cbuffer ViewCb : register(b129, space1) { float4 viewCb[4096]; };
cbuffer HeatCb : register(b130, space1) { float4 heatCb[4096]; };
ByteAddressBuffer lensBuf : register(t128, space1);
ByteAddressBuffer sceneBuf : register(t129, space1);
Buffer<float4> tileBuf : register(t0, space4);
Texture2D<float4> depthTex : register(t1, space4);
Texture2D<uint4> holeTex : register(t2, space4);
Texture2D<float4> shareTex : register(t3, space4);
Texture2D<float4> heatTex : register(t4, space4);
Buffer<float4> noiseBuf : register(t5, space4);
Texture2D<float4> waveTex : register(t6, space4);
Texture2D<float4> wideTex : register(t7, space4);
Texture2D<float4> closeTex : register(t8, space4);
Texture2D<float4> halfTex : register(t9, space4);
Texture2D<float4> wallTex : register(t10, space4);
Texture2D<float4> smallTex : register(t11, space4);
RWTexture2D<float4> colourTex : register(u0, space4);
RWTexture2D<float4> motionTex : register(u1, space4);
RWTexture2D<float4> plainTex : register(u2, space4);
RWTexture2D<float4> packedTex : register(u3, space4);
SamplerState softSamp : register(s0, space0);
SamplerState tiledSamp : register(s1, space0);
SamplerState nearSamp : register(s2, space0);

float2 Bearing(float2 uv)
{
    float2 side = frameCb[26].xy * mad(uv, float2(2.0, -2.0), float2(-1.0, 1.0));
    float3 way = mad(viewCb[9].xyz, side.y, viewCb[8].xyz * side.x) - viewCb[10].xyz;
    way *= rsqrt(max(mad(way.z, way.z, mad(way.x, way.x, way.y * way.y)), NOTHING));

    float level = abs(way.z);
    float rest = sqrt(1.0 - level);
    float bend = mad(level, mad(level, mad(level, -0.0187292993, 0.0742610022), -0.212114394), 1.57072878);
    float tilt = way.z < 0.0 ? mad(-rest, bend, HALF_TURN) : rest * bend;

    float slope = way.y * rcp(way.x);
    float size = abs(slope);
    bool steep = !(size <= 1.0);
    float least = steep ? rcp(size) : size;
    float square = least * least;
    float series = mad(mad(mad(mad(square, 0.0208350997, -0.0851330012), square, 0.180141002), square, -0.330299497),
        square, 0.999866009);
    float angle = steep ? mad(-least, series, QUARTER) : least * series;
    angle = slope < 0.0 ? -angle : angle;
    angle = way.x < 0.0 ? (way.y < 0.0 ? -HALF_TURN : HALF_TURN) + angle : angle;
    float turn = way.x == 0.0 ? (way.y < 0.0 ? -0.25 : 0.25) : PER_TURN * angle;
    return float2(turn, PER_TURN * tilt);
}

float2 Wave(float4 row, float2 bearing, float2 at, float2 right, float2 below)
{
    float2 from = mad(row.xy, at, row.zw);
    return waveTex.SampleGrad(tiledSamp, mad(row.xy, bearing, row.zw), mad(row.xy, right, row.zw) - from,
        mad(row.xy, below, row.zw) - from).xy;
}

uint Shared(float3 colour)
{
    colour = min(max(colour, 0.0), 65408.0);
    float most = max(max(max(1.52587890625e-05, colour.x), colour.y), colour.z);
    uint scale = (asuint(most) + 0x07804000) & 0x7f800000;
    uint3 parts = asuint(asfloat(scale) + colour);
    return ((scale << 4) + 0x10000000) | parts.z << 18 | parts.y << 9 | (parts.x & 511);
}

[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex)
{
    uint onLens = (ud[1].w & 3) << 2;
    uint onScene = ud[1].w & 12;
    uint number = group.x + ud[1].z;
    uint2 shelf = asuint(heatCb[13].xy);
    uint tile = asuint(tileBuf[min(shelf.x * shelf.y + (number >> 2), LAST_TEXEL)].x);
    float2 lens = asfloat(lensBuf.Load2(8 + onLens));
    float4 sizes = asfloat(lensBuf.Load4(68 + onLens));
    uint2 holes = sceneBuf.Load2(900 + onScene);
    uint turnOf = sceneBuf.Load(1520 + onScene);
    float pace = asfloat(sceneBuf.Load(1556 + onScene));

    uint2 corner = uint2((tile & 0xffff) << 1, tile >> 16 << 1) + uint2(((number + 1) & 2) << 2, (number & 2) << 2);
    uint2 at = corner + uint2(lane & 7, lane >> 3);
    float2 uv = sizes.zw * (0.5 + float2(at));
    float3 row = sizes.z * (0.5 + float3(uint3(0, 1, 2) + corner.x + (lane & 4)));

    float depth = depthTex.Load(uint3(at, 0)).x;
    uint column = holeTex.Load(uint3(min(holes - 1, uint2(at.x, at.y >> 4)), 0)).x;
    float4 colour = colourTex[at];
    float share = shareTex.Load(uint3(at, 0)).x;
    float4 heat = heatTex.SampleGrad(softSamp, uv, float2(row.y - row.x, 0.0), float2(row.z - row.x, 0.0));
    uint grain = asuint(noiseBuf[(at.x & 127) | (at.y & 127) << 7 | (turnOf & 7) << 14].x);

    bool whole = (column >> (at.y & 15) & 1) == 0;
    float away = frameCb[26].z * rcp(frameCb[26].w + 1.0 - depth);
    heat = select(heatCb[0] < away, heat, 0.0);
    float3 low = float3(heatCb[1].x, heatCb[4].x, heatCb[7].x);
    float3 force = mad(heat.xyz, float3(heatCb[1].y, heatCb[4].y, heatCb[7].y) - low, low);
    force = mad(mad(heat.w, heatCb[10].y - heatCb[10].x, heatCb[10].x), heatCb[12].xyz - force, force);
    float3 across = float3(heatCb[1].z, heatCb[4].z, heatCb[7].z) * force;
    float3 along = float3(heatCb[1].w, heatCb[4].w, heatCb[7].w) * force;
    float3 most = max(abs(across), abs(along));
    float strongest = max(max(most.x, most.y), most.z);

    float2 push = 0.0;
    bool bent = and(whole, strongest > FAINT);
    uint note = bent;
    note |= QuadReadAcrossX(note);
    note |= QuadReadAcrossY(note);
    [branch] if (note != 0)
    {
        float2 bearing = Bearing(uv);
        float2 first = QuadReadLaneAt(bearing, 0);
        float2 right = QuadReadLaneAt(bearing, 1);
        float2 below = QuadReadLaneAt(bearing, 2);
        float2 one = Wave(heatCb[2], bearing, first, right, below);
        float2 two = Wave(heatCb[3], bearing, first, right, below);
        float2 three = Wave(heatCb[5], bearing, first, right, below);
        float2 four = Wave(heatCb[6], bearing, first, right, below);
        float2 five = Wave(heatCb[8], bearing, first, right, below);
        float2 six = Wave(heatCb[9], bearing, first, right, below);
        float2 fine = -1.0 + one + two;
        float2 medium = -1.0 + three + four;
        float2 broad = -1.0 + five + six;
        push = mad(broad, float2(across.z, along.z),
            mad(medium, float2(across.y, along.y), fine * float2(across.x, along.x)));
        push = bent ? push : 0.0;
    }

    float2 ends = frameCb[182].xy;
    float haze = whole ? saturate(rcp(ends.y - ends.x) * (strongest - ends.x)) : 0.0;
    bool moved = haze > 0.0;
    float weight = moved ? max(share, saturate(mad(force.z, heatCb[11].z, mad(heatCb[11].x, force.x, heatCb[11].y * force.y)))) : share;
    float2 aim = moved ? push + uv : uv;
    float2 shaken = mad(frameCb[156].w, sizes.zw * mad(0.00390625, 0.5 + float2(grain & 255, grain >> 8 & 255), -0.5), aim);

    float3 wide = wideTex.SampleLevel(softSamp, shaken, 0.0).xyz;
    float3 close = closeTex.SampleLevel(softSamp, shaken, 0.0).xyz;
    bool even = ((at.x | at.y) & 1) == 0;
    float3 small = 0.0;
    if (even)
        small = smallTex.Load(uint3(at >> 1, 0)).xyz;

    float3 bent5 = 0.0;
    [branch] if (whole)
    {
        float2 near = shaken - sizes.zw;
        float2 next = mad(4.0, sizes.zw, near);
        float4 a = halfTex.GatherRed(nearSamp, near);
        float4 b = halfTex.GatherRed(nearSamp, float2(next.x, near.y));
        float4 c = halfTex.GatherRed(nearSamp, float2(near.x, next.y));
        float4 d = halfTex.GatherRed(nearSamp, next);
        float wall = wallTex.SampleLevel(softSamp, aim, 0.0).x;

        [branch] if (moved)
        {
            float2 size = sizes.xy * 0.5;
            float2 texel = floor(mad(size, aim, -0.5));
            float2 middle = 0.5 + texel;
            float2 off = mad(size, aim, -middle);
            float2 square = off * off;
            float2 rest = mad(off, off, -off);
            float2 halved = 0.5 * off;
            float2 last = halved * rest;
            float2 start = mad(off, off, -(mad(off, square, off) * 0.5));
            float2 both = mad(-halved, rest, 1.0) - start;
            float2 second = 1.0 + mad(1.5, square * off, -(2.5 * square));
            float2 per = rcp(size);
            float2 left = per * (-0.5 + texel);
            float2 mid = per * mad(both - second, rcp(both), middle);
            float2 right = per * (2.5 + texel);
            float3 top = smallTex.SampleLevel(softSamp, float2(mid.x, left.y), 0.0).xyz;
            float3 west = smallTex.SampleLevel(softSamp, float2(left.x, mid.y), 0.0).xyz;
            float3 here = smallTex.SampleLevel(softSamp, mid, 0.0).xyz;
            float3 east = smallTex.SampleLevel(softSamp, float2(right.x, mid.y), 0.0).xyz;
            float3 under = smallTex.SampleLevel(softSamp, float2(mid.x, right.y), 0.0).xyz;
            float4 motion = motionTex[at];

            float ofWest = both.y * start.x;
            float total = rcp(mad(both.x, last.y,
                mad(both.y, last.x, mad(both.x, both.y, mad(both.x, start.y, ofWest)))));
            bent5 = max(0.0, total * mad(under, both.x * last.y, mad(east, both.y * last.x,
                mad(here, both.x * both.y, mad(west, ofWest, top * (both.x * start.y))))));
            motion.xy = mad(pace * (heatCb[12].w * haze),
                mad(sizes.xy, mad(sizes.zw, motion.xy, -push), -motion.xy), motion.xy);
            motionTex[at] = motion;
        }

        float4 far = max(max(a, b), max(c, d));
        float farthest = max(max(max(far.x, far.y), max(far.z, far.w)), 0.0);
        weight *= saturate(min(away - wall, mad(lens.x, rcp(lens.y + 1.0 - farthest), -wall)) * 0.5);
    }

    float limit = frameCb[178].z;
    float high = saturate(rcp(1.0 - limit) * (weight - limit));
    float base = saturate(rcp(limit + 0.0) * weight);
    float3 mixed = mad(base, close - colour.xyz, colour.xyz);
    mixed = mad(high, wide - mixed, mixed);
    if (moved)
        mixed = mad(mad(mixed - bent5, weight, bent5 - mixed), haze, mixed);
    colourTex[at] = float4(mixed, colour.w);

    if (even)
    {
        small = mad(base, close - small, small);
        small = mad(high, wide - small, small);
        if (moved)
            small = mad(bent5 - small, haze, small);
        if ((asuint(frameCb[150].w) & 32) == 0)
            plainTex[at >> 1] = float4(small, 0.0);
        else
            packedTex[at >> 1] = float4(asfloat(Shared(small)), 0.0, 0.0, 0.0);
    }
}
