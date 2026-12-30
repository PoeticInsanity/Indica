// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

static const uint NOWHERE = 0xfffffffc;

static float2 pushes;
static float2 deepens;

void sees()
{
    float4 of = asfloat(eye.Load4(68));
    whole = min(of.xy, float2(size));
    pushes = of.zw;
    deepens = asfloat(eye.Load2(8));
}

float far_of(float near)
{
    return deepens.x / (deepens.y + 1.0 - near);
}

float2 pushed(Texture2D<float2> motion, uint2 grid, uint2 pixel)
{
    uint2 at = min(uint2((float2(pixel) + 0.5) * grid / whole), grid - 1);
    return pushes * motion[at] * whole;
}

struct Four
{
    int2 at[4];
};

Four beside(int2 first)
{
    Four of = { first, first + int2(1, 0), first + int2(0, 1), first + int2(1, 1) };
    return of;
}

Four around(int2 middle, uint turn)
{
    Four of;
    [unroll] for (uint n = 0; n < 4; ++n)
        of.at[n] = middle + (((turn & 1) == 0 ? AROUND[n] : AROUND[n + 4]) << ((turn >> 1) + 1));
    return of;
}

bool goes_on(uint turn, float found)
{
    return turn < 2 * RINGS && ((turn & 1) != 0 || found < 0.01);
}

float4 shares_of(float2 part)
{
    return float4((1.0 - part.x) * (1.0 - part.y), part.x * (1.0 - part.y), (1.0 - part.x) * part.y, part.x * part.y);
}

#if defined(CARRIES)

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

uint4 kept_at(int2 at)
{
    return uint4(both(GROUND, at), both(LIGHT, at));
}

void adds(inout Sum sum, uint4 from, float weight, Ground of)
{
    if (weight <= 0.0)
        return;
    uint note = from.x >> 16;
    float far = abs(f16tof32(from.x & 0xffff));
    bool same = far > least && note >> 6 == of.kind && dot(facing(from.y & 0xffffff), of.n) >= ALIKE;
    weight *= same ? saturate(2.0 - 2.0 * abs(far - of.far) / (apart * of.far)) : 0.0;
    if (weight <= 0.0)
        return;
    sum.light += weight * unpacked(from.z);
    sum.weight += weight;
    float3 gloss = unpacked(from.w);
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

void adds_four(inout Sum sum, Four of_them, float4 shares, Ground of)
{
    uint n;
    uint4 from[4];
    [unroll] for (n = 0; n < 4; ++n)
        from[n] = kept_at(of_them.at[n]);
    [unroll] for (n = 0; n < 4; ++n)
        adds(sum, from[n], outside(of_them.at[n]) ? 0.0 : shares[n], of);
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
#if defined(LOOKS_AROUND)
    if (!was_left_aside(pixel))
        return;
#endif
    float farthest = asfloat(eye.Load(56));
    float near = depth[pixel];
    uint2 grid;
    motion.GetDimensions(grid.x, grid.y);
    if (outside(pixel))
        return;
    if (near == 0.0) {
        light_out[pixel] = 0;
        gloss_out[pixel] = 0;
        depth_out[pixel] = farthest;
        normal_out[pixel] = 0.0;
        return;
    }
    float2 shown = pushed(motion, grid, pixel);
    uint classed = kinds[pixel].y;
    uint marked = marks[pixel].y;
    float4 turned = normal[pixel];
    float far = far_of(near);
    There from = there(pixel, near, far, shown);
    Ground of;
    of.n = facing(bits_of(turned) & 0xffffff);
    of.far = from.far;
    of.kind = (classed & 3) == 1 ? 1 : (classed & 7) == 2 ? 2 : (classed & 64) != 0 || (classed & 7) == 3 ? 3 : 0;

    float2 cell = clamp(from.at, 0.0, whole - 1.0);
    int2 first = int2(cell);
    Sum sum = (Sum)0;
    adds_four(sum, beside(first), shares_of(cell - first), of);
    bool uncovered = sum.weight < 0.01 || any(abs(cell - from.at) > 1.0);
#if defined(SIDE_BY_SIDE) && !defined(LOOKS_AROUND)
    if (sum.weight < 0.01) {
        leaves_aside(pixel);
        return;
    }
#endif
    Sum with = (Sum)0;
    float part = 0.0;
    float2 taken = cell;
    if (the_eye_goes()) {
        Ride ride = beside_what_rides(from);
        if (ride.share > 0.0) {
            Ground rode = of;
            rode.far = ride.far;
            int2 corner = int2(floor(ride.at));
            adds_four(with, beside(corner), shares_of(ride.at - corner), rode);
            part = with.weight < 0.01 ? 0.0 : uncovered ? ride.goes : ride.share;
            uncovered = uncovered && part <= 0.5;
            taken = part > 0.5 ? clamp(ride.at, 0.0, whole - 1.0) : cell;
        }
    }
    bool spreads = ((pixel.x | pixel.y) & 1) == 0;
    uint spread = kept.Load(spreads ? spread_at(min(uint2(0.5 * taken + 0.5), ((size + 1) >> 1) - 1)) : NOWHERE);
#if !defined(SIDE_BY_SIDE) || defined(LOOKS_AROUND)
    int2 nearest = int2(cell + 0.5);
    uint looks = part >= 1.0 ? 0 : looks_for(nearest, from, far);
    [loop] for (uint look = 0; look < looks && sum.weight < 0.01; ++look) {
        apart = look == 0 ? APART : WELL_APART;
        adds(sum, kept_at(nearest), look == 0 || outside(nearest) ? 0.0 : 1.0, of);
        [loop] for (uint turn = 0; goes_on(turn, sum.weight); ++turn)
            adds_four(sum, around(nearest, turn), 1.0, of);
    }
    if (part < 1.0 && sum.weight <= 0.0 && looks_further(from))
        adds_beside(sum, pixel, from.at, cell, of);
    if (part < 1.0 && sum.weight <= 0.0) {
        sum.light = unpacked(kept.Load(place(LIGHT, nearest)));
        sum.note = kept.Load(place(GROUND, nearest)) >> 16;
        sum.weight = 1.0;
    }
#endif
    if (part > 0.0)
        sum = mixed(sum, with, part);
    light_out[pixel] = packed(sum.light / sum.weight);
    gloss_out[pixel] = (marked & 8) != 0 && sum.shines > 0.0 ? packed(sum.gloss / sum.shines) : 0;
    depth_out[pixel] = (marked & 4) != 0 ? -far : far;
    normal_out[pixel] = folded(of.n) / 255.0;
    uint count = uncovered ? 1 : uint(sum.count / sum.weight + 0.5);
    note_out[pixel] = of.kind << 6 | (sum.note & 48) | min(count, 15);
    if (spreads)
        spread_out[pixel >> 1] = spread;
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

static float4 eye_b;
static float4 eye_c;
static float eye_d;

void looks()
{
    eye_b = asfloat(eye.Load4(16));
    eye_c = asfloat(eye.Load4(32));
    eye_d = asfloat(eye.Load(48));
}

Point point_of(uint2 pixel, float near, float4 turned)
{
    Point of;
    of.at = far_of(near) * ray_from(pixel, eye_b, eye_c, eye_d);
    of.n = facing(bits_of(turned) & 0xffffff);
    return of;
}

uint2 ground_at(int2 at)
{
#if defined(SIDE_BY_SIDE)
    return both(GROUND, at);
#else
    return uint2(kept.Load(place(GROUND, at)), kept.Load(place(FACING, at)));
#endif
}

float misses(int2 at, float3 from, uint2 ground)
{
    float miss = missed_by(at, from, abs(f16tof32(ground.x & 0xffff)), facing(ground.y & 0xffffff));
    return outside(at) ? 1e30 : miss;
}

uint4 kept_at(int2 at)
{
#if defined(SIDE_BY_SIDE)
    return uint4(ground_at(at), both(MIRROR, at));
#else
    return uint4(ground_at(at), kept.Load(place(MIRROR, at)), kept.Load(place(SAID, at)));
#endif
}

void adds(inout Shown shown, uint4 from, float weight, Mirror of)
{
    if (weight <= 0.0)
        return;
    float3 colour = unpacked(from.z);
    float far = f16tof32(from.x & 0xffff);
    uint said = from.w;
    bool rough = far < 0.0;
    bool same = any(colour > 0.0) && rough == of.rough && abs(far) > least;
    same = same && (rough ? dot(facing(from.y & 0xffffff), of.n) >= ALIKE : said >> 13 == of.kind);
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

void adds_four(inout Shown shown, Four of_them, float4 shares, Mirror of)
{
    uint n;
    uint4 from[4];
    [unroll] for (n = 0; n < 4; ++n)
        from[n] = kept_at(of_them.at[n]);
    [unroll] for (n = 0; n < 4; ++n)
        adds(shown, from[n], outside(of_them.at[n]) ? 0.0 : shares[n], of);
}

void shown_at(inout Shown shown, float2 cell, Mirror of)
{
    if (outside(int2(floor(cell + 0.5))))
        return;
    int2 first = int2(floor(cell));
    adds_four(shown, beside(first), shares_of(cell - first), of);
}

float bent(uint2 pixel, Point here)
{
    uint n;
    uint2 next[3];
    uint marked[3];
    float near[3];
    float4 turned[3];
    [unroll] for (n = 0; n < 3; ++n) {
        next[n] = min(pixel ^ uint2((n + 1) & 1, (n + 1) >> 1), uint2(whole) - 1);
        marked[n] = marks[next[n]].y;
        near[n] = depth[next[n]];
        turned[n] = normal[next[n]];
    }
    float bend = 0.0;
    bool alone = false;
    [unroll] for (n = 0; n < 3; ++n) {
        alone = alone || marked[n] == 0 || (marked[n] & 4) != 0;
        Point other = point_of(next[n], near[n], turned[n]);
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
#if defined(LOOKS_AROUND)
    if (!was_left_aside(pixel))
        return;
#endif
    sees();
    looks();
    uint marked = marks[pixel].y;
    float near = depth[pixel];
    uint2 grid;
    motion.GetDimensions(grid.x, grid.y);
    if (outside(pixel))
        return;
    if (marked == 0 || near == 0.0) {
        mirror_out[pixel] = 0;
        reaches(pixel, 0.0, 0.0, (Mirror)0);
        return;
    }
    float2 pushed_by = pushed(motion, grid, pixel);
    uint classed = kinds[pixel].y;
    Point here = point_of(pixel, near, normal[pixel]);
    float far = far_of(near);
    There from = there(pixel, near, far, pushed_by);
    Mirror of;
    of.n = here.n;
    of.far = from.far;
    of.kind = classed & 7;
    of.rough = (marked & 4) != 0;

    Shown shown = (Shown)0;
    float2 cell = clamp(from.at, 0.0, whole - 1.0);
    float2 found = cell;
    float3 from_title = here.at + float3(gaze[0].w, gaze[1].w, gaze[2].w);
    if (!of.rough) {
        Hit kept_hit = hit_of(low_of(cell));
        float bend = bent(pixel, here);
        float reach = kept_hit.reach;
        float3 went = kept_hit.went;
        float3 view = normalize(here.at);
        float3 bounce = reflect(view, here.n);
        float3 hit = from_title + reach * bounce - went;
        float closer = 1.0 / (1.0 + 2.0 * bend * reach * abs(dot(view, here.n)));
        float2 behind = seen_at(here.at + closer * reach * view - with_the_mirror(from_title - from.far * gazed(from.at), went, here.n, closer));
        float2 farther = seen_at(here.at * (1.0 + reach / far));
        int2 on[3] = { int2(floor(behind + 0.5)), int2(floor(from.at + 0.5)), int2(floor(farther + 0.5)) };
        uint2 under[3] = { ground_at(on[0]), ground_at(on[1]), ground_at(on[2]) };
        float3 miss = float3(misses(on[0], hit, under[0]), misses(on[1], hit, under[1]), misses(on[2], hit, under[2]));
        if (closer < FLAT) {
            float2 nearer = where_it_mirrors(miss.x <= miss.y ? behind : from.at, hit, here.n);
            int2 at = int2(floor(nearer + 0.5));
            float left = misses(at, hit, ground_at(at));
            behind = left < miss.x ? nearer : behind;
            miss.x = min(left, miss.x);
        }
        [loop] for (uint go = 0; go < 3 && shown.weight < 0.01; ++go) {
            uint best = miss.x <= miss.y ? (miss.x <= miss.z ? 0 : 2) : (miss.y <= miss.z ? 1 : 2);
            float2 at = best == 0 ? behind : best == 1 ? from.at : farther;
            shown_at(shown, at, of);
            found = shown.weight < 0.01 ? cell : at;
            miss = best == uint3(0, 1, 2) ? 2e30 : miss;
        }
    } else
        shown_at(shown, cell, of);
#if !defined(LOOKS_AROUND)
    reaches(pixel, found, from_title, of);
#endif
    bool uncovered = shown.weight < 0.01;
#if defined(SIDE_BY_SIDE) && !defined(LOOKS_AROUND)
    if (uncovered) {
        leaves_aside(pixel);
        return;
    }
#else
    int2 nearest = int2(cell + 0.5);
    uint looks = looks_for(nearest, from, far);
    [loop] for (uint look = 0; look < looks && shown.weight < 0.01; ++look) {
        apart = look == 0 ? APART : WELL_APART;
        adds(shown, kept_at(nearest), look == 0 || outside(nearest) ? 0.0 : 1.0, of);
        [loop] for (uint turn = 0; goes_on(turn, shown.weight); ++turn)
            adds_four(shown, around(nearest, turn), 1.0, of);
    }
    if (shown.weight <= 0.0 && looks_further(from)) {
        Mirrored mirrored = mirrored_beside(pixel, from.at, cell, of.n, of.far, of.kind, of.rough);
        shown.colour = mirrored.colour;
        shown.weight = mirrored.weight;
        shown.said = mirrored.said;
    }
#endif
    mirror_out[pixel] = shown.weight > 0.0 ? packed(shown.colour / shown.weight) : 0;
    if (!of.rough)
        said_out[pixel] = of.kind << 13 | (uncovered ? 1 << 10 | max(shown.said & 127, 51) : shown.said & 0x1fff);
}

#endif
