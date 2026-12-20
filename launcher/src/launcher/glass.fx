// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
sampler2D input : register(s0);
float2 size : register(c0);
float2 shape : register(c1);
float2 bend : register(c2);

float4 main(float2 uv : TEXCOORD) : COLOR
{
    float2 mid = size * 0.5;
    float2 d = uv * size - mid;
    float2 s = sign(d);
    float2 q = abs(d) - (mid - shape.x);
    float2 qp = max(q, 0);
    float dist = shape.x - (length(qp) + min(max(q.x, q.y), 0));
    float corner = step(0, q.x) * step(0, q.y);
    float axis = step(q.y, q.x);
    float2 straight = float2(s.x * axis, s.y * (1 - axis));
    float2 round = normalize(qp + 0.0001) * s;
    float2 n = lerp(straight, round, corner);
    float t = saturate(1 - dist / shape.y);
    float4 colour = tex2D(input, uv - n * (t * t * bend.x) / size);
    float grey = dot(colour.rgb, float3(0.2126, 0.7152, 0.0722));
    colour.rgb = min(saturate(lerp(grey.xxx, colour.rgb, bend.y)), colour.a);
    return colour;
}
