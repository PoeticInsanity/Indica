// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

float3 Rings(float3 g, float turn)
{
    return K(mad(-g, g, 1.0), 1.0 / exp2(1.5 * log2(mad(-turn, g, mad(g, g, 1.0)))));
}

void Sea(float3 from, float3 o, float3 way, float2 slant, float far, float cut, bool down, bool under, float level, out float3 pass, out float3 glow)
{
    float3 eye = viewCb[12].xyz;
    o = mad(under ? 0.0 : cut, way, o);
    float3 world = eye + o;
    float len = sqrt(mad(world.z, world.z, mad(world.x, world.x, world.y * world.y)));
    float3 bright, murk;
    Pigment(o.xy, bright, murk);
    float3 dark = max(murk, bright);

    float flat = mad(way.x, way.x, way.y * way.y);
    float3 n = float3(way.xy, -way.z + (under ? -0.3 : 0.3));
    float2 fold = Bowl(rsqrt(mad(n.z, n.z, flat)) * n);
    Spot s = Locate(world, KEPT);
    bool inside = 1.0 > s.edge;
    float lid = 1.0;
    bool found = false;
    float3 warm = 0.0, back = 0.0;
    float scene = asfloat(sceneBuf.Load(SCENE(8)));
    float cover = 1.0 < s.edge ? saturate(19.9999962 * (-0.949999988 + s.edge)) : 0.0;
    [branch] if (inside)
    {
        uint2 wide = gridBuf.Load2(GRID(1420));
        float3 dice = Dice(world);
        uint pick = select(dice.x < s.at.x, 4u, 0u) | select(dice.y < s.at.y, 2u, 0u) | select(and(!under, 0.0 < s.at.z), 1u, 0u);
        Cube cube = Words(probeBuf, s, Beyond(s, wide), wide);
        uint mask = Eight((cube.word0 & 0x20000000u) == 0, (cube.word1 & 0x20000000u) == 0), k = Next(mask, pick), word = 0;
        [branch] if (mask != 0)
        {
            word = WordAt(cube, k);
            found = true;
            float gate = openBuf[SeatAt(cube, k)].x;
            cover = and(1.0 > gate, 0.0 < gate) ? 1.0 : 0.0;
        }
        else cover = 0.0;
        float2 atlas = asfloat(gridBuf.Load2(GRID(1748)));
        float2 uv = atlas * (mad(fold, 4.0, 4.0) + Tile(word));
        uint2 h = lobeBuf.Load2(LOBE((word & 0x1ffff) * 56));
        float3 l = glowTex.SampleLevel(softSamp, uv, 0.0).xyz;
        float reach = reachTex.SampleLevel(flatSamp, uv, 0.0).x;
        warm = select(found, scene * mad(Lo3(h.x, h.y), 0.886227548, 0.0), 0.0);
        lid = saturate(0.00100000005 * (-1000.0 + reach));
        back = select(and(found, 1.0 > lid), (1.0 - lid) * (scene * l), 0.0);
    }
    float3 lamps = 0.0;
    [branch] if (under)
        lamps = SeaLamps(world, len);
    else
    {
        [branch] if (0.0 < lid) back = mad(Dome(o, world.xy, float3(way.xy, -way.z), slant, len, High(o.xy, o.z, true)), lid, back);
        back = K(saturate(0.0500000007 * (-20.0 + len)), back);
    }

    float4 r0 = sunCb[33], r1 = sunCb[34], r2 = sunCb[35];
    float2 uv2 = float2(r0.w + mad(r0.z, o.z, mad(r0.y, o.y, r0.x * o.x)), r1.w + mad(r1.z, o.z, mad(r1.y, o.y, r1.x * o.x)));
    float deep = r2.w + mad(r2.z, o.z, mad(r2.y, o.y, r2.x * o.x));
    float2 ring = mad(uv2, 2.0, -1.0);
    bool away = or(abs(ring.y) > 1.0, abs(ring.x) > 1.0);
    float3 veil = select(away, 0.0, veilTex.SampleLevel(flatSamp, uv2, 1.0).xyz);
    float3 sun = sunTex.SampleLevel(flatSamp, exp2(0.25 * log2(-0.000125000006 * eye.z)), 0.0).xyz;
    float2 g = asfloat(gridBuf.Load2(GRID(580)));
    float shade = saturate(exp2(-1.44269502 * min(veil.z, max(0.0, mad(veil.y, deep, -veil.x)))) + g.y);
    shade = mad(g.x - shade, away ? 1.0 : saturate(10.0 * (-0.899999976 + max(abs(ring.x), abs(ring.y)))), shade) * cover;

    float3 aim = asfloat(gridBuf.Load3(GRID(236)));
    float inv = rsqrt(mad(way.z, way.z, flat));
    float turn = mad(aim.z, inv * way.z, mad(aim.x, inv * way.x, aim.y * (inv * way.y))) * 2.0;
    float3 k = airCb[117].xyz;
    float3 phase = mad(0.0198943671, Rings(0.25 * k, turn), mad(0.0397887342, Rings(k * 0.5, turn), 0.0795774683 * Rings(k, turn)));
    float run = Stretch(far, cut, way.z, under);
    float sink = max(0.0, level - o.z);
    float rise = 1.0 - way.z;
    float tilt = 1.0 / max(9.99999975e-05, aim.z);
    float path = mad(-way.z, tilt, 1.0);
    float3 a = -1.44269502 * dark;
    pass = exp2(Z(run, a));
    float3 light = K((asfloat(glowBuf.Load(GLOW(84))) * (shade * asfloat(sunBuf.Load3(SUN(300))))) * sun, phase);
    light = K(saturate((exp2(Z(sink * tilt, a)) * (1.0 - exp2(Z(path * run, a)))) * (1.0 / path)), light);
    light = mad(saturate(1.0 - pass), lamps, light);
    light = mad(0.0443280153 * warm, saturate((exp2(Z(sink, a)) * (1.0 - exp2(Z(run * rise, a)))) * (1.0 / rise)), light);
    glow = Z(light, Z(bright, 1.0 / dark));
    if (under)
    {
        if (!or(down, Clears(way.z))) pass = 0.0;
    }
    else
    {
        float f = 1.0 - max(9.99999975e-05, -way.z);
        float f2 = f * f;
        float f5 = (f2 * f2) * f;
        glow = mad(mad(-0.980000019, f5, 0.980000019), glow, mad(f5, 0.980000019, 0.0199999996) * back);
    }
}
