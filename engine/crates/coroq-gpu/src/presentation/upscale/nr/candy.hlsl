// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Indica integration: selective port of CandyFX pre-frame-generation processing as IndicaFX
// from Candy v1.5.1 (source stand be98f993ba31daf14b76654d35b8aee0ebde0852; archive SHA-256
// 82321c38155c4743efe7db6423adbe64db52c33305745cf5e59459c7e6652936). Candy is the
// upstream project; Candy-LARP / LMB / larp-more-better v0.8.1 lineage and Beer by Foxhound
// attribution are retained from the Candy source. Road/frame-generation detail is wired
// through dlssfg::detail. Indica defaults keep the layer off; raw reflections use the engine's Beer RR path.

// IndicaFX 3.0 (selective port of CandyFX 3.0). DLSS 5, when active, has already resolved its own picture.

float3 srgb_to_linear(float3 v) {
    v = saturate(v);
    return lerp(v / 12.92, pow((v + 0.055) / 1.055, 2.4), step(0.04045, v));
}

float3 linear_to_srgb(float3 v) {
    v = saturate(v);
    return lerp(v * 12.92, 1.055 * pow(max(v, 1e-8), 1.0 / 2.4) - 0.055, step(0.0031308, v));
}

// SMPTE ST 2084.
static const float PQ_M1 = 0.1593017578125;
static const float PQ_M2 = 78.84375;
static const float PQ_C1 = 0.8359375;
static const float PQ_C2 = 18.8515625;
static const float PQ_C3 = 18.6875;

float3 pq_to_nits(float3 e) {
    float3 p = pow(saturate(e), 1.0 / PQ_M2);
    return 10000.0 * pow(max(p - PQ_C1, 0.0) / max(PQ_C2 - PQ_C3 * p, 1e-6), 1.0 / PQ_M1);
}

float3 nits_to_pq(float3 nits) {
    float3 y = pow(saturate(nits / 10000.0), PQ_M1);
    return pow((PQ_C1 + PQ_C2 * y) / (1.0 + PQ_C3 * y), PQ_M2);
}

cbuffer Params : register(b0) {
    uint g_mode;       // 1 on DLSS 5's picture, 2 without it
    uint g_hdr;        // the picture is HDR10: PQ over BT.2020
    uint g_src_srgb;   // the picture's view decodes sRGB itself
    uint g_steps;      // the brightness steps an SDR picture is stored in where they show, else 0
    uint g_src_w;
    uint g_src_h;
    uint g_work_w;
    uint g_work_h;
    float g_white;     // HDR10: the nits that are 1.0 (paper white)
    float g_max_ratio; // HDR10: the most a pixel's light is raised
    float g_peak;
    uint g_history_valid;
    uint2 g_mv_size;
    float2 g_mv_scale;
    float4 g_fx[10];
    float g_steady_vectors;
};
#define FX(i) g_fx[(i)/4][(i)%4]
#define g_color FX(4)
#define g_light FX(8)
#define g_shadow FX(9)
#define g_local FX(10)
#define g_clarity FX(11)
#define g_cool FX(12)
#define g_warm FX(13)
Texture2D<float2> g_motion : register(t3);
Texture2D<float4> g_history : register(t4);
#ifndef CANDY_WIDE
// R holds ungraded luma. G records a pending rise and the lifetime of a confirmed flash.
Texture2D<float2> g_last_light : register(t2);
RWTexture2D<float2> g_next_light : register(u1);
#endif

Texture2D<float4> g_src : register(t0);   // the title's picture
Texture2D<float4> g_neural : register(t1); // DLSS 5's, read without sRGB decode
RWTexture2D<float4> g_dst : register(u0); // encode: the proxy. resolve: the picture
SamplerState g_linear : register(s0);

static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

float3 finite_or_zero(float3 v) {
    return float3(isfinite(v.x) ? v.x : 0.0, isfinite(v.y) ? v.y : 0.0, isfinite(v.z) ? v.z : 0.0);
}

float3 bt2020_to_bt709(float3 c) {
    return float3(
        dot(c, float3(1.6604910, -0.5876411, -0.0728499)),
        dot(c, float3(-0.1245505, 1.1328999, -0.0083494)),
        dot(c, float3(-0.0181508, -0.1005789, 1.1187297)));
}

float3 bt709_to_bt2020(float3 c) {
    return float3(
        dot(c, float3(0.6274040, 0.3292820, 0.0433136)),
        dot(c, float3(0.0690970, 0.9195400, 0.0113612)),
        dot(c, float3(0.0163916, 0.0880132, 0.8955950)));
}

// The picture's value as linear light: SDR in [0, 1], HDR10 in BT.709
// with the paper white at 1 (below zero outside BT.709).
float3 decode(float3 c) {
    if (g_hdr != 0) {
        return finite_or_zero(bt2020_to_bt709(pq_to_nits(c)) / max(g_white, 1.0));
    }
    return g_src_srgb != 0 ? saturate(c) : srgb_to_linear(c);
}

// The inverse of `decode`, in what the picture stores.
float3 encode(float3 lin) {
    if (g_hdr != 0) {
        return nits_to_pq(max(bt709_to_bt2020(lin), 0.0) * max(g_white, 1.0));
    }
    return linear_to_srgb(lin);
}

float4 load_src(int2 at) {
    int2 q = clamp(at, int2(0, 0), int2((int)g_src_w - 1, (int)g_src_h - 1));
    return g_src.Load(int3(q, 0));
}

// Local addition: a value for each pixel, spread evenly over its neighbours.
float spread(float2 p) {
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float3 stored(int2 at) {
    float3 c = load_src(at).rgb;
    // The usual UNORM view is already encoded. Skip the conversion for the entire dispatch.
    [branch] if (g_src_srgb != 0) return linear_to_srgb(c);
    return c;
}

// Local addition: a slope the title stored in steps, as a sky or haze, between them again. Only where nothing
// around is farther than one step away and hardly a neighbour differs: what is drawn there stays.
float3 without_steps(int2 p, float3 c) {
    float one = 1.0 / float(g_steps);
    float3 near = abs(stored(p + int2(1, 0)) - c) + abs(stored(p - int2(1, 0)) - c)
                + abs(stored(p + int2(0, 1)) - c) + abs(stored(p - int2(0, 1)) - c);
    [branch] if (all(near < 2.5 * one)) {
        float turn, side;
        sincos(6.2831853 * spread(float2(p) + float2(37.0, 17.0)), turn, side);
        float2 by = (8.0 + 88.0 * spread(float2(p))) * float2(side, turn);
        bool found = false;
        // Wide for a gentle slope, then closer for a steeper one.
        [loop] for (int i = 0; i < 2 && !found; ++i) {
            int2 a = int2(round(by));
            int2 b = int2(-a.y, a.x);
            float3 e = stored(p + a), w = stored(p - a), n = stored(p + b), s = stored(p - b);
            float3 most = max(max(abs(e - c), abs(w - c)), max(abs(n - c), abs(s - c)));
            found = all(most < 1.5 * one);
            if (found) {
                c = 0.25 * (e + w + n + s);
            }
            by *= 0.25;
        }
    }
    return c;
}

// Only unfiltered UNORM samples have exact codes. Share the transfer across
// all twelve detail probes, never the filtered centre or the temporal history.
groupshared float light[256];

float3 detail_sample(int2 at) {
    float3 c = load_src(at).rgb;
    if (g_hdr == 0 && g_steps == 255 && g_src_srgb == 0) {
        uint3 code = uint3(round(saturate(c) * 255.0));
        return float3(light[code.r], light[code.g], light[code.b]);
    }
    return decode(c);
}

float candy_log_y(int2 at) {
    return log2(max(dot(detail_sample(at), LUMA), 0.0001));
}

float3 candy_grade(int2 p, float3 original, float3 result, float motion, float shadowWeight, float4 nearLuma) {
    float3 c = result;
    float sourceY = max(dot(original, LUMA), 0.0001);
    [branch] if (FX(16) != 0 || FX(17) != 0 || FX(19) != 0) {
        float center = log2(sourceY);
        // Three scales: adjacent pixels, a diagonal ring for surface texture,
        // and a wider cross for midtone clarity. Bound the contribution of
        // the wider taps so sharp silhouettes cannot cast a distant halo.
        int r = g_src_h >= 1800 ? 4 : 2;
        int2 x = int2(1, 0), y = int2(0, 1);
        float4 nearY = log2(max(nearLuma, 0.0001));
        float4 ringY = float4(candy_log_y(p+r*(x+y)), candy_log_y(p-r*(x+y)),
                              candy_log_y(p+r*(x-y)), candy_log_y(p-r*(x-y)));
        int w = 3*r;
        float4 farY = float4(candy_log_y(p+w*x), candy_log_y(p-w*x),
                             candy_log_y(p+w*y), candy_log_y(p-w*y));
        float4 quarter = float4(0.25, 0.25, 0.25, 0.25);
        float fine = dot(center - nearY, quarter);
        float surface = dot(clamp(center - ringY, -1.0, 1.0), quarter);
        float broad = dot(clamp(center - farY, -0.5, 0.5), quarter);
        float mid = saturate((center + 8.0) / 9.0);
        float midWeight = 4.0 * mid * (1.0 - mid);
        float detail = FX(19) * fine + 0.9 * FX(16) * surface
                     + 0.7 * FX(17) * broad * midWeight;
        float4 edges = max(abs(center - nearY), abs(center - ringY));
        float edge = max(max(edges.x, edges.y), max(edges.z, edges.w));
        detail *= 1.0 - FX(21) * smoothstep(0.25, 1.6, edge);
        detail *= 1.0 - FX(22) * max(saturate(motion), shadowWeight);
        // Soft limit in stops. Fade the correction smoothly into true black.
        float limit = 0.75 * FX(20);
        detail *= limit / max(limit + abs(detail), 0.00001);
        c *= exp2(detail * smoothstep(0.0001, 0.004, sourceY));
    }

    // Remove a bounded neutral veil without compressing super-white light.
    float dark = max(min(c.r, min(c.g, c.b)), 0.0);
    float veil = FX(18) * min(0.5 * dark, 0.18);
    c -= max(1.0 - c, 0.0) * (veil / (1.0 - veil));
    float l = max(dot(c, LUMA), 0.0);
    float gain = exp2(clamp(log2(max(l, 0.00001) / 0.18) * (FX(29) - 1.0), -2.0, 2.0));
    gain *= 1.0 + FX(24) * (1.0 - smoothstep(0.0, 0.20, l));
    c *= gain;
    l *= gain;

    // Temperature is a photographic warm/cool adjustment around D65.
    // Keep brightness and negative wide-gamut components through the grade.
    [branch] if (FX(28) != 6500.0 && l > 0.00001) {
        float warmth = (FX(28) - 6500.0) / 3000.0;
        c *= float3(1.0 + 0.18 * warmth, 1.0, 1.0 - 0.22 * warmth);
        c *= l / max(dot(c, LUMA), 0.5 * l);
    }
    // Signed tint in linear light. Positive moves toward magenta.
    // Normalize per pixel to preserve luminance, including HDR highlights.
    [branch] if (FX(39) != 0.0 && l > 0.00001) {
        // Ease the correction above diffuse midtones to avoid pink highlights.
        float weight = 1.0 - 0.35 * smoothstep(0.35, 1.0, l);
        c.g *= exp2(-0.5 * FX(39) * weight);
        c *= l / max(dot(c, LUMA), 0.5 * l);
    }
    float high = max(c.r, max(c.g, c.b));
    float low = min(c.r, min(c.g, c.b));
    float muted = 1.0 - saturate((high - low) / max(high, 0.0001));
    float boost = FX(26) - 1.0 + FX(27) * muted * muted;
    if (g_hdr == 0 && FX(2) > 0.5 && boost > 0.0) {
        // Use the ungraded colour, so temperature and exposure never move the mask.
        // Taper the added chroma only. Black, neutral settings and desaturation stay intact.
        float3 hue = original / max(sourceY, 0.0001);
        float warm = smoothstep(0.06, 0.36, hue.r - hue.g)
                   * smoothstep(0.02, 0.20, hue.g - hue.b)
                   * (1.0 - smoothstep(0.95, 1.5, hue.r - hue.b))
                   * smoothstep(0.008, 0.06, sourceY);
        float lights = smoothstep(0.60, 1.0, max(sourceY, l));
        boost *= 1.0 - max(0.52 * warm, 0.80 * lights);
    }
    c += (c - l) * boost;

    // A continuous shoulder compresses bright stops without clipping at
    // paper white. Optional filmic toe and shoulder preserve middle gray.
    float peak = g_hdr != 0 ? max(1.0, g_peak / max(g_white, 1.0)) : 1.0;
    float over = max(l - 0.6, 0.0);
    float shoulder = 1.0 + FX(23) * over / (peak - 0.6);
    float mapped = l - over * (1.0 - 1.0 / shoulder);
    if (FX(30) > 0.5) {
        mapped *= (mapped + 0.015) / (mapped + 0.03) * (0.21 / 0.195);
        float knee = 0.55 * peak;
        float top = max(mapped - knee, 0.0);
        mapped -= top * top / (peak - knee + top);
    }
    if (l > 0.00001) c *= mapped / l;
    if (g_hdr == 0 && FX(2) > 0.5 && boost > 0.0) {
        // Keep the hue of bright signs. Ease only the extra chroma into the remaining
        // SDR headroom before a single channel clips. Do not desaturate the source.
        float headroom = max(1.0 - mapped, 0.0);
        float chroma = max(c.r, max(c.g, c.b)) - mapped;
        float base = chroma / (1.0 + boost);
        float room = max(headroom - base, 0.0);
        float extra = max(chroma - base, 0.0);
        if (extra > 0.75 * room) {
            float over = extra - 0.75 * room;
            float kept = room * (0.75 + 0.25 * over / max(over + 0.25 * room, 1e-6));
            c = mapped + (c - mapped) * ((base + kept) / max(chroma, 1e-6));
        }
    }
    c += FX(25) * 0.01 * (1.0 - smoothstep(0.0, 0.10, mapped));

    // Limit only newly introduced overshoot, never flatten source highlights.
    if (g_hdr != 0 && FX(31) > 0.5) {
        float srcMax = max(original.r, max(original.g, original.b));
        float dstMax = max(c.r, max(c.g, c.b));
        float ceiling = max(peak, srcMax);
        if (dstMax > ceiling) c *= ceiling / dstMax;
    }
    return c;
}

#ifndef CANDY_WIDE
// A single jitter sample can light up several reconstructed pixels at once.
// Test changes, not brightness: permanent markings and rough texture can be
// brighter than a glint. Pair samples along the entire rim to catch thin lines.
float compact_rise(int2 p, float2 dims, float rise, uint age, out bool moving, out bool localRise,
                   out bool textured, out bool scattered, out bool smallSpot) {
    float fall = 0.0;
    float extent = 0.0;
    int litPairs = 0;
    int core = 0;
    float oldSpot = 0.0;
    scattered = false;
    float lo = 1.0, hi = 0.0, change = 0.0, span = 0.0;
    static const int2 axes[4] = { int2(1,0), int2(0,1), int2(-1,0), int2(0,-1) };
    [loop] for (int i = 0; i < 4; ++i) {
        int2 axis = axes[i];
        // An area light 6-9 pixels across can fit inside the rim. Avoid
        // punching a dark hole in its centre when both sides light up.
        [unroll] for (int k = 1; k <= 2; ++k) {
            int2 a = p + (5 - k) * axis;
            int2 b = p - k * axis;
            float2 rawA = g_last_light.Load(int3(a, 0));
            float2 rawB = g_last_light.Load(int3(b, 0));
            float da = dot(g_src.Load(int3(a, 0)).rgb, LUMA) - rawA.x;
            float db = dot(g_src.Load(int3(b, 0)).rgb, LUMA) - rawB.x;
            uint2 other = (uint2)round(float2(rawA.y, rawB.y) * 255.0) & 127u;
            scattered = scattered || any((other != 0u) && (other != age));
            oldSpot = max(oldSpot, max(da < -0.1 ? rawA.x : 0.0, db < -0.1 ? rawB.x : 0.0));
            core += int(da > 0.068) + int(db > 0.068);
            span = max(span, min(da, db));
            fall = max(fall, -min(da, db));
        }
        // A particle can move over a still background without a useful
        // motion vector. Look for its old position fading at the same time.
        int2 tangent = int2(-axis.y, axis.x);
        [loop] for (int block = 0; block < 4; ++block) {
            float2 uv = (float2(p) + 0.5 + (1.5 + 2 * (block & 1)) * axis
                       + (1.5 + (block & 2)) * tangent) / dims;
            float2 blockLight = g_last_light.SampleLevel(g_linear, uv, 0);
            float prior = blockLight.x;
            // The four taps contribute equal weights. If they all faded
            // together, each contributes either zero or the centre's age.
            // Reconstruct their sum modulo the pending bit. A different sum
            // signals independent flashes rather than a single blinking area.
            uint sum = (uint)round(blockLight.y * (4.0 * 255.0)) & 127u;
            scattered = scattered || (sum != 0u && all(sum != ((age * uint4(1,2,3,4)) & 127u)));
            fall = max(fall, prior - dot(g_src.SampleLevel(g_linear, uv, 0).rgb, LUMA));
        }
        [loop] for (int j = -5; j < 5; j += 2) {
            float2 uv = (float2(p + 5 * axis) + 0.5 + (j + 0.5) * tangent) / dims;
            float2 samplePair = g_last_light.SampleLevel(g_linear, uv, 0);
            float prior = samplePair.x;
            uint pairState = (uint)round(samplePair.y * (2.0 * 255.0)) & 127u;
            scattered = scattered || (pairState != 0u && pairState != age && pairState != ((age * 2u) & 127u));
            float now = dot(g_src.SampleLevel(g_linear, uv, 0).rgb, LUMA);
            lo = min(lo, prior);
            hi = max(hi, prior);
            // A thin line can touch just one pixel of a pair, even
            // at a corner or a line end. A fading neighbour is fine.
            [branch] if (now - prior > 0.25 * rise) {
                litPairs++;
                float2 mid = lerp((float2(p) + 0.5) / dims, uv, 0.6);
                float delta = dot(g_src.SampleLevel(g_linear, mid, 0).rgb, LUMA)
                            - g_last_light.SampleLevel(g_linear, mid, 0).x;
                extent = max(extent, min(delta, now - prior));
            }
            change = max(change, abs(now - prior) / max(0.5, 1.0 - prior));
        }
    }
    // Leave flat backgrounds to the conservative point filter below.
    // Independent grain in successive frames can differ by twice its
    // amplitude. It must not be mistaken for a departing light.
    moving = fall > max(0.10, 0.13 * rise);
    float grain = smoothstep(0.035, 0.085, hi - lo);
    // Allow unrelated changes on a few of the 20 perimeter pairs.
    // Flat backgrounds and changes spanning the rim are not road sparkle.
    smallSpot = core <= 2 && oldSpot > dot(g_src.Load(int3(p, 0)).rgb, LUMA) - 0.10;
    textured = hi - lo > 0.025 && litPairs < 9;
    localRise = grain > 0.0 && extent < 0.37 * rise && span < 0.60 * rise;
    // Give midtone glints a little noise tolerance. Keep the rim threshold
    // proportional on faint lines, even on a dark background.
    float scale = max(rise, min(0.65, 1.65 * rise));
    return grain * (1.0 - smoothstep(0.12, 0.23, max(change, span) / scale));
}

float glint_weight(int2 p, float2 dims, float2 delta, float y, float pastY, float baseY, float4 nearY, float single,
                   float raw, out float hold, out uint memory) {
    memory = 0;
    hold = 0.0;
    // Limit only the excess over the previous light. This keeps brighter peaks
    // brighter and lets a sustained light settle quickly, even at full strength.
    float excess = saturate(1.0 - max(pastY + 0.075, 1.6 * pastY) / max(y, 0.0001));
    float weight = max(single, min(0.65, 3.2 * FX(32)) * saturate(7.0 * FX(33)) * excess);
    float still = 1.0 - smoothstep(0.20, 1.0, length(delta * dims));
    [branch] if (still > 0.0 && all(p >= 3) && all(p + 3 < int2(dims))) {
        // Compare unfiltered input with unfiltered input. Reusing the damped
        // output here would keep a newly switched-on lamp dark indefinitely.
        float2 prior = g_last_light.Load(int3(p, 0));
        float rise = raw - prior.x;
        // Watch the falling edge too: a reflection can stay high for several
        // samples and its rise can coincide with a neighbour fading out.
        uint state = (uint)round(prior.y * 255.0);
        bool fixedPixel = still == 1.0;
        // RG8.y: 0 is unmarked, 1..96 count down since a drop, 97..105
        // count consecutive held samples. Bit 7 protects an initial ramp.
        // Leave an alternating light alone until there was a quiet interval.
        if (state == 105u) return 0.0;
        bool held = state > 96u && state < 105u;
        uint age = held ? 94u : (state & 127u);
        if (fixedPixel) {
            uint renewed = age > 0u && age < 95u ? 94u : 96u;
            memory = rise < -0.06 ? renewed : max(age, 1u) - 1u;
        }
        float strength = saturate(5.0 * FX(32)) * saturate(7.0 * FX(33));
        [branch] if (fixedPixel && held && y > pastY + max(0.030, pastY * 0.20)) {
            // Release a flat or steadily rising lamp. Only follow a varying
            // bright cluster, never indefinitely or across motion and cuts.
            float adjacent = 0.0;
            int stable = 0;
            int ramp = 0;
            static const int2 crossTap[4] = { int2(1,0), int2(-1,0), int2(0,1), int2(0,-1) };
            [unroll] for (int k = 0; k < 4; ++k) {
                int2 q = p + crossTap[k];
                float priorTap = g_last_light.Load(int3(q, 0)).x;
                float d = dot(g_src.Load(int3(q, 0)).rgb, LUMA) - priorTap;
                ramp += abs(d - rise) < 0.012 && abs(priorTap - prior.x) < 0.012;
                adjacent = max(adjacent, abs(d));
                stable += abs(d) <= 0.043;
            }
            if (rise > 0.08 && ((ramp >= 2 && ramp + stable == 4) || adjacent < 0.012)) return 0.0;
            if (max(adjacent, abs(rise)) > 0.043) {
                memory = state + 1u;
                hold = strength * (1.0 - 0.06 * smoothstep(99.0, 105.0, float(state)));
                return 0.0;
            }
        }
        // The second rise belongs to a sustained light, including
        // the ordinary point filter further down.
        if (rise <= 0.015 || (state & 128u) != 0) return 0.0;
        if (weight <= 0.0 && rise <= 0.06) return single;
        // Subpixel reprojection can mix a steady point with its dark neighbour.
        // Require a new light at this screen position as well.
        if (dot(srgb_to_linear(g_history.Load(int3(p, 0)).rgb), LUMA) >= 0.75 * y)
            return 0.0;
        float3 rim = 0.0;
        float3 previous = 0.0;
        float speed = 0.0;
        // Test the whole perimeter, including shallow diagonals. Also protect
        // the centre of 4-5 pixel lights that do not quite reach that perimeter.
        static const int2 axes[4] = { int2(1,0), int2(0,1), int2(-1,0), int2(0,-1) };
        [unroll] for (int i = 0; i < 4; ++i) {
            int2 axis = axes[i];
            int2 q = p + 3 * axis;
            [unroll] for (int j = -3; j < 3; ++j) {
                rim = max(rim, g_src.Load(int3(q + j * int2(-axis.y, axis.x), 0)).rgb);
            }
            if (all(nearY > 0.6 * baseY))
                rim = max(rim, g_src.Load(int3(p + 2 * axis, 0)).rgb);
            previous = max(previous, g_history.Load(int3(q, 0)).rgb);
            int2 cell = int2((float2(q) + 0.5) * float2(g_mv_size) / dims);
            float2 v = g_motion.Load(int3(cell, 0)) * g_mv_scale * dims / float2(g_mv_size);
            speed = max(speed, all((asuint(v) & 0x7f800000u) != 0x7f800000u) ? dot(v, v) : 1.0);
        }
        [branch] if (rise > 0.06 && speed < 1.0 && all(p >= 5) && all(p + 5 < int2(dims))) {
            bool moving, localRise, textured, scattered, smallSpot;
            float isolatedRise = compact_rise(p, dims, rise, age, moving, localRise, textured, scattered, smallSpot);
            bool4 same = abs(nearY - baseY) < 0.0035 * max(baseY, 0.10);
            bool spot = any(same.xy) && any(same.zw);
            // Equal luma alone is common in sunlit grains. Check the actual
            // colour for a line and require a flat core for a moving spot.
            bool lineEnd = all(abs(rim - g_src.Load(int3(p, 0)).rgb) < 0.0001);
            bool4 equal = abs(nearY - baseY) < 0.035 * max(baseY, 0.10);
            bool uniformSpot = any(equal.xy) && any(equal.zw);
            if (fixedPixel && speed <= 0.04) {
                bool coherent = (moving && uniformSpot && smallSpot) || lineEnd || (!scattered && !localRise);
                if (memory != 0 && age < 96u && textured && !coherent) {
                    memory = 97u;
                    hold = strength;
                    return 0.0;
                }
                if (localRise && !spot && !lineEnd && rise > 0.12) memory |= 128u;
            }
            if (moving) return 0.0;
            hold = strength * smoothstep(0.06, 0.18, rise) * isolatedRise
                * still * (1.0 - smoothstep(0.04, 1.0, speed));
        }
        // The channel maxima give a conservative upper bound with one decode
        // per picture. History is already graded, compare it to the graded light.
        float peak = dot(g_src_srgb != 0 ? rim : srgb_to_linear(rim), LUMA);
        float oldPeak = dot(srgb_to_linear(previous), LUMA);
        float continuation = max(peak / max(baseY, 0.0001), oldPeak / max(y, 0.0001));
        float compact = 1.0 - smoothstep(0.52, 0.90, continuation);
        return lerp(single, weight * compact, still * (1.0 - smoothstep(0.04, 1.0, speed)));
    }
    return single;
}
#endif

void resolve_pass(uint2 tid) {
    if (tid.x >= g_src_w || tid.y >= g_src_h) {
        return;
    }
    float4 source = g_src.Load(int3(tid, 0));
#ifndef CANDY_WIDE
    float raw = dot(source.rgb, LUMA);
    uint memory = 0;
#endif
    bool soft = g_steps != 0 && FX(5) > 0.5;
    [branch] if (soft) {
        [branch] if (g_src_srgb != 0) source.rgb = linear_to_srgb(source.rgb);
        source.rgb = without_steps(int2(tid), source.rgb);
        [branch] if (g_src_srgb != 0) source.rgb = srgb_to_linear(source.rgb);
    }
    float3 original = decode(source.rgb);
    float3 before = max(original, 0.0);
    float3 result = before;
    [branch] if (g_mode == 1) {
        float3 made = g_neural.Load(int3(tid, 0)).rgb;
        result = max(g_hdr != 0 ? decode(made) : srgb_to_linear(made), 0.0);
    }
    // CandyFX: blend only the chroma introduced by NR, preserving its luma.
    // The remaining controls are relative to unity in linear light, before
    // the stock HDR highlight guard and wide-gamut restoration.
    if (FX(14) > 0.5) {
    float baseY = dot(before, LUMA);
    float2 dims = float2(g_src_w, g_src_h);
    float2 coord = (float2(tid) + 0.5) / dims;
    float2 mvSize = max(float2(g_mv_size), 1.0);
    float2 delta = g_motion.Load(int3(int2(coord * mvSize), 0)) * g_mv_scale / mvSize;
    bool valid_vector = all((asuint(delta) & 0x7f800000u) != 0x7f800000u);
    if (!valid_vector) delta = 0.0;
    float motion = smoothstep(0.5, 14.0, length(delta * dims));
    [branch] if (g_mode == 1) {
        // Skin-colored midtones are a soft color mask, not a face detector.
        float3 chroma = before / max(baseY, 0.0001);
        float skin = smoothstep(0.01, 0.16, chroma.r - chroma.g)
                   * smoothstep(0.0, 0.12, chroma.g - chroma.b)
                   * (1.0 - smoothstep(0.5, 1.1, chroma.r - chroma.b))
                   * smoothstep(0.005, 0.06, baseY);
        float protect = (1.0 - skin * FX(34)) * (1.0 - motion * FX(37))
                      * (1.0 - smoothstep(0.55, 1.25, baseY) * FX(35));
        result = lerp(before, result, protect);
    }
    float y = max(dot(result, LUMA), 0.0);
    float3 sourceHue = baseY > 0.0001 ? before * (y / max(baseY, 0.0001)) : y.xxx;
    result = lerp(sourceHue, result, g_color);
    if (FX(36) > 0.5) {
        float bound = 0.025 + 0.35 * y;
        result = sourceHue + clamp(result - sourceHue, -bound, bound);
    }
    float gain = lerp(g_shadow, g_light, smoothstep(0.025, 0.55, y));
    float shift = (g_warm - g_cool) * 0.5;
    float3 tint = float3(1.0 + shift, 1.0, 1.0 - shift);
    result *= tint / dot(tint, LUMA);
    float shadowWeight = 0.0;
    float isolated = 0.0;
    float4 around = 0.0; // luma of the direct neighbours, for candy_grade too
    bool spatial = g_local != 1.0 || g_clarity != 1.0 || FX(32) > 0.0;
    [branch] if (spatial || FX(16) != 0 || FX(17) != 0 || FX(19) != 0) {
        int2 p = int2(tid);
        float3 east = detail_sample(p + int2(1,0));
        float3 west = detail_sample(p - int2(1,0));
        float3 north = detail_sample(p + int2(0,1));
        float3 south = detail_sample(p - int2(0,1));
        float3 nearMean = (east + west + north + south) * 0.25;
        around = float4(dot(east,LUMA), dot(west,LUMA), dot(north,LUMA), dot(south,LUMA));
        if (spatial) {
            float peak = max(max(around.x, around.y), max(around.z, around.w));
            float low = min(min(around.x, around.y), min(around.z, around.w));
            // Reuse the clarity taps. Leave high-contrast boundaries and deep black alone.
            float span = (max(peak,baseY) - min(low,baseY)) / (0.012 + baseY);
            shadowWeight = saturate(3.0 * FX(32)) * (1.0 - smoothstep(0.018, 0.09, baseY))
                         * (1.0 - smoothstep(0.18, 0.55, span)) * smoothstep(0.0004, 0.003, baseY);
            // An isolated peak must also be new relative to the reprojected picture.
            isolated = smoothstep(0.14, 0.45, baseY - 4.0 * max(peak, 0.0)) * min(0.45, FX(32) * 2.0);
            float surround = max(0.0, dot(nearMean, LUMA));
            float edge = (baseY - surround) / (0.02 + baseY + surround);
            result = lerp(result, before, FX(32) * smoothstep(0.04, 0.55, abs(edge)));
            gain *= 1.0 + (g_clarity - 1.0) * edge;
            gain *= 1.0 + (g_local - 1.0) * (0.18 - surround) / (0.18 + surround);
        }
    }
    result *= gain;
    result = candy_grade(int2(tid), before, result, motion, shadowWeight, around);
    // Reproject only valid, matching history and limit its influence at
    // disocclusions. The history texture is always read without sRGB decode.
    float2 prev = coord + delta;
    [branch] if (g_history_valid != 0 && FX(33) > 0 && all(prev >= 0.0) && all(prev < 1.0)) {
        float3 packed = g_history.SampleLevel(g_linear, prev, 0).rgb;
        float3 past = g_hdr != 0 ? decode(packed) : srgb_to_linear(packed);
        float still = 1.0 - motion;
        // Cap suppression even at maximum strength so a persistent lamp recovers.
        float flash = isolated * still * (1.0 - smoothstep(0.08, 0.35, dot(past, LUMA) / max(baseY, 0.0001)));
#ifdef CANDY_WIDE
        result *= 1.0 - flash * saturate(FX(33) * 6.0);
#else
        float damp = flash * saturate(FX(33) * 6.0);
        float hold = 0.0;
        [branch] if (g_hdr == 0 && g_mode == 2 && g_steps == 255 && g_steady_vectors > 0.5 && valid_vector && FX(32) > 0.0) {
            damp = glint_weight(int2(tid), dims, delta, dot(result, LUMA), dot(past, LUMA), baseY, around, damp, raw, hold, memory);
        }
        result = lerp(result * (1.0 - damp), past, hold);
#endif
        float3 diff = past - result;
        float limit = 0.008 + 0.12 * max(0.0, dot(result, LUMA));
        float matchWeight = 1.0 - smoothstep(limit, 3.0 * limit, max(abs(diff.x),max(abs(diff.y),abs(diff.z))));
        result += clamp(diff, -limit, limit) * (min(FX(33) * (1.0 + 2.0 * shadowWeight), 0.85) * matchWeight * still);
    }
    }
    if (g_hdr != 0) {
        // Brightening is held to `g_max_ratio` of the pixel's light (plus
        // a floor): a highlight in a part the model brightened as a whole.
        float was = dot(before, LUMA);
        float now = dot(max(result, 0.0), LUMA);
        float most = was * g_max_ratio + 0.02;
        if (now > most) {
            result *= most / now;
        }
    }
    // Colour outside BT.709, which the proxy cannot hold, is kept as it was.
    result += min(original, 0.0);
    float3 shown = encode(finite_or_zero(result));
    if (soft) {
        // Between two steps, as many pixels of either as it takes.
        float3 by = float3(spread(float2(tid)), spread(float2(tid) + float2(5.0, 59.0)), spread(float2(tid) + float2(83.0, 11.0)));
        shown += (by - 0.5) / float(g_steps);
    }
#ifndef CANDY_WIDE
    g_next_light[tid] = float2(raw, float(memory) / 255.0);
#endif
    g_dst[tid] = float4(shown, source.a);
}

[numthreads(8, 8, 1)]
void main(uint3 tid : SV_DispatchThreadID, uint thread : SV_GroupIndex) {
    if (g_hdr == 0 && g_steps == 255 && g_src_srgb == 0) {
        [unroll] for (uint k = 0; k < 256; k += 64) {
            uint i = k + thread;
            light[i] = srgb_to_linear(float(i) / 255.0).x;
        }
        GroupMemoryBarrierWithGroupSync();
    }
    resolve_pass(tid.xy);
}
