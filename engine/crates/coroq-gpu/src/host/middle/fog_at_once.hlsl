// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

static const int2 AROUND[8] = { int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1), int2(1, 1), int2(-1, -1), int2(1, -1), int2(-1, 1) };

static float2 points;

struct Sum
{
    float3 veil[2];
    float3 light[2];
    float weight;
    float most;
    float nearer;
    uint heaviest[2];
    bool covered;
};

struct Wanted
{
    float far;
    uint guide;
    uint pair;
    uint pairs;
};

struct Kept
{
    float far;
    uint veil[2];
    uint light[2];
};

struct Four
{
    int2 at[4];
};

struct Read
{
    Kept from[4];
};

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

#if defined(SIDE_BY_SIDE)

Kept open_from(uint4 shown, uint4 rest)
{
    Kept from;
    from.far = asfloat(rest.z);
    from.veil[0] = shown.x;
    from.light[0] = shown.y;
    from.veil[1] = shown.z;
    from.light[1] = shown.w;
    return from;
}

Kept behind_from(uint4 rest)
{
    Kept from;
    from.far = asfloat(rest.w);
    from.veil[0] = rest.x;
    from.light[0] = rest.y;
    from.veil[1] = 0;
    from.light[1] = 0;
    return from;
}

Kept kept_at(int2 at, Wanted of)
{
    uint4 rest = kept.Load4(place(FIRST + 4, at));
    if (of.guide == GLASS)
        return behind_from(rest);
    return open_from(kept.Load4(place(FIRST, at)), rest);
}

#else

Kept kept_at(int2 at, Wanted of)
{
    Kept from;
    from.far = asfloat(kept.Load(place(of.guide, at)));
    [unroll] for (uint n = 0; n < 2; ++n) {
        bool there = n < of.pairs;
        from.veil[n] = there ? kept.Load(place(FIRST + 2 * (of.pair + n), at)) : 0;
        from.light[n] = there ? kept.Load(place(FIRST + 2 * (of.pair + n) + 1, at)) : 0;
    }
    return from;
}

#endif

void takes(inout Sum sum, Kept from, float weight, Wanted of)
{
    bool heaviest = weight > sum.most;
    [unroll] for (uint n = 0; n < 2; ++n) {
        if (n < of.pairs) {
            uint veil = from.veil[n];
            sum.veil[n] += weight * float3(veil & 1023, veil >> 10 & 1023, veil >> 20 & 1023);
            sum.light[n] += weight * unpacked(from.light[n]);
            sum.heaviest[n] = heaviest ? veil >> 30 : sum.heaviest[n];
        }
    }
    sum.weight += weight;
    sum.most = heaviest ? weight : sum.most;
}

void adds(inout Sum sum, Kept from, float weight, Wanted of)
{
    if (weight <= 0.0)
        return;
    weight *= alike(from.far, of.far);
    if (weight > 0.0)
        takes(sum, from, weight, of);
}

Read kept_at_four(Four of_them, Wanted of)
{
    Read read;
    [unroll] for (uint n = 0; n < 4; ++n)
        read.from[n] = kept_at(of_them.at[n], of);
    return read;
}

void adds_four(inout Sum sum, Read read, Four of_them, float4 shares, Wanted of)
{
    [unroll] for (uint n = 0; n < 4; ++n) {
        int2 at = of_them.at[n];
        adds(sum, read.from[n], any(at < 0) || any(float2(at) >= points) ? 0.0 : shares[n], of);
    }
}

void reaches(inout Sum sum, int2 nearest, Wanted of)
{
    [loop] for (uint look = 0; look < 2 && sum.weight <= 0.0; ++look) {
        apart = look == 0 ? APART : WELL_APART;
        [loop] for (uint n = 0; n < 8; ++n) {
            int off = first_alike(nearest, AROUND[n], of.guide, of.far, points);
            if (off > 0)
                adds(sum, kept_at(nearest + off * AROUND[n], of), 1.0 / float(off * off * dot(AROUND[n], AROUND[n])), of);
        }
    }
    apart = APART;
}

void takes_the_next(inout Sum sum, float2 cell, float long, Wanted of)
{
    float limit = asfloat(eye.Load(LIMIT));
    int2 nearest = int2(cell + 0.5);
    Next next = { nearest, asfloat(kept.Load(place(of.guide, nearest))) };
    bool shorter = of.guide == FAR && of.far > 0.0 && of.far < min(next.far, limit);
    [loop] for (uint n = 0; n < 8 && shorter; ++n)
        looks_beside(next, nearest, AROUND[n], of.far, points);
    takes(sum, kept_at(next.at, of), 1.0, of);
    if (shorter) {
        goes_only_as_far(sum.veil[0], sum.light[0], (cell + 0.5) / points, long, min(next.far, limit));
        sum.veil[1] = sum.veil[0];
        sum.light[1] = sum.light[0];
    }
}

struct Search
{
    Wanted of;
    float2 cell;
    float nearer;
    float long;
    Four at;
    Read read;
};

Search begun(Lens lens, uint2 pixel, float far, Wanted of)
{
    Search go;
    float2 at = (float2(pixel) + 0.5) / points;
    float3 from = in_the_title_s(lens, at, far, 1.0);
    of.far = of.far > 0.0 ? max(from.z, 1e-3) : 0.0;
    go.of = of;
    go.cell = clamp(from.xy * points - 0.5, 0.0, points - 1.0);
    go.nearer = as_long(lens, at, far);
    go.long = long_ago(lens, at, far);
    int2 first = int2(go.cell);
    Four beside = { first, first + int2(1, 0), first + int2(0, 1), first + int2(1, 1) };
    go.at = beside;
#if defined(SIDE_BY_SIDE) && !defined(LOOKS_AROUND)
    go.read = (Read)0;
#else
    go.read = kept_at_four(beside, of);
#endif
    return go;
}

Sum gathered(Search go)
{
    Sum sum = (Sum)0;
    float2 part = go.cell - int2(go.cell);
    float4 shares = float4((1.0 - part.x) * (1.0 - part.y), part.x * (1.0 - part.y), (1.0 - part.x) * part.y, part.x * part.y);
    adds_four(sum, go.read, go.at, shares, go.of);
    sum.covered = sum.weight >= 0.01;
#if !defined(SIDE_BY_SIDE) || defined(LOOKS_AROUND)
    int2 nearest = int2(go.cell + 0.5);
    [loop] for (uint turn = 0; turn < 2 * RINGS && ((turn & 1) != 0 || sum.weight < 0.01); ++turn) {
        Four around;
        [unroll] for (uint n = 0; n < 4; ++n)
            around.at[n] = nearest + (((turn & 1) == 0 ? AROUND[n] : AROUND[n + 4]) << (turn >> 1));
        adds_four(sum, kept_at_four(around, go.of), around, 1.0, go.of);
    }
    reaches(sum, nearest, go.of);
    if (sum.weight <= 0.0)
        takes_the_next(sum, go.cell, go.long, go.of);
#endif
    sum.nearer = go.nearer;
    return sum;
}

float4 veil_of(Sum sum, uint n)
{
    float3 veil = pow(saturate(sum.veil[n] / (1023.0 * sum.weight)), sum.nearer);
    return float4(floor(1023.0 * veil + 0.5) / 1023.0, sum.covered ? sum.heaviest[n] / 3.0 : 0.0);
}

uint light_of(Sum sum, uint n)
{
    return packed(sum.light[n] * sum.nearer / sum.weight);
}

void writes_the_open(uint2 pixel, Sum sum)
{
    veil_since[pixel] = veil_of(sum, 0);
    light_since[pixel] = light_of(sum, 0);
    veil[pixel] = veil_of(sum, 1);
    light[pixel] = light_of(sum, 1);
}

void writes_to_the_glass(uint2 pixel, Sum sum)
{
    veil_to_glass[pixel] = veil_of(sum, 0);
    light_to_glass[pixel] = light_of(sum, 0);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 pixel = id.xy;
#if defined(LOOKS_AROUND)
    if ((kept.Load(aside_at(pixel)) & aside_bit(pixel)) == 0)
        return;
#endif
    Lens lens = looks();
    float far = far_from[pixel];
    float glass = glass_from[pixel];
    points = cells_of(POINTS, size);
    if (any(float2(pixel) >= points))
        return;
    Wanted of = { far, FAR, 0, 2 };
    Wanted to_glass = { glass, GLASS, 2, 1 };
#if defined(SIDE_BY_SIDE) && !defined(LOOKS_AROUND)
    Search open = begun(lens, pixel, far, of);
    Search behind = begun(lens, pixel, glass > 0.0 ? glass : far, to_glass);
    [unroll] for (uint n = 0; n < 4; ++n) {
        uint4 rest = kept.Load4(place(FIRST + 4, open.at.at[n]));
        open.read.from[n] = open_from(kept.Load4(place(FIRST, open.at.at[n])), rest);
        behind.read.from[n] = behind_from(rest);
    }
    [branch] if (glass > 0.0)
        behind.read = kept_at_four(behind.at, to_glass);
    Sum in_the_open = gathered(open);
    Sum behind_it = gathered(behind);
    if (!in_the_open.covered || !behind_it.covered) {
        kept.InterlockedOr(aside_at(pixel), aside_bit(pixel));
        return;
    }
    writes_the_open(pixel, in_the_open);
    writes_to_the_glass(pixel, behind_it);
#else
    Search open = begun(lens, pixel, far, of);
    Search behind = begun(lens, pixel, glass > 0.0 ? glass : far, to_glass);
    writes_the_open(pixel, gathered(open));
    writes_to_the_glass(pixel, gathered(behind));
#endif
}
