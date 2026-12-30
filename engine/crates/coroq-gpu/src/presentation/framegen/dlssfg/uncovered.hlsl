// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer C : register(b0) {
    float4 c_size;
    float4 c_proj;
    float4 c_depth;
    float4 c_now0;
    float4 c_now1;
    float4 c_now2;
    float4 c_before0;
    float4 c_before1;
    float4 c_before2;
    float4 c_moved;
    float4 c_axis;
    uint4 c_grid;
    float2 c_shown;
    float c_reach;
    uint c_interface;
};
Texture2D<float> t_depth : register(t0);
Texture2D<float2> t_vectors : register(t1);
RWTexture2D<float> u_was : register(u0);

static const float SKY = 1e6;

float distance_of(float d) {
    float z = c_depth.y / (d + c_depth.x);
    return d > 0.0 && z > 0.0 && z < SKY ? z : SKY;
}

#if PASS == 0

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (all(id.xy < uint2(c_size.xy))) u_was[id.xy] = distance_of(t_depth[id.xy]);
}

#else

Texture2D<float4> t_scene : register(t2);
Texture2D<float4> t_overlaid : register(t3);
RWTexture2D<float4> u_made : register(u1);

bool finite(float v) { return (asuint(v) & 0x7f800000u) != 0x7f800000u; }

uint2 given_at(float2 p) { return uint2(clamp(p * c_size.xy / c_shown, 0.0, c_size.xy - 1.0)); }

float2 vector_at(float2 p) {
    float2 v = t_vectors[given_at(p)] * c_size.zw * c_shown / c_size.xy;
    return finite(v.x) && finite(v.y) ? v : 0.0;
}

float3 seen(float2 p) {
    float2 from = p - 0.5;
    int2 first = int2(floor(from)), last = int2(c_shown) - 1;
    float2 part = frac(from);
    float3 a = t_scene[clamp(first, 0, last)].rgb, b = t_scene[clamp(first + int2(1, 0), 0, last)].rgb;
    float3 c = t_scene[clamp(first + int2(0, 1), 0, last)].rgb, d = t_scene[clamp(first + int2(1, 1), 0, last)].rgb;
    return lerp(lerp(a, b, part.x), lerp(c, d, part.x), part.y);
}

bool outside(float2 p) { return any(p < 0.0) || any(p >= c_shown); }

float hidden(float2 from, float nearer, float stood, int reach, float apart) {
    float taps = 0.0;
    for (int y = -reach; y <= reach; y++) {
        for (int x = -reach; x <= reach; x++) {
            float2 place = from + float2(x, y) * apart;
            uint2 at = given_at(place);
            bool there = max(u_was[at], distance_of(t_depth[at])) < nearer;
            taps += there && length(vector_at(place)) < stood ? 1.0 : 0.0;
        }
    }
    return taps;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= uint2(c_shown))) return;
    float2 p = float2(id.xy) + 0.5;
    float2 v = vector_at(p);
    for (uint i = 0; i < 4; i++) v = vector_at(p - v * 0.5);
    float2 prior = p + v * 0.5, next = p - v * 0.5;
    if (dot(v, v) < 1.0 || outside(prior) || outside(next)) return;
    float z = distance_of(t_depth[given_at(next)]);
    if (z >= SKY) return;
    float2 ndc = float2(2.0 * next.x / c_shown.x - 1.0, 1.0 - 2.0 * next.y / c_shown.y);
    float3 at = float3(ndc / c_proj.xy * z, -z);
    float3 there = at.x * c_now0.xyz + at.y * c_now1.xyz + at.z * c_now2.xyz + c_moved.xyz;
    float3 still = float3(dot(there, c_before0.xyz), dot(there, c_before1.xyz), dot(there, c_before2.xyz));
    if (still.z >= -1e-4) return;
    float2 then = c_proj.zw * still.xy / -still.z;
    float2 where = float2(then.x * 0.5 + 0.5, 0.5 - then.y * 0.5) * c_shown;
    float stays = saturate(2.0 - length(where - prior) / (0.75 * c_reach));
    if (stays <= 0.0) return;
    float2 beside = float2(0.0, 1.5 * c_reach);
    float slope = min(abs(distance_of(t_depth[given_at(next + beside)]) - z), abs(distance_of(t_depth[given_at(next - beside)]) - z));
    float nearer = -still.z * (0.97 - 2.0 * slope / z);
    float stood = 0.25 * length(v);
    if (hidden(prior, nearer, stood, 1, 2.0 * c_reach) == 0.0) return;
    float way = stays * saturate(hidden(prior, nearer, stood, 2, c_reach) / 12.5);
    if (way <= 0.0 || (c_interface != 0 && any(abs(t_scene[id.xy].rgb - t_overlaid[id.xy].rgb) > 0.006))) return;
    float4 made = u_made[id.xy];
    u_made[id.xy] = float4(lerp(made.rgb, seen(next), way), made.a);
}

#endif
