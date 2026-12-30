// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer C : register(b0) {
    float2 c_size;
    float2 c_render;
    float2 c_scale;
    uint c_interface;
    uint c_now;
    uint c_cell;
    uint c_linear;
    uint c_turn;
};

Texture2D<float4> t_scene : register(t0);
Texture2D<float4> t_shown : register(t1);
Texture2D<float4> t_vectors : register(t2);
Texture2D<float4> t_prior : register(t3);
RWTexture2D<float4> u_kept : register(u0);
RWTexture2D<float4> u_made : register(u1);
RWTexture2DArray<float4> u_light : register(u2);
RWTexture2DArray<float> u_map : register(u3);

static const uint WHOLE = 2;
static const uint STAYS = 0;
static const uint GOES = 1;
static const uint FILLED = 2;
static const uint LASTS = 3;
static const uint SMOOTH = 4;
static const uint TURNS = 3;
static const float NEAR = 0.02;
static const float SHARE = 0.08;
static const float AROUND[3] = { 0.4026, 0.2442, 0.0545 };

uint2 cells() { return (uint2(c_size) + c_cell - 1) / c_cell; }

float brightest(float3 a, float3 b) {
    float3 most = max(a, b);
    return max(most.r, max(most.g, most.b));
}

float apart(float3 a, float3 b) {
    float3 off = abs(a - b);
    return max(off.r, max(off.g, off.b));
}

float allowed(float3 a, float3 b) { return NEAR + SHARE * brightest(a, b); }

float alike(float3 a, float3 b) { return saturate(2.0 - apart(a, b) / allowed(a, b)); }

float unlike(float3 a, float3 b, float both) { return saturate((apart(a, b) - both) / allowed(a, b) - 1.0); }

float stands(int2 p) {
    int2 last = int2(cells()) - 1;
    float goes = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) goes = max(goes, u_map[uint3(clamp(p + int2(x, y), 0, last), GOES)]);
    }
    return 1.0 - goes;
}

#if PASS == 0

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (all(id.xy < uint2(c_size))) u_kept[id.xy] = t_scene[id.xy];
}

#elif PASS == 1

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint2 first = id.xy * c_cell, end = min(first + c_cell, uint2(c_size));
    if (any(first >= end)) return;
    float3 light = 0.0;
    for (uint y = first.y; y < end.y; y++) {
        for (uint x = first.x; x < end.x; x++) {
            float3 one = max(t_scene[uint2(x, y)].rgb, 0.0);
            light += c_linear != 0 ? pow(one, 1.0 / 2.2) : one;
        }
    }
    uint2 held = end - first;
    u_light[uint3(id.xy, WHOLE)] = float4(light / float(held.x * held.y), 1.0);
}

#elif PASS == 2

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    int2 last = int2(cells()) - 1;
    if (any(int2(id.xy) > last)) return;
    float3 light = 0.0;
    for (int y = -2; y <= 2; y++) {
        for (int x = -2; x <= 2; x++) light += AROUND[abs(x)] * AROUND[abs(y)] * u_light[uint3(clamp(int2(id.xy) + int2(x, y), 0, last), WHOLE)].rgb;
    }
    u_light[uint3(id.xy, c_now)] = float4(light, 1.0);
}

#elif PASS == 3

float2 vector_at(float2 p) {
    float2 v = t_vectors[uint2(clamp(p * float(c_cell) / c_size * c_render, 0.0, c_render - 1.0))].xy;
    bool finite = all((asuint(v) & 0x7f800000u) != 0x7f800000u);
    return finite ? v * c_scale * c_size / c_render / float(c_cell) : 0.0;
}

float3 light_at(float2 p, uint image) {
    float2 at = p - 0.5;
    float2 part = frac(at);
    int2 first = int2(floor(at)), last = int2(cells()) - 1;
    float3 a = u_light[uint3(clamp(first, 0, last), image)].rgb, b = u_light[uint3(clamp(first + int2(1, 0), 0, last), image)].rgb;
    float3 c = u_light[uint3(clamp(first + int2(0, 1), 0, last), image)].rgb, d = u_light[uint3(clamp(first + 1, 0, last), image)].rgb;
    return lerp(lerp(a, b, part.x), lerp(c, d, part.x), part.y);
}

float nearer(float3 taken, float3 other, float3 there) { return saturate(2.0 - 2.0 * apart(taken, other) / max(apart(taken, there), 1e-4)); }

bool inside(float2 p) { return all(p >= 0.0) && all(p <= c_size / float(c_cell)); }

float of_the_ground(float2 own, float2 v) { return saturate(2.0 - length(own - v) / max(0.3 * length(v), 0.25)); }

float goes_on(float2 p, float2 v, float3 was, float3 is) {
    float2 prior = p + v, next = p - v;
    float in_prior = inside(prior) ? alike(is, light_at(prior, 1 - c_now)) : 1.0, in_next = inside(next) ? alike(was, light_at(next, c_now)) : 1.0;
    return min(in_prior, in_next);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= cells())) return;
    float2 p = float2(id.xy) + 0.5;
    float2 own = vector_at(p), v = own;
    for (uint i = 0; i < 3; i++) v = vector_at(p - v * 0.5);
    float2 prior = p + v * 0.5, next = p - v * 0.5;
    bool has_prior = inside(prior), has_next = inside(next);
    uint before = 1 - c_now;
    float3 was = u_light[uint3(id.xy, before)].rgb, is = u_light[uint3(id.xy, c_now)].rgb;
    float3 there = (was + is) * 0.5;
    float3 from_prior = light_at(prior, before), from_next = light_at(next, c_now);
    float both = apart(was, is);
    float off_prior = has_prior ? unlike(from_prior, there, both) : 0.0, off_next = has_next ? unlike(from_next, there, both) : 0.0;
    float3 at_prior = light_at(prior, c_now), at_next = light_at(next, before);
    float near_prior = nearer(from_prior, at_prior, there), near_next = nearer(from_next, at_next, there);
    float held_prior = alike(from_prior, at_prior) * near_prior, held_next = alike(from_next, at_next) * near_next;
    float ground = of_the_ground(own, v);
    float same = has_prior && has_next ? alike(from_prior, from_next) * lerp(1.0, goes_on(p, v, was, is), ground) : 0.0;
    float left_prior = 1.0 - lerp(held_prior, near_prior, ground), left_next = 1.0 - lerp(held_next, near_next, ground);
    float goes = max(min(off_prior, off_next) * same, max(off_prior * left_prior, off_next * left_next));
    float stays = alike(was, is) * max(off_prior * held_prior, off_next * held_next) * (1.0 - same) * saturate(2.0 * length(v) - 1.0);
    u_map[uint3(id.xy, STAYS)] = stays;
    u_map[uint3(id.xy, GOES)] = goes;
}

#elif PASS == 4

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    int2 last = int2(cells()) - 1;
    if (any(int2(id.xy) > last)) return;
    float stays = 0.0;
    for (int y = -2; y <= 2; y++) {
        for (int x = -2; x <= 2; x++) {
            if (x * x + y * y <= 5) stays = max(stays, u_map[uint3(clamp(int2(id.xy) + int2(x, y), 0, last), STAYS)]);
        }
    }
    u_map[uint3(id.xy, FILLED)] = stays * alike(u_light[uint3(id.xy, 0)].rgb, u_light[uint3(id.xy, 1)].rgb) * stands(int2(id.xy));
}

#elif PASS == 5

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    int2 last = int2(cells()) - 1;
    if (any(int2(id.xy) > last)) return;
    float way = 0.0;
    for (int y = -2; y <= 2; y++) {
        for (int x = -2; x <= 2; x++) way += AROUND[abs(x)] * AROUND[abs(y)] * u_map[uint3(clamp(int2(id.xy) + int2(x, y), 0, last), FILLED)];
    }
    u_map[uint3(id.xy, SMOOTH + c_turn)] = way * stands(int2(id.xy));
}

#elif PASS == 6

float around(int2 p, int2 last, uint turn) {
    float most = 0.0;
    for (int y = -3; y <= 3; y++) {
        for (int x = -3; x <= 3; x++) {
            if (x * x + y * y <= 10) most = max(most, u_map[uint3(clamp(p + int2(x, y), 0, last), SMOOTH + turn)]);
        }
    }
    return saturate(most);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    int2 last = int2(cells()) - 1;
    if (any(int2(id.xy) > last)) return;
    float before = min(around(int2(id.xy), last, (c_turn + 1) % TURNS), around(int2(id.xy), last, (c_turn + 2) % TURNS));
    u_map[uint3(id.xy, LASTS)] = u_map[uint3(id.xy, SMOOTH + c_turn)] * before;
}

#else

float way_at(float2 p) {
    float2 at = p / float(c_cell) - 0.5;
    float2 part = frac(at);
    int2 first = int2(floor(at)), last = int2(cells()) - 1;
    float a = u_map[uint3(clamp(first, 0, last), LASTS)], b = u_map[uint3(clamp(first + int2(1, 0), 0, last), LASTS)];
    float c = u_map[uint3(clamp(first + int2(0, 1), 0, last), LASTS)], d = u_map[uint3(clamp(first + 1, 0, last), LASTS)];
    return lerp(lerp(a, b, part.x), lerp(c, d, part.x), part.y);
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= uint2(c_size))) return;
    float way = way_at(float2(id.xy) + 0.5);
    if (way < 0.004) return;
    float3 scene = t_scene[id.xy].rgb;
    if (c_interface != 0 && any(abs(scene - t_shown[id.xy].rgb) > 0.006)) return;
    float4 made = u_made[id.xy];
    u_made[id.xy] = float4(lerp(made.rgb, (t_prior[id.xy].rgb + scene) * 0.5, way), made.a);
}

#endif
