// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#if defined(KEEPS_SUN) || defined(CARRIES_SUN)
#define SUN 1
#else
#define SUN 0
#endif

Texture2D<float> depth : register(t0);
ByteAddressBuffer counter : register(t7);
#if SUN
typedef uint Said;
#else
typedef float Said;
#endif
RWTexture2D<Said> shown : register(u0);

static const uint COUNT = 1520;
static const uint TIMES = 0x0f00;
static const uint MARKED = 0x2000;
static const uint ALL_BUT_THE_LIGHT = 0xff00;
static const uint IN_THE_SUN = 255;
static const float FARTHEST = 65000.0;
static const float HARDLY = 1e-4;
static const float NOT_CUT_BELOW = 1.0 + 1.0 / 8192.0;

static float2 deepens;

void sees()
{
    whole = min(asfloat(eye.Load2(68)), float2(size));
    deepens = asfloat(eye.Load2(8));
}

float closeness(float near)
{
    return (deepens.y + 1.0 - near) / deepens.x;
}

uint2 cells()
{
    return (size + 1) >> 1;
}

uint kept_at(uint2 cell)
{
    return 4 * (cell.y * cells().x + cell.x);
}

struct Point
{
    uint2 pixel;
    float near;
};

Point point_of(uint2 cell)
{
#if SUN
    bool nearest = ((counter.Load(COUNT) ^ cell.x ^ cell.y) & 1) != 0;
#else
    bool nearest = true;
#endif
    Point seen_there;
    seen_there.pixel = 2 * cell;
    seen_there.near = 0.0;
    if (outside(2 * cell))
        return seen_there;
    [unroll] for (uint n = 0; n < 4; ++n) {
        uint2 pixel = min(2 * cell + uint2(n & 1, n >> 1), size - 1);
        float near = depth[pixel];
        if (near > 0.0 && (seen_there.near == 0.0 || (nearest ? near > seen_there.near : near < seen_there.near))) {
            seen_there.pixel = pixel;
            seen_there.near = near;
        }
    }
    return seen_there;
}

#if SUN

uint word_of(Said said)
{
    return said & 0xffff;
}

float2 kind_of(uint word)
{
    return (word & TIMES) == 0 ? 0.0 : (word & MARKED) != 0 ? float2(0.0, 1.0) : float2(1.0, 0.0);
}

float light_of(uint word)
{
    float light = (word & 255) / 255.0;
    return light * light;
}

Said told(float light, uint word)
{
    return word & ALL_BUT_THE_LIGHT | uint(255.0 * sqrt(light) + 0.5);
}

Said as_it_was(uint word)
{
    return word & 0xffff;
}

static const Said LIT = IN_THE_SUN;
static const Said NOTHING_THERE = 0;

#else

uint word_of(Said said)
{
    return f32tof16(said);
}

float2 kind_of(uint word)
{
    return float2(1.0, 0.0);
}

float light_of(uint word)
{
    return f16tof32(word & 0xffff);
}

Said told(float light, uint word)
{
    return light * NOT_CUT_BELOW;
}

Said as_it_was(uint word)
{
    return light_of(word);
}

static const Said LIT = 1.0;
static const Said NOTHING_THERE = 1.0;

#endif

#if defined(KEEPS_SUN) || defined(KEEPS_LAMPS)

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 cell = id.xy;
    if (any(cell >= cells()))
        return;
    sees();
    float near = point_of(cell).near;
    kept.Store(kept_at(cell), near > 0.0 ? word_of(shown[cell]) | f32tof16(min(1.0 / closeness(near), FARTHEST)) << 16 : 0);
}

#else

float square(float value)
{
    return value * value;
}

struct Sum
{
    float2 light;
    float2 weight;
    float whole;
    float most;
    uint best;
    float off;
    uint closest;
};

uint word_at(int2 cell)
{
    return all(cell >= 0) && all(cell < int2(cells())) ? kept.Load(kept_at(cell)) : 0;
}

void adds(inout Sum sum, uint word, float share, float close, float slope)
{
    float far = f16tof32(word >> 16);
    float off = abs(1.0 / max(far, 1e-3) - close);
    if (far > 0.0 && (sum.closest == 0 || off < sum.off)) {
        sum.off = off;
        sum.closest = word;
    }
    float finely = 1.0 + square(off / (0.002 * close + 0.2 * slope));
    float weight = far > 0.0 ? share * saturate(2.0 - 2.0 * off / (APART * close + 4.0 * slope)) / square(finely) : 0.0;
    float2 of_its_kind = weight * kind_of(word);
    sum.light += of_its_kind * light_of(word);
    sum.weight += of_its_kind;
    sum.whole += weight;
    sum.best = weight > sum.most ? word : sum.best;
    sum.most = max(sum.most, weight);
}

Said shown_by(Sum sum)
{
    float2 kind = kind_of(sum.best);
    float weight = dot(kind, sum.weight);
    return weight > 0.0 ? told(dot(kind, sum.light) / weight, sum.best) : as_it_was(sum.best);
}

float slope_at(uint2 pixel, float near)
{
    int2 last = int2(whole) - 1;
    float2 by;
    [unroll] for (uint n = 0; n < 2; ++n) {
        int2 along = n == 0 ? int2(1, 0) : int2(0, 1);
        float before = depth[clamp(int2(pixel) - along, 0, last)];
        float after = depth[clamp(int2(pixel) + along, 0, last)];
        by[n] = min(abs(before - near), abs(after - near));
    }
    return by.x + by.y;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 cell = id.xy;
    if (any(cell >= cells()))
        return;
    sees();
    if (outside(2 * cell))
        return;
    Point seen_there = point_of(cell);
    if (seen_there.near <= 0.0) {
        shown[cell] = NOTHING_THERE;
        return;
    }
    Way title = way(float4((float2(seen_there.pixel) + 0.5) / whole, 1.0, seen_there.near), to_title);
    float2 at = float2(cell) + 0.5 * title.exact;
    float deeper = max(1.0 + title.deeper, 0.1);
    float close = closeness(seen_there.near) / deeper;
    float slope = slope_at(seen_there.pixel, seen_there.near) / (abs(deepens.x) * deeper);

    int2 first = int2(floor(at));
    float2 part = at - first;
    Sum sum = (Sum)0;
    adds(sum, word_at(first), (1.0 - part.x) * (1.0 - part.y), close, slope);
    adds(sum, word_at(first + int2(1, 0)), part.x * (1.0 - part.y), close, slope);
    adds(sum, word_at(first + int2(0, 1)), (1.0 - part.x) * part.y, close, slope);
    adds(sum, word_at(first + int2(1, 1)), part.x * part.y, close, slope);

    int2 nearest = int2(floor(at + 0.5));
    [loop] for (uint turn = 0; turn < 2 * RINGS && sum.whole < HARDLY; ++turn) {
        [unroll] for (uint n = 0; n < 4; ++n) {
            uint word = word_at(nearest + (AROUND[(turn & 1) * 4 + n] << (turn >> 1)));
            adds(sum, word, 1.0, close, slope);
        }
    }
    if (sum.whole > 0.0)
        shown[cell] = shown_by(sum);
    else if (sum.closest != 0)
        shown[cell] = as_it_was(sum.closest);
    else
        shown[cell] = LIT;
}

#endif
