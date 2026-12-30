// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#if defined(RESTS)

static float4 seen[3];
static float4 gaze[3];

#else

cbuffer Of : register(b0)
{
    float4 to_title[3];
    float4 to_former[3];
    float4 seen[3];
    float4 gaze[3];
    float share;
};

#endif

cbuffer Each : register(b1)
{
    uint2 size;
#if defined(CARRIES)
    uint2 wide;
    uint deep;
#endif
};
ByteAddressBuffer eye : register(t2);
ByteAddressBuffer grid : register(t3);
RWByteAddressBuffer kept : register(u6);

static const uint CELLS = 0x1d0;
static const uint SLICE_OF_A_DISTANCE = 0x258;
static const uint DISTANCE_OF_A_SLICE = 0x404;
static const uint FARTHEST = 0x4b4;

struct Lens
{
    float4 b;
    float4 c;
    float d;
};

Lens looks()
{
    Lens of;
    of.b = asfloat(eye.Load4(16));
    of.c = asfloat(eye.Load4(32));
    of.d = asfloat(eye.Load(48));
    return of;
}

float3 ray_through(Lens of, float2 at)
{
    at = float2(2.0 * at.x - 1.0, 1.0 - 2.0 * at.y);
    float4 b = of.b;
    float4 c = of.c;
    return float3(b.x * at.x + b.y * at.y + b.z, b.w * at.x + c.x * at.y + c.y, c.z * at.x + c.w * at.y + of.d);
}

float3 in_the_title_s(Lens of, float2 at, float far, float moved)
{
    float4 spot = float4(far * ray_through(of, at), moved);
    float deep = dot(seen[2], spot);
    float2 on = float2(dot(seen[0], spot), dot(seen[1], spot)) / max(deep, 1e-3);
    return float3(deep > 1e-3 ? clamp(on, -1.0, 2.0) : at, deep);
}

float2 cells_of(uint at, float2 most)
{
    float2 cells = asfloat(grid.Load2(at));
    return all(cells >= 1.0) && all(cells <= most) ? cells : most;
}

#if defined(RESTS)

static const uint LOOKS = 0;
static const uint MORE = 36;

void keeps_the_looks(uint at)
{
    Lens of = looks();
    kept.Store4(at + LOOKS, asuint(of.b));
    kept.Store4(at + LOOKS + 16, asuint(of.c));
    kept.Store(at + LOOKS + 32, asuint(of.d));
}

void looks_back(uint at, float3 moved)
{
    float4 b = asfloat(kept.Load4(at + LOOKS));
    float4 c = asfloat(kept.Load4(at + LOOKS + 16));
    float d = asfloat(kept.Load(at + LOOKS + 32));
    float3 across = float3(b.x, b.w, c.z);
    float3 up = float3(b.y, c.x, c.w);
    float3 ahead = float3(b.z, c.y, d);
    float3 row = cross(up, ahead);
    float one = dot(across, row);
    float per = 1.0 / (abs(one) > 1e-12 ? one : 1e-12);
    float3 x = per * row;
    float3 y = per * cross(ahead, across);
    float3 z = per * cross(across, up);
    float3 rows[3] = { 0.5 * (x + z), 0.5 * (z - y), z };
    [unroll] for (uint n = 0; n < 3; ++n) {
        seen[n] = float4(rows[n], dot(rows[n], moved));
        gaze[n] = float4(2.0 * across[n], -2.0 * up[n], ahead[n] - across[n] + up[n], moved[n]);
    }
}

#endif

#if defined(KEEPS) || defined(CARRIES)

static const uint POINTS = 0x1b8;

#if defined(SIDE_BY_SIDE)

static const uint FIRST = 0;
static const uint FAR = 6;
static const uint GLASS = 7;

uint place(uint of, uint2 at)
{
    return 4 * ((of & ~3u) * size.x * size.y + 4 * (at.y * size.x + at.x) + (of & 3));
}

uint aside_at(uint2 pixel)
{
    uint2 group = pixel >> 3;
    return 32 * size.x * size.y + 4 * (2 * (group.y * ((size.x + 7) >> 3) + group.x) + (pixel.y >> 2 & 1));
}

uint aside_bit(uint2 pixel)
{
    return 1u << (8 * (pixel.y & 3) + (pixel.x & 7));
}

#else

static const uint FAR = 0;
static const uint GLASS = 1;
static const uint FIRST = 2;

uint place(uint of, uint2 at)
{
    return 4 * (of * size.x * size.y + at.y * size.x + at.x);
}

#endif

float as_long(Lens of, float2 at, float far)
{
    float3 spot = far * ray_through(of, at);
    float3 moved = float3(gaze[0].w, gaze[1].w, gaze[2].w);
    return length(spot) / max(length(spot + moved), 1e-3);
}

float long_ago(Lens of, float2 at, float far)
{
    float3 spot = far * ray_through(of, at);
    float3 moved = float3(gaze[0].w, gaze[1].w, gaze[2].w);
    return max(length(spot + moved), 1e-3);
}

float as_far_on(float2 on, float long)
{
    float3 way = float3(on, 1.0);
    return long / length(float3(dot(gaze[0].xyz, way), dot(gaze[1].xyz, way), dot(gaze[2].xyz, way)));
}

uint bits_of(float4 veil)
{
    uint4 each = uint4(veil * float4(1023.0, 1023.0, 1023.0, 3.0) + 0.5);
    return each.x | each.y << 10 | each.z << 20 | each.w << 30;
}

Texture2D<float> far_from : register(t0);
Texture2D<float> glass_from : register(t1);
RWTexture2D<unorm float4> veil_since : register(u0);
RWTexture2D<uint> light_since : register(u1);
RWTexture2D<unorm float4> veil : register(u2);
RWTexture2D<uint> light : register(u3);
RWTexture2D<unorm float4> veil_to_glass : register(u4);
RWTexture2D<uint> light_to_glass : register(u5);

static float2 points_then;
static float brighter = 1.0;

static const float APART = 0.15;
static const float WELL_APART = 0.6;
static const float SKY = 1e5;
static const uint RINGS = 5;
static const int FARTHEST_OFF = 512;
static const uint LIMIT = 56;
static const float FAINTEST = 0.5 / 1023.0;
static float apart = APART;

float alike(float far, float wanted)
{
    bool same = far >= SKY && wanted >= SKY || far <= 0.0 && wanted <= 0.0;
    return same ? 1.0 : wanted > 0.0 ? saturate(2.0 - 2.0 * abs(far - wanted) / (apart * wanted)) : 0.0;
}

bool is_alike(int2 at, uint guide, float wanted, float2 most)
{
    bool there = all(at >= 0) && all(float2(at) < most);
    return there && alike(asfloat(kept.Load(place(guide, at))), wanted) > 0.0;
}

int first_alike(int2 from, int2 way, uint guide, float wanted, float2 most)
{
    int before = 0;
    int off = 1;
    [loop] while (off <= FARTHEST_OFF && !is_alike(from + off * way, guide, wanted, most)) {
        before = off;
        off *= 2;
    }
    [loop] for (uint turn = 0; turn < 5 && off <= FARTHEST_OFF && before + 1 < off; ++turn) {
        int half_way = (before + off) >> 1;
        if (is_alike(from + half_way * way, guide, wanted, most))
            off = half_way;
        else
            before = half_way;
    }
    return off <= FARTHEST_OFF ? off : 0;
}

struct Next
{
    int2 at;
    float far;
};

float apart_by(float far, float wanted)
{
    return max(far, wanted) / min(far, wanted);
}

void looks_beside(inout Next next, int2 from, int2 way, float wanted, float2 most)
{
    [loop] for (int off = 1; off <= FARTHEST_OFF; off *= 2) {
        int2 at = from + off * way;
        float far = all(at >= 0) && all(float2(at) < most) ? asfloat(kept.Load(place(FAR, at))) : 0.0;
        if (far > 0.0 && apart_by(far, wanted) < apart_by(next.far, wanted)) {
            next.at = at;
            next.far = far;
        }
    }
}

#if defined(CARRIES)

RWByteAddressBuffer kept_of_the_volume : register(u7);

struct Volume
{
    float2 cells;
    float farthest;
    float2 into;
    uint each;
};

Volume as_it_was_kept()
{
    Volume of;
#if defined(RESTS)
    uint at = 8 * wide.x * wide.y * deep + MORE;
    of.cells = clamp(asfloat(kept_of_the_volume.Load2(at)), 1.0, float2(wide));
    of.farthest = asfloat(kept_of_the_volume.Load(at + 8));
    of.into = asfloat(kept_of_the_volume.Load2(at + 12));
#else
    of.cells = cells_of(CELLS, wide);
    of.farthest = asfloat(grid.Load(FARTHEST));
    of.into = asfloat(grid.Load2(SLICE_OF_A_DISTANCE));
#endif
#if defined(SIDE_BY_SIDE)
    of.each = 8;
#else
    of.each = 4;
#endif
    return of;
}

float4 veil_on_the_way(Volume of, float2 on, float far)
{
    uint3 last = uint3(wide, deep) - 1;
    float slice = of.into.y * log2(saturate(far / of.farthest) * of.into.x + 1.0) * deep;
    float3 cell = clamp(float3(on * of.cells, slice) - 0.5, 0.0, float3(of.cells, deep) - 1.0);
    uint3 first = uint3(cell);
    float3 part = cell - first;
    float4 sum = 0.0;
    [unroll] for (uint n = 0; n < 8; ++n) {
        uint3 beside = uint3(n & 1, n >> 1 & 1, n >> 2);
        uint3 at = min(first + beside, last);
        float3 share = beside != 0 ? part : 1.0 - part;
        uint bits = kept_of_the_volume.Load(of.each * ((at.z * wide.y + at.y) * wide.x + at.x));
        if (bits >> 30 != 0)
            sum += share.x * share.y * share.z * float4(bits & 1023, bits >> 10 & 1023, bits >> 20 & 1023, 1023.0);
    }
    return sum.w > 0.01 ? float4(sum.xyz / sum.w, 1.0) : 0.0;
}

float3 left_as_far(float3 whole, float2 on, float far, float reach)
{
    float3 by_the_whole = pow(whole, far / reach);
    if (deep == 0)
        return by_the_whole;
    Volume of = as_it_was_kept();
    float end = min(far, of.farthest);
    float4 seen_there = veil_on_the_way(of, on, end);
    if (seen_there.w <= 0.0)
        return by_the_whole;
    float3 there = max(seen_there.xyz, FAINTEST);
    float3 goes_on = pow(there, far / end);
    return far > end && reach > far ? min(goes_on, there * pow(whole / there, (far - end) / (reach - end))) : goes_on;
}

void goes_only_as_far(inout float3 veil, inout float3 light, float2 on, float long, float reach)
{
    float far = as_far_on(on, long);
    float3 whole = max(veil / 1023.0, FAINTEST);
    float3 left = left_as_far(whole, on, far, reach);
    light *= whole < 0.999 ? (1.0 - left) / max(1.0 - whole, 0.001) : far / reach;
    veil = 1023.0 * left;
}

#endif

#if defined(RESTS)

ByteAddressBuffer scales : register(t4);
ByteAddressBuffer view : register(t5);

static const uint BRIGHTENED_BY = 4;
static const uint AWAY_FROM_IT = 0xc0;

uint after_the_points()
{
    return 32 * size.x * size.y;
}

void keeps_the_rest()
{
    uint at = after_the_points();
    keeps_the_looks(at);
    kept.Store2(at + MORE, asuint(cells_of(POINTS, size)));
    kept.Store(at + MORE + 8, scales.Load(BRIGHTENED_BY));
    kept.Store3(at + MORE + 12, view.Load3(AWAY_FROM_IT));
}

void goes_back(float2 points)
{
    uint at = after_the_points();
    looks_back(at, asfloat(kept.Load3(at + MORE + 12)) - asfloat(view.Load3(AWAY_FROM_IT)));
    points_then = clamp(asfloat(kept.Load2(at + MORE)), 1.0, float2(size));
    float then = asfloat(kept.Load(at + MORE + 8));
    float now = asfloat(scales.Load(BRIGHTENED_BY));
    brighter = then > 0.0 && now > 0.0 ? clamp(now / then, 0.25, 4.0) : 1.0;
}

#else

void keeps_the_rest()
{
}

void goes_back(float2 points)
{
    points_then = points;
}

#endif

#endif
