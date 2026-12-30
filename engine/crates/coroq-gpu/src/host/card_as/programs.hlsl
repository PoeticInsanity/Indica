// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

RWByteAddressBuffer Out : register(u0);
RWStructuredBuffer<uint64_t> Wide : register(u1);
RWTexture2D<uint64_t> Tiles : register(u2);
RasterizerOrderedTexture2D<float4> Ordered : register(u3);
RaytracingAccelerationStructure World : register(t0);
Texture2D<float4> Picture : register(t1);
SamplerState Held : register(s9);
groupshared uint64_t Shared;

struct Corner {
    float4 place : SV_Position;
};

float4 vertex(uint id : SV_VertexID) : SV_Position {
    return float4(id == 1 ? 3 : -1, id == 2 ? 3 : -1, 0.5, 1);
}

float4 pixel() : SV_Target {
    return 1;
}

[outputtopology("triangle")]
[numthreads(1, 1, 1)]
void mesh(out vertices Corner corners[3], out indices uint3 triangles[1]) {
    SetMeshOutputCounts(3, 1);
    corners[0].place = vertex(0);
    corners[1].place = vertex(1);
    corners[2].place = vertex(2);
    triangles[0] = uint3(0, 1, 2);
}

float4 barycentrics(float3 at : SV_Barycentrics) : SV_Target {
    return float4(at, 1);
}

float4 stencil(out uint value : SV_StencilRef) : SV_Target {
    value = 3;
    return 1;
}

float4 ordered(float4 at : SV_Position) : SV_Target {
    Ordered[uint2(at.xy)] += 1;
    return 1;
}

float4 rate(uint at : SV_ShadingRate) : SV_Target {
    return at;
}

[numthreads(1, 1, 1)]
void plain(uint3 id : SV_DispatchThreadID) {
    Out.Store(0, id.x);
}

[numthreads(1, 1, 1)]
void sampled() {
    Out.Store4(0, asuint(Picture.SampleLevel(Held, float2(1.375, 0.375), 0)));
}

[numthreads(1, 1, 1)]
void doubles(uint3 id : SV_DispatchThreadID) {
    Out.Store<double>(0, Out.Load<double>(8) * id.x);
}

[numthreads(1, 1, 1)]
void rays(uint3 id : SV_DispatchThreadID) {
    RayDesc ray;
    ray.Origin = id;
    ray.Direction = float3(0, 0, 1);
    ray.TMin = 0;
    ray.TMax = 1;
    RayQuery<RAY_FLAG_NONE> query;
    query.TraceRayInline(World, 0, 0xFF, ray);
    query.Proceed();
    Out.Store(0, query.CommittedStatus());
}

[numthreads(1, 1, 1)]
void raw_atomics(uint3 id : SV_DispatchThreadID) {
    InterlockedMax(Wide[id.x], uint64_t(id.y) << 32);
}

[numthreads(1, 1, 1)]
void typed_atomics(uint3 id : SV_DispatchThreadID) {
    InterlockedMax(Tiles[id.xy], uint64_t(id.y) << 32);
}

[numthreads(2, 1, 1)]
void group_atomics(uint3 id : SV_DispatchThreadID) {
    uint64_t before;
    InterlockedExchange(Shared, uint64_t(id.y) << 32, before);
    Out.Store<uint64_t>(0, before);
}

#ifdef HALVES
[numthreads(1, 1, 1)]
void halves(uint3 id : SV_DispatchThreadID) {
    Out.Store<float16_t>(0, Out.Load<float16_t>(2) * float16_t(id.x));
}
#endif

#ifdef WAVE
[WaveSize(WAVE)]
[numthreads(64, 1, 1)]
void waves(uint3 id : SV_DispatchThreadID) {
    Out.Store(0, WaveActiveSum(id.x));
}
#endif
