// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#if defined(CARRIES) || defined(MIRRORS)

static const uint ALONG = 8;
static const uint WIDER = 10;
static const float STRIDES = 6.0;
static const float4 BESIDE = float4(-5.0, -1.5, 1.5, 5.0);
static const float FARTHER = 4.0;
static const uint CLOSELY = 24;
static const float FACES = 0.0001;

struct Decor
{
    int2 at[4];
    float4 shares;
};

struct Wanted
{
    float3 n;
    float far;
    float3 spot;
    float least;
    float sky;
    uint2 alike;
    uint shines_as;
};

float kept_far(int2 at)
{
    return abs(f16tof32(kept.Load(place(GROUND, at)) & 0xffff));
}

bool was_hidden(int2 nearest, float far)
{
    float before = kept_far(nearest);
    return before > 0.0 && before < (1.0 - APART) * far;
}

bool looks_further(There from)
{
    return (looks_beside & BESIDE_WHAT_HID) != 0 && from.known;
}

uint looks_for(int2 nearest, There from, float far)
{
    float closest = looks_further(from) ? min(from.far, far) : 0.0;
    least = (1.0 - APART) * closest;
    return was_hidden(nearest, closest) ? 1 : 2;
}

bool was_in_view(float2 at, int2 nearest, Wanted of)
{
    uint2 ground = both(GROUND, nearest);
    bool as_far = abs(abs(f16tof32(ground.x & 0xffff)) - of.far) <= APART * of.far;
    bool alike = (ground.x & of.alike.x) == of.alike.y && dot(facing(ground.y & 0xffffff), of.n) >= ALIKE;
    return as_far && alike && !outside(floor(at + 0.5));
}

float least_beside(int2 nearest, float far)
{
    return was_hidden(nearest, far) ? sqrt(kept_far(nearest) * far) : far / FARTHER;
}

float share_of(int2 at, uint4 ground, Wanted of)
{
    float far = abs(f16tof32(ground.x & 0xffff));
    float3 to = far * gazed(at) - of.spot;
    bool shows = far > 0.0 && far < 0.9 * of.sky && !outside(at);
    bool alike = (ground.x & of.alike.x) == of.alike.y && far <= FARTHER * of.far;
#if defined(MIRRORS)
    shows = shows && any(unpacked(ground.z) > 0.0);
    alike = alike && (of.shines_as == 0 || ground.w >> 13 == of.shines_as);
#endif
    bool faces = dot(facing(ground.y & 0xffffff), of.n) >= ALIKE;
    bool same = alike && faces && abs(dot(to, of.n)) <= 0.015 * of.far + 0.3 * length(to);
    float beyond = (alike ? (faces ? 0.01 : 0.00001) : 0.00000001) / (1.0 + 8.0 * abs(far - of.far) / of.far);
    return !shows ? 0.0 : same ? 1.0 : far >= of.least ? beyond : 0.0;
}

uint4 ground_of(int2 at)
{
    uint4 of = uint4(both(GROUND, at), 0, 0);
#if defined(MIRRORS)
    of.zw = both(MIRROR, at);
#endif
    return of;
}

Decor seen_from(int2 at[4], Wanted of)
{
    uint n;
    Decor here;
    uint4 ground[4];
    here.at = at;
    [unroll] for (n = 0; n < 4; ++n)
        ground[n] = ground_of(at[n]);
    [unroll] for (n = 0; n < 4; ++n)
        here.shares[n] = share_of(at[n], ground[n], of);
    return here;
}

Decor seeks(uint2 pixel, float2 cell, Wanted of)
{
    float2 back = float2(pixel) - cell;
    float went = length(back);
    float2 across = float2(-back.y, back.x) / max(went, 1.0);
    int2 nearest = int2(cell + 0.5);
    Decor best = (Decor)0;
    float most = 0.0;
    [loop] for (uint turn = went < STRIDES ? ALONG : 0; turn < ALONG + WIDER && most < 1.0; ++turn) {
        uint n;
        int2 at[4];
        float2 along = cell + back * ((turn + 1) / STRIDES);
        int ring = int(uint(whole.y) / 36 << ((turn - ALONG) >> 1 & 7));
        [unroll] for (n = 0; n < 4; ++n)
            at[n] = turn < ALONG ? int2(floor(along + BESIDE[n] * across + 0.5)) : nearest + ring * AROUND[4 * (turn & 1) + n];
        Decor here = seen_from(at, of);
        float sum = dot(here.shares, 1.0);
        if (sum > most) {
            most = sum;
            best = here;
        }
    }
    float4 shares = best.shares;
    float top = max(max(shares.x, shares.y), max(shares.z, shares.w));
    int2 like = shares.x == top ? best.at[0] : shares.y == top ? best.at[1] : shares.z == top ? best.at[2] : best.at[3];
    int step = max(int(whole.y) / 480, 1);
    [loop] for (uint by = 1; by <= CLOSELY && most > 0.0 && most < FACES; ++by) {
        int off = step * int(by);
        int2 at[4] = { like + int2(off, 0), like - int2(off, 0), like + int2(0, off), like - int2(0, off) };
        Decor here = seen_from(at, of);
        float sum = dot(here.shares, 1.0);
        if (sum >= FACES) {
            most = sum;
            best = here;
        }
    }
    return best;
}

#endif

#if defined(CARRIES)

struct Sum
{
    float3 light;
    float weight;
    float3 gloss;
    float shines;
    float count;
    float most;
    uint note;
};

struct Ground
{
    float3 n;
    float far;
    uint kind;
};

void adds_beside(inout Sum sum, uint2 pixel, float2 at, float2 cell, Ground of)
{
    Wanted wanted;
    wanted.n = of.n;
    wanted.far = of.far;
    wanted.spot = of.far * gazed(at);
    wanted.sky = asfloat(eye.Load(56));
    wanted.least = least_beside(int2(cell + 0.5), of.far);
    wanted.alike = uint2(3, of.kind) << 22;
    wanted.shines_as = 0;
    if (was_in_view(at, int2(cell + 0.5), wanted))
        return;
    Decor decor = seeks(pixel, cell, wanted);
    [unroll] for (uint n = 0; n < 4; ++n) {
        float weight = decor.shares[n];
        uint note = kept.Load(place(GROUND, decor.at[n])) >> 16;
        float3 gloss = unpacked(kept.Load(place(GLOSS, decor.at[n])));
        sum.light += weight * unpacked(kept.Load(place(LIGHT, decor.at[n])));
        sum.weight += weight;
        sum.gloss += weight * gloss;
        sum.shines += any(gloss > 0.0) ? weight : 0.0;
        sum.count += weight * (note & 15);
        if (weight > sum.most) {
            sum.most = weight;
            sum.note = note;
        }
    }
    kept.InterlockedAdd(tally_at(sum.weight > 0.0 ? 1 : 2), 1);
}

#elif defined(MIRRORS)

struct Mirrored
{
    float3 colour;
    float weight;
    uint said;
};

Mirrored mirrored_beside(uint2 pixel, float2 at, float2 cell, float3 n, float far, uint kind, bool rough)
{
    Wanted wanted;
    wanted.n = n;
    wanted.far = far;
    wanted.spot = far * gazed(at);
    wanted.sky = asfloat(eye.Load(56));
    wanted.least = least_beside(int2(cell + 0.5), far);
    wanted.alike = uint2(1, rough) << 15;
    wanted.shines_as = rough ? 0 : kind;
    Mirrored of = (Mirrored)0;
    if (was_in_view(at, int2(cell + 0.5), wanted))
        return of;
    Decor decor = seeks(pixel, cell, wanted);
    float most = 0.0;
    [unroll] for (uint k = 0; k < 4; ++k) {
        float weight = decor.shares[k];
        of.colour += weight * unpacked(kept.Load(place(MIRROR, decor.at[k])));
        of.weight += weight;
        of.said = weight > most ? kept.Load(place(SAID, decor.at[k])) : of.said;
        most = max(most, weight);
    }
    kept.InterlockedAdd(tally_at(of.weight > 0.0 ? 3 : 4), 1);
    return of;
}

#endif
