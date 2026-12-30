// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#if defined(CARRIES)

static const float CLOSE_BY = 1.5;
static const float AS_FAR_AS = 2.5;
static const float LEAST_GONE = 0.15;
static const float GONE_FAR = 0.3;

groupshared float4 ride_at[64];
groupshared float3 ride_goes[64];
groupshared uint some_ride;

float far_of(float near);

struct Ride
{
    float share;
    float goes;
    float far;
    float2 at;
};

float3 gone()
{
    return float3(gaze[0].w, gaze[1].w, gaze[2].w);
}

float goes_far()
{
    return (looks_beside & BESIDE_WHAT_RIDES) != 0 ? saturate((length(gone()) - LEAST_GONE) / (GONE_FAR - LEAST_GONE)) : 0.0;
}

bool the_eye_goes()
{
    return goes_far() > 0.0;
}

float apart_by(uint2 middle, Texture2D<float> depth)
{
    float near = depth[min(middle, uint2(whole) - 1)];
    float across = length(float3(gaze[0].x, gaze[1].x, gaze[2].x)) / whole.x;
    float wide = near > 0.0 ? AS_FAR_AS / (far_of(near) * across) : 0.0;
    return exp2(0.25 * ceil(4.0 * log2(clamp(wide, 3.0, 0.5 * whole.y) / 3.0)));
}

bool serves(uint2 tile)
{
#if defined(LOOKS_AROUND)
    return any(kept.Load2(aside_at(8 * tile)) != 0);
#else
    return true;
#endif
}

void takes_what_rides(uint2 tile, uint n, Texture2D<float> depth, Texture2D<float2> motion)
{
    ride_at[n] = 0.0;
    ride_goes[n] = 0.0;
    if (n == 0)
        some_ride = 0;
    GroupMemoryBarrierWithGroupSync();
    uint2 middle = 8 * tile + 4;
    float by = apart_by(middle, depth);
    float2 cell = floor(middle / by + 0.5) + float2(n & 7, n >> 3) - 3.5;
    cell.x += frac(0.5 * floor(cell.y)) > 0.25 ? 0.25 : -0.25;
    int2 pixel = int2(floor(cell * by));
    float near = !serves(tile) || outside(pixel) ? 0.0 : depth[max(pixel, 0)];
    if (near > 0.0) {
        uint2 grid;
        motion.GetDimensions(grid.x, grid.y);
        uint2 told = min(uint2((float2(pixel) + 0.5) * grid / whole), grid - 1);
        float2 shown = asfloat(eye.Load2(76)) * motion[told] * whole;
        float far = far_of(near);
        float4 at = float4((float2(pixel) + 0.5) / whole, 1.0, near);
        float rides = rides_along(shown, length(way(at, to_former).exact));
        if (rides > 0.0) {
            Way title = way(at, to_title);
            There from = there(pixel, near, far, shown);
            float3 stood = far * max(1.0 + title.deeper, 0.1) * gazed(float2(pixel) + title.exact);
            ride_at[n] = float4(stood, rides);
            ride_goes[n] = from.far * gazed(from.at) - stood;
            InterlockedOr(some_ride, 1);
        }
    }
    GroupMemoryBarrierWithGroupSync();
#if !defined(LOOKS_AROUND)
    if (n == 0 && some_ride != 0)
        kept.InterlockedAdd(tally_at(5), 1);
#endif
}

Ride beside_what_rides(There from)
{
    Ride of = (Ride)0;
    float3 spot = from.far * gazed(from.at);
    float4 goes = 0.0;
    if (some_ride != 0 && from.stands) {
        [loop] for (uint n = 0; n < 64; ++n) {
            float off = distance(spot, ride_at[n].xyz);
            float share = ride_at[n].w * saturate((AS_FAR_AS - off) / (AS_FAR_AS - CLOSE_BY));
            goes += share * float4(ride_goes[n], 1.0);
            of.share = max(of.share, share);
        }
    }
    if (of.share > 0.0) {
        spot += goes.xyz / goes.w - gone();
        of.goes = goes_far();
        of.share *= of.goes;
        of.far = dot(seen[2], float4(spot, 1.0));
        of.at = seen_at(spot);
    }
    return of;
}

Sum mixed(Sum one, Sum other, float part)
{
    Sum of;
    float2 parts = float2(1.0 - part, part);
    float2 lit = parts / max(float2(one.weight, other.weight), 1e-6);
    float2 shines = float2(one.shines > 0.0, other.shines > 0.0) * parts;
    float2 shone = shines / max(float2(one.shines, other.shines), 1e-6);
    of.light = lit.x * one.light + lit.y * other.light;
    of.weight = 1.0;
    of.gloss = shone.x * one.gloss + shone.y * other.gloss;
    of.shines = shines.x + shines.y;
    of.count = lit.x * one.count + lit.y * other.count;
    of.most = 1.0;
    of.note = part > 0.5 ? other.note : one.note;
    return of;
}

#endif
