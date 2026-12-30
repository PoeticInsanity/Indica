// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#define TURN 6.28318548
#define PER_TURN 0.159154937
#define THIRD 0.333333343
#define PER_BYTE 0.00392156886
#define PER_NUDGE 0.001953125
#define MOST 3.40282347e+38
#define EDGE_OF_BINS 1024
#define WORDS_OF_CELL 13
#define MANY 4096

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };
cbuffer SwitchCb : register(b128, space1) { float4 switchCb[4096]; };
cbuffer SunCb : register(b129, space1) { float4 sunCb[4096]; };
cbuffer PassCb : register(b130, space1) { float4 passCb[4096]; };
cbuffer ViewCb : register(b131, space1) { float4 viewCb[4096]; };
ByteAddressBuffer lensBuf : register(t128, space1);
ByteAddressBuffer gridBuf : register(t129, space1);
ByteAddressBuffer cloudBuf : register(t130, space1);
ByteAddressBuffer dayBuf : register(t131, space1);
ByteAddressBuffer lampBuf : register(t0, space4);
Texture2D<uint4> tileTex : register(t1, space4);
Texture2D<float4> depthTex : register(t2, space4);
Buffer<float4> binBuf : register(t3, space4);
Buffer<float4> cellBuf : register(t4, space4);
Texture2D<float4> deepTex : register(t5, space4);
Texture2D<float4> markTex : register(t6, space4);
Texture2D<float4> moreTex : register(t7, space4);
Texture2D<float4> kindTex : register(t8, space4);
Texture2D<float4> cloudTex : register(t9, space4);
Texture2D<float4> nearTex : register(t10, space4);
Texture2D<float4> shadeTex : register(t11, space4);
Texture2D<float4> halfTex : register(t12, space4);
Texture2D<uint4> thinTex : register(t13, space4);
RWTexture2D<float4> amountTex : register(u0, space4);
RWTexture2D<uint> markedTex : register(u1, space4);
RWTexture2D<uint> lampedTex : register(u2, space4);
SamplerState pointSamp : register(s0, space0);
SamplerState softSamp : register(s1, space0);
SamplerComparisonState shadeSamp : register(s2, space0);

struct Place
{
    float3 at;
    float away;
    uint2 pixel;
    uint pick;
};

struct Light
{
    float amount;
    float reach;
    float cloud;
};

groupshared float amounts[64];

float Of(float4 v, uint k)
{
    return k == 0 ? v.x : k == 1 ? v.y : k == 2 ? v.z : v.w;
}

float Folded(float angle)
{
    float turns = angle * PER_TURN;
    return (turns - round(turns)) * TURN;
}

bool Lamped(float4 depths, float2 lens, float cap, float edge, uint2 pixel, uint onGrid)
{
    float4 away = lens.x * rcp(lens.y + 1.0 - depths);
    bool4 near = and(abs(depths) > 0.0, away < edge);
    uint4 slots = min(uint4(1024.0 * saturate(away * rcp(edge))), 1023);
    uint2 a = asuint(binBuf[slots.x].xy);
    uint2 b = asuint(binBuf[slots.y].xy);
    uint2 c = asuint(binBuf[slots.z].xy);
    uint2 d = asuint(binBuf[slots.w].xy);
    uint3 grid = gridBuf.Load3(1296 + onGrid);
    uint2 tile = uint2((float2(pixel) + 0.5) * rcp(float(grid.z)));
    float deep = deepTex.Load(uint3(tile, 0)).y;

    uint4 firsts = select(near, uint4(a.x, b.x, c.x, d.x), 0xffffffff);
    uint4 lasts = select(near, uint4(a.y, b.y, c.y, d.y), 0);
    uint first = min(min(firsts.x, firsts.y), min(firsts.z, firsts.w));
    uint last = max(max(lasts.x, lasts.y), max(lasts.z, lasts.w));
    if (first > last)
        return false;

    float4 nearest = select(near, away, MOST);
    float4 farthest = select(near, away, 0.0);
    float per = rcp(max(min(deep, cap), min(max(deep, cap), edge)));
    float2 span = float2(min(min(nearest.x, nearest.y), min(nearest.z, nearest.w)),
        max(max(max(farthest.x, farthest.y), max(farthest.z, farthest.w)), 0.0));
    uint2 slices = min(uint2(float(grid.y) * saturate(span * per)), grid.y - 1);
    uint row = grid.y * tile.y + grid.y * tile.x * grid.x;
    uint many = 1 - first + last;
    uint2 words = uint2(first, last) >> 5;

    for (uint slice = slices.x, n = 0; slice <= slices.y && n < MANY; ++slice, ++n)
    {
        uint cell = (row + slice) * WORDS_OF_CELL;
        uint head = asuint(cellBuf[cell].x);
        if (head == 0)
            continue;
        for (uint word = words.x, m = 0; word <= words.y && m < MANY; ++word, ++m)
        {
            if ((head >> (word & 31) & 1) == 0)
                continue;
            int start = clamp(int(first - (word << 5)), 0, 31);
            int length = min(int(many), 32 - start);
            uint window = length != 32 ? ((1u << (length & 31)) - 1) << start : 0xffffffff;
            uint bits = asuint(cellBuf[cell + 1 + word].x) & window;
            for (uint k = 0; bits != 0 && k < MANY; ++k)
            {
                uint lamp = firstbitlow(bits) + (word << 5);
                bits &= bits - 1;
                if ((lampBuf.Load(lamp * 512 + 24 + ((ud[1].z >> 28) & 12)) & 0x20000) == 0)
                    return true;
            }
        }
    }
    return false;
}

float Cloud(Place place, uint onCloud)
{
    float3 at = place.at;
    float3 flat = float3(sunCb[33].w + (sunCb[33].z * at.z + (sunCb[33].y * at.y + sunCb[33].x * at.x)),
        sunCb[34].w + (sunCb[34].z * at.z + (sunCb[34].y * at.y + sunCb[34].x * at.x)),
        sunCb[35].w + (sunCb[35].z * at.z + (sunCb[35].y * at.y + sunCb[35].x * at.x)));
    float2 side = abs(flat.xy * 2.0 + -1.0);
    float2 limits = asfloat(cloudBuf.Load2(580 + onCloud));
    float3 map = cloudTex.SampleLevel(softSamp, flat.xy, 1.0).xyz;
    bool outside = or(side.y > 1.0, side.x > 1.0);
    map = outside ? 0.0 : map;
    float fade = outside ? 1.0 : saturate(10.0 * (-0.899999976 + max(side.x, side.y)));
    float shade = saturate(limits.y + exp2(-1.44269502 * min(map.z, max(0.0, flat.z * map.y - map.x))));
    return fade * (limits.x - shade) + shade;
}

Light Sun(Place place, float cloud, uint onGrid, uint onDay)
{
    float3 at = place.at;
    float3 seen = float3(sunCb[2].x * at.z + (sunCb[1].x * at.y + sunCb[0].x * at.x),
        sunCb[2].y * at.z + (sunCb[1].y * at.y + sunCb[0].y * at.x),
        sunCb[2].z * at.z + (sunCb[1].z * at.y + sunCb[0].z * at.x));
    float shake = 5.58823776 * float((gridBuf.Load(1520 + onGrid) + 1) & 63);
    float2 pixel = float2(place.pixel);
    float noise = frac(52.9829178 * frac(0.0671105608 * (shake + pixel.x) + 0.00583714992 * (shake + pixel.y)));
    float spread = sunCb[2].w * noise;
    bool tall = asuint(sunCb[28].y) != 0;

    float3 at4[4];
    float ends[4];
    [unroll] for (uint n = 0; n < 4; ++n)
    {
        at4[n] = seen * sunCb[9 + n].xyz + sunCb[13 + n].xyz;
        float end = max(abs(at4[n].x), abs(at4[n].y));
        ends[n] = tall ? max(5.00000048 * max(0.0, -0.400000006 + abs(-0.5 + at4[n].z)), end) : end;
    }
    float4 radii = sunCb[6];
    float3 rooms = 0.5 - (sunCb[21].z * radii.xyz + spread);
    bool first = and(ends[0] < rooms.x, gridBuf.Load(1324 + onGrid) == 0x3f800000);
    uint ring = first ? 0 : ends[1] < rooms.y ? 1 : ends[2] < rooms.z ? 2 : 3;
    float3 spot = ring == 3 ? at4[3] : ring == 2 ? at4[2] : ring == 1 ? at4[1] : at4[0];
    float radius = Of(radii, ring);
    float steps = Of(sunCb[17], ring);
    float2 uv = float2(0.5 + spot.x, 0.25 * spot.y + 0.25 * (0.5 + float(ring)));
    float up = asfloat(dayBuf.Load(280 + onDay));
    float lean = min(Of(sunCb[18], ring) * (saturate(up + 1.0) * rcp(sunCb[21].x)) + steps, Of(sunCb[19], ring));
    float limit = spot.z - (noise * lean + steps);
    float softness = Of(sunCb[7], ring) * (sunCb[5].y * saturate(1.33333337 * (1.0 - cloud)) + sunCb[5].x);

    float2 turned;
    sincos(Folded(TURN * noise), turned.y, turned.x);
    float2 texel = float2(sunCb[21].z, 0.25 * sunCb[21].w);
    float2 twice = texel + texel;
    float2 x = twice.x * turned;
    float2 y = twice.y * turned;
    float one = shadeTex.SampleCmpLevelZero(shadeSamp, float2(x.y + uv.x, y.x + uv.y), limit);
    float two = shadeTex.SampleCmpLevelZero(shadeSamp, float2(-x.x * 0.5 + uv.x, 0.5 * y.y + uv.y), limit);
    float three = shadeTex.SampleCmpLevelZero(shadeSamp, float2(0.25 * x.y + uv.x, 0.25 * -y.x + uv.y), limit);
    uint2 size;
    shadeTex.GetDimensions(size.x, size.y);

    bool hard = or(2.0 > radius, ring == 3);
    [branch] if (and(asuint(viewCb[18].y) != 0, !hard))
    {
        uint2 whole;
        nearTex.GetDimensions(whole.x, whole.y);
        float2 found = nearTex.SampleLevel(pointSamp, uv + PER_NUDGE / float2(max(whole, 1)), 0.0).xy;
        hard = or(!(2.0 < softness * (limit - found.x)), limit > 0.5 * sunCb[9 + ring].z + found.y);
    }

    float open = THIRD * (one + two + three);
    bool above = 0.0 < up;
    float amount = hard ? open : 0.0;
    [branch] if (and(!hard, !and(9.99999975e-05 > open, above)))
    {
        float2 a = texel * (turned.y * radius);
        float2 b = texel * (turned.x * radius);
        float2 ways[8] =
        {
            float2(0.382683426 * b.x + -0.923879504 * a.x, 0.382683426 * a.y + 0.923879504 * b.y),
            float2(0.382683426 * a.x + -0.923879504 * b.x, -0.382683426 * b.y + -0.923879504 * a.y),
            float2(0.382682979 * a.x + 0.923879743 * b.x, 0.923879743 * a.y + -0.382682979 * b.y),
            float2(-0.923879325 * a.x - 0.382683903 * b.x, 0.923879325 * b.y - 0.382683903 * a.y),
            float2(0.923879385 * a.x + -0.382683843 * b.x, -0.923879385 * b.y + -0.382683843 * a.y),
            float2(0.923879325 * b.x + -0.382683903 * a.x, 0.923879325 * a.y + 0.382683903 * b.y),
            float2(-0.382682949 * a.x - 0.923879743 * b.x, 0.382682949 * b.y + -0.923879743 * a.y),
            float2(0.923879325 * a.x + 0.382683903 * b.x, 0.382683903 * a.y + -0.923879325 * b.y),
        };
        static const float radius8[8] =
        {
            0.0811898857, 0.174692824, 0.28937906, 0.421875, 0.570044875, 0.732377589, 0.90773046, 1.09519994,
        };
        static const uint weights[8] =
        {
            1063991076, 1062422357, 1060498241, 1058275328, 1054614292, 1049167310, 1035794384, 3183671344,
        };
        static const float bands[9] =
        {
            0.0009765625, 0.00659179734, 0.0305175837, 0.0837402418, 0.177978516, 0.324951172, 0.536376953,
            0.823974609, 1.19946289,
        };
        float2 nudge = PER_NUDGE / float2(max(size, 1));
        float slant = -(radius * steps);
        float depths[8];
        [unroll] for (uint k = 0; k < 8; ++k)
            depths[k] = shadeTex.SampleLevel(pointSamp, radius8[k] * ways[k] + uv + nudge, 0.0).x;
        float sum = 0.0;
        float total = 0.0;
        bool hidden[8];
        [unroll] for (uint j = 0; j < 8; ++j)
        {
            hidden[j] = radius8[j] * slant + limit > depths[j];
            float weight = hidden[j] ? asfloat(weights[j]) : 0.0;
            sum = depths[j] * weight + sum;
            total = total + weight;
        }
        float gap = total != 0.0 ? softness * (sum * -rcp(max(9.99999975e-06, total)) + limit) : 0.0;
        float width = max(0.03125, saturate(gap * rcp(radius)));
        float square = width * width;
        float free = above ? 0.0009765625 : 0.0009765625 * open;
        [unroll] for (uint i = 0; i < 8; ++i)
            free = free + (hidden[i] ? 0.0 : saturate(-bands[i] + min(bands[i + 1], square)));
        free = free * rcp(square);
        free = above ? open * free : free;
        amount = free * free;
    }

    Light light;
    light.cloud = cloud;
    light.reach = 1.0;
    light.amount = saturate(amount);
    if (asuint(sunCb[8].z) != 0)
    {
        float end = min(1.0, min(min(ends[0], ends[1]), ends[2]));
        end = int(sunCb[8].w) == 3 ? end : min(end, ends[3]);
        float past = end * 16.6666679 + -7.0;
        float fade = saturate(past);
        light.reach = saturate(past + 1.0);
        light.amount = saturate(amount + fade * fade);
    }
    return light;
}

float Dimmed(Place place, float reach, uint2 cell, uint onGrid)
{
    uint2 moved = gridBuf.Load2(1532 + onGrid) + place.pixel;
    float2 parts = frac(THIRD * float2(moved));
    uint step = gridBuf.Load(1520 + onGrid) + int(mad(9.0, parts.y, 3.0 * parts.x));
    step %= 9;
    float angle = step != 0 ? 3.14159274 * (0.100000001 * float(407331666u >> ((step << 2) + 28 & 28) & 15)) : 2.82743335;
    float2 way;
    sincos(Folded(angle), way.y, way.x);

    float2 pixel = float2(place.pixel);
    uint2 less = uint2(mad(-1.04999995, way, pixel)) >> 1;
    uint2 more = uint2(mad(1.04999995, way, pixel)) >> 1;
    uint2 across = uint2(mad(1.04999995, way.yx, pixel)) >> 1;
    uint3 a = uint3(less.x, more.y, 0);
    uint3 b = uint3(across, 0);
    uint3 c = uint3(more.x, less.y, 0);
    uint3 d = uint3(less, 0);
    float4 depths = float4(halfTex.Load(a).x, halfTex.Load(b).x, halfTex.Load(c).x, halfTex.Load(d).x);
    uint4 thin = uint4(thinTex.Load(a).x, thinTex.Load(b).x, thinTex.Load(c).x, thinTex.Load(d).x);
    uint own = thinTex.Load(uint3((asuint(switchCb[14].y) & 4) != 0 ? place.pixel : cell, 0)).x;

    bool4 alike = 0.075000003 > abs(mad(-abs(place.away), rcp(abs(depths)), 1.0));
    float4 weights = select(alike, 1.0, 0.0);
    float total = weights.x + weights.y + weights.z + weights.w;
    float4 values = PER_BYTE * float4(thin & 255);
    values *= values;
    float summed = mad(values.z, weights.z, mad(values.x, weights.x, values.y * weights.y));
    float mean = mad(values.w, weights.w, summed) * rcp(total);
    float still = PER_BYTE * float(own & 255);
    bool gone = ((thin.x | thin.y | thin.z | thin.w | own) & 0x2000) != 0;
    return saturate(1.0 - reach + (total != 0.0 ? mean : gone ? 0.0 : still * still));
}

float Blurred(float value, uint2 cell)
{
    bool inner = all(and(cell > 0, cell < 7));
    float sum = value;
    float total = 1.0;
    [unroll] for (int x = -2; x <= 2; ++x)
    {
        [unroll] for (int y = -2; y <= 2; ++y)
        {
            if (x == 0 && y == 0)
                continue;
            uint2 at = cell + uint2(x, y);
            bool there = and(max(at.x, at.y) < 8, or(inner, max(abs(x), abs(y)) < 2));
            float other = amounts[(at.x << 3 | at.y) & 63];
            float weight = 1.0 / float(1 + x * x + y * y);
            [flatten] if (and(there, 1.0 >= other))
            {
                sum = mad(weight, other, sum);
                total = total + weight;
            }
        }
    }
    return sum * rcp(total);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint3 inGroup : SV_GroupThreadID)
{
    uint word = ud[1].z;
    uint onLens = (word & 3) << 2;
    uint onGrid = word & 12;
    uint onCloud = (word >> 2) & 12;
    uint onDay = (word >> 4) & 12;
    float4 sizes = passCb[3];
    uint2 full = id.xy << 1;
    uint2 block = uint2(id.x >> 9, id.y >> 8);
    uint bit = 1u << ((id.y >> 6 & 3) << 3 | (id.x >> 6 & 7));
    bool always = passCb[11].z > 0.0;
    bool inside = all(uint2(sizes.xy) > full);
    bool on = and(inside, (tileTex.Load(uint3(block, 0)).x & bit) != 0);

    bool marked = and(always, all(inGroup.xy == 0));
    bool lamped = false;
    bool wet = false;
    float value = MOST;
    float dim = 1.0;
    float cloud = 1.0;
    [branch] if (on)
    {
        float2 uv = sizes.zw * (1.0 + float2(full));
        float4 depths = depthTex.GatherRed(pointSamp, uv);
        wet = any(0.0 < depths);
        [branch] if (wet)
        {
            float4 lens = asfloat(lensBuf.Load4(8 + onLens));
            float4 slant = asfloat(lensBuf.Load4(24 + onLens));
            float3 rise = asfloat(lensBuf.Load3(40 + onLens));
            float cap = asfloat(lensBuf.Load(52 + onLens));
            float4 screen = asfloat(lensBuf.Load4(68 + onLens));
            float edge = f16tof32(asuint(binBuf[EDGE_OF_BINS].x));
            float4 marks = markTex.GatherRed(pointSamp, uv);
            float4 kinds = kindTex.GatherAlpha(pointSamp, uv);
            bool4 noted = 0.0 < marks;
            if (asuint(passCb[17].x) != 0)
                noted = or(noted, 0.0 < moreTex.GatherRed(pointSamp, uv));
            marked = or(marked, and(!always, any(and(noted, 0.0 < depths))));

            Place place;
            place.pick = depths.x != 0.0 ? 0 : depths.y != 0.0 ? 1 : depths.z != 0.0 ? 2 : 3;
            place.pixel = full | uint2(place.pick != 0, 1 - (place.pick >> 1));
            place.away = lens.x * rcp(lens.y + 1.0 - Of(depths, place.pick));
            float2 clip = screen.zw * (0.5 + float2(place.pixel)) * float2(2.0, -2.0) + float2(-1.0, 1.0);
            place.at = place.away * float3(slant.x + (lens.z * clip.x + lens.w * clip.y),
                slant.w + (slant.y * clip.x + slant.z * clip.y), rise.z + (rise.x * clip.x + rise.y * clip.y));

            cloud = Cloud(place, onCloud);
            value = cloud * 0.0;
            [branch] if (asuint(sunCb[3].w) != 0)
            {
                Light light = Sun(place, cloud, onGrid, onDay);
                value = cloud * light.amount;
                uint kind = uint(255.0 * Of(kinds, place.pick));
                [branch] if (and(and(0.0 < value, 0.0 < light.reach),
                    and((kind & 64) == 0, (asuint(switchCb[14].y) & 1) != 0)))
                    dim = Dimmed(place, light.reach, id.xy, onGrid);
            }

            [branch] if ((lampedTex[block] & bit) == 0)
                lamped = Lamped(depths, lens.xy, cap, edge, uint2(screen.xy * uv), onGrid);
        }
    }

    [branch] if (WaveActiveAnyTrue(or(marked, lamped)))
    {
        marked = WaveActiveAnyTrue(marked);
        lamped = WaveActiveAnyTrue(lamped);
        if (WaveIsFirstLane())
        {
            if (marked)
                InterlockedOr(markedTex[block], bit);
            if (lamped)
                InterlockedOr(lampedTex[block], bit);
        }
    }

    amounts[inGroup.x << 3 | inGroup.y] = value;
    GroupMemoryBarrierWithGroupSync();

    [branch] if (wet)
    {
        if (1.0 >= value)
            value = Blurred(value, inGroup.xy);
        amountTex[id.xy] = float4(saturate(value * dim), saturate(cloud), 0.0, 0.0);
    }
    else
        amountTex[id.xy] = float4(1.0, 1.0, 0.0, 0.0);
}
