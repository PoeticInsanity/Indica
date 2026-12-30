// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#if defined(KEEPS_WATER) || defined(CARRIES_WATER)
#define WATER 1
#define SIDE 16
#else
#define WATER 0
#define SIDE 8
#endif

Texture2D<float2> depth : register(t0);
ByteAddressBuffer tiles : register(t7);
ByteAddressBuffer nearer : register(t8);
ByteAddressBuffer fades : register(t9);
RWTexture2D<uint> shown : register(u0);

static const uint COLOUR = 0;
static const uint BLACK = 1;
static const uint SPLIT = 0x520;
static const uint FADE = 0x750;
static const float FARTHEST = 10000.0;
static const float NO_RAY = -1.0;

static float2 deepens;

void sees()
{
    whole = min(asfloat(eye.Load2(68)), float2(size));
    deepens = asfloat(eye.Load2(8));
}

float far_of(float near)
{
    return deepens.x / (deepens.y + 1.0 - near);
}

uint2 pixel_of(uint group, uint2 local)
{
    uint number = group + traced.x;
#if WATER
    uint tile = tiles.Load(4 * number);
    return 2 * uint2(tile & 0xffff, tile >> 16) + local;
#else
    uint tile = tiles.Load(4 * (number >> 2));
    return uint2(tile & 0xffff, tile >> 16) + 8 * uint2(number & 1, number >> 1 & 1) + local;
#endif
}

float near_of(float2 texel)
{
#if WATER
    return texel.x;
#else
    float4 by = asfloat(nearer.Load4(SPLIT));
    float near = texel.y;
    return by.w == 1.0 ? near : near > by.w ? near * by.y + by.z : near * by.x;
#endif
}

bool is_there(float near, float far)
{
#if WATER
    return near > 0.0 && far > 0.0;
#else
    float4 by = asfloat(fades.Load4(FADE));
    return near > 0.0 && far > 0.0 && saturate(by.x * far + by.y) * by.z + by.w != 0.0;
#endif
}

uint2 cells()
{
    return (size + 1) >> 1;
}

uint away_at(uint2 at)
{
    at >>= 1;
    return 4 * (size.x * size.y + at.y * cells().x + at.x);
}

uint facing_at(uint2 at)
{
    return away_at(at) + 4 * cells().x * cells().y;
}

uint when_at(uint2 at)
{
    at >>= 3;
    return 4 * (size.x * size.y + 2 * cells().x * cells().y + at.y * ((size.x + 7) >> 3) + at.x);
}

#if defined(KEEPS_WATER) || defined(KEEPS_GLASS)

Texture2D<float> reached : register(t1);
Texture2D<uint> rays : register(t2);
Texture2D<float4> normal : register(t3);

float reach_of(uint2 cell)
{
    float reach = reached[cell];
    return (rays[cell] & 0x20000000) != 0 ? NO_RAY : reach >= 0.0 ? min(reach, FARTHEST) : FARTHEST;
}

[numthreads(SIDE, SIDE, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID)
{
    uint2 pixel = pixel_of(group.x, local.xy);
    if (any(pixel >= size))
        return;
    sees();
    if (all((local.xy & 7) == 0))
        kept.Store(when_at(pixel), traced.y);
    uint colour = shown[pixel];
    float near = near_of(depth[pixel]);
    kept.Store(place(COLOUR, pixel), colour == 0 && near > 0.0 ? BLACK : colour);
    if (((pixel.x | pixel.y) & 1) != 0)
        return;
    [unroll] for (uint n = 1; n < 4; ++n)
        near = max(near, near_of(depth[min(pixel + uint2(n & 1, n >> 1), size - 1)]));
    float far = near > 0.0 ? far_of(near) : 0.0;
    kept.Store(away_at(pixel), f32tof16(far) | f32tof16(reach_of(pixel >> 1)) << 16);
#if WATER
    kept.Store(facing_at(pixel), bits_of(normal[pixel]) & 0xffffff);
#endif
}

#else

#if WATER
Texture2D<float4> normal : register(t3);
#else
Texture2D<float2> motion : register(t3);
Texture2D<float> drawn : register(t4);
#endif

static const int2 BESIDE[5] = { int2(0, 0), int2(2, 0), int2(-2, 0), int2(0, 2), int2(0, -2) };

struct Sum
{
    float3 colour;
    float weight;
};

uint2 within(int2 at)
{
    return uint2(clamp(at, 0, int2(size) - 1));
}

float reach_at(float2 at)
{
    uint n;
    float reach[5];
    [unroll] for (n = 0; n < 5; ++n) {
        uint2 on = within(int2(floor(at + 0.5)) + BESIDE[n]);
        uint away = kept.Load(away_at(on));
        reach[n] = kept.Load(when_at(on)) == traced.y && (away & 0xffff) != 0 ? f16tof32(away >> 16) : NO_RAY;
    }
    float first = NO_RAY;
    [unroll] for (n = 0; n < 5; ++n)
        first = first < 0.0 ? reach[n] : first;
    return first;
}

void adds(inout Sum sum, int2 at, float share, float far)
{
    uint2 on = within(at);
    float3 colour = unpacked(kept.Load(place(COLOUR, on)));
    bool now = kept.Load(when_at(on)) == traced.y;
    float weight = now && !outside(at) && any(colour > 0.0) ? share : 0.0;
#if !WATER
    float was = f16tof32(kept.Load(away_at(on)) & 0xffff);
    weight *= saturate(2.0 - 2.0 * abs(was - far) / (APART * far));
#endif
    sum.colour += weight * colour;
    sum.weight += weight;
}

void adds_around(inout Sum sum, float2 at, float far)
{
    int2 first = int2(floor(at));
    float2 part = at - first;
    adds(sum, first, (1.0 - part.x) * (1.0 - part.y), far);
    adds(sum, first + int2(1, 0), part.x * (1.0 - part.y), far);
    adds(sum, first + int2(0, 1), (1.0 - part.x) * part.y, far);
    adds(sum, first + int2(1, 1), part.x * part.y, far);
}

#if WATER

float misses(float2 cell, float3 from)
{
    int2 at = int2(floor(cell + 0.5));
    uint2 on = within(at);
    float far = f16tof32(kept.Load(away_at(on)) & 0xffff);
    float miss = missed_by(at, from, far, facing(kept.Load(facing_at(on))));
    return outside(at) || far == 0.0 || kept.Load(when_at(on)) != traced.y ? 1e30 : miss;
}

#else

float2 moved_by(uint2 pixel, float near, float far)
{
    uint2 grid;
    motion.GetDimensions(grid.x, grid.y);
    uint2 at = min(uint2((float2(pixel) + 0.5) * grid / whole), grid - 1);
    float behind = far_of(drawn[pixel]);
    float2 told = asfloat(eye.Load2(76)) * motion[at] * whole;
    bool its_own = abs(behind - far) < 0.125 * max(behind, 0.001);
    return its_own ? told : way(float4((float2(pixel) + 0.5) / whole, 1.0, near), to_former).exact;
}

#endif

[numthreads(SIDE, SIDE, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID)
{
    uint2 pixel = pixel_of(group.x, local.xy);
    if (any(pixel >= size))
        return;
    sees();
    float near = near_of(depth[pixel]);
    float far = far_of(near);
    if (!is_there(near, far) || outside(pixel)) {
        shown[pixel] = 0;
        return;
    }
    float3 ray = ray_from(pixel, asfloat(eye.Load4(16)), asfloat(eye.Load4(32)), asfloat(eye.Load(48)));
    float3 here = far * ray;
    float3 view = normalize(ray);
    There from;
#if WATER
    from.at = seen_at(here);
    from.far = far;
#else
    from = there(pixel, near, far, moved_by(pixel, near, far));
#endif
    float2 last = whole - 1.0;
    float2 own = clamp(from.at, 0.0, last);
    float reach = reach_at(own);
    float2 mirrored = reach > 0.0 ? seen_at(here + reach * view) : from.at;
#if WATER
    float3 hit = here + reach * reflect(view, facing(bits_of(normal[pixel]) & 0xffffff)) + float3(gaze[0].w, gaze[1].w, gaze[2].w);
    if (reach > 0.0 && misses(from.at, hit) < misses(mirrored, hit))
        mirrored = from.at;
#endif
    Sum sum = (Sum)0;
    adds_around(sum, mirrored, from.far);
    if (sum.weight < 0.01)
        adds_around(sum, own, from.far);
#if !WATER
    if (sum.weight < 0.01)
        adds(sum, pixel, 1.0, far);
#endif
    int2 nearest = int2(floor(own + 0.5));
    [loop] for (uint turn = 0; turn < 2 * RINGS && sum.weight < 0.01; ++turn)
        [unroll] for (uint n = 0; n < 4; ++n)
            adds(sum, nearest + (AROUND[(turn & 1) * 4 + n] << ((turn >> 1) + 1)), 1.0, from.far);
    shown[pixel] = sum.weight > 0.0 ? packed(sum.colour / sum.weight) : 0;
}

#endif
