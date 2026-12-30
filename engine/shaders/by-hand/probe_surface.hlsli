// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

float Pick(float4 v, uint k) { return select(k == 3, v.w, select(k == 2, v.z, select(k == 1, v.y, v.x))); }

float Open(float3 rel, bool free)
{
    uint map = gridBuf.Load(GRID(2028));
    float open = 1.0;
    [branch] if (and(map != 0, !free))
    {
        float high = airCb[179].x;
        Texture2D<float4> tex = ResourceDescriptorHeap[min(map & 0x7ffffff, LAST_VIEW)];
        float top = tex.SampleLevel(borderSamp, float2(mad(airCb[33].x, rel.x, airCb[34].x), mad(-rel.y, airCb[33].y, 1.0 - airCb[34].y)), 0.0).x;
        open = saturate(Closed((1.0 / high) * 2.0) * (high + (rel.z - top)));
    }
    return open;
}

float3 Around(Hit h, float3 dice, float3 near, float3 at, float3 n, bool back, uint room, bool solid, float least, float roof, bool bound, out float bare)
{
    Spot s = Locate(near, KEPT);
    bool away = !(1.0 > s.edge);
    Find f = (Find)0;
    [branch] if (!away) f = Search(LIT, KEPT, s, Corner(s.at, dice, n, back), near, at, n, room, solid, least);
    bool found = f.found;
    float past = saturate(19.9999962 * (-0.949999988 + s.edge));
    Bump b = Shape(n, back);
    float scene = asfloat(sceneBuf.Load(SCENE(8))), open = 0.0;
    float3 l = 0.0;
    [branch] if (found)
    {
        if (!KEPT) open = openBuf[f.at].x;
        l = Flow(f.seat, b, scene);
    }
    bare = Bare(found, open, s.edge, roof, room);
    [branch] if (and(0.0 < past, !bound)) l = mad(mad(roof, SkyFlow(at, b, scene), -l), past, l);
    return l;
}

float3 Distant(Hit h, float3 dice, float3 dye)
{
    float3 near = mad(asfloat(gridBuf.Load(GRID(1000))), h.way, h.p);
    Spot s = Locate(near, KEPT);
    float3 l = 0.0;
    [branch] if (1.0 > s.edge)
    {
        Find f = Search(LIT, KEPT, s, Corner(s.at, dice, h.way, false), near, h.p, h.way, h.room, false, 0.0);
        [branch] if (f.found)
        {
            float2 uv = asfloat(gridBuf.Load2(GRID(1748))) * (mad(Bowl(h.way), 4.0, 4.0) + Tile(f.seat));
            float even = passCb[2].y;
            l = K(float3(mad(even, 1.0 - dye.xy, dye.xy), even * (1.0 - dye.z) + dye.z), asfloat(sceneBuf.Load(SCENE(8))) * glowTex.SampleLevel(softSamp, uv, 0.0).xyz);
        }
    }
    return l;
}

float Sky(Hit h, float3 dice, float3 near, uint kind, uint word, float roof, bool flip)
{
    float3 at = near, n = h.n;
    float least = 0.0;
    uint room = h.room;
    [branch] if (flip)
    {
        if (!and((kind & 4) != 0, asfloat(gridBuf.Load(GRID(2012))) < h.gloss)) return 0.0;
        near = mad(0.25, h.way - n, h.p);
        at = h.p;
        n = -n;
        least = 0.00100000005;
        room = (word & 3) == 2 ? 8190 : room;
    }
    Spot s = Locate(near, false);
    Find f = (Find)0;
    [branch] if (1.0 > s.edge) f = Search(probeBuf, reachTex, false, s, Corner(s.at, dice, n, false), near, at, n, room, !flip, least);
    float open = 0.0;
    [branch] if (f.found) open = openBuf[f.at].x;
    return Bare(f.found, open, s.edge, roof, room);
}

float3 Cover(Hit h, float3 rel)
{
    float low = asfloat(frameBuf.Load(FRAME(1744)));
    float3 rate = asfloat(frameBuf.Load3(FRAME(1756)));
    float2 base = asfloat(frameBuf.Load2(FRAME(1772)));
    float3 a = asfloat(gridBuf.Load3(GRID(1944)));
    float4 b = asfloat(gridBuf.Load4(GRID(1960))), c = asfloat(gridBuf.Load4(GRID(1976)));
    float2 uv = float2(mad(rate.y, rel.x, base.x), mad(rate.z, rel.y, base.y));
    float roof = roofTex.SampleLevel(flatSamp, uv, 0.0).x, kind = roofKindTex.SampleLevel(flatSamp, uv, 0.0).x;
    float v = max(0.0, (1.0 - h.indoor) - saturate(mad(a.x, sqrt(Dot(h.p, h.p)), a.y)));
    float3 tint = mad(float3(b.w - b.x, c.x - b.y, c.y - b.z), v, b.xyz);
    float s = saturate(Closed(1.0 / a.z) * mad(-a.z, kind, mad(-(rate.x - low), roof, rel.z - low) - c.w));
    float3 cover = mad(mad(1.0 - tint, s, -1.0 + tint), saturate(kind * c.z), 1.0);
    return KEPT ? cover : asfloat(gridBuf.Load(GRID(1768))) * cover;
}

float3 Sun(Hit h, float3 dice, float3 probe, float3 rel, uint kind, uint flags, uint word, float roof, float bare, float shine)
{
    float power = asfloat(gridBuf.Load(GRID(1808)));
    if (!(0.0 < power)) return 0.0;

    float4 a = sunCb[33], b = sunCb[34], c = sunCb[35];
    float2 uv = float2(a.w + mad(a.z, h.p.z, mad(a.y, h.p.y, a.x * h.p.x)), b.w + mad(b.z, h.p.z, mad(b.y, h.p.y, b.x * h.p.x)));
    float deep = c.w + mad(c.z, h.p.z, mad(c.y, h.p.y, c.x * h.p.x));
    float2 ring = mad(uv, 2.0, -1.0);
    bool away = or(abs(ring.y) > 1.0, abs(ring.x) > 1.0);
    float3 veil = 0.0;
    [branch] if (!away) veil = veilTex.SampleLevel(flatSamp, uv, 1.0).xyz;
    float2 g = asfloat(gridBuf.Load2(GRID(580)));
    float vis = saturate(exp2(-1.44269502 * min(veil.z, max(0.0, mad(veil.y, deep, -veil.x)))) + g.y);
    vis = mad(g.x - vis, away ? 1.0 : saturate(10.0 * (-0.899999976 + max(abs(ring.x), abs(ring.y)))), vis) * roof;
    [branch] if (vis == 0.0) return 0.0;

    float3 aim = asfloat(sunBuf.Load3(SUN(272)));
    float face = Dot(aim, h.n);
    bool flip = and(h.glossy, 0.0 < face);
    float lit = 0.0, blend = 1.0;
    float3 stain = 1.0;
    bool edge = true;
    [branch] if (and(asuint(sunCb[3].w) != 0, and((kind & 1u << 28) == 0, (flags & 32) != 0)))
    {
        float len = sqrt(Dot(h.p, h.p));
        float push = passCb[0].w * saturate(0.25 * len);
        float3 q = mad(-aim, push, mad(push, flip ? -h.n : h.n, h.p));
        uint thing = 0;
        [branch] if (h.glossy) thing = thingBuf.Load(THING(((worldBuf.Load(WORLD(12)) >> 16) << 5) | 24));

        float rim = 0.5 - sunCb[23].z * 0.5;
        float3 v = mad(sunCb[2].xyz, q.z, mad(sunCb[1].xyz, q.y, sunCb[0].xyz * q.x));
        float2 c0 = mad(sunCb[9].xy, v.xy, sunCb[13].xy), c1 = mad(sunCb[10].xy, v.xy, sunCb[14].xy), c2 = mad(sunCb[11].xy, v.xy, sunCb[15].xy);
        uint k = 3;
        if (max(abs(c2.x), abs(c2.y)) < rim) k = 2;
        if (max(abs(c1.x), abs(c1.y)) < rim) k = 1;
        if (and(max(abs(c0.x), abs(c0.y)) < rim, asfloat(frameBuf.Load(FRAME(1324))) == 1.0)) k = 0;
        if (asuint(sunCb[40].w) != 0)
        {
            float4 e = sunCb[40] + mad(sunCb[39], q.z, mad(sunCb[38], q.y, sunCb[37] * q.x));
            if (!and(and(abs(e.x) < e.w, abs(e.y) < e.w), 0.0 <= e.z)) k = 3;
        }

        float3 m = mad(sunCb[9 + k].xyz, v, sunCb[13 + k].xyz);
        float2 at = float2(0.5 + m.x, 0.25 * ((0.5 + float(k)) + m.y));
        bool plain = and((word & 5) != 4, h.room == 0);
        float grow = plain ? 1.0 : Pick(sunCb[20], k), calm = h.room == 8189 ? 0.25 : 1.0;
        float bias = (grow * Pick(sunCb[17], k)) * calm;
        float slope = mad((grow * Pick(sunCb[18], k)) * calm, saturate(face + 1.0) * (1.0 / sunCb[21].x), bias);
        bool lean = and(0.0 < face, and(k == 0, (thing & 0x300000) == 0x200000));
        float e = 1.0 - abs(face);
        float ref = mad(-min(slope, Pick(sunCb[19], k)), lean ? mad(e, 7.0, 2.25) : 0.25, m.z - (lean ? mad(7.0, e, 2.0) * bias : bias));
        uint2 size;
        nearTex.GetDimensions(size.x, size.y);
        float near = nearTex.SampleLevel(nearSamp, at + 0.001953125 / float2(max(size, 1)), 0.0).x;
        lit = castTex.SampleCmpLevelZero(lessSamp, at, ref);
        [branch] if (near < ref) stain = stainTex.SampleLevel(flatSamp, at, 0.0).xyz;
        if ((thing & 1u << 20) != 0)
        {
            float f = saturate(5.0 * face);
            lit = saturate(mad(-(f * f), (-2.0 * f) + 3.0, 1.0)) * lit;
        }
        edge = and(float(k) == sunCb[3].w + -1.0, 0.5 < max(abs(m.x), abs(m.y)));
        blend = min(1.0, mad(16.0 < len ? 1.0 : 0.0, h.indoor, and(k == 3, (asuint(sunCb[28].z) & 1) != 0) ? 1.0 : 0.0));
    }
    float sky = flip ? shine : bare;
    if (KEPT)
    {
        sky = 0.0;
        [branch] if (or(edge, and(blend != 0.0, lit != 0.0))) sky = Sky(h, dice, probe, kind, word, roof, flip);
    }
    vis = vis * (edge ? sky : min(lit, mad(blend, sky - lit, lit)));
    [branch] if (vis == 0.0) return 0.0;

    float3 beam = asfloat(sunBuf.Load3(SUN(288)));
    float3 l = asfloat(sunBuf.Load3(SUN(316))) * (asfloat(glowBuf.Load(GLOW(180))) * ((stain * vis) * power));
    l = l * sunTex.SampleLevel(flatSamp, exp2(0.25 * log2(0.000125000006 * rel.z)), 0.0).xyz;
    l = l * mad(asfloat(sunBuf.Load3(SUN(328))) + -1.0, h.indoor, 1.0);
    [branch] if (and(0.0 < h.water, any(0.0 < l)))
    {
        float f = 1.0 - min(max(-beam.z, 9.99999975e-05), 1.0);
        float f2 = f * f;
        float path = max(0.0, (1.0 / max(9.99999975e-05, -beam.z)) * h.water);
        l = K(l, exp2(Z(path, -1.44269502 * Dark(rel.xy)))) * mad((f2 * f2) * f, -0.980000019, 0.980000019);
    }
    float2 lobe = CurveAt(mad(-beam.z, h.n.z, mad(-beam.x, h.n.x, -(beam.y * h.n.y))), 1.0);
    return mad(h.glossy ? 0.318309873 * h.lobe.x : 0.318309873, lobe.x, (h.glossy ? 0.954929531 * h.lobe.y : 0.0) * lobe.y) * l;
}

float3 Torch(Hit h, float3 rel, float part, float3 sum)
{
    float3 eye = viewCb[12].xyz;
    int2 c = 15 + int2(ceil(0.0625 * mad(-16.0, float2(int2(-0.0625 * eye.xy)), (-8.0 + h.p.xy) - eye.xy)));
    int level = 1 + int(ceil(0.0625 * rel.z));
    if (or(or(any(c < 0), any(c >= 30)), or(level < 0, level >= 15))) return sum;
    uint at = uint((c.y * 30 + c.x) + 900 * level) * 20;
    uint count = min(paneCellBuf.Load(PANECELL(at + 16)), 4096);
    uint pick = 0;
    float best = 0.0, power = 0.0;
    [loop] for (uint i = 0; i < count; i++)
    {
        uint id = (paneCellBuf.Load(PANECELL(at + ((i << 1) & ~3u))) >> ((i << 4) & 16)) & 2047;
        uint rec = id * 92;
        float4 r = asfloat(paneBuf.Load4(PANE(rec)));
        float3 d = asfloat(paneBuf.Load3(PANE(rec + 16)));
        float4 e = asfloat(paneBuf.Load4(PANE(rec + 44))), wall = asfloat(paneBuf.Load4(PANE(rec + 64)));
        float3 to = r.xyz - h.p;
        float d2 = Dot(to, to);
        float3 l = Near(d2) * to;
        float s = saturate((saturate(mad(-d.z, l.z, mad(d.x, -l.x, -(d.y * l.y)))) - e.x) * e.z);
        float q = K(d2, 1.0 / (abs(r.w) * abs(r.w)));
        float s2 = s * s;
        float f = saturate(mad(-q, q, 1.0));
        float w = saturate(mad(-wall.z, to.z, mad(wall.x, -to.x, -(wall.y * to.y))) + wall.w);
        w = ((f * f) * s) * mad(s2 * s2, mad(-s, s, mad(-s, s, 3.0)), mad(s, -s, s)) * (any(wall.xyz != 0.0) ? w * w : 1.0);
        float score = w * e.w;
        if (score > best)
        {
            best = score;
            power = w;
            pick = rec;
        }
    }
    if (!(0.0 < best)) return sum;

    uint2 uv = paneBuf.Load2(PANE(pick + 84));
    uint tag = paneBuf.Load(PANE(pick + 28)) & 255, tint = paneBuf.Load(PANE(pick + 80));
    float3 to = asfloat(paneBuf.Load3(PANE(pick))) - h.p;
    float r = max(9.99999975e-06, min(5.0, h.soft));
    float r2 = r * r;
    float d2 = Dot(to, to);
    float3 l = Near(d2) * to;
    float over = r2 * (1.0 / mad(r, r, d2 + h.soft));
    float2 lobe = ((1.0 / r2) * power) * over * Curve(Dot(h.n, l), over);
    float3 dye = 0.00392156886 * float3(tint & 255, (tint >> 8) & 255, (tint >> 16) & 255);
    [branch] if (tag != 255)
    {
        float3 a = asfloat(paneBuf.Load3(PANE(pick + 16))), b = asfloat(paneBuf.Load3(PANE(pick + 32)));
        float2 size = asfloat(paneBuf.Load2(PANE(pick + 44)));
        float k = 1.0 / (Dot(a, l) * size.y);
        float side = mad(mad(b.y, a.x, -(b.x * a.y)), l.z, mad(mad(b.z, a.y, -(b.y * a.z)), l.x, mad(b.x, a.z, -(b.z * a.x)) * l.y));
        dye = maskTex.SampleLevel(flatSamp, float3(mad((side * size.x) * k, 0.5, 0.5), mad((size.x * Dot(b, l)) * k, -0.5, 0.5), float(tag)), 0.0).xyz * dye;
    }
    [branch] if ((uv.x | uv.y) != 0)
    {
        float2 q = asfloat(uv);
        uint lane = WaveGetLaneIndex() & ~3u;
        float2 o = WaveReadLaneAt(q, lane), x = WaveReadLaneAt(q, lane | 1), y = WaveReadLaneAt(q, lane | 2);
        dye = K(paneTex.SampleGrad(tileSamp, q, x - o, y - o).xyz * dye, dimTex.SampleGrad(tileSamp, q, x - o, y - o).xxx);
    }
    return Z(K(asfloat(paneBuf.Load(PANE(pick + 56))) * part, dye), (float3)mad(h.glossy ? 0.318309873 * h.lobe.x : 0.318309873, lobe.x, (h.glossy ? 0.954929531 * h.lobe.y : 0.0) * lobe.y)) + sum;
}

float3 Surface(Hit h, float3 dice, float3 dye, uint kind, uint word, float roof, bool under)
{
    float3 rel = h.p - viewCb[12].xyz;
    bool lone = (word & 5) == 4, inside = h.indoor != 0.0;
    float bare, shine = 0.0;
    float3 turn = h.n - h.way;
    float3 near = mad(min(mad(saturate(h.far * 4.0), 0.200000003, 0.0500000007), h.far) * turn, rsqrt(Dot(turn, turn)), h.p);
    float3 base = 0.318309873 * Around(h, dice, near, near, h.n, false, h.room, true, 0.0, roof, or(lone, or(under, h.room != 0)), bare);
    float3 soft = 0.0, mirror = 0.0;
    [branch] if ((kind & 4) != 0)
    {
        float face = min(max(mad(-h.way.z, h.n.z, mad(-h.way.x, h.n.x, -(h.way.y * h.n.y))), 9.99999975e-05), 1.0);
        float3 sheen = sheenTex.SampleLevel(softSamp, float2(face, 0.5), 0.0).xyz;
        float spec = 0.0399999991 * (sheen.y - sheen.x);
        soft = K(sheen.z, base);
        [branch] if (h.glossy)
        {
            [branch] if (asfloat(gridBuf.Load(GRID(2012))) < h.gloss)
            {
                uint room = (word & 3) == 2 ? 8190 : h.room;
                float3 c = Around(h, dice, mad(0.25, h.way - h.n, h.p), h.p, -h.n, true, room, false, 0.00100000005, roof, or(or(lone, under), or(room != 0, inside)), shine);
                float k = 0.075990878 * h.lobe.y, z = k * c.z + soft.z;
                soft = mad(k, c, soft);
                if (KEPT) soft.z = z;
            }
        }
        soft = soft * (1.0 - spec);
        mirror = K(spec, base);
    }

    float3 sum = 0.0;
    uint flags = frameBuf.Load(FRAME(1804));
    float part = 0.0;
    [branch] if ((kind & 1) != 0)
    {
        float reach = KEPT ? passCb[3].y : passCb[3].x;
        uint cell = LampCell(h.p);
        uint head = 128;
        [branch] if (cell != 0xffffffff) head = cellBuf[cell << 3].x;
        part = asfloat(gridBuf.Load(GRID(1788))) * saturate((-Closed((1.0 / reach) * 2.0) * mad(-0.5, reach, h.far)) + 1.0);
        [branch] if (and(or(!inside, (head & kind & 128) != 0), and((kind & 2048) != 0, (flags & 64) != 0)))
            sum = Sun(h, dice, near, rel, kind, flags, word, roof, bare, shine);
#ifndef NO_LAMPS
        [branch] if (and((kind & 2) != 0, and((head & ~128u) != 0, 0.0 < part)))
            sum = Lamps(h, cell << 3, head, part, sum);
#endif
    }
    float3 cover = 1.0;
    [branch] if ((kind & 4) != 0)
    {
        cover = Cover(h, rel);
        soft = K(cover, soft);
        mirror = K(cover, mirror);
    }
    sum += soft;
    [branch] if (and((kind & 3) == 3, and((flags & 16) != 0, !inside))) sum = Torch(h, rel, part, sum);

    float4 fade = asfloat(gridBuf.Load4(GRID(1896)));
    float len = sqrt(Dot(h.p, h.p));
    float fog = saturate(mad(len, fade.z, fade.w)) * saturate(mad(len, fade.x, fade.y));
    sum = mad(asfloat(gridBuf.Load3(GRID(2016))), fog * h.indoor, sum);
    float ground = asfloat(gridBuf.Load(GRID(1864)));
    [branch] if (and(ground > 0.0, h.room == 0))
    {
        float4 a = airCb[139], b = airCb[141];
        float3 c = groundTex.SampleLevel(borderSamp, float2(mad(a.z, rel.x, a.x), mad(a.w, rel.y, a.y)), 0.0).xyz;
        float2 rise = asfloat(gridBuf.Load2(GRID(1888)));
        float up = saturate(h.n.z) * exp2(asfloat(gridBuf.Load(GRID(1868))) * max(log2(saturate(mad(rel.z, rise.x, rise.y))), -3.40282347e+38));
        float ring = 1.0;
        if (b.z != -1.0)
        {
            float2 d = rel.xy - b.xy;
            float e = saturate(mad(b.z, sqrt(mad(d.x, d.x, d.y * d.y)), -b.w) * (1.0 / (1.0 - b.w)));
            ring = mad(e * e, (-2.0 * e) + 3.0, 9.99999975e-05);
        }
        sum = mad((asfloat(frameBuf.Load3(FRAME(1276))) * (mad(c, ground * fog, airCb[180].yzw) * cover)) * up, ring, sum);
    }
    return mad(sum, dye, mirror);
}
