// Copyright (C) 2026 the Coroq contributors and the authors listed for this file in NOTICE.
// SPDX-License-Identifier: GPL-3.0-or-later

uint pack_title_rgb9e5(float3 color)
{
    color = float3(color.r > 0.0 ? min(color.r, 65408.0) : 0.0,
                   color.g > 0.0 ? min(color.g, 65408.0) : 0.0,
                   color.b > 0.0 ? min(color.b, 65408.0) : 0.0);
    float peak = max(asfloat(0x37800000u), max(color.r, max(color.g, color.b)));
    uint bias_bits = (asuint(peak) + 0x07804000u) & 0x7f800000u;
    precise float3 mantissa = color + asfloat(bias_bits);
    uint3 m = asuint(mantissa) & 511u;
    uint exponent = (bias_bits << 4u) + 0x10000000u;
    return m.r | (m.g << 9u) | (m.b << 18u) | exponent;
}

float3 unpack_title_rgb9e5(uint word)
{
    return float3(word & 511u, (word >> 9u) & 511u, (word >> 18u) & 511u) * asfloat(((word >> 27u) + 103u) << 23u);
}

float3 finite_radiance(float3 color)
{
    return min(max(color, 0.0), 65504.0);
}

float3 layer_radiance(float3 color)
{
    color = finite_radiance(color);
    return color * (48.0 / max(48.0, max(color.r, max(color.g, color.b))));
}
