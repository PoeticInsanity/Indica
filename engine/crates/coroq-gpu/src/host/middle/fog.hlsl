// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

#if defined(KEEPS) || defined(CARRIES)

#if defined(KEEPS)

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 at = id.xy;
    if (any(at >= size))
        return;
    if (all(at == 0))
        keeps_the_rest();
#if defined(SIDE_BY_SIDE)
    kept.Store4(place(FIRST, at), uint4(bits_of(veil_since[at]), light_since[at], bits_of(veil[at]), light[at]));
    kept.Store4(place(FIRST + 4, at), uint4(bits_of(veil_to_glass[at]), light_to_glass[at], asuint(far_from[at]), asuint(glass_from[at])));
    if (all((at & uint2(7, 3)) == 0))
        kept.Store(aside_at(at), 0);
#else
    kept.Store(place(FAR, at), asuint(far_from[at]));
    kept.Store(place(GLASS, at), asuint(glass_from[at]));
    kept.Store(place(FIRST, at), bits_of(veil_since[at]));
    kept.Store(place(FIRST + 1, at), light_since[at]);
    kept.Store(place(FIRST + 2, at), bits_of(veil[at]));
    kept.Store(place(FIRST + 3, at), light[at]);
    kept.Store(place(FIRST + 4, at), bits_of(veil_to_glass[at]));
    kept.Store(place(FIRST + 5, at), light_to_glass[at]);
#endif
}

#else

static const int2 AROUND[8] = { int2(1, 0), int2(-1, 0), int2(0, 1), int2(0, -1), int2(1, 1), int2(-1, -1), int2(1, -1), int2(-1, 1) };

static float2 points;

struct Sum
{
    float3 veil[2];
    float3 light[2];
    float weight;
    float most;
    float nearer;
    uint heaviest;
    bool covered;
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

struct Wanted
{
    float far;
    uint guide;
    uint pair;
    uint pairs;
};

void takes(inout Sum sum, int2 at, float weight, Wanted of)
{
    uint pair = of.pair;
    for (uint n = 0; n < of.pairs; ++n) {
        uint veil = kept.Load(place(FIRST + 2 * (pair + n), at));
        sum.veil[n] += weight * float3(veil & 1023, veil >> 10 & 1023, veil >> 20 & 1023);
        sum.light[n] += weight * unpacked(kept.Load(place(FIRST + 2 * (pair + n) + 1, at)));
    }
    sum.weight += weight;
    if (weight > sum.most) {
        sum.most = weight;
        sum.heaviest = at.x | at.y << 16;
    }
}

void adds(inout Sum sum, int2 at, float weight, Wanted of)
{
    if (weight <= 0.0 || any(at < 0) || any(float2(at) >= points_then))
        return;
    float far = asfloat(kept.Load(place(of.guide, at)));
    weight *= alike(far, of.far);
    if (weight > 0.0)
        takes(sum, at, weight, of);
}

void reaches(inout Sum sum, int2 nearest, Wanted of)
{
    [loop] for (uint look = 0; look < 2 && sum.weight <= 0.0; ++look) {
        apart = look == 0 ? APART : WELL_APART;
        [loop] for (uint n = 0; n < 8; ++n) {
            int off = first_alike(nearest, AROUND[n], of.guide, of.far, points_then);
            if (off > 0)
                adds(sum, nearest + off * AROUND[n], 1.0 / float(off * off * dot(AROUND[n], AROUND[n])), of);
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
        looks_beside(next, nearest, AROUND[n], of.far, points_then);
    takes(sum, next.at, 1.0, of);
    if (shorter) {
        goes_only_as_far(sum.veil[0], sum.light[0], (cell + 0.5) / points_then, long, min(next.far, limit));
        sum.veil[1] = sum.veil[0];
        sum.light[1] = sum.light[0];
    }
}

Sum gathered(uint2 pixel, float far, Wanted of)
{
    Sum sum = (Sum)0;
    float2 at = (float2(pixel) + 0.5) / points;
    float3 from = in_the_title_s(looks(), at, far, 1.0);
    of.far = of.far > 0.0 ? max(from.z, 1e-3) : 0.0;
    float2 cell = clamp(from.xy * points_then - 0.5, 0.0, points_then - 1.0);
    int2 first = int2(cell);
    float2 part = cell - first;
    adds(sum, first, (1.0 - part.x) * (1.0 - part.y), of);
    adds(sum, first + int2(1, 0), part.x * (1.0 - part.y), of);
    adds(sum, first + int2(0, 1), (1.0 - part.x) * part.y, of);
    adds(sum, first + int2(1, 1), part.x * part.y, of);
    sum.covered = sum.weight >= 0.01;
    int2 nearest = int2(cell + 0.5);
    [loop] for (uint ring = 0; ring < RINGS && sum.weight < 0.01; ++ring) {
        [loop] for (uint n = 0; n < 8; ++n)
            adds(sum, nearest + (AROUND[n] << ring), 1.0, of);
    }
    reaches(sum, nearest, of);
    if (sum.weight <= 0.0)
        takes_the_next(sum, cell, long_ago(looks(), at, far), of);
    sum.nearer = as_long(looks(), at, far);
    return sum;
}

float4 veil_of(Sum sum, uint n, uint pair)
{
    uint heaviest = kept.Load(place(FIRST + 2 * (pair + n), uint2(sum.heaviest & 0xffff, sum.heaviest >> 16)));
    float3 veil = pow(saturate(sum.veil[n] / (1023.0 * sum.weight)), sum.nearer);
    return float4(floor(1023.0 * veil + 0.5) / 1023.0, sum.covered ? (heaviest >> 30) / 3.0 : 0.0);
}

uint light_of(Sum sum, uint n)
{
    return packed(brighter * sum.light[n] * sum.nearer / sum.weight);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint2 pixel = id.xy;
    points = cells_of(POINTS, size);
    if (any(float2(pixel) >= points))
        return;
    goes_back(points);
    float far = far_from[pixel];
    Wanted of = { far, FAR, 0, 2 };
    Sum sum = gathered(pixel, far, of);
    veil_since[pixel] = veil_of(sum, 0, 0);
    light_since[pixel] = light_of(sum, 0);
    veil[pixel] = veil_of(sum, 1, 0);
    light[pixel] = light_of(sum, 1);
    float glass = glass_from[pixel];
    Wanted to_glass = { glass, GLASS, 2, 1 };
    sum = gathered(pixel, glass > 0.0 ? glass : far, to_glass);
    veil_to_glass[pixel] = veil_of(sum, 0, 2);
    light_to_glass[pixel] = light_of(sum, 0);
}

#endif

#else

static uint3 whole;

uint place(uint3 at)
{
#if defined(SIDE_BY_SIDE)
    return 8 * ((at.z * whole.y + at.y) * whole.x + at.x);
#else
    return 4 * ((at.z * whole.y + at.y) * whole.x + at.x);
#endif
}

bool filled(uint3 at)
{
    return kept.Load(place(at)) >> 30 != 0;
}

struct Slices
{
    float2 cells;
    float farthest;
    float2 into;
};

Slices sliced()
{
    Slices of;
    of.cells = cells_of(CELLS, whole.xy);
    of.farthest = asfloat(grid.Load(FARTHEST));
    of.into = asfloat(grid.Load2(SLICE_OF_A_DISTANCE));
    return of;
}

uint after_the_cells()
{
    return 8 * whole.x * whole.y * whole.z;
}

#if defined(RESTS)

void keeps_the_rest()
{
    uint at = after_the_cells();
    Slices of = sliced();
    keeps_the_looks(at);
    kept.Store2(at + MORE, asuint(of.cells));
    kept.Store3(at + MORE + 8, asuint(float3(of.farthest, of.into)));
}

Slices goes_back(Slices now)
{
    uint at = after_the_cells();
    float3 distances = asfloat(kept.Load3(at + MORE + 8));
    looks_back(at, 0.0);
    now.cells = clamp(asfloat(kept.Load2(at + MORE)), 1.0, float2(whole.xy));
    now.farthest = distances.x;
    now.into = distances.yz;
    return now;
}

#else

void keeps_the_rest()
{
#if defined(KEEPS_VEIL)
    kept.Store(after_the_cells(), grid.Load(FARTHEST));
#endif
}

Slices goes_back(Slices now)
{
    return now;
}

#endif

#if defined(KEEPS_VEIL) || defined(CARRIES_VEIL)

typedef float4 Texel;
RWTexture3D<unorm float4> volume : register(u0);

uint bits_at(uint3 at)
{
    return place(at);
}

uint bits_of(Texel of)
{
    uint4 each = uint4(of * float4(1023.0, 1023.0, 1023.0, 3.0) + 0.5);
    return each.x | each.y << 10 | each.z << 20 | each.w << 30;
}

Texel value_of(uint bits)
{
    return float4(bits & 1023, bits >> 10 & 1023, bits >> 20 & 1023, bits >> 30) / float4(1023.0, 1023.0, 1023.0, 3.0);
}

Texel rounded(Texel of, bool found)
{
    of.a = found;
    return value_of(bits_of(of));
}

#else

typedef float3 Texel;
RWTexture3D<float3> volume : register(u0);

uint bits_at(uint3 at)
{
#if defined(SIDE_BY_SIDE)
    return place(at) + 4;
#else
    return place(uint3(at.xy, at.z + whole.z));
#endif
}

uint bits_of(Texel of)
{
    uint3 each = f32tof16(of);
    return (each.x >> 4 & 0x7ff) | (each.y >> 4 & 0x7ff) << 11 | (each.z >> 5 & 0x3ff) << 22;
}

Texel value_of(uint bits)
{
    return f16tof32(uint3((bits & 0x7ff) << 4, (bits >> 11 & 0x7ff) << 4, bits >> 22 << 5));
}

Texel rounded(Texel of, bool found)
{
    uint3 each = f32tof16(clamp(of, 0.0, 64000.0)) + uint3(8, 8, 16);
    return f16tof32(uint3(each.xy & 0x7ff0, each.z & 0x7fe0));
}

#endif

#if defined(KEEPS_VEIL) || defined(KEEPS_GLOW)

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    volume.GetDimensions(whole.x, whole.y, whole.z);
    if (all(id == 0))
        keeps_the_rest();
    if (all(id < whole))
        kept.Store(bits_at(id), bits_of(volume[id]));
}

#else

#if defined(SIDE_BY_SIDE)

struct Cell
{
    bool filled;
    uint bits;
};

Cell cell_at(uint3 at)
{
    Cell of;
#if defined(CARRIES_GLOW)
    uint2 both = kept.Load2(place(at));
    of.filled = both.x >> 30 != 0;
    of.bits = both.y;
#else
    of.bits = kept.Load(place(at));
    of.filled = of.bits >> 30 != 0;
#endif
    return of;
}

#endif

uint3 last_filled(uint3 at)
{
    uint low = 0;
    uint high = at.z;
    [loop] for (uint turn = 0; turn < 8 && low + 1 < high; ++turn) {
        uint half_way = (low + high) >> 1;
        if (filled(uint3(at.xy, half_way)))
            low = half_way;
        else
            high = half_way;
    }
    return uint3(at.xy, low);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    volume.GetDimensions(whole.x, whole.y, whole.z);
    if (any(id >= whole))
        return;
    Slices now = sliced();
    Slices then = goes_back(now);
    float2 out_of = asfloat(grid.Load2(DISTANCE_OF_A_SLICE));
    float far = now.farthest * out_of.y * (exp2((id.z + 0.5) / whole.z * out_of.x) - 1.0);
    float3 from = in_the_title_s(looks(), (float2(id.xy) + 0.5) / now.cells, far, 0.0);
    float slice = then.into.y * log2(saturate(from.z / then.farthest) * then.into.x + 1.0) * whole.z;
    float3 cell = clamp(float3(from.xy * then.cells, slice) - 0.5, 0.0, float3(then.cells, whole.z) - 1.0);
    uint3 first = uint3(cell);
    float3 part = cell - first;
    Texel sum = 0.0;
    float weight = 0.0;
    [unroll] for (uint n = 0; n < 8; ++n) {
        uint3 on = uint3(n & 1, n >> 1 & 1, n >> 2);
        uint3 at = min(first + on, whole - 1);
        float3 each = on != 0 ? part : 1.0 - part;
#if defined(SIDE_BY_SIDE)
        Cell of = cell_at(at);
        float of_it = of.filled ? each.x * each.y * each.z : 0.0;
        sum += of_it * value_of(of.bits);
#else
        float of_it = filled(at) ? each.x * each.y * each.z : 0.0;
        sum += of_it * value_of(kept.Load(bits_at(at)));
#endif
        weight += of_it;
    }
    if (weight < 0.01) {
        sum = value_of(kept.Load(bits_at(last_filled(uint3(cell + 0.5)))));
        volume[id] = rounded(sum, false);
        return;
    }
    volume[id] = rounded(sum / weight, weight > 0.5);
}

#endif

#endif
