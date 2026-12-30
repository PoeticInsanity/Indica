// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Indica integration: selective port of Candy v1.5.1 frame-generation detail (source stand
// be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936).
// Candy is the upstream project; adapted into Indica with attribution preserved.

cbuffer Constants : register(b0)
{
    uint2 size;    // of the pictures
    uint2 render;  // of the motion vectors and the depth
    float2 scale;  // a vector times this: pixels of the render size, from the frame to the one before it
    float back;    // how far the generated picture lies behind the frame, 1 being the frame before
    uint flags;
};

static const uint INVERTED = 1u;
static const uint PQ = 2u;
static const uint SDR8 = 4u;
static const uint TILE = 16u;

SamplerState smooth : register(s0);

#if defined(SMALL)

Texture2D<float4> picture : register(t0);
RWTexture2D<float4> small_out : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    float2 texel = 1.0 / float2(size);
    float2 at = (float2(id.xy) * 4.0 + 2.0) * texel;
    small_out[id.xy] = 0.25 * (picture.SampleLevel(smooth, at + float2(-1.0, -1.0) * texel, 0) + picture.SampleLevel(smooth, at + float2(1.0, -1.0) * texel, 0)
        + picture.SampleLevel(smooth, at + float2(-1.0, 1.0) * texel, 0) + picture.SampleLevel(smooth, at + float2(1.0, 1.0) * texel, 0));
}

#else

Texture2D<float4> frame : register(t0);
Texture2D<float2> vectors : register(t1);
Texture2D<float> depth : register(t2);
Texture2D<float4> small_frame : register(t3);
Texture2D<float4> small_made : register(t4);
Texture2D<float4> nearest : register(t5);
#if defined(NEAREST)
RWTexture2D<float4> nearest_out : register(u0);
#else
RWTexture2D<float4> made : register(u0);
#endif

float2 moved(int2 at)
{
    return vectors[clamp(at, 0, int2(render) - 1)] * scale;
}

float2 motion(float2 at)
{
    float2 from = floor(at - 0.5);
    float2 part = at - 0.5 - from;
    int2 b = int2(from);
    return lerp(lerp(moved(b), moved(b + int2(1, 0)), part.x), lerp(moved(b + int2(0, 1)), moved(b + int2(1, 1)), part.x), part.y);
}

// Even along a plane on the screen, whatever its slope.
float nearness(int2 at)
{
    float d = depth[clamp(at, 0, int2(render) - 1)];
    return (flags & INVERTED) != 0u ? d : 1.0 - d;
}

#if defined(NEAREST)

// What is nearest in each tile: its motion and its nearness.
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    int2 first = int2(id.xy * TILE);
    if (any(first >= int2(render)))
        return;
    float most = -1.0;
    int2 at = first;
    [loop] for (uint n = 0u; n < TILE * TILE; ++n)
    {
        int2 here = first + int2(n % TILE, n / TILE);
        float z = nearness(here);
        if (z > most)
        {
            most = z;
            at = here;
        }
    }
    nearest_out[id.xy] = float4(moved(at), most, 0.0);
}

#else

// Catmull-Rom in nine reads: a plain bilinear one would soften what is to be given back.
float3 sharp(float2 at)
{
    float2 texel = 1.0 / float2(size);
    float2 middle = floor(at - 0.5) + 0.5;
    float2 f = at - middle;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 at0 = (middle - 1.0) * texel;
    float2 at12 = (middle + w2 / w12) * texel;
    float2 at3 = (middle + 2.0) * texel;
    float3 sum = 0.0;
    sum += frame.SampleLevel(smooth, float2(at0.x, at0.y), 0).rgb * (w0.x * w0.y);
    sum += frame.SampleLevel(smooth, float2(at12.x, at0.y), 0).rgb * (w12.x * w0.y);
    sum += frame.SampleLevel(smooth, float2(at3.x, at0.y), 0).rgb * (w3.x * w0.y);
    sum += frame.SampleLevel(smooth, float2(at0.x, at12.y), 0).rgb * (w0.x * w12.y);
    sum += frame.SampleLevel(smooth, float2(at12.x, at12.y), 0).rgb * (w12.x * w12.y);
    sum += frame.SampleLevel(smooth, float2(at3.x, at12.y), 0).rgb * (w3.x * w12.y);
    sum += frame.SampleLevel(smooth, float2(at0.x, at3.y), 0).rgb * (w0.x * w3.y);
    sum += frame.SampleLevel(smooth, float2(at12.x, at3.y), 0).rgb * (w12.x * w3.y);
    sum += frame.SampleLevel(smooth, float2(at3.x, at3.y), 0).rgb * (w3.x * w3.y);
    return sum;
}

float3 around(Texture2D<float4> of, float2 at)
{
    float2 step = 4.0 / float2(size);
    return 0.25 * (of.SampleLevel(smooth, at + float2(-step.x, -step.y), 0).rgb + of.SampleLevel(smooth, at + float2(step.x, -step.y), 0).rgb
        + of.SampleLevel(smooth, at + float2(-step.x, step.y), 0).rgb + of.SampleLevel(smooth, at + float2(step.x, step.y), 0).rgb);
}

float differs(float3 a, float3 b)
{
    float3 apart = abs(a - b);
    float3 most = max(a, b);
    return max(apart.r, max(apart.g, apart.b)) / (max(most.r, max(most.g, most.b)) + 0.05);
}

struct Place
{
    float trust;  // 0: it stays as generated
    float2 p;     // in the generated picture
    float2 q;     // the same place of the road in the frame
    float2 t;     // its motion there
    float z;      // its nearness there
    float2 slope;
    float3 shift; // from the frame's light to the generated picture's
};

Place place(uint2 at)
{
    Place made_of = (Place)0;
    if (any(at >= size))
        return made_of;
    float2 here = (float2(at) + 0.5) / float2(size);
    float2 p = here * float2(render);
    float2 first = moved(int2(p));
    float2 t = first;
    float2 q = p - back * t;
    [loop] for (uint i = 0u; i < 8u; ++i)
    {
        t = motion(q);
        float2 next = p - back * t;
        float2 by = abs(next - q);
        q = next;
        if (max(by.x, by.y) < 0.05)
            break;
    }
    float2 border = min(q, float2(render) - q);
    t = motion(q);
    float far = length(t);
    // By its bits: the compiler may take a comparison with what is no number as it likes.
    bool4 broken = (asuint(float4(first, t)) & 0x7f800000u) == 0x7f800000u;
    if (any(broken) || min(border.x, border.y) <= 3.0)
        return made_of;
    float trust = 1.0 - smoothstep(0.1, 0.3, length(q + back * t - p));
    trust *= smoothstep(3.0, 19.0, min(border.x, border.y));
    // With no movement there is no smear to repair. Keep the interpolated light
    // instead of repeating a brief SDR glint in every generated picture.
    if ((flags & SDR8) != 0u)
        trust *= smoothstep(0.20, 0.80, length(t * float2(size) / float2(render)));
    // Another thing now stands where this one was.
    trust *= 1.0 - smoothstep(1.0, 2.0, length(first - t) / (1.0 + 0.15 * far));
    // At speed the way between two frames is no line any more, and the grain would land beside its place.
    trust *= 1.0 - smoothstep(0.35, 1.1, 0.5 * (1.0 - back) * length(first - t));
    [branch] if (!(trust > 0.0))
        return made_of;

    // One surface around it: neither its motion nor its nearness has an edge.
    int2 c = int2(q);
    float2 own = moved(c);
    float2 bent = max(abs(moved(c + int2(2, 0)) + moved(c - int2(2, 0)) - 2.0 * own), abs(moved(c + int2(0, 2)) + moved(c - int2(0, 2)) - 2.0 * own));
    trust *= 1.0 - smoothstep(0.3, 0.8, max(bent.x, bent.y));
    float z = nearness(c);
    float4 beside = float4(nearness(c + int2(2, 0)), nearness(c - int2(2, 0)), nearness(c + int2(0, 2)), nearness(c - int2(0, 2)));
    float fold = max(abs(beside.x + beside.y - 2.0 * z), abs(beside.z + beside.w - 2.0 * z));
    trust *= z > 0.0 ? 1.0 - smoothstep(0.01, 0.04, fold / z) : 0.0;
    if (!(trust > 0.0))
        return made_of;

    // Both pictures show the same there, but for the detail: not a shadow, a mirror image or a light that moves by itself.
    float2 there = q / float2(render);
    float3 in_made = around(small_made, here);
    float3 in_frame = around(small_frame, there);
    // PQ spans far more light with the same step.
    float loose = (flags & PQ) != 0u ? 0.35 : 1.0;
    trust *= 1.0 - smoothstep(0.06 * loose, 0.14 * loose, differs(in_made, in_frame));
    [branch] if (!(trust > 0.0))
        return made_of;
    // A thin one is lost in that mean.
    trust *= 1.0 - smoothstep(0.15 * loose, 0.35 * loose, differs(small_made.SampleLevel(smooth, here, 0).rgb, small_frame.SampleLevel(smooth, there, 0).rgb));
    if (!(trust > 0.0))
        return made_of;
    made_of.trust = trust;
    made_of.p = p;
    made_of.q = q;
    made_of.t = t;
    made_of.z = z;
    made_of.slope = 0.25 * (beside.xz - beside.yw);
    made_of.shift = in_made - in_frame;
    return made_of;
}

// What the places of a group have in common, to look through the tiles once for all of them.
static const float PARTS = 16.0;
static const uint ROOM = 96u;
groupshared uint least_near;
groupshared int4 least;    // motion in PARTS of a pixel, tile in the frame
groupshared int4 greatest;
groupshared uint count;
groupshared int2 listed[ROOM];

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID, uint3 group : SV_GroupID, uint n : SV_GroupIndex)
{
    if (n == 0u)
    {
        least_near = 0x7f7fffffu;
        least = 0x7fffffff;
        greatest = int(0x80000001u);
        count = 0u;
    }
    GroupMemoryBarrierWithGroupSync();
    Place here = place(id.xy);
    int2 last = int2((render - 1u) / TILE);
    int2 tile = int2(here.p) / int(TILE);
    int2 other = int2(here.q) / int(TILE);
    if (here.trust > 0.0)
    {
        int4 low = int4(int2(floor(here.t * PARTS)), other);
        int4 high = int4(int2(ceil(here.t * PARTS)), other);
        InterlockedMin(least_near, asuint(here.z));
        InterlockedMin(least.x, low.x);
        InterlockedMin(least.y, low.y);
        InterlockedMin(least.z, low.z);
        InterlockedMin(least.w, low.w);
        InterlockedMax(greatest.x, high.x);
        InterlockedMax(greatest.y, high.y);
        InterlockedMax(greatest.z, high.z);
        InterlockedMax(greatest.w, high.w);
    }
    GroupMemoryBarrierWithGroupSync();

    // It is where it was generated or, when the view turns, where the road here came from.
    int2 made_low = int2((float2(group.xy * 8u) + 0.5) / float2(size) * float2(render)) / int(TILE) - 2;
    int2 made_high = int2((float2(group.xy * 8u) + 7.5) / float2(size) * float2(render)) / int(TILE) + 2;
    int2 made_wide = made_high - made_low + 1;
    int2 from_wide = greatest.zw - least.zw + 5;
    bool some = greatest.z >= least.z;
    uint first_ones = uint(made_wide.x * made_wide.y);
    bool apart_far = some && (any(from_wide > 7) || first_ones + uint(from_wide.x * from_wide.y) > ROOM);
    uint all_ones = some && !apart_far ? first_ones + uint(from_wide.x * from_wide.y) : 0u;
    float2 slowest = float2(least.xy) / PARTS;
    float2 fastest = float2(greatest.xy) / PARTS;
    [loop] for (uint i = n; i < all_ones; i += 64u)
    {
        bool one = i < first_ones;
        uint j = one ? i : i - first_ones;
        uint wide = uint(one ? made_wide.x : from_wide.x);
        int2 at = (one ? made_low : least.zw - 2) + int2(j % wide, j / wide);
        bool again = !one && all(at >= made_low) && all(at <= made_high);
        if (all(at >= 0) && all(at <= last) && !again)
        {
            float3 of = nearest[at].xyz;
            if (of.z > 1.03 * asfloat(least_near) && length(max(abs(of.xy - slowest), abs(of.xy - fastest))) > 1.0)
            {
                uint to;
                InterlockedAdd(count, 1u, to);
                listed[to] = at;
            }
        }
    }
    GroupMemoryBarrierWithGroupSync();

    // Something nearer, which goes its own way, stands here in the generated picture though the frame shows the road there.
    // The road itself is nearer farther down. No return from within the loops: the compiler got it wrong.
    bool covered = false;
    uint looks = here.trust > 0.0 ? (apart_far ? 50u : count) : 0u;
    [loop] for (uint l = 0u; l < looks && !covered; ++l)
    {
        int2 at = apart_far ? (l < 25u ? tile : other) + int2(l % 5u, l % 25u / 5u) - 2 : listed[min(l, ROOM - 1u)];
        if (all(at >= 0) && all(at <= last) && (all(abs(at - tile) <= 2) || all(abs(at - other) <= 2)))
        {
            float3 of = nearest[at].xyz;
            float apart = length(of.xy - here.t);
            if (of.z > 1.03 * here.z && apart > 1.0)
            {
                int2 from = int2(here.p - back * of.xy);
                [loop] for (int k = 0; k < 5; ++k)
                {
                    int2 a = from + int2(k == 1 ? -3 : k == 2 ? 3 : 0, k == 3 ? -3 : k == 4 ? 3 : 0);
                    float road = 1.03 * here.z + max(0.0, dot(float2(a - int2(here.q)), here.slope));
                    covered = covered || (nearness(a) > road && length(moved(a) - of.xy) < 2.0 + 0.3 * apart);
                }
            }
        }
    }
    if (here.trust > 0.0 && !covered)
    {
        float4 before = made[id.xy];
        float3 given = sharp(here.q / float2(render) * float2(size)) + here.shift;
        // A drop or a thin rim can escape the quarter-size checks. Keep large local contrast changes in their own picture.
        // PQ is already close to logarithmic. A relative threshold on PQ codes would
        // reject the same fine grain much earlier on a dark road than in daylight.
        float3 change = abs(before.rgb - given);
        float reject = (flags & PQ) != 0u
            ? smoothstep(0.08, 0.125, max(change.r, max(change.g, change.b)))
            : smoothstep(0.33, 0.45, differs(before.rgb, given));
        float trust = here.trust * (1.0 - reject);
        if (trust > 0.0)
            made[id.xy] = float4(lerp(before.rgb, given, trust), before.a);
    }
}

#endif
#endif
