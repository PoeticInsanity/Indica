// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

float3 Direction(float3 from, uint texel, uint2 cell, float side, out float2 slant)
{
    uint3 s = (asuint(floor((-0.25 + from) - viewCb[12].xyz)) & 0xffffff) * 12616645u + 1013904223u;
    uint d = (texel & 0xffffff) * 12616645u + 1013904223u;
    uint p = (s.y & 0xffffff) * (d & 0xffffff) + s.x;
    uint q = (p & 0xffffff) * (s.z & 0xffffff) + s.y;
    uint r = (p & 0xffffff) * (q & 0xffffff) + s.z;
    d = (q & 0xffffff) * (r & 0xffffff) + d;
    p ^= p >> 12;
    q ^= q >> 12;
    r ^= r >> 12;
    d ^= d >> 12;
    p = q * d + p;
    q = p * r + q;
    float2 u = mad(mad(passCb[0].z, mad(5.96046448e-08, float2(uint2(p, q) & 0xffffff), -0.5), 0.5 + float2(cell)) * (1.0 / side), 2.0, -1.0);
    float z = (1.0 - abs(u.x)) - abs(u.y);
    float k = 1.0 - abs(z);
    float t = or(0.0 < k, 0.0 > k) ? 0.785398185 * mad(abs(u.y) - abs(u.x), 1.0 / k, 1.0) : 0.0;
    float a = mad(t, 0.159154937, -trunc(0.159154937 * t));
    a = (a - round(a)) * 6.28318548;
    float c = abs(cos(a)), e = abs(sin(a)), h = abs(mad(-k, k, 1.0)), w = sqrt(mad(-k, k, 2.0));
    float2 v = float2(0.0 > u.x ? 0.0 - c : c, 0.0 > u.y ? 0.0 - e : e);
    slant = float2(v.y + v.x, v.x - v.y) * (0.5 * (w * k));
    return float3(v * (w * k), 0.0 > z ? -h : h);
}

float3 Place(uint2 wide, uint index, float3 at, float scale, float rise)
{
    float2 step = 1.0 / float2(wide);
    float2 p = mad((0.5 + float2(index / (wide.y * wide.x), (index / wide.y) % wide.x)) * step.x, 2.0, -1.0);
    return float3(mad(scale, p, at.xy), mad(rise, mad((0.5 + float(index % wide.y)) * step.y, 2.0, -1.0), at.z));
}

struct Ray
{
    uint word, room, tag;
    bool sunk;
};

Ray Fetch(uint i)
{
    i = i * 6;
    uint b0 = rayBuf[i].x, b1 = rayBuf[i + 1].x, b2 = rayBuf[i + 2].x, b3 = rayBuf[i + 3].x, b4 = rayBuf[i + 4].x, b5 = rayBuf[i + 5].x;
    Ray r;
    r.word = (b3 << 24) | ((b2 << 16) | ((b1 << 8) | b0));
    r.room = ((b5 << 6) & 8128) | (b4 & 63);
    r.tag = (b5 >> 7) & 1;
    r.sunk = (b4 & 64) != 0;
    return r;
}

float Reach(int3 texel)
{
    float far = farTex.Load(texel).x;
    return max(0.0, KEPT ? abs(far) : far);
}

float Brightness(float3 c) { return mad(0.0720999986, c.z, mad(0.212500006, c.x, 0.715399981 * c.y)); }
bool Alive(uint word, float3 kept) { return (word & 1) != 0 ? any(or(0.0 < kept, 0.0 > kept)) : (word >> 31) != 0; }
bool Known(uint word, float far) { return and(and(10000.0 > far, (word & 1) != 0), (asuint(passCb[5].y) & 64) != 0); }

bool Busy(bool fresh, uint crew) { return or(WaveGetLaneCount() < crew, WaveActiveAnyTrue(fresh)); }

uint Notable(Ray r, float3 kept, uint home)
{
    bool bright = 0.25 < Brightness(K(kept, dimmerTex.Load(int3(0, 0, 0)).xxx));
    return ((r.room != home >> 17 ? 1 : 0) + r.tag) + (bright ? 1 : 0);
}

float3 Kept(uint word)
{
    float3 kept = 0.0;
    if ((word & 1) != 0) kept = K(asfloat(gridBuf.Load(GRID(1828))), mad(asfloat(sceneBuf.Load(SCENE(8))), float3(f16tof32((word >> 17) & 0x7fe0), f16tof32((word >> 7) & 0x7fe0), f16tof32((word << 3) & 0x7fe0)), 0.0));
    return kept;
}

float3 Normal(uint word)
{
    float2 n = mad(0.0645161271, float2((word >> 11) & 31, (word >> 6) & 31), -1.0);
    float z = (1.0 - abs(n.x)) - abs(n.y);
    float t = saturate(-z);
    n += select(0.0 <= n, -t, t);
    return rsqrt(mad(z, z, mad(n.x, n.x, n.y * n.y))) * float3(n, z);
}

uint Pack(float3 v)
{
    v = min(max(v, 0.0), 65408.0);
    uint e = 0x7f800000 & (0x7804000 + asuint(max(max(max(1.52587891e-05, v.x), v.y), v.z)));
    uint3 b = asuint(asfloat(e) + v);
    return ((b.z << 18) | ((e << 4) + 0x10000000)) | (b.y << 9) | (b.x & 511);
}

void Heaven(float3 way, out float3 sky, out float3 haze)
{
    float3 cube = CubeWay(way);
    sky = asfloat(sceneBuf.Load(SCENE(8))) * skyCube.SampleLevel(flatSamp, cube, 0.0).xyz;
    haze = hazeCube.SampleLevel(flatSamp, cube, 0.0).xyz;
}

Hit Land(float3 p, float3 way, float far, uint word, uint room, float water, uint kind)
{
    Hit h;
    h.p = p;
    h.way = way;
    h.n = 0.0;
    h.far = far;
    h.water = water;
    h.indoor = and(room != 0, room != 8189) ? 1.0 : 0.0;
    h.gloss = 0.0;
    h.lobe = 0.0;
    h.room = room;
    h.soft = (kind & 0x100000) != 0 ? max(passCb[33].y, passCb[6].y * far) : 0.0;
    if ((word & 1) == 0)
    {
        h.n = Normal(word);
        h.gloss = saturate(0.142857149 * float((word >> 3) & 7));
    }
    h.glossy = 0.0 < h.gloss;
    [branch] if (h.glossy)
    {
        float s = saturate(h.gloss + h.gloss);
        float e = exp2((1.0 / max(9.99999975e-05, 0.200000003 * h.gloss)) * mad(s * s, 0.0913706869, -0.0961796716));
        h.lobe = float2(mad(-0.600000024, s, 1.0), (0.25 * e) * mad(e, e, 3.0));
        h.soft = max(h.soft, 0.5 * far);
    }
    return h;
}

struct Shot
{
    float3 from, way;
    float2 slant;
    float far, level, reach, cut, water, roof;
    Ray r;
    bool on, hit, full, under, down, some;
};

float3 Dyed(uint word) { return select((word & 1) == 0, 0.0322580636 * float3((word >> 16) & 31, (word >> 21) & 31, (word >> 26) & 31), 0.0); }
uint Crowd(Shot s) { return select(s.hit, select(s.full, 0u, 1u), 2u); }

Shot Aim(float3 from, float3 way, float2 slant, float far, Ray r, float level)
{
    Shot s;
    float3 eye = viewCb[12].xyz, o = from - eye;
    bool sea = or(-1000.0 < level, -1000.0 > level);
    float rise = or(0.0 < way.z, 0.0 > way.z) ? 1.0 / way.z : 0.0;
    s.from = from;
    s.way = way;
    s.slant = slant;
    s.far = far;
    s.level = level;
    s.r = r;
    s.hit = 10000.0 > far;
    s.full = or((r.word & 5) != 4, and(r.room != 0, r.room != 8189));
    s.under = and(o.z < level, sea);
    s.water = 0.0;
    s.on = true;
    s.some = true;
    [branch] if (s.hit)
    {
        float3 rel = mad(far, way, from) - eye;
        s.water = or(s.under, and(sea, r.sunk)) ? max(0.0, level - rel.z) : 0.0;
        s.down = 0.0 < s.water;
        s.reach = far;
        s.cut = max(9.99999975e-05, (level - o.z) * rise);
        s.roof = Open(rel, s.full ? s.under : s.down);
    }
    else
    {
        s.down = 0.0 > way.z;
        s.reach = airCb[145].w + airCb[145].w;
        s.cut = max(9.99999975e-05, ((eye.z + level) - from.z) * rise);
        s.roof = Open(o, s.under);
        s.some = !all(s.roof * Dyed(r.word) == 0.0);
    }
    return s;
}

void Clear(uint lane)
{
    if (lane < 12) noted[lane] = 0;
    GroupMemoryBarrierWithGroupSync();
}

void Gather(Shot s)
{
    [branch] if (and(s.on, (asuint(passCb[5].y) & 32) != 0))
    {
        uint crowd = Crowd(s);
        Trip t = Plan(s.from, s.way, s.reach, s.cut, s.down, s.under, crowd);
        [branch] if (t.some) Note(t.p0, crowd << 1);
        [branch] if (t.two) Note(t.p1, 6 + (crowd << 1));
    }
    GroupMemoryBarrierWithGroupSync();
}

float3 Shaded(Shot s, uint home)
{
    uint word = s.r.word, room = s.r.room;
    uint kind = asuint(passCb[5].y);
    bool plain = and(KEPT, or(int(kind) < 0, asuint(passCb[34].x) != 0));
    if (and(KEPT, or(int(kind) < 0, asuint(passCb[34].x) == 0))) kind &= ~4u;
    float3 eye = viewCb[12].xyz, from = s.from, way = s.way;
    float3 o = from - eye, p = mad(s.far, way, from), dye = Dyed(word), color;
    float2 slant = AGAIN ? s.slant : float2(way.y + way.x, way.x - way.y) * 0.5;
    bool hit = s.hit, full = s.full, under = s.under, down = s.down, high = false;
    float roof = s.roof;

    [branch] if (hit)
    {
        Hit h = Land(p, way, s.far, word, room, s.water, kind);
        float3 dice = Dice(way);
        [branch] if (full) color = Surface(h, dice, dye, kind, word, roof, under);
        else color = plain ? 0.0 : Distant(h, dice, dye);
    }
    else
    {
        high = High(o.xy, o.z, true);
        [branch] if (down)
        {
            color = Ground(o, way);
            [branch] if (high)
            {
                float3 sky, haze;
                Heaven(way, sky, haze);
                color = mad(haze, color, sky);
            }
        }
        else
        {
            color = Dome(o, from.xy, way, slant, sqrt(mad(from.z, from.z, AGAIN ? mad(from.x, from.x, from.y * from.y) : mad(from.y, from.y, from.x * from.x))), high);
            high = false;
        }
    }

    [branch] if ((kind & 0x400020) != 0)
    {
        float3 pass = 1.0, glow = 0.0;
        [branch] if ((kind & 32) != 0)
        {
            Air(from, way, s.reach, s.cut, down, under, Crowd(s), pass, glow);
            if (hit)
            {
                [branch] if (!(sqrt(Dot(from, from)) >= abs(airCb[135].x)))
                {
                    bool a = High(o.xy, o.z, false);
                    [branch] if (a != High(p.xy - eye.xy, p.z - eye.z, false))
                    {
                        float3 sky, haze;
                        Heaven(way, sky, haze);
                        glow = a ? mad(haze, glow, sky) : mad(sky, pass, glow);
                        pass = K(haze, pass);
                    }
                }
                glow = K(roof, glow);
                pass = mad(-1.0 + pass, roof, 1.0);
            }
        }
        float3 clear = 1.0, tide = 0.0;
        [branch] if (and((kind & 0x400000) != 0, or(down, under))) Sea(from, o, way, slant, s.reach, s.cut, down, under, s.level, clear, tide);
        glow = under ? mad(clear, glow, tide) : mad(tide, pass, glow);
        [branch] if (hit) color = mad(Z(pass, color), clear, glow);
        else
        {
            pass = Z(clear, pass);
            [branch] if (high)
            {
                float3 sky, haze;
                Heaven(way, sky, haze);
                pass = K(haze, pass);
                glow = mad(haze, glow, sky);
            }
            color = mad(pass, color, glow);
        }
    }

    float lit = 0.0;
    if (home != 0) lit = hit ? (and(room != 0, room != 8189) ? 0.0 : 1.0) : 1.0;
    if (or(!hit, full)) color = K(mad(asfloat(sunBuf.Load3(SUN(328))) + -1.0, lit, 1.0), color);
    if (!hit)
    {
        [branch] if (and(down, !under))
        {
            float f = 1.0 - min(max(-way.z, 9.99999975e-05), 1.0);
            float f2 = f * f;
            float3 far10 = 10000.0 - eye;
            color = mad(mad((f2 * f2) * f, 0.980000019, 0.0199999996), Dome(far10, 10000.0, float3(way.xy, -way.z), slant, 17320.5078, High(far10.xy, far10.z, true)) - color, color);
        }
        color = K(roof * dye, color);
    }
    return color;
}
