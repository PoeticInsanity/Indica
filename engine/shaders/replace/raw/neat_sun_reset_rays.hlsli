// Adapted from NEAT v0.2.0 (clemthohere/NEAT-Xbox-compatibility-layer), GPL-3.0-or-later.
#ifndef SUN_RESET_RAYS_HLSLI
#define SUN_RESET_RAYS_HLSLI

#ifndef SUN_RESET_RAYS
#define SUN_RESET_RAYS 4
#endif

#ifndef SUN_MOVABLE_RAYS
#define SUN_MOVABLE_RAYS 1
#endif

struct SunLight
{
    float3 axis_cos;
    float3 axis_sin;
    float3 to_sun;
};

struct SunPixel
{
    bool traced;
    uint far_flags;
    uint2 pixel;
    float3 pos;
    float3 normal;
    float slope;
    float unit;
    float off_min;
    float back;
    uint curve;
    uint stencil;
    uint material;
    float bias;
    float tmin;
    float far_step;
    float disc;
};

SunPixel sun_pixel(uint2 pixel, float3 pos, float3 normal, float3 geometric, float3 shading, float depth, float tmin_base, float bias, uint cls, float back, uint curve, uint stencil, uint material, float disc)
{
    SunPixel s;
    s.traced = false;
    s.far_flags = 516u;
    s.pixel = pixel;
    s.pos = pos;
    s.normal = normal;
    float lean = dot(geometric, shading);
    float lean2 = lean * lean;
    s.slope = clamp(1.0f - lean2 * lean2, 0.0f, 1.0f);
    s.stencil = 7u & stencil;
    s.unit = ((0.0f < back) && ((3104u & cls) == 0u) && (s.stencil != 5u)) ? 0.004999999888241291046142578125f : 0.001000000047497451305389404296875f;
    s.off_min = ((3u & s.stencil) == 1u) ? 0.0f : (0.004999999888241291046142578125f * (0.5f * depth));
    s.back = back;
    s.curve = curve;
    s.material = material;
    s.bias = bias;
    s.tmin = max(0.001000000047497451305389404296875f, tmin_base + bias);
    float away = clamp(0.01666666753590106964111328125f * (depth - 140.0f), 0.0f, 1.0f);
    s.far_step = (away * (away * (3.0f - 2.0f * away))) * (-5.0f) + 8.5f;
    s.disc = disc;
    return s;
}

uint sun_slot(uint table, uint entry) { return table_lists.Load<uint>(min(((table + entry) >> 5u) << 2u, 2147483584u)); }
uint sun_at(uint slot, uint off)
{
    uint shift = view_shifts.Load<uint>(min(slot, 2097151u) << 2u);
    return min(((off + shift) < shift) ? off : (off + shift), 2147483584u) & 4294967292u;
}
uint sun_load(uint slot, uint off) { ByteAddressBuffer r = ResourceDescriptorHeap[min(slot, 999999u)]; return r.Load<uint>(sun_at(slot, off)); }
uint4 sun_load4(uint slot, uint off) { ByteAddressBuffer r = ResourceDescriptorHeap[min(slot, 999999u)]; return r.Load4(sun_at(slot, off)); }

float sun_to_half(float v)
{
    uint a = asuint(v) & 2147483647u;
    float h = (a < 947912704u) ? (round(asfloat(a) * 16777216.0f) * 0.000000059604644775390625f) : asfloat(((a + 4095u + ((a >> 13u) & 1u)) >> 13u) << 13u);
    return (v < 0.0f) ? (-h) : h;
}

bool sun_commits(uint table, uint record, uint instance, float3 at, SamplerState smp)
{
    uint records = sun_slot(table, 256u);
    uint rec = record * 116u;
    if ((32u & sun_load(records, rec + 4u)) == 0u)
    {
        return 3u == (7u & sun_load(records, rec));
    }
    uint instances = sun_slot(table, 32u);
    uint inst = ((instance >> 10u) & 8191u) * 68u;
    uint picture = (sun_load(instances, inst + 48u) << 5u) >> 5u;
    uint row = ((sun_load(instances, inst + 60u) >> 16u) + (1023u & instance)) << 5u;
    uint rows = sun_slot(table, 672u);
    float4 u = asfloat(sun_load4(rows, row));
    float4 v = asfloat(sun_load4(rows, row + 16u));
    float2 uv = float2((u.x * at.x + u.y * at.y) + (u.z * at.z + u.w), (v.x * at.x + v.y * at.y) + (v.z * at.z + v.w));
    Texture2D<float4> t = ResourceDescriptorHeap[NonUniformResourceIndex(min(min(picture, 606782u), 999999u))];
    return sun_to_half(t.SampleLevel(smp, uv, 0.0f).y) >= asfloat(sun_load(records, rec + 84u));
}

struct SunHit
{
    bool hit;
    bool back;
    float t;
    uint record;
    uint count;
};

SunHit sun_trace(RaytracingAccelerationStructure scene, uint flags, uint mask, float3 origin, float tmin, float3 direction, uint table, SamplerState smp)
{
    SunHit h;
    h.hit = false;
    h.back = false;
    h.t = 4096.0f;
    h.record = 0u;
    h.count = 0u;
    float from = max(tmin, 0.0f);
    if ((from < 4096.0f) && !isnan(tmin) && !any(isnan(origin)) && !any(isnan(direction)))
    {
        RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> rq;
        RayDesc ray = { origin, from, direction, 4096.0f };
        rq.TraceRayInline(scene, flags, mask, ray);
        while (rq.Proceed())
        {
            if (!(65535u > h.count))
            {
                rq.Abort();
                break;
            }
            h.count = h.count + 1u;
            if ((rq.CandidateType() == CANDIDATE_NON_OPAQUE_TRIANGLE)
                && sun_commits(table, rq.CandidateGeometryIndex() + (16383u & rq.CandidateInstanceContributionToHitGroupIndex()), rq.CandidateInstanceID(), direction * rq.CandidateTriangleRayT() + origin, smp))
            {
                rq.CommitNonOpaqueTriangleHit();
                break;
            }
        }
        if (rq.CommittedStatus() == COMMITTED_TRIANGLE_HIT)
        {
            h.hit = true;
            h.back = !rq.CommittedTriangleFrontFace();
            h.t = rq.CommittedRayT();
            h.record = rq.CommittedGeometryIndex() + (16383u & rq.CommittedInstanceContributionToHitGroupIndex());
        }
    }
    return h;
}

float sun_ray(SunPixel s, SunLight sun, uint table, uint slice, uint2 shift, SamplerState smp)
{
    uint2 q = (s.pixel + shift) & 127u;
    Buffer<float4> texels = ResourceDescriptorHeap[min(sun_slot(table, 576u), 999999u)];
    uint noise = asuint(texels.Load((slice << 14u) | (q.y << 7u) | q.x).x);
    float u1 = 0.00390625f * (0.5f + float(noise & 255u));
    float u2 = 0.00390625f * (0.5f + float((noise >> 8u) & 255u));
    float u3 = 0.00390625f * (0.5f + float((noise >> 16u) & 255u));

    float a = u1 * 2.0f - 1.0f;
    float b = u2 * 2.0f - 1.0f;
    bool wide = abs(a) > abs(b);
    float turn = wide ? (0.785398185253143310546875f * (b / a)) : (1.57079637050628662109375f - 0.785398185253143310546875f * (a / b));
    float2 e = s.disc * ((wide ? a : b) * float2(cos(turn), sin(turn)));
    float3 direction = (sun.axis_cos * e.x + sun.axis_sin * e.y) + sun.to_sun * sqrt(1.0f - dot(e, e));

    float3 origin = s.pos + s.normal * max(s.slope * (u3 * s.unit + s.unit), s.off_min);
    float facing = dot(s.normal, direction);

    if ((0.0f < s.back) && (s.stencil != 5u) && (0.0f > facing))
    {
        bool keep = false;
        if (s.stencil == 0u)
        {
            uint entry = sun_load(sun_slot(table, 608u), s.material * 48u + 12u) >> 16u;
            keep = (1u & (sun_load(sun_slot(table, 96u), entry * 32u + 24u) >> 20u)) != 0u;
        }
        if (!keep)
        {
            float depth = ((3u & s.stencil) == 1u) ? 0.02999999932944774627685546875f : 0.100000001490116119384765625f;
            if (s.curve != 0u)
            {
                uint curves = sun_slot(table, 640u);
                float3 k = asfloat(uint3(sun_load(curves, s.curve * 48u + 36u), sun_load(curves, s.curve * 48u + 40u), sun_load(curves, s.curve * 48u + 44u)));
                float rem = saturate(1.0f - s.back);
                depth = ((rem > 0.0f) ? exp2(k.x * log2(rem)) : 0.0f) * (k.z - k.y) + k.y;
            }
            origin = s.pos - s.normal * depth;
        }
    }

    SunHit h = sun_trace(scene0, RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH, 0xE5u, origin, s.tmin, direction, table, smp);
    if (h.hit && h.back && (0.4000000059604644775390625f > h.t) && ((1u & (sun_load(sun_slot(table, 256u), h.record * 116u) >> 13u)) != 0u))
    {
        h = sun_trace(scene0, RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH, 0xE5u, direction * (0.001000000047497451305389404296875f + h.t) + origin, s.tmin, direction, table, smp);
    }
    if (!h.hit)
    {
        float far_tmin = s.tmin + ((0.20000000298023223876953125f * (1.0f / max(0.100000001490116119384765625f, abs(facing))) + s.bias) + s.far_step);
        h = sun_trace(scene1, s.far_flags, 0xA0u, origin, far_tmin, direction, table, smp);
    }
    return (h.hit || (h.count > 65534u)) ? 0.0f : 1.0f;
}

float sun_mean(float first, SunPixel s, SunLight sun, uint table, uint own_slice, uint frame, uint rays, SamplerState smp)
{
    float mean = first;
    if (s.traced && (0.0f < s.disc))
    {
        uint2 shift = uint2(97u, 73u) * frame;
        float sum = first;
        [loop] for (uint k = 0u; k + 1u < rays; k++)
        {
            sum += sun_ray(s, sun, table, (own_slice + 1u + (3u * frame + k) % 7u) & 7u, shift, smp);
        }
        mean = sum / float(rays);
    }
    return mean;
}

#endif
