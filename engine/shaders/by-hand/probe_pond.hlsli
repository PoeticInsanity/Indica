// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

void Sea(float3 from, float3 o, float3 way, float2 slant, float far, float cut, bool down, bool under, float level, out float3 pass, out float3 glow)
{
    float2 p = mad(under ? 0.0 : cut, way.xy, o.xy);
    float3 bright, murk;
    Pigment(p, bright, murk);
    float3 dark = max(murk, bright);
    pass = exp2(Z(Stretch(far, cut, way.z, under), -1.44269502 * dark));
    glow = 0.0;
    [branch] if (under)
    {
        float3 world = float3(viewCb[12].xy + p, from.z);
        glow = K(saturate(1.0 - pass), Z(Z(bright, 1.0 / dark), SeaLamps(world, sqrt(mad(world.z, world.z, mad(world.x, world.x, world.y * world.y))))));
        if (!or(down, Clears(way.z))) pass = 0.0;
    }
}
