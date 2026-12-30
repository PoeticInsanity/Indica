// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

static const uint ONLY_HOW_FAR = 4;
static const uint WITHOUT_A_NOTE = 8;
static const uint FROM_THE_EYE = 16;

void sees()
{
    whole = min(asfloat(eye.Load2(68)), float2(size));
}

float far_of(float near)
{
    float2 by = asfloat(eye.Load2(8));
    return by.x / (by.y + 1.0 - near);
}

float2 pushed(Texture2D<float2> motion, uint2 pixel)
{
    uint2 grid;
    motion.GetDimensions(grid.x, grid.y);
    uint2 at = min(uint2((float2(pixel) + 0.5) * grid / whole), grid - 1);
    return asfloat(eye.Load2(76)) * motion[at] * whole;
}

#if defined(KEEPS)

RWTexture2D<uint> light : register(u0);
RWTexture2D<uint> gloss : register(u1);
RWTexture2D<float> depth : register(u2);
RWTexture2D<uint> note : register(u3);
RWTexture2D<uint> spread : register(u5);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 at = id.xy;
    if (any(at >= size))
        return;
#if defined(SIDE_BY_SIDE)
    kept.Store2(place(LIGHT, at), uint2(light[at], gloss[at]));
    none_aside(at);
#else
    kept.Store(place(LIGHT, at), light[at]);
    kept.Store(place(GLOSS, at), gloss[at]);
#endif
    kept.Store(place(GROUND, at), f32tof16(depth[at]) | note[at] << 16);
    if (all(at < (size + 1) >> 1))
        kept.Store(spread_at(at), spread[at]);
    if (all(at == 0))
        kept.InterlockedAdd(tally_at(0), 1);
}

#elif defined(CARRIES)

Texture2D<float> depth : register(t0);
Texture2D<uint2> kinds : register(t1);
Texture2D<float2> motion : register(t2);
Texture2D<float4> normal : register(t3);
Texture2D<uint2> marks : register(t4);
RWTexture2D<uint> light_out : register(u0);
RWTexture2D<uint> gloss_out : register(u1);
RWTexture2D<float> depth_out : register(u2);
RWTexture2D<uint> note_out : register(u3);
RWTexture2D<float2> normal_out : register(u4);
RWTexture2D<uint> spread_out : register(u5);

void adds(inout Sum sum, int2 at, float weight, Ground of)
{
    if (weight <= 0.0 || outside(at))
        return;
    uint ground = kept.Load(place(GROUND, at));
    uint note = ground >> 16;
    float far = abs(f16tof32(ground & 0xffff));
    bool same = far > least && note >> 6 == of.kind && dot(facing(kept.Load(place(FACING, at)) & 0xffffff), of.n) >= ALIKE;
    weight *= same ? saturate(2.0 - 2.0 * abs(far - of.far) / (apart * of.far)) : 0.0;
    if (weight <= 0.0)
        return;
    sum.light += weight * unpacked(kept.Load(place(LIGHT, at)));
    sum.weight += weight;
    float3 gloss = unpacked(kept.Load(place(GLOSS, at)));
    if (any(gloss > 0.0)) {
        sum.gloss += weight * gloss;
        sum.shines += weight;
    }
    sum.count += weight * (note & 15);
    if (weight > sum.most) {
        sum.most = weight;
        sum.note = note;
    }
}

void adds_around(inout Sum sum, float2 cell, Ground of)
{
    int2 first = int2(floor(cell));
    float2 part = cell - first;
    adds(sum, first, (1.0 - part.x) * (1.0 - part.y), of);
    adds(sum, first + int2(1, 0), part.x * (1.0 - part.y), of);
    adds(sum, first + int2(0, 1), (1.0 - part.x) * part.y, of);
    adds(sum, first + int2(1, 1), part.x * part.y, of);
}

uint2 folded(float3 n)
{
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    float under = saturate(-n.z);
    float2 at = n.xy + float2(n.x >= 0.0 ? under : -under, n.y >= 0.0 ? under : -under);
    return uint2(255.0 * saturate(0.5 * at + 0.5) + 0.5);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint3 tile : SV_GroupID, uint own : SV_GroupIndex)
{
    uint2 pixel = id.xy;
    sees();
    if (the_eye_goes())
        takes_what_rides(tile.xy, own, depth, motion);
    if (outside(pixel))
        return;
    float near = depth[pixel];
    if (near == 0.0) {
        light_out[pixel] = 0;
        gloss_out[pixel] = 0;
        depth_out[pixel] = asfloat(eye.Load(56));
        normal_out[pixel] = 0.0;
        return;
    }
    float far = far_of(near);
    There from = there(pixel, near, far, pushed(motion, pixel));
    uint classed = kinds[pixel].y;
    uint marked = marks[pixel].y;
    Ground of;
    of.n = facing(bits_of(normal[pixel]) & 0xffffff);
    of.far = from.far;
    of.kind = (classed & 3) == 1 ? 1 : (classed & 7) == 2 ? 2 : (classed & 64) != 0 || (classed & 7) == 3 ? 3 : 0;

    float2 cell = clamp(from.at, 0.0, whole - 1.0);
    Sum sum = (Sum)0;
    adds_around(sum, cell, of);
    bool uncovered = sum.weight < 0.01 || any(abs(cell - from.at) > 1.0);
    Sum with = (Sum)0;
    float part = 0.0;
    float2 taken = cell;
    if (the_eye_goes()) {
        Ride ride = beside_what_rides(from);
        if (ride.share > 0.0) {
            Ground rode = of;
            rode.far = ride.far;
            adds_around(with, ride.at, rode);
            part = with.weight < 0.01 ? 0.0 : uncovered ? ride.goes : ride.share;
            uncovered = uncovered && part <= 0.5;
            taken = part > 0.5 ? clamp(ride.at, 0.0, whole - 1.0) : cell;
        }
    }
    int2 nearest = int2(cell + 0.5);
    uint looks = part >= 1.0 ? 0 : looks_for(nearest, from, far);
    [loop] for (uint look = 0; look < looks && sum.weight < 0.01; ++look) {
        apart = look == 0 ? APART : WELL_APART;
        adds(sum, nearest, float(look), of);
        [loop] for (uint ring = 0; ring < RINGS && sum.weight < 0.01; ++ring) {
            [loop] for (uint n = 0; n < 8; ++n)
                adds(sum, nearest + (AROUND[n] << (ring + 1)), 1.0, of);
        }
    }
    if (part < 1.0 && sum.weight <= 0.0 && looks_further(from))
        adds_beside(sum, pixel, from.at, cell, of);
    if (part < 1.0 && sum.weight <= 0.0) {
        sum.light = unpacked(kept.Load(place(LIGHT, nearest)));
        sum.note = kept.Load(place(GROUND, nearest)) >> 16;
        sum.weight = 1.0;
    }
    if (part > 0.0)
        sum = mixed(sum, with, part);
    light_out[pixel] = packed(sum.light / sum.weight);
    gloss_out[pixel] = (marked & 8) != 0 && sum.shines > 0.0 ? packed(sum.gloss / sum.shines) : 0;
    depth_out[pixel] = (marked & 4) != 0 ? -far : far;
    normal_out[pixel] = folded(of.n) / 255.0;
    uint count = uncovered ? 1 : uint(sum.count / sum.weight + 0.5);
    note_out[pixel] = of.kind << 6 | (sum.note & 48) | min(count, 15);
    if (((pixel.x | pixel.y) & 1) == 0)
        spread_out[pixel >> 1] = kept.Load(spread_at(min(uint2(0.5 * taken + 0.5), ((size + 1) >> 1) - 1)));
}

#elif defined(NOTES)

Texture2D<float> depth : register(t0);
Texture2D<uint2> kinds : register(t1);
Texture2D<float4> normal : register(t3);
Texture2D<float4> hit : register(t5);

static const float NEAREST = 0.05;
static const float MISSED = 9999.0;

float from_the_surface(float went, float far)
{
    float ray = abs(went);
    if (ray == 0.0 || ray >= MISSED)
        return ray;
    return ray - far >= -max(far * 0.04, 0.08) ? max(ray - far, NEAREST) : 0.0;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 at = id.xy;
    if (any(at >= size))
        return;
    kept.Store(place(FACING, at), bits_of(normal[at]));
    if ((looks_beside & WITHOUT_A_NOTE) != 0)
        kept.Store(place(SAID, at), (kinds[at].y & 7) << 13);
    if (all(at < traced)) {
        float4 told = hit[at];
        if ((looks_beside & FROM_THE_EYE) != 0)
            told.x = from_the_surface(told.x, far_of(depth[at]));
        uint4 half_of = f32tof16(told);
        if ((looks_beside & ONLY_HOW_FAR) != 0)
            half_of.yzw = 0;
        kept.Store2(hit_at(at), uint2(half_of.x | half_of.y << 16, half_of.z | half_of.w << 16));
    }
}

#elif defined(KEEPS_MIRRORS)

RWTexture2D<uint> mirror : register(u0);
RWTexture2D<uint> said : register(u1);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 at = id.xy;
    if (any(at >= size))
        return;
    bool noted = (looks_beside & WITHOUT_A_NOTE) == 0;
#if defined(SIDE_BY_SIDE)
    if (noted)
        kept.Store2(place(MIRROR, at), uint2(mirror[at], said[at]));
    else
        kept.Store(place(MIRROR, at), mirror[at]);
    none_aside(at);
#else
    kept.Store(place(MIRROR, at), mirror[at]);
    if (noted)
        kept.Store(place(SAID, at), said[at]);
#endif
}

#elif defined(MIRRORS)

Texture2D<float> depth : register(t0);
Texture2D<uint2> kinds : register(t1);
Texture2D<float2> motion : register(t2);
Texture2D<float4> normal : register(t3);
Texture2D<uint2> marks : register(t4);
RWTexture2D<uint> mirror_out : register(u0);
RWTexture2D<uint> said_out : register(u1);
RWTexture2D<float> reach_out : register(u2);

struct Point
{
    float3 at;
    float3 n;
    float near;
};

struct Mirror
{
    float3 n;
    float far;
    uint kind;
    bool rough;
};

struct Shown
{
    float3 colour;
    float weight;
    float most;
    uint said;
};

Point point_of(uint2 pixel)
{
    Point of;
    of.near = depth[pixel];
    float4 b = asfloat(eye.Load4(16));
    float4 c = asfloat(eye.Load4(32));
    float d = asfloat(eye.Load(48));
    of.at = far_of(of.near) * ray_from(pixel, b, c, d);
    of.n = facing(bits_of(normal[pixel]) & 0xffffff);
    return of;
}

float misses(float2 cell, float3 from)
{
    int2 at = int2(floor(cell + 0.5));
    float miss = 1e30;
    if (!outside(at)) {
        float far = abs(f16tof32(kept.Load(place(GROUND, at)) & 0xffff));
        miss = missed_by(at, from, far, facing(kept.Load(place(FACING, at)) & 0xffffff));
    }
    return miss;
}

void adds(inout Shown shown, int2 at, float weight, Mirror of)
{
    if (weight <= 0.0 || outside(at))
        return;
    float3 colour = unpacked(kept.Load(place(MIRROR, at)));
    float far = f16tof32(kept.Load(place(GROUND, at)) & 0xffff);
    uint said = kept.Load(place(SAID, at));
    bool rough = far < 0.0;
    bool same = any(colour > 0.0) && rough == of.rough && abs(far) > least;
    same = same && (rough ? dot(facing(kept.Load(place(FACING, at)) & 0xffffff), of.n) >= ALIKE : said >> 13 == of.kind);
    weight *= same ? saturate(2.0 - 2.0 * abs(abs(far) - of.far) / (apart * of.far)) : 0.0;
    if (weight <= 0.0)
        return;
    shown.colour += weight * colour;
    shown.weight += weight;
    if (weight > shown.most) {
        shown.most = weight;
        shown.said = said;
    }
}

void shown_at(inout Shown shown, float2 cell, Mirror of)
{
    if (outside(int2(floor(cell + 0.5))))
        return;
    int2 first = int2(floor(cell));
    float2 part = cell - first;
    adds(shown, first, (1.0 - part.x) * (1.0 - part.y), of);
    adds(shown, first + int2(1, 0), part.x * (1.0 - part.y), of);
    adds(shown, first + int2(0, 1), (1.0 - part.x) * part.y, of);
    adds(shown, first + int2(1, 1), part.x * part.y, of);
}

float bent(uint2 pixel, Point here)
{
    float bend = 0.0;
    bool alone = false;
    for (uint n = 1; n < 4; ++n) {
        uint2 beside = min(pixel ^ uint2(n & 1, n >> 1), uint2(whole) - 1);
        uint marked = marks[beside].y;
        alone = alone || marked == 0 || (marked & 4) != 0;
        Point other = point_of(beside);
        bend += length(other.n - here.n) / max(2e-4, length(other.at - here.at));
    }
    return alone ? 0.0 : bend / 3.0;
}

void reaches(uint2 pixel, float2 cell, float3 from, Mirror of)
{
    if ((looks_beside & HOW_FAR_UNREAD) != 0)
        return;
    uint2 low = pixel * traced / uint2(whole);
    if (all(first_of(low) == pixel))
        reach_out[low] = of.far > 0.0 ? reach_at(cell, from, of.n, of.far) : 0.0;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 pixel = id.xy;
    sees();
    if (outside(pixel))
        return;
    uint marked = marks[pixel].y;
    Point here = point_of(pixel);
    if (marked == 0 || here.near == 0.0) {
        mirror_out[pixel] = 0;
        reaches(pixel, 0.0, 0.0, (Mirror)0);
        return;
    }
    float far = far_of(here.near);
    There from = there(pixel, here.near, far, pushed(motion, pixel));
    Mirror of;
    of.n = here.n;
    of.far = from.far;
    of.kind = kinds[pixel].y & 7;
    of.rough = (marked & 4) != 0;

    Shown shown = (Shown)0;
    float2 cell = clamp(from.at, 0.0, whole - 1.0);
    float2 found = cell;
    float3 from_title = here.at + float3(gaze[0].w, gaze[1].w, gaze[2].w);
    if (!of.rough) {
        Hit kept_hit = hit_of(low_of(cell));
        float reach = kept_hit.reach;
        float3 went = kept_hit.went;
        float3 view = normalize(here.at);
        float3 bounce = reflect(view, here.n);
        float3 hit = from_title + reach * bounce - went;
        float closer = 1.0 / (1.0 + 2.0 * bent(pixel, here) * reach * abs(dot(view, here.n)));
        float2 cells[3] = {
            seen_at(here.at + closer * reach * view - with_the_mirror(from_title - from.far * gazed(from.at), went, here.n, closer)),
            from.at,
            seen_at(here.at * (1.0 + reach / far))
        };
        float miss[3] = { misses(cells[0], hit), misses(cells[1], hit), misses(cells[2], hit) };
        if (closer < FLAT) {
            float2 nearer = where_it_mirrors(miss[0] <= miss[1] ? cells[0] : cells[1], hit, here.n);
            float left = misses(nearer, hit);
            cells[0] = left < miss[0] ? nearer : cells[0];
            miss[0] = min(left, miss[0]);
        }
        [loop] for (uint turn = 0; turn < 3 && shown.weight < 0.01; ++turn) {
            uint best = miss[0] <= miss[1] ? (miss[0] <= miss[2] ? 0 : 2) : (miss[1] <= miss[2] ? 1 : 2);
            shown_at(shown, cells[best], of);
            found = shown.weight < 0.01 ? cell : cells[best];
            miss[best] = 2e30;
        }
    } else
        shown_at(shown, cell, of);
    reaches(pixel, found, from_title, of);
    bool uncovered = shown.weight < 0.01;
    int2 nearest = int2(cell + 0.5);
    uint looks = looks_for(nearest, from, far);
    [loop] for (uint look = 0; look < looks && shown.weight < 0.01; ++look) {
        apart = look == 0 ? APART : WELL_APART;
        adds(shown, nearest, float(look), of);
        [loop] for (uint ring = 0; ring < RINGS && shown.weight < 0.01; ++ring) {
            [loop] for (uint n = 0; n < 8; ++n)
                adds(shown, nearest + (AROUND[n] << (ring + 1)), 1.0, of);
        }
    }
    if (shown.weight <= 0.0 && looks_further(from)) {
        Mirrored mirrored = mirrored_beside(pixel, from.at, cell, of.n, of.far, of.kind, of.rough);
        shown.colour = mirrored.colour;
        shown.weight = mirrored.weight;
        shown.said = mirrored.said;
    }
    mirror_out[pixel] = shown.weight > 0.0 ? packed(shown.colour / shown.weight) : 0;
    if (!of.rough)
        said_out[pixel] = of.kind << 13 | (uncovered ? 1 << 10 | max(shown.said & 127, 51) : shown.said & 0x1fff);
}

#endif
