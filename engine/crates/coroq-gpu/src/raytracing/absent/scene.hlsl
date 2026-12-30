// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Scene : register(b0)
{
    uint most;
    uint begins;
    float2 follows;
    float day;
    float room;
    float outside;
    float narrowest;
    float3 least;
};

ByteAddressBuffer requests : register(t0);
ByteAddressBuffer heads : register(t1);
ByteAddressBuffer eye : register(t2);
ByteAddressBuffer exposure : register(t3);
ByteAddressBuffer grid : register(t4);
RWByteAddressBuffer lights : register(u0);
RWByteAddressBuffer kept : register(u1);

static const uint LANES = 64;
static const uint RAYS = 128;
static const uint SURE_RAYS = 32;
static const uint LAYERS = 4;
static const uint FOUND = 1;
static const uint OF_PROBES = 32;
static const float BRIGHTEST = 8.0;
static const float FAINTEST = 0.02;
static const float WEIGHT_OF_ALL = 4.0;
static const float ABOVE = 0.05;
static const float MOST_LIGHT = 1e9;

float3 unpacked(uint word)
{
    return float3(word & 511, word >> 9 & 511, word >> 18 & 511) * asfloat(((word >> 27) + 103) << 23);
}

uint packed(float3 light)
{
    light = min(max(light, 0.0), 65408.0);
    float top = max(max(max(1.52587891e-05, light.x), light.y), light.z);
    uint e = (asuint(top) + 0x07804000) & 0x7f800000;
    uint3 m = asuint(asfloat(e) + light);
    return m.z << 18 | (e << 4) + 0x10000000 | (m.y & 511) << 9 | (m.x & 511);
}

float brightness(float3 light)
{
    return dot(light, float3(0.2126, 0.7152, 0.0722));
}

float rises(uint request)
{
    float2 o = 0.000122085214 * float2(request & 8191, request >> 13 & 8191) * 2.0 - 1.0;
    float up = 1.0 - (abs(o.x) + abs(o.y));
    float t = 1.0 - abs(up);
    return up < 0.0 ? t * t - 1.0 : 1.0 - t * t;
}

bool finite(float value)
{
    return (asuint(value) & 0x7f800000) != 0x7f800000;
}

float back_to_the_image()
{
    float part = asfloat(exposure.Load(4));
    return finite(part) ? part : 0.0;
}

uint2 tiles_of_the_screen()
{
    return min(grid.Load2(1796), 1024);
}

uint in_use(uint2 tiles)
{
    return min(most, tiles.x * tiles.y * LAYERS);
}

float side_of(uint2 tiles)
{
    float2 size = asfloat(eye.Load2(68)) / float2(max(tiles, 1));
    return max(16.0, 16.0 * ceil(max(size.x, size.y) / 16.0 - 0.01));
}

[numthreads(64, 1, 1)]
void gathers(uint probe : SV_DispatchThreadID)
{
    if (probe >= in_use(tiles_of_the_screen()))
        return;
    float4 sum = 0.0;
    if (asfloat(heads.Load(12 * probe + 4)) > 0.0) {
        float before = begins ? 0.0 : brightness(asfloat(kept.Load3(0))) * back_to_the_image();
        float brightest = begins ? 65408.0 : max(BRIGHTEST * before, FAINTEST);
        for (uint ray = 0; ray < SURE_RAYS; ray++) {
            uint at = 4 * (RAYS * probe + ray);
            if (requests.Load(at) >> 30 != FOUND)
                continue;
            float3 light = unpacked(lights.Load(at));
            sum += float4(light * min(1.0, brightest / max(brightness(light), 1e-9)), 1.0);
        }
    }
    kept.Store4(OF_PROBES + 16 * probe, asuint(sum));
}

groupshared float4 lit[64];
groupshared float2 seen[64];

[numthreads(64, 1, 1)]
void settles(uint lane : SV_GroupIndex)
{
    uint2 tiles = tiles_of_the_screen();
    uint count = in_use(tiles);
    uint first = min(count, tiles.x * tiles.y);
    float side = side_of(tiles);
    float4 unit = asfloat(eye.Load4(68));
    float3x3 axes = float3x3(asfloat(eye.Load3(16)), asfloat(eye.Load3(28)), asfloat(eye.Load3(40)));
    float4 sum = 0.0;
    float2 sky = 0.0;
    for (uint probe = lane; probe < count; probe += LANES) {
        sum += asfloat(kept.Load4(OF_PROBES + 16 * probe));
        if (probe < first) {
            float2 at = (float2(probe % tiles.x, probe / tiles.x) + 0.5) * side * unit.zw;
            float3 way = mul(axes, float3(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 1.0));
            float up = way.z / max(length(way), 1e-6);
            if (up > ABOVE)
                sky += float2(asfloat(heads.Load(12 * probe + 4)) > 0.0 ? 0.0 : up, up);
        }
    }
    lit[lane] = sum;
    seen[lane] = sky;
    GroupMemoryBarrierWithGroupSync();
    if (lane == 0) {
        for (uint other = 1; other < LANES; other++) {
            sum += lit[other];
            sky += seen[other];
        }
        float4 was = begins ? float4(0.0, 0.0, 0.0, 0.5) : asfloat(kept.Load4(0));
        float unit_of_light = asfloat(exposure.Load(0));
        bool sound = finite(unit_of_light) && unit_of_light > 0.0 && finite(dot(sum, 1.0));
        float3 mean = sound && sum.w > 0.0 ? min(sum.rgb / sum.w * unit_of_light, MOST_LIGHT) : was.rgb;
        float sure = saturate(sky.y / max(0.02 * float(first), 1e-6));
        float open = sky.y > 0.0 ? sky.x / sky.y : was.w;
        float4 next = float4(lerp(was.rgb, mean, follows.x), lerp(was.w, open, begins ? sure : sure * follows.y));
        if (finite(dot(next, 1.0)))
            kept.Store4(0, asuint(next));
    }
}

[numthreads(64, 1, 1)]
void answers(uint probe : SV_DispatchThreadID)
{
    uint2 tiles = tiles_of_the_screen();
    if (probe >= in_use(tiles))
        return;
    uint2 head = heads.Load2(12 * probe);
    float far = asfloat(head.y);
    if (!(far > 0.0))
        return;
    float4 all = asfloat(kept.Load4(0));
    float open = lerp(narrowest, 1.0, saturate(all.w));
    float4 near = float4(all.rgb * back_to_the_image(), 1.0) * WEIGHT_OF_ALL + asfloat(kept.Load4(OF_PROBES + 16 * probe));
    int2 tile = int2(float2(head.x & 8191, head.x >> 13 & 8191) / side_of(tiles));
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 at = tile + int2(x, y);
            if (any(at < 0) || any(at >= int2(tiles)))
                continue;
            uint other = uint(at.y) * tiles.x + uint(at.x);
            float deep = other == probe || other >= most ? 0.0 : asfloat(heads.Load(12 * other + 4));
            if (deep > 0.0)
                near += asfloat(kept.Load4(OF_PROBES + 16 * other)) / (1.0 + 8.0 * abs(deep - far) / far);
        }
    }
    float3 back = max(near.rgb / near.w * lerp(outside, 1.0, room), least);
    for (uint ray = 0; ray < RAYS; ray++) {
        uint place = 4 * (RAYS * probe + ray);
        uint request = requests.Load(place);
        if (request >> 30 != 0)
            continue;
        float sky = (1.0 - room) * lerp(saturate(5.0 * rises(request) + 0.5) * open, 1.0, day);
        lights.Store(place, packed(lerp(back, unpacked(lights.Load(place)), sky)));
    }
}
