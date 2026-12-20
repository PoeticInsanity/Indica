// Adapted from NEAT v0.2.0 (clemthohere/NEAT-Xbox-compatibility-layer), GPL-3.0-or-later.
#ifndef RESET_RAYS_HLSLI
#define RESET_RAYS_HLSLI

static const uint RESET_RAYS = 4u;

struct ResetPixel
{
    bool traced;
    float3 pos;
    float3 normal;
    float slope;
    float off_min;
    float off_add;
    float thick;
    float back;
    uint curve;
    uint cls;
    uint material;
    float tmin_add;
};

ByteAddressBuffer reset_raw(uint i) { ByteAddressBuffer r = ResourceDescriptorHeap[i]; return r; }
Buffer<float4> reset_texels(uint i) { Buffer<float4> r = ResourceDescriptorHeap[i]; return r; }

uint reset_slot(uint table, uint entry) { return RESET_TABLES.Load<uint>(((table + entry) >> 5u) << 2u); }
uint reset_load(uint slot, uint off) { return reset_raw(min(slot, 999999u)).Load<uint>(shifted(slot, off)); }
uint4 reset_load4(uint slot, uint off) { return reset_raw(min(slot, 999999u)).Load4(shifted(slot, off)); }

float3 reset_light_point(uint shape, float3 to_light, float3 a, float3 b, float2 size, float u1, float u2)
{
    float2 q = 2.0f * float2(u2, u1) - 1.0f;
    float3 c = cross(a, b);
    bool wide = abs(q.x) > abs(q.y);
    float turn = wide
        ? (0.785398185253143310546875f * (q.y / q.x))
        : ((q.y != 0.0f) ? (1.57079637050628662109375f - 0.785398185253143310546875f * (q.x / q.y)) : 0.0f);
    float2 disk = (wide ? q.x : q.y) * float2(cos(turn), sin(turn));
    float3 p;
    if (shape == 0u)
    {
        float d2 = dot(to_light, to_light);
        float d = sqrt(max(1e-12f, d2));
        float3 n = to_light / d;
        float3 up = (abs(n.z) < 0.9900000095367431640625f) ? float3(0.0f, 0.0f, 1.0f) : float3(1.0f, 0.0f, 0.0f);
        float3 t = normalize(cross(up, n));
        float3 s = cross(n, t);
        float sin2 = min(size.x * size.x / max(1e-4f, d2), 1.0f);
        float2 e = sqrt(sin2) * disk;
        float3 w = n * sqrt(max(0.0f, 1.0f - dot(e, e))) + t * e.x + s * e.y;
        p = w * (d / max(9.9999997473787516355514526367188e-05f, dot(w, n)));
    }
    else if (shape == 1u)
    {
        p = to_light + size.x * (b * disk.x + c * disk.y);
    }
    else if (shape == 2u)
    {
        float3 v = to_light - (0.5f * size.y) * a;
        float v2 = max(dot(v, v), 1e-12f);
        float t0 = dot(a, v);
        float h2 = max(v2 - t0 * t0, 1e-12f);
        float t1 = t0 + size.y;
        float s0 = t0 * rsqrt(v2);
        float s1 = t1 * rsqrt(max(t1 * t1 + h2, 1e-12f));
        float s = s0 + u2 * (s1 - s0);
        float3 w = (v - a * t0) * (rsqrt(h2) * sqrt(max(0.0f, 1.0f - s * s))) + a * s;
        float3 n_raw = a * dot(w, a) - w;
        float3 n = n_raw * rsqrt(max(dot(n_raw, n_raw), 1e-12f));
        float den = dot(n, w);
        float at = (9.9999997473787516355514526367188e-05f < abs(den)) ? (dot(v + size.x * n, n) / den) : -1.0f;
        bool met = (9.9999997473787516355514526367188e-05f < abs(den)) && (0.0f <= at);
        float3 wa = cross(w, a);
        p = w * (met ? at : -1.0f) + (wa * rsqrt(max(dot(wa, wa), 1e-12f))) * (q.y * size.x);
    }
    else
    {
        p = to_light + b * (size.x * q.x) + c * (size.y * q.y);
    }
    return p;
}

float reset_ray(ResetPixel s, uint table, uint light, uint2 pixel, uint frame, uint kind, SamplerState s0)
{
    uint noise = asuint(reset_texels(min(reset_slot(table, 1312u), 999999u)).Load(((frame << 13u) & 114688u) | ((pixel.y & 127u) << 7u) | (pixel.x & 127u)).x);
    float u1 = 0.00390625f * (0.5f + float((noise >> 8u) & 255u));
    float u2 = 0.00390625f * (0.5f + float(noise & 255u));
    float u3 = 0.00390625f * (0.5f + float((noise >> 16u) & 255u));

    uint records = reset_slot(table, 864u);
    uint at = light << 9u;
    float3 centre = asfloat(reset_load4(records, at).xyz);
    uint4 r20 = reset_load4(records, at + 20u);
    uint r36 = reset_load(records, at + 36u);
    uint4 r96 = reset_load4(records, at + 96u);
    uint4 r128 = reset_load4(records, at + 128u);
    uint shape = r20.y >> 30u;
    float3 a = normalize(float3(f16tof32(r20.x & 65535u), f16tof32(r20.x >> 16u), f16tof32(r20.y & 65535u)));
    float3 b = normalize(float3(f16tof32(r20.w & 65535u), f16tof32(r20.w >> 16u), f16tof32(r36 & 65535u)));
    float2 size = float2(f16tof32(r128.x & 65535u), f16tof32(r128.x >> 16u));
    float gap = f16tof32(r96.z & 65535u);

    float offset = max(min(0.0500000007450580596923828125f, max(s.slope * (1.0f + u3), s.off_min)) + s.off_add, s.thick);
    float3 origin = s.pos + s.normal * offset;
    float3 to_point = reset_light_point(shape, centre - origin, a, b, max(size, 0.00999999977648258209228515625f), u1, u2);
    float reach = length(to_point);
    float3 direction = to_point * rsqrt(dot(to_point, to_point));

    if ((s.cls != 5u) && (0.0f < s.back) && (0.0f > dot(s.normal, direction)))
    {
        bool keep = false;
        if (s.cls == 0u)
        {
            uint entry = reset_load(reset_slot(table, 1344u), s.material * 48u + 12u) >> 16u;
            keep = ((reset_load(reset_slot(table, 224u), entry * 32u + 24u) >> 20u) & 1u) != 0u;
        }
        if (!keep)
        {
            float depth = ((s.cls & 3u) == 1u) ? 0.02999999932944774627685546875f : 0.100000001490116119384765625f;
            if (s.curve != 0u)
            {
                uint curves = reset_slot(table, 1440u);
                float3 k = asfloat(uint3(reset_load(curves, s.curve * 48u + 36u), reset_load(curves, s.curve * 48u + 40u), reset_load(curves, s.curve * 48u + 44u)));
                float rem = saturate(1.0f - s.back);
                depth = ((rem > 0.0f) ? exp2(k.x * log2(rem)) : 0.0f) * (k.z - k.y) + k.y;
            }
            origin = s.pos - s.normal * depth;
            offset = -depth;
        }
    }

    float edge = (shape == 1u) ? (0.0039215688593685626983642578125f * float(reset_load(records, at + 64u) >> 24u)) : 0.0f;
    float bias = asfloat(reset_load(reset_slot(table, 320u), (light << 3u) | 4u));
    float tmin = 0.001000000047497451305389404296875f + 0.001000000047497451305389404296875f * u3 + s.tmin_add;
    float tmax = max(reach - gap - bias - edge - abs(dot(s.normal, direction)) * offset, tmin);
    float bound = reach - tmin - gap;

    ShadowRaysPass p;
    p.records = min(reset_slot(table, 640u), 999999u);
    p.palette = min(reset_slot(table, 448u), 999999u);
    p.key52 = ((r36 << 5u) & 4292870144u) | (r96.w & 2097151u);
    p.key53 = ((((r96.w >> 23u) & 1u) != 0u) ? 2147483648u : 0u) | ((r128.w >> 3u) & 2097151u);
    p.lod_scale = max(max(size.x, size.y), 9.9999997473787516355514526367188e-05f) / length(centre - s.pos);
    p.zero_term = origin;

    uint slot = r96.x & 16777215u;
    ShadowRaysHit h = shadow_rays_miss(tmax);
    if (slot == 0u)
    {
        h = shadow_rays_trace_at(scene0, origin, tmin, direction, tmax, p, s0, kind, bound);
    }
    else if (shows_structure(slot))
    {
        RaytracingAccelerationStructure scene = ResourceDescriptorHeap[slot];
        h = shadow_rays_trace_at(scene, origin, tmin, direction, tmax, p, s0, kind, bound);
    }
    return (h.hit || (h.count > 65534u)) ? 0.0f : 1.0f;
}

float reset_mean(float first, ResetPixel s, uint table, uint light, uint2 pixel, uint frame, uint kind, SamplerState s0)
{
    float sum = first;
    [loop] for (uint k = 1u; k < RESET_RAYS; k++)
    {
        sum += reset_ray(s, table, light, pixel, frame + 2u * k, kind, s0);
    }
    return sum / float(RESET_RAYS);
}

#endif
