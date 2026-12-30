// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Of : register(b0)
{
    float4 to_title[3];
    float4 to_former[3];
    float4 seen[3];
    float4 gaze[3];
    float share;
};
cbuffer Each : register(b1)
{
    uint2 size;
    uint2 traced;
    uint looks_beside;
};
ByteAddressBuffer eye : register(t6);
RWByteAddressBuffer kept : register(u6);

static const uint LIGHT = 0;
static const uint GLOSS = 1;
static const uint GROUND = 2;
static const uint FACING = 3;
static const uint MIRROR = 4;
static const uint SAID = 5;
static const uint EACH = 6;
static const uint TALLY = 6;
static const uint BESIDE_WHAT_HID = 1;
static const uint BESIDE_WHAT_RIDES = 2;
static const uint HOW_FAR_UNREAD = 32;

static float2 whole;

static const float APART = 0.15;
static const float WELL_APART = 0.6;
static const int SPAN = 4;
static const float FARTHEST_STEP = 64.0;
static const float FLAT = 0.95;
static float apart = APART;
static float least = 0.0;
static const float ALIKE = 0.75;
static const float NOTHING_MET = 1000.0;
static const uint RINGS = 5;
static const int2 AROUND[8] = { int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1), int2(1, 1), int2(-1, -1), int2(1, -1), int2(-1, 1) };

#if defined(SIDE_BY_SIDE)

uint place(uint of, uint2 at)
{
    return 4 * ((of & ~1u) * size.x * size.y + 2 * (at.y * size.x + at.x) + (of & 1));
}

uint2 both(uint first, uint2 at)
{
    return kept.Load2(place(first, at));
}

#else

uint place(uint of, uint2 at)
{
    return 4 * (of * size.x * size.y + at.y * size.x + at.x);
}

uint2 both(uint first, uint2 at)
{
    uint one = kept.Load(place(first, at));
    return uint2(one, kept.Load(place(first + 1, at)));
}

#endif

uint spread_at(uint2 at)
{
    return 4 * (EACH * size.x * size.y + at.y * ((size.x + 1) >> 1) + at.x);
}

uint tally_at(uint n)
{
    uint2 halved = (size + 1) >> 1;
    return 4 * (EACH * size.x * size.y + halved.x * halved.y + n);
}

uint hit_at(uint2 at)
{
    return tally_at(TALLY) + 8 * (at.y * traced.x + at.x);
}

#if defined(SIDE_BY_SIDE)

uint aside_at(uint2 pixel)
{
    uint2 group = pixel >> 3;
    return hit_at(uint2(0, traced.y)) + 4 * (2 * (group.y * ((size.x + 7) >> 3) + group.x) + (pixel.y >> 2 & 1));
}

uint aside_bit(uint2 pixel)
{
    return 1u << (8 * (pixel.y & 3) + (pixel.x & 7));
}

void none_aside(uint2 pixel)
{
    if (all((pixel & uint2(7, 3)) == 0))
        kept.Store(aside_at(pixel), 0);
}

void leaves_aside(uint2 pixel)
{
    kept.InterlockedOr(aside_at(pixel), aside_bit(pixel));
}

bool was_left_aside(uint2 pixel)
{
    return (kept.Load(aside_at(pixel)) & aside_bit(pixel)) != 0;
}

#endif

float3 unpacked(uint light)
{
    return float3(light & 511, light >> 9 & 511, light >> 18 & 511) * asfloat(((light >> 27) + 103) << 23);
}

uint packed(float3 light)
{
    light = clamp(light, 0.0, 65408.0);
    float top = max(max(max(asfloat(0x37800000), light.x), light.y), light.z);
    uint scale = (asuint(top) + 0x07804000) & 0x7f800000;
    uint3 bits = asuint(asfloat(scale) + light);
    return bits.z << 18 | ((scale << 4) + 0x10000000) | bits.y << 9 | (bits.x & 511);
}

float3 facing(uint bits)
{
    float2 at = float2(bits & 4095, bits >> 12 & 4095) / 2047.5 - 1.0;
    float3 n = float3(at, 1.0 - abs(at.x) - abs(at.y));
    float under = saturate(-n.z);
    n.xy += float2(n.x >= 0.0 ? -under : under, n.y >= 0.0 ? -under : under);
    return normalize(n);
}

uint bits_of(float4 texel)
{
    uint4 each = uint4(255.0 * texel + 0.5);
    return each.x | each.y << 8 | each.z << 16 | each.w << 24;
}

bool outside(float2 at)
{
    return any(at < 0.0) || any(at >= whole);
}

struct Way
{
    float2 straight;
    float2 exact;
    float deeper;
};

Way way(float4 at, float4 to[3])
{
    Way of;
    of.deeper = dot(to[2], at);
    of.straight = (float2(dot(to[0], at), dot(to[1], at)) - at.xy * of.deeper) * whole;
    of.exact = of.straight / max(1.0 + of.deeper, 0.1);
    return of;
}

struct There
{
    float2 at;
    float far;
    bool known;
    bool stands;
};

float rides_along(float2 shown, float moved)
{
    return saturate(2.0 - length(shown) / (0.2 * max(moved, 1.0))) * saturate(moved - 1.0);
}

There there(uint2 pixel, float near, float far, float2 shown)
{
    float4 at = float4((float2(pixel) + 0.5) / whole, 1.0, near);
    Way title = way(at, to_title);
    Way former = way(at, to_former);
    float moved = length(former.exact);
    float stands = saturate(2.0 - length(shown - former.exact) / max(0.5, 0.03 * moved));
    float rides = rides_along(shown, moved);
    float2 exact = title.exact - share * former.exact;
    float2 straight = title.straight - share * former.straight;
    There of;
    of.at = float2(pixel) + share * shown + (1.0 - rides) * lerp(straight, exact, stands);
    of.far = far * lerp(max(1.0 + title.deeper, 0.1), 1.0, rides);
    of.known = stands > 0.5 || rides >= 1.0;
    of.stands = stands > 0.5;
    return of;
}

float3 ray_from(uint2 pixel, float4 b, float4 c, float d)
{
    float2 at = (float2(pixel) + 0.5) / whole;
    at = float2(2.0 * at.x - 1.0, 1.0 - 2.0 * at.y);
    return float3(b.x * at.x + b.y * at.y + b.z, b.w * at.x + c.x * at.y + c.y, c.z * at.x + c.w * at.y + d);
}

float2 seen_at(float3 spot)
{
    float4 at = float4(spot, 1.0);
    float deep = dot(seen[2], at);
    float2 on = float2(dot(seen[0], at), dot(seen[1], at)) / (deep > 0.0 ? deep : 1.0);
    return deep > 0.0 ? clamp(on, -1.0, 2.0) * whole - 0.5 : -1e6;
}

float3 gazed(float2 at)
{
    float3 on = float3((at + 0.5) / whole, 1.0);
    return float3(dot(gaze[0].xyz, on), dot(gaze[1].xyz, on), dot(gaze[2].xyz, on));
}

float3 with_the_mirror(float3 rode, float3 went, float3 n, float closer)
{
    float3 apart_by = went - rode;
    float deep = dot(apart_by, n);
    return rode + closer * (apart_by - deep * n) - closer * closer * deep * n;
}

float missed_by(int2 at, float3 from, float far, float3 n)
{
    float3 ray = gazed(at);
    float3 to = from - far * ray;
    float3 bounce = reflect(normalize(ray), n);
    float square = dot(to, to);
    return abs(square - sqrt(square) * dot(bounce, to));
}

struct Side
{
    float3 at;
    float3 n;
    float2 off;
};

#if defined(SIDE_BY_SIDE)

Side side_from(int2 at, uint2 ground, float3 from, float3 across, float3 along)
{
    Side side;
    side.at = abs(f16tof32(ground.x & 0xffff)) * gazed(at);
    side.n = facing(ground.y & 0xffffff);
    float3 off = normalize(normalize(from - side.at) - normalize(side.at)) - side.n;
    side.off = float2(dot(off, across), dot(off, along));
    return side;
}

Side side_of(int2 at, float3 from, float3 across, float3 along)
{
    return side_from(at, both(GROUND, at), from, across, along);
}

Side beside(int2 at, inout int2 by, Side here, Side side, float3 from, float3 across, float3 along)
{
    if (outside(at + by) || dot(side.n, here.n) < 0.7 || distance(side.at, here.at) > 0.1 * length(here.at)) {
        by = -by;
        side = side_of(max(at + by, 0), from, across, along);
    }
    return side;
}

#else

Side side_of(int2 at, float3 from, float3 across, float3 along)
{
    Side side;
    side.at = abs(f16tof32(kept.Load(place(GROUND, at)) & 0xffff)) * gazed(at);
    side.n = facing(kept.Load(place(FACING, at)) & 0xffffff);
    float3 off = normalize(normalize(from - side.at) - normalize(side.at)) - side.n;
    side.off = float2(dot(off, across), dot(off, along));
    return side;
}

Side beside(int2 at, inout int2 by, Side here, float3 from, float3 across, float3 along)
{
    Side side = side_of(at + by, from, across, along);
    if (outside(at + by) || dot(side.n, here.n) < 0.7 || distance(side.at, here.at) > 0.1 * length(here.at)) {
        by = -by;
        side = side_of(max(at + by, 0), from, across, along);
    }
    return side;
}

#endif

float2 where_it_mirrors(float2 cell, float3 from, float3 n)
{
    float3 across = normalize(cross(n, abs(n.y) < 0.9 ? float3(0.0, 1.0, 0.0) : float3(1.0, 0.0, 0.0)));
    float3 along = cross(n, across);
    [loop] for (uint turn = 0; turn < 3; ++turn) {
        int2 at = int2(floor(cell + 0.5));
        if (outside(at))
            break;
        int2 right = int2(SPAN, 0);
        int2 down = int2(0, SPAN);
#if defined(SIDE_BY_SIDE)
        uint2 ground[3] = { both(GROUND, at), both(GROUND, at + right), both(GROUND, at + down) };
        Side here = side_from(at, ground[0], from, across, along);
        Side on_the_right = side_from(at + right, ground[1], from, across, along);
        Side below = side_from(at + down, ground[2], from, across, along);
        float2 x = beside(at, right, here, on_the_right, from, across, along).off - here.off;
        float2 y = beside(at, down, here, below, from, across, along).off - here.off;
#else
        Side here = side_of(at, from, across, along);
        float2 x = beside(at, right, here, from, across, along).off - here.off;
        float2 y = beside(at, down, here, from, across, along).off - here.off;
#endif
        x /= right.x;
        y /= down.y;
        float turns = x.x * y.y - x.y * y.x;
        if (abs(turns) < 1e-12)
            break;
        float2 by = float2(here.off.x * y.y - here.off.y * y.x, x.x * here.off.y - x.y * here.off.x) / turns;
        cell = float2(at) - clamp(by, -FARTHEST_STEP, FARTHEST_STEP);
        if (all(abs(by) < 0.5))
            break;
    }
    return cell;
}

uint2 low_of(float2 cell)
{
    return min(uint2((cell + 0.5) * traced / whole), traced - 1);
}

uint2 first_of(uint2 low)
{
    return (low * uint2(whole) + traced - 1) / traced;
}

struct Hit
{
    float reach;
    float3 went;
};

Hit hit_of(uint2 low)
{
    uint2 word = kept.Load2(hit_at(low));
    Hit hit;
    hit.reach = abs(f16tof32(word.x & 0xffff));
    hit.went = float3(f16tof32(word.x >> 16), f16tof32(word.y & 0xffff), f16tof32(word.y >> 16)) * (share / max(1.0 - share, 0.01));
    return hit;
}

float reach_at(float2 cell, float3 from, float3 n, float far)
{
    uint2 low = low_of(cell + 0.5 * (whole / traced - 1.0));
    uint2 at = first_of(low);
    uint2 ground = both(GROUND, at);
    float kept_far = abs(f16tof32(ground.x & 0xffff));
    float3 kept_n = facing(ground.y & 0xffffff);
    if (kept_far == 0.0 || abs(kept_far - far) > APART * far || dot(kept_n, n) < ALIKE)
        return 0.0;
    Hit hit = hit_of(low);
    if (hit.reach == 0.0 || hit.reach >= NOTHING_MET)
        return hit.reach;
    float3 ray = gazed(at);
    float3 met = kept_far * ray + hit.reach * reflect(normalize(ray), kept_n) + hit.went;
    return max(length(met - from), 0.001);
}
