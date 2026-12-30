// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer C : register(b0) {
    float2 c_size;
    float2 c_render;
    float2 c_scale;
    float c_lead;
    uint c_interface;
    uint c_now;
    uint c_cell;
};

Texture2D<float4> t_scene : register(t0);
Texture2D<float> t_depth : register(t4);
RWTexture2D<float> u_was : register(u3);

#if PASS == 0

RWTexture2D<float4> u_kept : register(u0);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (all(id.xy < uint2(c_size))) u_kept[id.xy] = t_scene[id.xy];
    if (all(id.xy < uint2(c_render))) u_was[id.xy] = t_depth[id.xy];
}

#elif PASS == 1

RWTexture2DArray<float> u_light : register(u2);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 first = id.xy * c_cell, end = min(first + c_cell, uint2(c_size));
    if (any(first >= end)) return;
    float light = 0.0;
    for (uint y = first.y; y < end.y; y++) {
        for (uint x = first.x; x < end.x; x++) light += dot(t_scene[uint2(x, y)].rgb, 1.0 / 3.0);
    }
    uint2 held = end - first;
    u_light[uint3(id.xy, c_now)] = light / float(held.x * held.y);
}

#else

static const float NEARER = 0.7;

Texture2D<float4> t_shown : register(t1);
Texture2D<float4> t_vectors : register(t2);
Texture2D<float4> t_prior : register(t3);
RWTexture2D<float4> u_made : register(u1);
RWTexture2DArray<float> u_light : register(u2);

uint2 given_at(float2 p) { return uint2(clamp(p / c_size * c_render, 0.0, c_render - 1.0)); }

float2 vector_at(float2 p) {
    float2 v = t_vectors[given_at(p)].xy;
    bool finite = all((asuint(v) & 0x7f800000u) != 0x7f800000u);
    return finite ? v * c_scale * c_size / c_render : 0.0;
}

float3 seen(Texture2D<float4> t, float2 p) {
    float2 at = p - 0.5;
    float2 part = frac(at);
    int2 first = int2(floor(at)), last = int2(c_size) - 1;
    float3 a = t[clamp(first, 0, last)].rgb, b = t[clamp(first + int2(1, 0), 0, last)].rgb;
    float3 c = t[clamp(first + int2(0, 1), 0, last)].rgb, d = t[clamp(first + 1, 0, last)].rgb;
    return lerp(lerp(a, b, part.x), lerp(c, d, part.x), part.y);
}

float light_around(float2 p, uint image) {
    float2 from = p / float(c_cell) - 1.5;
    int2 first = int2(floor(from)), last = int2((uint2(c_size) - 1) / c_cell);
    float2 part = frac(from);
    float light = 0.0;
    for (int y = 0; y < 4; y++) {
        float down = y == 0 ? 1.0 - part.y : y == 3 ? part.y : 1.0;
        for (int x = 0; x < 4; x++) {
            float across = x == 0 ? 1.0 - part.x : x == 3 ? part.x : 1.0;
            light += down * across * u_light[int3(clamp(first + int2(x, y), 0, last), image)];
        }
    }
    return light / 9.0;
}

float beyond(float2 p) {
    float2 out_by = max(-p, p - c_size);
    return max(out_by.x, out_by.y);
}

bool goes_by(float2 now, float2 v) {
    float near = 0.0625 * length(v) + min(1.5, 0.03 * length(v));
    for (uint i = 1; i <= 16; i++) {
        float2 ahead = v * (-0.125 * float(i));
        if (length(ahead - 0.5 * (v - vector_at(now + ahead))) < near) return true;
    }
    return false;
}

bool was_another(float2 before, float2 now) {
    float deep = t_depth[given_at(now)], was = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) was = max(was, u_was[given_at(before + 1.5 * float2(x, y) * c_size / c_render)]);
    }
    return NEARER * was > deep || NEARER * deep > u_was[given_at(before)];
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= uint2(c_size))) return;
    float2 p = float2(id.xy) + 0.5;
    float2 v = vector_at(p);
    if (max(beyond(p - v * 0.5), beyond(p + v * 0.5)) <= -c_lead - 0.25 * length(v)) return;
    for (uint i = 0; i < 3; i++) v = vector_at(p - v * 0.5);
    float2 prior = p + v * 0.5, next = p - v * 0.5;
    float lost_prior = beyond(prior), lost_next = beyond(next);
    float lost = max(lost_prior, lost_next);
    float past = 1.0 + 0.25 * length(v);
    if (lost <= -c_lead || lost >= past) return;
    if (c_interface != 0 && any(abs(t_scene[id.xy].rgb - t_shown[id.xy].rgb) > 0.006)) return;
    float3 before = seen(t_prior, prior), after = seen(t_scene, next);
    float3 apart = (before - after) * 0.5;
    if (dot(apart, apart) < 1e-6) return;
    bool prior_alone = lost_next > lost_prior;
    if ((prior_alone && was_another(prior, next)) || goes_by(next, v)) return;
    float4 made = u_made[id.xy];
    float3 beyond_both = max(max(min(before, after) - made.rgb, made.rgb - max(before, after)), 0.0);
    float3 allowed = 0.04 + 0.1 * max(before, after);
    float of_both = saturate(2.0 - max(max(beyond_both.r / allowed.r, beyond_both.g / allowed.g), beyond_both.b / allowed.b));
    float earlier = light_around(p, 1 - c_now), now = light_around(p, c_now);
    float taken = prior_alone ? light_around(prior, 1 - c_now) : light_around(next, c_now);
    float low = min(earlier, now), high = max(earlier, now);
    float in_place = saturate(2.0 - max(max(low - taken, taken - high), 0.0) / (0.01 + 0.25 * high));
    float one_loses_more = saturate(abs(lost_prior - lost_next) / (0.5 * length(v) + 0.01));
    float way = smoothstep(-c_lead, 0.0, lost) * (1.0 - smoothstep(0.0, past, lost)) * in_place * one_loses_more * of_both;
    u_made[id.xy] = float4(lerp(made.rgb, prior_alone ? before : after, way), made.a);
}

#endif
