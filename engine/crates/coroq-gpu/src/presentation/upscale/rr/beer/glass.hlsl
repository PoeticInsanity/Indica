// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Constants : register(b0)
{
    uint2 size;
};

Texture2D<uint2> layer_in : register(t0);
Texture2D<float> depth_in : register(t1);
Texture2D<float2> distance_in : register(t2);
Texture2D<uint> owners_in : register(t3);
RWTexture2D<float4> specular_out : register(u0);
RWTexture2D<float4> normals_out : register(u1);
RWTexture2D<float> hit_out : register(u2);
RWTexture2D<float4> albedo_out : register(u3);

bool glass_surface(uint2 word)
{
    return (word.x & 0xffffffu) != 0u && asfloat(word.y) > 0.0;
}

bool glass_traced(uint2 p)
{
    uint word = owners_in[p];
    return word != 0xffffffffu && (word & 0xa0000000u) == 0x80000000u;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (any(id.xy >= size) || !guides_from(GLASS_SEEN))
        return;
    uint2 layer = layer_in[id.xy];
    if (!glass_surface(layer) || asfloat(layer.y) < depth_in[id.xy] * 0.999)
        return;

    float3 n = unpack_normal(layer.x);
    float roughness = float((layer.x >> 24u) & 31u) / 31.0;
    float ndotv = saturate(dot(n, -ray_at(id.xy, size)));
    int2 center = int2(id.xy);
    float distance = distance_in[center].x;
    if (!glass_traced(center) || !isfinite(distance) || distance == 0.0)
    {
        distance = 0.0;
        float best = 16.0;
        [loop]
        for (uint i = 0u; i < 24u; ++i)
        {
            if (i == 8u && distance != 0.0)
                break;
            int2 tap = center + neighbors[i];
            if (any(tap < 0) || any(tap >= int2(size)))
                continue;
            if (!glass_traced(tap))
                continue;
            float d = distance_in[tap].x;
            if (!isfinite(d) || d == 0.0)
                continue;
            uint2 candidate = layer_in[tap];
            if (!glass_surface(candidate))
                continue;
            float separation = dot(float2(neighbors[i]), float2(neighbors[i]));
            if (separation < best && dot(n, unpack_normal(candidate.x)) > 0.95)
            {
                distance = d;
                best = separation;
            }
        }
    }
    float3 spec = env_brdf(0.04, roughness * roughness, ndotv);
    specular_out[id.xy] = float4(spec, 1.0);
    normals_out[id.xy] = float4(n, roughness);
    hit_out[id.xy] = guide_distance(distance);
    float fresnel = saturate(max(spec.r, max(spec.g, spec.b)));
    float keep = saturate(1.0 - saturate(fresnel * 2.5 + 0.35 * (1.0 - roughness)));
    float4 a = albedo_out[id.xy];
    albedo_out[id.xy] = float4(a.rgb * keep, a.a);
}
