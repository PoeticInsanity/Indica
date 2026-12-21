// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Constants : register(b0)
{
    uint2 size;
    uint flags;
    uint unused;
    float4 right_w;
    float4 up_h;
    float4 forward;
};

static const uint SRGB_VIEW = 1u;
static const uint NORMALS_IN_VIEW = 2u;
static const uint UNWRITTEN_NEUTRAL = 8u;
static const uint SKY_BY_DEPTH = 16u;
static const uint DEPTH_INVERTED = 32u;
static const uint WATER_AT_DISPATCH = 512u;
static const float WATER_F0 = 0.02;
static const float WATER_ROUGHNESS = 0.03;
static const float3 WATER_DIFFUSE = float3(0.02, 0.03, 0.035);
static const float SKIN_F0 = 0.028;

#ifndef SHOW

Texture2D<float4> albedo_in : register(t0);
Texture2D<float4> normal_in : register(t1);
Texture2D<float4> specular_in : register(t2);
Texture2D<float> depth_in : register(t3);
RWTexture2D<float4> diffuse_out : register(u0);
RWTexture2D<float4> specular_out : register(u1);
RWTexture2D<float4> normals_out : register(u2);

float3 to_linear(float3 c)
{
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}

float3 octahedral(float x, float y)
{
    float z = 1.0 - abs(x) - abs(y);
    float t = saturate(-z);
    x += x >= 0.0 ? -t : t;
    y += y >= 0.0 ? -t : t;
    return normalize(float3(x, y, z));
}

float3 env_brdf_approx2(float3 specular_color, float alpha, float n_dot_v)
{
    n_dot_v = saturate(abs(n_dot_v));
    float4 x;
    x.x = 1.0;
    x.y = n_dot_v;
    x.z = n_dot_v * n_dot_v;
    x.w = n_dot_v * x.z;
    float4 y;
    y.x = 1.0;
    y.y = alpha;
    y.z = alpha * alpha;
    y.w = alpha * y.z;
    float2x2 m1 = float2x2(0.99044, -1.28514, 1.29678, -0.755907);
    float3x3 m2 = float3x3(1.0, 2.92338, 59.4188, 20.3225, -27.0302, 222.592, 121.563, 626.13, 316.627);
    float2x2 m3 = float2x2(0.0365463, 3.32707, 9.0632, -9.04756);
    float3x3 m4 = float3x3(1.0, 3.59685, -1.36772, 9.04401, -16.3174, 9.22949, 5.56589, 19.7886, -20.2123);
    float bias = dot(mul(m1, x.xy), y.xy) * rcp(dot(mul(m2, x.xyw), y.xyw));
    float scale = dot(mul(m3, x.xy), y.xy) * rcp(dot(mul(m4, x.xzw), y.xyw));
    bias *= saturate(specular_color.g * 50.0);
    return mad(specular_color, max(0.0, scale), max(0.0, bias));
}

bool at_far_plane(float depth)
{
    return (flags & DEPTH_INVERTED) != 0u ? depth <= 0.0 : depth >= 1.0;
}

float3 ray_at(int2 p)
{
    float2 ndc = float2((float(p.x) + 0.5) * right_w.w - 1.0, 1.0 - (float(p.y) + 0.5) * up_h.w);
    return forward.xyz + ndc.x * right_w.xyz + ndc.y * up_h.xyz;
}

float3 water_normal(int2 p)
{
    float3 n = normalize(up_h.xyz);
    if ((flags & DEPTH_INVERTED) != 0u)
    {
        int2 last = int2(size) - 1;
        int2 l = int2(max(p.x - 1, 0), p.y);
        int2 r = int2(min(p.x + 1, last.x), p.y);
        int2 u = int2(p.x, max(p.y - 1, 0));
        int2 d = int2(p.x, min(p.y + 1, last.y));
        float dl = depth_in.Load(int3(l, 0));
        float dr = depth_in.Load(int3(r, 0));
        float du = depth_in.Load(int3(u, 0));
        float dd = depth_in.Load(int3(d, 0));
        if (!(at_far_plane(dl) || at_far_plane(dr) || at_far_plane(du) || at_far_plane(dd)))
        {
            float3 across = ray_at(r) / dr - ray_at(l) / dl;
            float3 down = ray_at(d) / dd - ray_at(u) / du;
            float3 c = cross(across, down);
            float len = length(c);
            if (len > 0.0)
            {
                c /= len;
                n = dot(c, ray_at(p)) > 0.0 ? -c : c;
            }
        }
    }
    return n;
}

void water(uint2 id)
{
    if (at_far_plane(depth_in.Load(int3(id, 0))) || any(normals_out[id]))
        return;
    float3 n = water_normal(int2(id));
    float3 ray = normalize(ray_at(int2(id)));
    diffuse_out[id] = float4(WATER_DIFFUSE, 1.0);
    specular_out[id] = float4(env_brdf_approx2(WATER_F0.xxx, WATER_ROUGHNESS * WATER_ROUGHNESS, dot(n, -ray)), 1.0);
    normals_out[id] = float4(n, WATER_ROUGHNESS);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= size.x || id.y >= size.y)
        return;
    int3 at = int3(id.xy, 0);

    if ((flags & WATER_AT_DISPATCH) != 0u)
    {
        water(id.xy);
        return;
    }

    if ((flags & SKY_BY_DEPTH) != 0u && at_far_plane(depth_in.Load(at)))
    {
        diffuse_out[id.xy] = float4(0.5, 0.5, 0.5, 1.0);
        specular_out[id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        normals_out[id.xy] = float4(0.0, 0.0, 0.0, 0.0);
        return;
    }

    float4 a = albedo_in.Load(at);
    float3 diffuse = (flags & SRGB_VIEW) != 0u ? a.rgb : to_linear(a.rgb);
    uint model = uint(a.a * 255.0 + 0.5) & 31u;

    float4 g = normal_in.Load(at);
    uint3 bytes = uint3(g.gba * 255.0 + 0.5);
    uint word = bytes.x | (bytes.y << 8) | (bytes.z << 16);
    float3 n = octahedral(float(word & 0xfffu) * (2.0 / 4095.0) - 1.0, float((word >> 12) & 0xfffu) * (2.0 / 4095.0) - 1.0);
    float roughness = saturate(1.0 - g.r);

    float3 s = specular_in.Load(at).rgb;
    if ((flags & UNWRITTEN_NEUTRAL) != 0u && !any(a.rgb) && !any(g) && !any(s))
    {
        diffuse_out[id.xy] = float4(0.5, 0.5, 0.5, 1.0);
        specular_out[id.xy] = float4(0.0, 0.0, 0.0, 1.0);
        normals_out[id.xy] = float4(0.0, 0.0, 0.0, 0.0);
        return;
    }
    float3 kept = 1.0 - s * s;
#ifdef GUIDE_DECODE
    float3 f0 = 1.0 - kept * kept;
    if (model == 19u || model == 21u || model == 22u)
        f0 = f0.rrr;
    else if (model == 6u)
        f0 = (0.0464609563 * max(0.5, saturate(21.5234489 * f0.x))).xxx;
#else
    float3 f0 = (model == 21u || model == 22u) ? SKIN_F0.xxx : 1.0 - kept * kept;
#endif

    float2 ndc = float2((float(id.x) + 0.5) * right_w.w - 1.0, 1.0 - (float(id.y) + 0.5) * up_h.w);
    float3 ray;
    if ((flags & NORMALS_IN_VIEW) != 0u)
        ray = normalize(float3(ndc.x * length(right_w.xyz), ndc.y * length(up_h.xyz), -1.0));
    else
        ray = normalize(forward.xyz + ndc.x * right_w.xyz + ndc.y * up_h.xyz);
    float n_dot_v = dot(n, -ray);

    diffuse_out[id.xy] = float4(diffuse, 1.0);
    specular_out[id.xy] = float4(env_brdf_approx2(f0, roughness * roughness, n_dot_v), 1.0);
    if ((flags & 4u) != 0u) {
        float2 uv = float2(word & 4095u, word >> 12) / 4095.0;
        uint material = (model == 21u || model == 22u) ? 1u : (roughness < 0.2 ? 2u : 0u);
        normals_out[id.xy] = float4(uv, roughness, material / 3.0);
    } else {
        normals_out[id.xy] = float4(n, roughness);
    }
}

#else

RWTexture2D<float4> picture_out : register(u0);
Texture2D<float4> diffuse_in : register(t0);
Texture2D<float4> specular_guide_in : register(t1);
Texture2D<float4> normals_in : register(t2);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (id.x >= size.x || id.y >= size.y)
        return;
    int3 at = int3(int2(float2(id.xy) * float2(right_w.w, up_h.w)), 0);
    uint which = (flags >> 8) & 3u;
    float3 v;
    if (which == 0u)
        v = diffuse_in.Load(at).rgb;
    else if (which == 1u)
        v = specular_guide_in.Load(at).rgb;
    else if (which == 2u)
        v = normals_in.Load(at).xyz * 0.5 + 0.5;
    else
        v = normals_in.Load(at).www;
    picture_out[id.xy] = float4(v, 1.0);
}

#endif
