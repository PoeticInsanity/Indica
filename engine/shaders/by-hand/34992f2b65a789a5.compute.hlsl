// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

cbuffer UserData : register(b0, space0) { uint4 ud[3]; };
cbuffer PassCb : register(b128, space1) { float4 passCb[4096]; };
cbuffer PastCb : register(b129, space1) { float4 pastCb[4096]; };

ByteAddressBuffer lightBuf : register(t128, space1);
ByteAddressBuffer eyeBuf : register(t129, space1);
ByteAddressBuffer fadeBuf : register(t130, space1);
ByteAddressBuffer splitBuf : register(t131, space1);
ByteAddressBuffer pastLightBuf : register(t132, space1);

Buffer<uint4> tileBuf : register(t0, space4);
Texture2D<float4> colourTex : register(t1, space4);
Texture2D<uint4> cellTex : register(t2, space4);
Texture2D<float4> depthTex : register(t3, space4);
Texture2D<float4> toneTex : register(t4, space4);
Texture2D<float4> pastTex : register(t5, space4);
Texture2D<float4> hitTex : register(t6, space4);
Texture2D<uint4> keptTex : register(t7, space4);
Texture2D<float4> motionTex : register(t8, space4);
Texture2D<float4> drawnTex : register(t9, space4);

RWTexture2D<uint4> packedOut : register(u0, space4);
RWTexture2D<float4> plainOut : register(u1, space4);

groupshared float3 rays[64];
groupshared float2 spots[64];
groupshared uint found[64];
groupshared float steps[64];
groupshared float3 gaps[128];
groupshared float2 moves[128];
groupshared uint changes;

static const uint NO_PANE = 0xffffffff;
static const uint A_RAY = 1;
static const uint A_PAST = 2;
static const uint ITS_OWN_PAST = 4;
static const float FAR_AWAY = 10000.0;
static const float3 LUMA = float3(asfloat(0x3e59999a), asfloat(0x3f372474), asfloat(0x3d93a92a));

static const float SPREAD = 0.35;
static const float AROUND = 3.0;
static const float WITHIN = 3.5;
static const float PAST_WEIGHT = 2.0;
static const float LEAST_GAP = 0.07;
static const float NEARER = 0.001;
static const float CLEARER = 0.9;
static const float CHANCE = 2.5;
static const float CHANGED = 4.0;
static const uint ENOUGH = 1;

#define PASS(o) (passCb[(o) >> 4][((o) >> 2) & 3])

uint Nudge(uint i) { return ((ud[2].w >> (i << 1)) & 3) << 2; }

static float white;
static float pastLight;
static float2 full;

struct Eye {
    float2 depth;
    float3 across;
    float3 up;
    float3 ahead;
    float2 shift;
    float2 motion;
};

struct Told {
    float3 mean;
    float3 square;
    float count;
    float squares;
    float closest;
    float2 move;
};

Eye ReadEye()
{
    Eye eye;
    uint at = Nudge(1);
    eye.depth = asfloat(eyeBuf.Load2(at + 0x8));
    float3 x = asfloat(eyeBuf.Load3(at + 0x10)), y = asfloat(eyeBuf.Load3(at + 0x1c)), z = asfloat(eyeBuf.Load3(at + 0x28));
    eye.across = float3(x.x, y.x, z.x);
    eye.up = float3(x.y, y.y, z.y);
    eye.ahead = float3(x.z, y.z, z.z);
    float2 lean = float2(dot(eye.ahead, eye.across) / dot(eye.across, eye.across), dot(eye.ahead, eye.up) / dot(eye.up, eye.up));
    eye.shift = lean * float2(0.5, -0.5) * full;
    if (!all(abs(eye.shift) < 1.5))
        eye.shift = 0.0;
    eye.motion = asfloat(eyeBuf.Load2(at + 0x4c));
    return eye;
}

float Distance(float2 depth, float d) { return depth.x / ((depth.y + 1.0) - d); }

float PaneDistance(float2 uv, float2 depth)
{
    float d = depthTex.Load(int3(uint2(float2(PASS(0x60), PASS(0x64)) * uv), 0)).y;
    float4 fade = asfloat(fadeBuf.Load4(Nudge(2) + 0x750));
    float4 split = asfloat(splitBuf.Load4(Nudge(3) + 0x520));
    if (split.w != 1.0)
        d = split.w < d ? d * split.y + split.z : d * split.x;
    float z = Distance(depth, d);
    return and(and(0.0 <= z, d != 0.0), saturate(fade.x * z + fade.y) * fade.z + fade.w != 0.0) ? z : -1.0;
}

float3 Toned(float3 c) { return c / (white * dot(c, LUMA) + 1.0); }

bool Kept(uint2 pixel)
{
    uint2 tile = pixel >> 4;
    return ((keptTex.Load(int3(tile >> uint2(3, 2), 0)).x >> ((tile.x & 7) | ((tile.y & 3) << 3))) & 1) != 0;
}

float4 Past(float2 at)
{
    if (any(at < 0.0) || any(at > full))
        return 0.0;
    float2 low = floor(at - 0.5);
    float2 part = round((at - 0.5 - low) * 256.0) / 256.0;
    float4 sum = 0.0;
    for (uint i = 0; i < 4; ++i) {
        uint2 on = uint2(i & 1, i >> 1);
        float2 share = select(on != 0, part, 1.0 - part);
        uint2 pixel = uint2(clamp(low + float2(on), 0.0, full - 1.0));
        if (share.x * share.y == 0.0 || !Kept(pixel))
            continue;
        float3 c = pastLight * pastTex.Load(int3(pixel, 0)).xyz;
        if (any(c > 0.0))
            sum += share.x * share.y * float4(Toned(c), 1.0);
    }
    return sum.w > 0.0 ? float4(sum.xyz / sum.w, 1.0) : 0.0;
}

float4 Cubic(float t)
{
    return float4(((-0.5 * t + 1.0) * t - 0.5) * t, (1.5 * t - 2.5) * t * t + 1.0, ((-1.5 * t + 2.0) * t + 0.5) * t, (0.5 * t - 0.5) * t * t);
}

float4 SharpPast(float2 at)
{
    float2 low = floor(at - 0.5);
    float2 part = round((at - 0.5 - low) * 256.0) / 256.0;
    int2 first = int2(low) - 1;
    if (all(or(part == 0.0, part == 1.0)) || any(first < 0) || any(first + 3 >= int2(full)))
        return Past(at);
    if (!Kept(first) || !Kept(first + int2(3, 0)) || !Kept(first + int2(0, 3)) || !Kept(first + 3))
        return Past(at);
    float4 across = Cubic(part.x), down = Cubic(part.y);
    float3 sum = 0.0, least = 1e9, most = 0.0;
    float brightest = 0.0;
    for (int y = 0; y < 4; ++y)
        for (int x = 0; x < 4; ++x) {
            float3 c = pastLight * pastTex.Load(int3(first + int2(x, y), 0)).xyz;
            if (!any(c > 0.0))
                return Past(at);
            c = Toned(c);
            sum += across[x] * down[y] * c;
            if (and((x + 1) >> 1 == 1, (y + 1) >> 1 == 1)) {
                least = min(least, c);
                most = max(most, c);
                brightest = max(brightest, dot(c, LUMA));
            }
        }
    sum = clamp(sum, least, most);
    return float4(sum * min(1.0, brightest / max(dot(sum, LUMA), 1e-9)), 1.0);
}

float2 PastPlace(Eye eye, float2 uv, float far)
{
    float3 p = (eye.across * (2.0 * uv.x - 1.0) + eye.up * (1.0 - 2.0 * uv.y) + eye.ahead) * far;
    float4 clip = p.x * pastCb[26] + p.y * pastCb[27] + p.z * pastCb[28] + pastCb[29];
    return clip.w > 0.0 ? (clip.xy / clip.w * float2(0.5, -0.5) + 0.5) * full : -1.0;
}

bool Recalled(uint at, float3 c, float2 place, float2 spot, float2 then)
{
    float2 move = then - place;
    float4 past = any(then < 0.0) ? 0.0 : Past(spot + move);
    gaps[at] = c - past.xyz;
    moves[at] = move;
    return past.w > 0.0;
}

void Hear(inout Told told, uint at, float d, float after)
{
    float g = exp(d * (-0.5 / (AROUND * AROUND)));
    float3 gap = gaps[at];
    told.mean += g * gap;
    told.square += g * gap * gap;
    told.count += g;
    told.squares += g * g;
    if (after < told.closest - NEARER) {
        told.closest = after;
        told.move = moves[at];
    }
}

float Misses(Told told) { return dot(told.square, 1.0) / told.count; }

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 local : SV_GroupThreadID, uint index : SV_GroupIndex)
{
    uint number = group.x + ud[2].z;
    uint tile = tileBuf[number >> 2].x;
    uint2 corner = uint2(tile & 0xffff, tile >> 16) + (uint2(number & 1, (number >> 1) & 1) << 3);
    uint2 pixel = corner + local.xy;
    int2 small = int2(float2(PASS(0x10), PASS(0x14)));
    full = float2(PASS(0x40), PASS(0x44));
    float2 inverse = float2(PASS(0x48), PASS(0x4c));
    uint ratio = uint(round(PASS(0x40) / PASS(0x10)));
    int2 origin = int2(corner / ratio) - 2;
    white = PASS(0x90) * toneTex.Load(int3(0, 0, 0)).x;
    pastLight = asfloat(pastLightBuf.Load(Nudge(4)));
    float2 light = asfloat(lightBuf.Load2(Nudge(0)));
    bool remembers = asuint(PASS(0x274)) != 0;
    Eye eye = ReadEye();
    if (index == 0)
        changes = 0;

    {
        int2 p = clamp(origin + int2(local.xy), 0, small - 1);
        uint word = cellTex.Load(int3(p, 0)).x;
        float3 c = light.x * colourTex.Load(int3(p, 0)).xyz;
        int2 on = p * int(ratio) + int2((word >> 24) & 1, (word >> 25) & 1);
        float2 place = float2(on) + 0.5;
        float2 spot = place + eye.shift;
        bool ray = and(and(word != NO_PANE, all(isfinite(c))), any(c != 0.0));
        uint has = ray ? A_RAY : 0;
        c = ray ? Toned(c) : 0.0;
        if (and(ray, remembers)) {
            float2 uv = place * inverse;
            float pane = max(PaneDistance(uv, eye.depth), 0.0);
            float hit = hitTex.Load(int3(p, 0)).x;
            float reach = pane + (0.0 <= hit ? hit : FAR_AWAY);
            steps[index] = 64.0 * floor(4.0 * log2(max(reach, 0.001)));
            float drawn = Distance(eye.depth, drawnTex.Load(int3(on, 0)).x);
            if (Recalled(index, c, place, spot, PastPlace(eye, uv, reach)))
                has |= A_PAST;
            if (abs(drawn - pane) < 0.125 * max(drawn, 0.001)
                && Recalled(index + 64, c, place, spot, (uv + eye.motion * motionTex.Load(int3(on, 0)).xy) * full))
                has |= ITS_OWN_PAST;
        }
        rays[index] = c;
        spots[index] = spot;
        found[index] = has;
    }
    GroupMemoryBarrierWithGroupSync();

    float2 middle = float2(pixel) + 0.5;
    bool pane = all(int2(pixel) < int2(full)) && PaneDistance(middle * inverse, eye.depth) >= 0.0;
    float3 sum = 0.0, least = 1e9, most = -1e9;
    float weight = 0.0, kept = 0.0;
    float4 past = 0.0;
    if (pane) {
        int2 cell = clamp(int2(pixel / ratio) - origin, 2, 5);
        Told told = (Told)0;
        told.closest = 1e9;
        Told own = told;
        for (int dy = -2; dy <= 2; ++dy)
            for (int dx = -2; dx <= 2; ++dx) {
                uint at = uint((cell.y + dy) * 8 + cell.x + dx);
                uint has = found[at];
                if ((has & A_RAY) == 0)
                    continue;
                float2 away = spots[at] - middle;
                float d = dot(away, away);
                float far = 1.0 / (5.0 * d + 1.0);
                float w = exp(d * (-0.5 / (SPREAD * SPREAD))) + 1e-9 * far * far * far * far;
                sum += w * rays[at];
                weight += w;
                if (max(abs(dx), abs(dy)) <= 1) {
                    least = min(least, rays[at]);
                    most = max(most, rays[at]);
                }
                if ((has & A_PAST) != 0)
                    Hear(told, at, d, d + (d < WITHIN * WITHIN ? steps[at] : 1e6));
                if ((has & ITS_OWN_PAST) != 0)
                    Hear(own, at + 64, d, d);
            }
        if (own.count > 0.0 && (told.count == 0.0 || Misses(own) < CLEARER * Misses(told)))
            told = own;
        if (told.count > 0.0) {
            float3 mean = told.mean / told.count;
            float gap = LEAST_GAP / white;
            float3 chance = mean * mean / (max(told.square / told.count - mean * mean, 0.0) + gap * gap);
            float moved = sqrt(max(max(chance.x, chance.y), chance.z) * told.count * told.count / told.squares);
            past = SharpPast(middle + told.move);
            kept = past.w * PAST_WEIGHT * saturate((CHANGED - moved) / (CHANGED - CHANCE));
            if (moved >= CHANGED)
                InterlockedAdd(changes, 1);
        }
    }
    GroupMemoryBarrierWithGroupSync();

    if (any(int2(pixel) >= int2(full)))
        return;
    float3 c = 0.0;
    if (pane) {
        if (changes >= ENOUGH && all(least <= most))
            past.xyz = clamp(past.xyz, least, most);
        sum += kept * past.xyz;
        weight += kept;
        c = weight > 0.0 ? sum / weight : 0.0;
        c = min(max(light.y * c / (1.0 - white * dot(c, LUMA)), 0.0), 65408.0);
    }

    if (asuint(PASS(0x2a0)) != 0) {
        float top = max(max(max(asfloat(0x37800000), c.x), c.y), c.z);
        uint scale = (asuint(top) + 0x07804000) & 0x7f800000;
        uint3 bits = asuint(asfloat(scale) + c);
        packedOut[pixel] = ((bits.z << 18) | ((scale << 4) + 0x10000000)) | (bits.y << 9) | (bits.x & 0x1ff);
    } else
        plainOut[pixel] = float4(c, 0.0);
}
