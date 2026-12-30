// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

struct Dust
{
    float3 murk;
    float3 mist;
    float3 grit;
    float lean;
    float sum;
    float lit;
    float dim;
};

struct Look
{
    float3 mist, spark, murk, hill, veil, high, low, sun;
    float2 uv;
    float smog, deep, up;
    bool inside;
};

groupshared uint noted[12];

float3 Yard(float3 p) { return (1.0 / (asfloat(puffBuf.Load(PUFF(23076))) * 0.5)) * (viewCb[12].xyz + p); }
bool Within(float3 cell) { return and(min(min(cell.x, cell.y), cell.z) > -1.0, Most(cell) < 0.99999994); }

void Note(float3 p, uint at)
{
    float3 cell = Yard(p);
    [branch] if (Within(cell))
    {
        float size = asfloat(puffBuf.Load(PUFF(23072)));
        uint3 c = min(uint3(size * saturate(mad(cell, 0.5, 0.5))), uint(size) - 1);
        c.z += c.z;
        uint a = puffGridTex.Load(int4(c, 0)).x, b = puffGridTex.Load(int4(c.xy, c.z + 1, 0)).x;
        [branch] if (a != 0) InterlockedOr(noted[at], a);
        [branch] if (b != 0) InterlockedOr(noted[at + 1], b);
    }
}

void Puffs(inout Dust d, float3 world, uint2 all2)
{
    [loop] for (uint word = 0; word < 2; word++)
    {
        uint bits = select(word == 0, all2.x, all2.y);
        [loop] while (bits != 0)
        {
            uint n = (word << 5) + firstbitlow(bits);
            bits &= bits - 1;
            uint at = PUFF((n * 9 + 1443) << 4);
            float3 w = world - asfloat(puffBuf.Load3(at));
            uint4 kind = puffBuf.Load4(at + 16);
            float bulk = float(puffBuf.Load(at + 76) & 255);
            float3 a = asfloat(puffBuf.Load3(at + 80)), b = asfloat(puffBuf.Load3(at + 96)), c2 = asfloat(puffBuf.Load3(at + 112));
            float4 e = asfloat(puffBuf.Load4(at + 128));
            float3 murk = puffCellBuf[(n << 1) | 1].xyz;
            float3 l = mad(c2, w.z, mad(b, w.y, w.x * a));
            float g = or(e.z < 0.0, e.z > 0.0) ? e.z : 0.0001;
            float h = mad(-e.z, l.y, mad(e.y, l.z, 1.0));
            float s = (sqrt(mad(4.0 * l.y, g, h * h)) - h) * (1.0 / (g + g));
            float t = K(l.z, 1.0 / mad(s, e.z, 1.0));
            float r = K(l.x, 1.0 / mad(e.x, t, mad(s, e.w, 1.0)));
            bool within = (kind.w & 4) != 0 ? and(abs(r) < 1.0, and(abs(s) < 1.0, abs(t) < 1.0)) : 1.0 > sqrt(mad(r, r, mad(t, t, s * s)));
            if (!within) continue;
            float k = 0.00392156886 * bulk;
            if ((kind.w & 3) == 0)
                d.murk += K(k, murk);
            else
            {
                d.murk += K(k, K(k, murk) - d.murk);
                d.mist = K(1.0 - k, d.mist);
                d.grit = mad(-k, d.grit, d.grit);
                d.lit += (0.0 - d.lit) * k;
                d.lean += (0.0 - d.lean) * k;
                d.sum = (0.0 - d.sum) * k + d.sum;
            }
            d.dim = mad(mad(0.0322580636 * (-1.0 + d.dim), float((kind.w >> 8) & 31), 1.0 - d.dim), k, d.dim);
        }
    }
}

Look Peer(float3 p, float2 pit, float3 grid)
{
    Look k;
    float3 world = viewCb[12].xyz + p;
    float3 q = float3(p.xy - pit, airCb[145].z + p.z);
    k.up = sqrt(mad(q.z, q.z, mad(q.x, q.x, q.y * q.y)));
    float high = k.up - airCb[145].z;
    float row = exp2(log2(saturate(0.000250000012 * high)) * 0.5);
    float lean = saturate(-high * (1.0 / airCb[62].x) + 1.0);
    k.uv = float2(sunCb[33].w + mad(sunCb[33].z, world.z, mad(sunCb[33].y, world.y, sunCb[33].x * world.x)), sunCb[34].w + mad(sunCb[34].z, world.z, mad(sunCb[34].y, world.y, sunCb[34].x * world.x)));
    k.deep = sunCb[35].w + mad(sunCb[35].z, world.z, mad(sunCb[35].y, world.y, sunCb[35].x * world.x));
    float3 dome = float3(mad(grid.z, world.xy, grid.xy), 0.0);
    k.inside = Within(Yard(p));
    k.mist = airTex.SampleLevel(flatSamp, float2(row, 0.375), 0.0).xyz;
    k.spark = airTex.SampleLevel(flatSamp, float2(row, 0.125), 0.0).xyz;
    k.murk = airTex.SampleLevel(flatSamp, float2(row, 0.625), 0.0).xyz;
    k.hill = hillTex.SampleLevel(borderSamp, float2(mad(airCb[33].x, p.x, airCb[34].x), mad(-airCb[33].y, p.y, 1.0 - airCb[34].y)), 0.0).xyz;
    k.smog = smogTex.SampleLevel(tileSamp, mad(mad(airCb[132].zw, lean, p.xy), airCb[63].x, 0.5), 0.0).x;
    k.veil = veilTex.SampleLevel(flatSamp, k.uv, 1.0).xyz;
    k.high = skyHighTex.SampleLevel(flatSamp, dome, 0.0).xyz;
    k.low = skyLowTex.SampleLevel(flatSamp, dome, 0.0).xyz;
    k.sun = sunTex.SampleLevel(flatSamp, exp2(0.25 * log2(0.000125000006 * p.z)), 0.0).xyz;
    return k;
}

float3 Weigh(Look k, float3 p, float stride, float ramp, float turn, uint at, out float3 pass)
{
    float high = k.up - airCb[145].z;
    bool low = asfloat(frameBuf.Load(FRAME(1756))) > p.z;

    float knee = hazeCb[11].z;
    float u = hazeCb[11].w * (knee - ramp);
    float bend = knee > ramp ? (knee * ramp) * (1.0 / (u + ramp)) : mad((-1.0 + ramp) * (1.0 - knee), 1.0 / ((1.00000095 - ramp) - u), 1.0);
    float thick = mad(hazeCb[12].y - hazeCb[12].x, saturate(mad(k.up, hazeCb[14].y, hazeCb[14].z)), hazeCb[12].x) * mad(hazeCb[11].y + -1.0, saturate(bend), 1.0);

    Dust d;
    d.mist = K(thick, k.mist);
    d.murk = K(thick, k.murk);
    d.grit = 0.0;
    float over = low ? K(saturate((k.hill.x - p.z) * (1.0 / (1.00000001e-07 + airCb[167].w))), k.hill.z) : 0.0, dirt = 0.0;
    [branch] if (0.0 < over)
    {
        d.grit = K(airCb[51].xyz, over.xxx);
        d.murk = mad(airCb[57].xyz, over, d.murk);
        dirt = Most(d.grit);
    }
    bool shut = and(low, p.z < k.hill.y - airCb[179].x);
    float two = saturate(-(high - airCb[67].x) * airCb[67].y + 1.0);
    float one = saturate(-(high - airCb[66].x) * airCb[66].y + 1.0);
    float layer = mad(airCb[67].z, (two * two) * two, airCb[66].z * ((one * one) * one));
    float smog = airCb[169].w * (saturate(20.0 * -(saturate((high - airCb[62].x) * airCb[62].z) - (-0.0500000007 + airCb[131].w)) + 1.0) * k.smog);
    float peak = Most(d.mist);
    float bulk = (Most(layer * airCb[50].xyz) + dirt) + Most(smog * airCb[52].xyz);
    d.murk = mad(airCb[58].xyz, smog, mad(airCb[56].xyz, layer, d.murk));
    d.grit = mad(airCb[52].xyz, smog, mad(airCb[50].xyz, layer, d.grit));
    d.lean = mad(airCb[72].y, bulk, airCb[72].x * peak);
    d.sum = bulk + peak;
    d.lit = d.sum;
    d.dim = 0.0;
    uint2 bits = uint2(noted[at], noted[at + 1]);
    [branch] if (and(k.inside, (bits.x | bits.y) != 0)) Puffs(d, viewCb[12].xyz + p, bits);

    pass = exp2(Z(-1.44269502 * stride, d.murk));
    if (d.dim != 0.0) return 0.0;

    float part = 1.0 / d.sum;
    bool some = 0.0 < d.sum;
    float share = some ? K(part, d.lit) : 1.0;
    float2 ring = mad(k.uv, 2.0, -1.0);
    bool away = or(abs(ring.y) > 1.0, abs(ring.x) > 1.0);
    float3 veil = select(away, 0.0, k.veil);
    float shade = saturate(exp2(-1.44269502 * min(veil.z, max(0.0, mad(veil.y, k.deep, -veil.x)))) + airCb[68].y);
    shade = mad(airCb[68].z - shade, away ? 1.0 : saturate(10.0 * (-0.899999976 + max(abs(ring.x), abs(ring.y)))), shade);
    shade = select(shut, 0.0, shade);

    float scene = asfloat(sceneBuf.Load(SCENE(8)));
    float3 blue = mad(scene * (0.886227548 * (k.high - k.low)), saturate(airCb[134].w * p.z), scene * (0.886227548 * k.low));
    blue = select(or(shut, or(share == 0.0, airCb[161].z == 0.0)), 0.0, airCb[161].z * (share * blue));
    float lobe = K(saturate(mad(airCb[148].z, Most(d.grit), -1.0) * -2.0), some ? K(part, d.lean) : d.lean);
    float phase = 0.0795774683 * K(mad(-lobe, lobe, 1.0), 1.0 / exp2(1.5 * log2(mad(-(turn + turn), lobe, mad(lobe, lobe, 1.0)))));
    float3 light = asfloat(glowBuf.Load(GLOW(240))) * ((shade * airCb[69].xyz) * k.sun);
    float fog = airCb[162].w;
    light = mad(mad(light, phase, blue), d.grit, select(or(or(d.mist == 0.0, fog == 0.0), blue == 0.0), 0.0, (fog * d.mist) * blue));
    float3 spark = saturate(1.33333337 * (-0.25 + shade)) * (thick * k.spark);
    spark = min(max(spark, 0.0), max(0.0, asfloat(frameBuf.Load(FRAME(1224)))));
    light = mad(spark, asuint(sunCb[3].w) == 0 ? share : 1.0, light);
    float3 veiled = 1.0 - pass, thin = 1.0 / max(9.99999997e-07, d.murk);
    return select(or(veiled == 0.0, thin == 0.0), 0.0, (veiled * light) * thin);
}

float2 Shell(float3 q, float3 way, float aa, float r, float qq)
{
    float b = mad(q.z, way.z, mad(q.x, way.x, q.y * way.y)) * 2.0;
    float d = mad(b, b, -((4.0 * aa) * mad(-r, r, qq)));
    bool hit = and(!(0.0 > d), aa != 0.0);
    float s = sqrt(d);
    float k = 1.0 / (hit ? aa + aa : -1.0);
    return hit ? float2((-b - s) * k, (s - b) * k) : -1.0;
}

struct Trip
{
    float3 p0, p1;
    float share, start0, stride0, start1, stride1, turn;
    bool some, two;
};

Trip Plan(float3 from, float3 way, float far, float cut, bool down, bool under, uint crowd)
{
    Trip r = (Trip)0;
    float share = saturate(mad(sqrt(mad(from.z, from.z, mad(from.x, from.x, from.y * from.y))), airCb[183].z, airCb[183].w)) * saturate(mad(far, airCb[183].x, airCb[183].y));
    [branch] if (and(share != 0.0, !and(down, under)))
    {
        float stop = and(down, !under) ? cut : far;
        float hub = airCb[145].z;
        float deep = airCb[145].w + airCb[145].w;
        float aa = mad(way.z, way.z, mad(way.x, way.x, way.y * way.y));
        float2 pit = asfloat(gridBuf.Load2(GRID(600)));
        float3 q = float3((from.xy - viewCb[12].xy) - pit, hub + (from.z - viewCb[12].z));
        float qq = crowd == 2 ? mad(q.x, q.x, mad(q.y, q.y, q.z * q.z)) : mad(q.z, q.z, mad(q.x, q.x, q.y * q.y));
        float2 t = Shell(q, way, aa, airCb[62].x + hub, qq);
        bool up = 0.0 < saturate((((sqrt(qq) - hub) - airCb[62].x) * airCb[62].z));
        float near = min(t.x, t.y);
        float end = min(up ? stop : max(t.x, t.y), stop);
        float start = up ? min(0.0 > near ? deep : near, stop) : 0.0;
        [branch] if (start < end)
        {
            float3 o = (under ? mad(cut, way, from) : from) - viewCb[12].xyz;
            q = float3(o.xy - pit, hub + o.z);
            t = Shell(q, way, aa, airCb[62].y + hub, mad(q.z, q.z, mad(q.x, q.x, q.y * q.y)));
            float4 orb = hazeCb[2];
            float3 m = float3(mad(0.00100000005, o.x, -orb.y), mad(0.00100000005, o.y, -orb.z), orb.x + mad(0.00100000005, o.z, -orb.w));
            float2 v = 1000.0 * Shell(m, way, aa, orb.x, mad(m.z, m.z, mad(m.x, m.x, m.y * m.y)));
            bool inner = and(and(0.0 < v.y, 0.0 < v.x), asfloat(moonBuf.Load(MOON(56))) < end);
            float last = inner ? min(min(end, v.x), v.y) : (or(0.0 < t.x, 0.0 < t.y) ? min(end, max(t.x, t.y)) : 0.0);
            last = min(airCb[128].z, last);

            float inv = rsqrt(aa);
            float turn = min(max(mad(airCb[73].z, inv * way.z, mad(airCb[73].x, inv * way.x, airCb[73].y * (inv * way.y))), -1.0), 1.0);
            float span = last - start;
            float stride = min(max(9.99999997e-07, span * (1.0 / max(1.0, round(0.00499999989 * span)))), max(0.00999999978, span));
            float more = -200.0 + (end - start);
            r.some = true;
            r.two = 0.0 < more;
            r.share = share;
            r.turn = turn;
            r.start0 = start;
            r.stride0 = stride;
            r.start1 = 200.0 + start;
            r.stride1 = min(more, max(0.00999999978, last - r.start1));
            r.p0 = mad(min(mad(0.5, stride, start), last), way, o);
            r.p1 = mad(min(mad(0.5, r.stride1, r.start1), last), way, o);
        }
    }
    return r;
}

void Air(float3 from, float3 way, float far, float cut, bool down, bool under, uint crowd, out float3 pass, out float3 glow)
{
    pass = 1.0;
    glow = 0.0;
    Trip r = Plan(from, way, far, cut, down, under, crowd);
    [branch] if (r.some)
    {
        float2 pit = asfloat(gridBuf.Load2(GRID(600)));
        float3 grid = asfloat(gridBuf.Load3(GRID(1996)));
        uint at = crowd << 1;
        Look a = Peer(r.p0, pit, grid), b = a;
        [branch] if (r.two) b = Peer(r.p1, pit, grid);
        [loop] for (uint i = 0; i < 2; i++)
        {
            float3 e;
            float3 l = Weigh(a, r.p0, r.stride0, saturate(hazeCb[14].x * r.start0), r.turn, at, e);
            glow = mad(l, pass, glow);
            pass = Z(e, pass);
            if (!r.two) break;
            r.two = false;
            a = b;
            r.p0 = r.p1;
            r.stride0 = r.stride1;
            r.start0 = r.start1;
            at += 6;
        }
        glow = r.share * glow;
        pass = mad(-1.0 + pass, r.share, 1.0);
    }
    if (!(10000.0 <= far)) pass = max(0.0500000007, saturate(mad(far, airCb[161].x, airCb[161].y))) * pass;
}

bool High(float2 p, float z, bool sky)
{
    float2 q = p - asfloat(gridBuf.Load2(GRID(600)));
    float h = airCb[145].z + z;
    float3 a = select(sky, float3(q, h), float3(h, q));
    return 0.0 < saturate(((sqrt(mad(a.x, a.x, mad(a.y, a.y, a.z * a.z))) - airCb[145].z) - airCb[62].x) * airCb[62].z);
}

float3 Ground(float3 o, float3 way)
{
    float2 rate = asfloat(frameBuf.Load2(FRAME(1760))), base = asfloat(frameBuf.Load2(FRAME(1772)));
    float t = max(0.0, o.z) * (1.0 / -way.z);
    return asfloat(sceneBuf.Load(SCENE(8))) * tex26.SampleLevel(flatSamp, mad(rate, mad(t, way.xy, o.xy), base), 0.0).xyz;
}

float3 Dome(float3 o, float2 world, float3 way, float2 slant, float far, bool high)
{
    float near = high ? 0.0 : saturate(0.0199999996 * (-100.0 + far));
    float scene = asfloat(sceneBuf.Load(SCENE(8)));
    float3 c = 0.0;
    float keep = 0.0;
    [branch] if (0.0 < near)
    {
        uint count = asuint(airCb[173].w), tile = asuint(airCb[177].x);
        float wide = float(count), size = airCb[174].x, side = float(tile);
        float rim = size * mad(1.0 / wide, 0.5, 1.0);
        [branch] if (!or(abs(world.y) > rim, abs(world.x) > rim))
        {
            float2 u = mad(wide, mad(o.xy, 1.0 / size, 1.0), -0.5);
            uint2 i = uint2(int2(u));
            uint2 a = i % count, b = (i + 1) % count;
            float2 f = float2(Frac(u.x), Frac(u.y));
            float k = 1.0 / ((abs(way.x) + way.z) + abs(way.y));
            float2 d = mad(slant, k, 0.5) * side;
            d = max(min(d, 0.5), min(max(d, 0.5), -0.5 + side));
            float part = 1.0 / float(tile * count);
            float2 lo = mad(side, float2(int2(a)), d) * part, hi = mad(side, float2(int2(b)), d) * part;
            float3 s = landTex.SampleLevel(flatSamp, lo, 0.0).xyz * ((1.0 - f.y) * (1.0 - f.x));
            s = mad(landTex.SampleLevel(flatSamp, float2(hi.x, lo.y), 0.0).xyz, (1.0 - f.y) * f.x, s);
            s = mad(landTex.SampleLevel(flatSamp, float2(lo.x, hi.y), 0.0).xyz, (1.0 - f.x) * f.y, s);
            s = mad(landTex.SampleLevel(flatSamp, hi, 0.0).xyz, f.y * f.x, s);
            c = near * (scene * s);
        }
        keep = and(c.x == 0.0, and(c.y == 0.0, c.z == 0.0)) ? 0.0 : near;
    }
    [branch] if (1.0 > keep) c = mad(scene, (1.0 - keep) * cube27.SampleLevel(flatSamp, CubeWay(way), 0.0).xyz, c);
    float4 g = asfloat(gridBuf.Load4(GRID(1820)));
    float m = mad(saturate(Closed(1.0 / g.y) * far), 1.0 - g.x, g.x);
    return select(or(m == 0.0, g.w == 0.0), 0.0, g.w * (m * c));
}

float Stretch(float far, float cut, float up, bool under) { return min(150.0, under ? (0.0 < up ? min(far, cut) : far) : max(9.99999975e-05, far - cut)); }

bool Clears(float up)
{
    float c = -up, d = mad(-1.32249999, mad(-c, c, 1.0), 1.0);
    float x = 0.0 <= d ? mad(-1.14999998, up, -mad(1.14999998, c, sqrt(d))) : 0.0;
    return or(0.0 < x, 0.0 > x);
}
