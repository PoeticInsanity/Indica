// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer RuleCb : register(b128, space1) { float4 ruleCb[4096]; };
cbuffer CameraCb : register(b129, space1) { float4 cameraCb[4096]; };

ByteAddressBuffer viewBuf : register(t128, space1);
ByteAddressBuffer brightBuf : register(t129, space1);
ByteAddressBuffer gridBuf : register(t130, space1);
ByteAddressBuffer flagBuf : register(t131, space1);
ByteAddressBuffer pastBrightBuf : register(t132, space1);
ByteAddressBuffer windBuf : register(t0, space4);
ByteAddressBuffer thingBuf : register(t1, space4);
ByteAddressBuffer headBuf : register(t2, space4);
Texture2D<float4> stepTex : register(t3, space4);
Texture2D<uint4> kindTex : register(t4, space4);
Texture2D<float4> motionTex : register(t5, space4);
Texture2D<float4> depthTex : register(t7, space4);
Texture2D<float4> otherDepthTex : register(t8, space4);
Texture2D<float4> thingTex : register(t9, space4);
Buffer<uint4> shareBuf : register(t10, space4);
Buffer<uint4> wholeBuf : register(t11, space4);
Texture2D<float4> pastDepthTex : register(t12, space4);
Texture2D<float4> normalTex : register(t13, space4);
Texture2D<float4> pastLightTex : register(t14, space4);
Texture2D<float4> sureTex : register(t15, space4);

RWBuffer<uint4> rayOut : register(u0, space4);
RWBuffer<float4> startOut : register(u1, space4);
RWBuffer<uint4> lightOut : register(u2, space4);
RWByteAddressBuffer leftOut : register(u3, space4);
RWByteAddressBuffer movedOut : register(u4, space4);

SamplerState depthSampler : register(s0, space0);
SamplerState lightSampler : register(s1, space0);

#define LANES 32
#define STEPS 7
#define KINDS 8
#define LAST_TEXEL 134217727
#define DROPPED 0x80000000
#define FOUND 0x40000000
#define REQUEST 0x1fffffff

#define VIEW(o) (((ud[1].w & 3) << 2) + (o))
#define BRIGHT(o) ((ud[1].w & 12) + (o))
#define GRID(o) (((ud[1].w >> 2) & 12) + (o))
#define FLAG(o) (((ud[1].w >> 4) & 12) + (o))
#define PAST(o) (((ud[1].w >> 6) & 12) + (o))
#define WIND(i) ((i) * 32 + ((ud[1].w >> 28) & 12) + 24)
#define THING(i) ((i) * 48 + ((ud[1].w >> 26) & 12) + 12)
#define HEAD(i) ((i) * 12 + ((ud[1].w >> 24) & 12))
#define LEFT(i) ((i) * 4 + ((ud[1].w >> 22) & 12))
#define MOVED(i) ((i) * 4 + ((ud[1].w >> 20) & 12))

groupshared uint left[KINDS];
groupshared uint moved;

float Zero(float a, float b) { return select(or(a == 0.0, b == 0.0), 0.0, a * b); }

float Noise(uint index)
{
    uint s = 1013904223 + (asuint(ruleCb[2].z) & 16777215) * 12616645;
    uint a = (s & 16777215) * 3110692 + (index * 12616645 + 1013904223);
    uint b = (a & 16777215) * 3110692 + s;
    uint c = (a & 16777215) * (b & 16777215) + 1026520868;
    uint n = ((b >> 12 ^ b) & 16777215) * ((c >> 12 ^ c) & 16777215) + (a >> 12 ^ a);
    return 5.96046448e-08 * float(n & 16777215);
}

float3 Direction(uint request)
{
    float2 o = 0.000122085214 * float2(request & 8191, (request >> 13) & 8191);
    o = o * 2.0 + -1.0;
    float up = 1.0 - (abs(o.x) + abs(o.y));
    float t = 1.0 - abs(up);
    float turn = select(t != 0.0, 0.785398185 * ((abs(o.y) - abs(o.x)) * (1.0 / t) + 1.0), 0.0);
    float m = -t * t;
    float flat = t * sqrt(m + 2.0);
    float a = turn * 0.159154937 + -trunc(0.159154937 * turn);
    a = (a - round(a)) * 6.28318548;
    float x = abs(cos(a));
    float y = abs(sin(a));
    float z = abs(m + 1.0);
    return float3(flat * select(o.x < 0.0, -x, x), flat * select(o.y < 0.0, -y, y), select(up < 0.0, -z, z));
}

float3 Normal(float3 raw)
{
    uint low = uint(255.0 * raw.y) << 8 | uint(255.0 * raw.x);
    uint high = (uint(255.0 * raw.z) << 16 | low) >> 12;
    float2 o = 0.000244200259 * float2(low & 4095, high & 4095);
    o = o * 2.0 + -1.0;
    float up = 1.0 - abs(o.x) - abs(o.y);
    float fold = saturate(-up);
    o += select(0.0 <= o, -fold, fold);
    float k = rsqrt(up * up + (o.x * o.x + o.y * o.y));
    return float3(o * k, up * k);
}

uint Packed(float3 light)
{
    light = min(max(light, 0.0), 65408.0);
    float top = max(max(max(1.52587891e-05, light.x), light.y), light.z);
    uint e = (asuint(top) + 125845504) & 2139095040;
    uint3 m = asuint(asfloat(e) + light);
    return m.z << 18 | (e << 4) + 268435456 | m.y << 9 | (m.x & 511);
}

[numthreads(LANES, 1, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID)
{
    uint first = (group.x + ud[1].z) << 5;
    uint probe = first >> 7;
    uint ray = first + local.x;
    uint2 grid = gridBuf.Load2(GRID(1796));
    uint3 head = headBuf.Load3(HEAD(probe));
    uint share = shareBuf[probe].x;
    float2 lens = asfloat(viewBuf.Load2(VIEW(8)));
    float3 a = asfloat(viewBuf.Load3(VIEW(16)));
    float3 b = asfloat(viewBuf.Load3(VIEW(28)));
    float3 c = asfloat(viewBuf.Load3(VIEW(40)));
    float4 unit = asfloat(viewBuf.Load4(VIEW(68)));
    uint request = rayOut[min(ray, LAST_TEXEL)].x;

    float depth = asfloat(head.y);
    if (or(grid.y * grid.x * asuint(ruleCb[31].y) <= probe, !(0.0 <= depth)))
        return;

    if (local.x < KINDS)
        left[local.x] = 0;
    if (local.x == KINDS)
        moved = 0;
    GroupMemoryBarrierWithGroupSync();

    uint index = (first & 127) + local.x;
    bool spare = and(((head.x >> 26) & 1) != 0, 119 < index);
    uint allowed = 0;
    if ((first & 127) != 0) {
        uint whole = wholeBuf[share >> 8].x;
        float part = select(whole != 0, float(share & 255) * (1.0 / float(whole)), 1.0);
        allowed = uint(part * float(min(asuint(ruleCb[28].x), whole)));
    }
    bool dropped = and(and(31 < index, !spare), allowed < index - 32);

    uint2 pixel = uint2(head.x & 8191, (head.x >> 13) & 8191);
    float3 x = float3(a.x, b.x, c.x);
    float3 y = float3(a.y, b.y, c.y);
    float3 z = float3(a.z, b.z, c.z);
    float2 at = float2((unit.z * (0.5 + float(pixel.x))) * 2.0 + -1.0, (unit.w * (0.5 + float(pixel.y))) * -2.0 + 1.0);
    float3 pos = depth * (z + (x * at.x + y * at.y));

    if (int(request) >= 0) {
        float3 end = pos;
        bool found = false;
        if (!or(dropped, spare)) {
            float3 way = Direction(request);
            float reach = min(min(depth, ruleCb[10].z * max(1.0, (ruleCb[30].x * depth) * (1.0 / cameraCb[5].y))), ruleCb[10].w);
            float3 to = way * reach + pos;
            float4 here = cameraCb[25] + (cameraCb[24] * pos.z + (cameraCb[23] * pos.y + cameraCb[22] * pos.x));
            float4 there = cameraCb[25] + (cameraCb[24] * to.z + (cameraCb[23] * to.y + cameraCb[22] * to.x));
            float3 from = here.xyz * (1.0 / here.w);
            float3 path = there.xyz * (1.0 / there.w) - from;
            float most = max(abs(path.x), abs(path.y));
            path *= min(1.0, (1.0 - abs(select(most == abs(path.x), from.x, from.y))) * (1.0 / most));
            path.xy = float2(0.5, -0.5) * path.xy;
            from.xy = float2(from.x, -from.y) * 0.5 + 0.5;

            int steps = asint(ruleCb[19].w);
            float one = 1.0 / float(steps);
            float thick = one * (ruleCb[19].z * abs(path.z));
            uint2 size;
            stepTex.GetDimensions(size.x, size.y);
            float2 nudge = 0.001953125 / float2(max(size, 1));
            float t = Noise(index) * one + one;
            float before = 0.0;
            float below = 0.0;
            float stop = 1.0;
            bool hit = false;
            [loop] for (int done = 0; and(done < steps - 1, !hit); done += STEPS) {
                float along[STEPS];
                float gap[STEPS];
                [unroll] for (uint i = 0; i < STEPS; i++) {
                    along[i] = t;
                    gap[i] = stepTex.SampleLevel(depthSampler, (path.xy * t + from.xy) + nudge, 0.0).x;
                    t = one + t;
                }
                [unroll] for (uint k = 0; k < STEPS; k++) {
                    float g = (path.z * along[k] + from.z) - gap[k];
                    bool taken = and(!hit, done + int(k) < steps - 1);
                    below = select(and(taken, and(0.0 > g, below == 0.0)), along[k], below);
                    bool touch = and(taken, abs(thick + g) < thick);
                    stop = select(touch, saturate(-g * (1.0 / max(9.99999975e-05, before - g))) * -one + along[k], stop);
                    hit = or(hit, touch);
                    before = g;
                }
            }

            float3 spot = path * saturate(stop) + from;
            float past = lens.y + 1.0;
            bool sure = false;
            if (hit) {
                int2 texel = int2(unit.xy * spot.xy);
                bool windy = (flagBuf.Load(FLAG(1804)) & 2097152) != 0;
                motionTex.GetDimensions(size.x, size.y);
                float4 four = sureTex.GatherRed(depthSampler, spot.xy);
                float2 motion = motionTex.SampleLevel(depthSampler, spot.xy + 0.001953125 / float2(max(size, 1)), 0.0).xy;
                float3 raw = normalTex.Load(int3(texel, 0)).xyz;
                uint kind = kindTex.Load(int3(texel, 0)).y & 7;
                float2 name = 0.0;
                if (windy)
                    name = thingTex.Load(int3(texel, 0)).zw;
                float shown;
                if ((asuint(ruleCb[20].y) & 1) == 0)
                    shown = depthTex.Load(int3(texel, 0)).x;
                else
                    shown = abs(otherDepthTex.Load(int3(texel, 0)).x);

                float nearest = min(min(min(four.x, four.y), four.z), four.w);
                sure = abs(nearest - spot.z) < thick;
                float3 up = Normal(raw);
                motion = unit.zw * motion;
                float2 old = motion + spot.xy;
                bool inside = and(and(0.0 <= old.x, 0.0 <= old.y), and(1.0 >= old.y, 1.0 >= old.x));
                bool facing = !(0.0 < up.z * way.z + (up.x * way.x + up.y * way.y));
                if (and(and(sure, inside), and(facing, asuint(ruleCb[2].x) != 0))) {
                    float4 was = abs(pastDepthTex.GatherRed(depthSampler, old));
                    float3 light = pastLightTex.SampleLevel(lightSampler, old, 0.0).xyz;
                    windy = and(windy, or((kind & 3) == 1, kind == 0));
                    uint thing = 0;
                    if (windy)
                        thing = thingBuf.Load(THING(uint(255.0 * name.y) << 8 | uint(255.0 * name.x))) >> 16;

                    float deep = max(max(max(was.x, was.y), was.z), was.w);
                    float far = lens.x * (1.0 / (past - nearest));
                    float2 ndc = float2(old.x * 2.0 + -1.0, old.y * -2.0 + 1.0);
                    float3 row = float3(ruleCb[21].z + (ruleCb[21].x * ndc.x + ruleCb[21].y * ndc.y),
                                        ruleCb[22].z + (ruleCb[22].x * ndc.x + ruleCb[22].y * ndc.y),
                                        ruleCb[23].z + (ruleCb[23].x * ndc.x + ruleCb[23].y * ndc.y));
                    float3 away = ruleCb[24].xyz + (-deep * row + pos);
                    float apart = min(max(0.0, sqrt(away.z * away.z + (away.x * away.x + away.y * away.y))), 1.0);
                    found = 0.5 > min(apart, saturate(8.0 * (abs(deep - far) * (1.0 / max(9.99999975e-06, deep)))));
                    if (found) {
                        if (windy)
                            kind = (windBuf.Load(WIND(thing)) & 255) != 0 ? 2 : kind;
                        if (head.z >> 24 != kind) {
                            float2 on = float2(mad(unit.z + unit.z, 0.5 + float(uint(texel.x)), -1.0), mad(-(unit.w + unit.w), 0.5 + float(uint(texel.y)), 1.0));
                            float3 place = Zero(lens.x, 1.0 / (past - shown)) * mad(x, on.x, mad(y, on.y, z));
                            float3 still = cameraCb[29].xyw + mad(cameraCb[28].xyw, place.z, mad(cameraCb[27].xyw, place.y, cameraCb[26].xyw * place.x));
                            float w = 1.0 / still.z;
                            float dx = abs(mad(-0.5, Zero(still.x, w), -0.5 + spot.x) + motion.x);
                            float dy = abs(mad(0.5, Zero(still.y, w), -0.5 + spot.y) + motion.y);
                            InterlockedAdd(moved, uint(255.0 * saturate(16.0 * sqrt(mad(dy, dy, dx * dx)))));
                        }
                        light = asfloat(brightBuf.Load(BRIGHT(4))) * (asfloat(pastBrightBuf.Load(PAST(0))) * light);
                        lightOut[min(ray, LAST_TEXEL)] = uint4(Packed(light), 0, 0, 0);
                    }
                }
            }
            if (!sure) {
                spot = select(0.0 < below, path * max(0.0, -2.0 * one + below) + from, spot);
                float far = lens.x * (1.0 / (past - spot.z));
                end = mad(x, mad(spot.x, 2.0, -1.0), mad(y, mad(1.0 - spot.y, 2.0, -1.0), z)) * far;
            }
        }

        float3 gone = end - pos;
        uint now = request & REQUEST;
        if (!or(found, dropped))
            InterlockedAdd(left[now >> 26], 1);
        startOut[min(ray, LAST_TEXEL)] = sqrt(mad(gone.z, gone.z, mad(gone.y, gone.y, gone.x * gone.x))).xxxx;
        rayOut[min(ray, LAST_TEXEL)] = (now | select(found, FOUND, 0) | select(dropped, DROPPED, 0)).xxxx;
    }

    GroupMemoryBarrierWithGroupSync();
    uint rest;
    if (local.x < KINDS) {
        uint n = left[local.x];
        if (n != 0) {
            uint side = asuint(ruleCb[4].z) << 4;
            uint2 tile = uint2(float2(pixel) * (1.0 / float(side)));
            tile += select(side <= pixel - tile * side, 1, 0);
            leftOut.InterlockedAdd(LEFT((asuint(ruleCb[9].x) * tile.y + tile.x) << 3 | local.x), n, rest);
        }
    }
    if (and(local.x == KINDS, moved != 0))
        movedOut.InterlockedAdd(MOVED(probe), moved, rest);
}
