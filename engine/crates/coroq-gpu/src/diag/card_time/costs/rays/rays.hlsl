// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

RaytracingAccelerationStructure world : register(t0);
RWByteAddressBuffer written : register(u0);

cbuffer Words : register(b0)
{
    uint seed;
    uint counted;
    uint side;
    uint rows;
};

static const uint COLUMNS = 113;
static const uint HITS = 4096;

float part(inout uint state)
{
    state = state * 1664525u + 1013904223u;
    uint v = (state ^ (state >> 16)) * 0x7feb352du;
    v = (v ^ (v >> 15)) * 0x846ca68bu;
    return float((v ^ (v >> 16)) >> 8) / 16777216.0f;
}

void follow(uint place, float3 from, float3 to)
{
    RayDesc ray;
    ray.Origin = from;
    ray.Direction = normalize(to);
    ray.TMin = 0.0f;
    ray.TMax = 1000.0f;
    RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> query;
    query.TraceRayInline(world, RAY_FLAG_NONE, 0xFF, ray);
    while (query.Proceed())
    {
    }
    bool hit = query.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
    written.Store((place & 1023u) * 4u, asuint(hit ? query.CommittedRayT() : 0.0f));
    if (counted != 0 && hit)
    {
        uint before;
        written.InterlockedAdd(HITS, 1u, before);
    }
}

[numthreads(64, 1, 1)]
void scattered(uint id : SV_DispatchThreadID)
{
    uint state = id * 2654435761u + seed;
    float3 from = float3(part(state) * float(COLUMNS), part(state) * float(rows), 0.5f + 2.0f * part(state));
    float3 to = float3(part(state) * 2.0f - 1.0f, part(state) * 2.0f - 1.0f, -0.4f * part(state) - 0.02f);
    follow(id, from, to);
}

[numthreads(8, 8, 1)]
void picture(uint2 id : SV_DispatchThreadID)
{
    float2 at = (float2(id) + 0.5f) / float(side) * 2.0f - 1.0f;
    float3 from = float3(0.5f * float(COLUMNS) + float(seed & 255u) / 256.0f, -2.0f, 2.5f);
    follow(id.y * side + id.x, from, float3(at.x, 1.0f, -0.35f + 0.35f * at.y));
}
