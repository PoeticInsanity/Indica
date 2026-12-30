// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer Constants : register(b0)
{
    uint2 size;
};

#if defined(RAYS)

RWTexture2D<uint> titles : register(u0);
RWTexture2D<uint> kept : register(u1);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (all(id.xy < size))
        kept[id.xy] = titles[id.xy];
}

#elif defined(TRACE)

Texture2D<float2> distance_in : register(t0);
Texture2D<uint> owners_in : register(t1);
ByteAddressBuffer camera : register(t6);
RWTexture2D<float2> distance_out : register(u0);
RWTexture2D<uint> owners_out : register(u1);

float4 row(uint at)
{
    return asfloat(camera.Load4(at * 4u));
}

bool is_a_camera()
{
    float4 world_x = row(0u), world_y = row(4u), world_z = row(8u);
    float4 right = row(32u), up = row(36u), back = row(40u);
    float3x3 there = float3x3(world_x.xyz, world_y.xyz, world_z.xyz);
    float3x3 again = float3x3(right.xyz, up.xyz, back.xyz);
    float3x3 both = mul(there, again) - float3x3(1, 0, 0, 0, 1, 0, 0, 0, 1);
    bool turned = all(abs(both[0]) < 1e-3) && all(abs(both[1]) < 1e-3) && all(abs(both[2]) < 1e-3);
    float4 across = row(16u), down = row(20u), depth = row(24u), far = row(28u);
    return turned && across.x > 0.0 && down.y > 0.0 && depth.w == -1.0 && far.w == 0.0 && far.z > 0.0;
}

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (all(id.xy == 0u))
    {
        float4 depth = row(24u);
        notes.Store(TRACE_SEEN, is_a_camera() ? this_time() : 0u);
        notes.Store2(TRACE_JITTER, asuint(depth.xy * float2(size) * float2(-0.5, 0.5)));
        notes.Store4(TRACE_RIGHT, asuint(float4(row(32u).xyz, row(16u).x)));
        notes.Store4(TRACE_UP, asuint(float4(row(36u).xyz, row(20u).y)));
        notes.Store4(TRACE_BACK, asuint(float4(row(40u).xyz, row(28u).z)));
        notes.Store(TRACE_BIAS, asuint(depth.z));
        notes.Store2(TRACE_GRID, size);
    }
    if (any(id.xy >= size))
        return;
    distance_out[id.xy] = distance_in[id.xy];
    owners_out[id.xy] = owners_in[id.xy];
}

#elif defined(WATER_SURFACE)

Texture2D<float4> surface_in : register(t0);
Texture2D<float> depth_in : register(t1);
ByteAddressBuffer frame : register(t6);
RWTexture2D<unorm float4> surface_out : register(u0);
RWTexture2D<float> depth_out : register(u1);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (all(id.xy == 0u))
    {
        notes.Store(WATER_SEEN, this_time());
        notes.Store(WATER_BIAS, frame.Load(0x264u));
    }
    if (any(id.xy >= size))
        return;
    surface_out[id.xy] = surface_in[id.xy];
    depth_out[id.xy] = depth_in[id.xy];
}

#elif defined(WATER_RAYS)

Texture2D<float2> distance_in : register(t0);
Texture2D<uint> owners_in : register(t1);
RWTexture2D<float2> distance_out : register(u0);
RWTexture2D<uint> owners_out : register(u1);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (all(id.xy == 0u))
        notes.Store(WATER_TRACED, this_time());
    if (any(id.xy >= size))
        return;
    distance_out[id.xy] = distance_in[id.xy];
    owners_out[id.xy] = owners_in[id.xy];
}

#elif defined(GLASS)

Texture2D<uint2> layer_in : register(t0);
Texture2D<float2> distance_in : register(t1);
Texture2D<uint> owners_in : register(t2);
RWTexture2D<uint2> layer_out : register(u0);
RWTexture2D<float2> distance_out : register(u1);
RWTexture2D<uint> owners_out : register(u2);

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    if (all(id.xy == 0u))
        notes.Store(GLASS_SEEN, this_time());
    if (any(id.xy >= size))
        return;
    layer_out[id.xy] = layer_in[id.xy];
    distance_out[id.xy] = distance_in[id.xy];
    owners_out[id.xy] = owners_in[id.xy];
}

#elif defined(NEXT)

[numthreads(1, 1, 1)]
void main()
{
    notes.Store(CLOCK, this_time());
    for (uint at = COUNTS; at < COUNTS_END; at += 4u)
        notes.Store(at, 0u);
}

#endif
