// Adapted from NEAT v0.2.0 (clemthohere/NEAT-Xbox-compatibility-layer), GPL-3.0-or-later.
#include "neat_sun_blur.hlsli"

uint raw_sun_word(uint word)
{
    if ((word & 0xff00u) == 0x0f00u)
    {
        return word;
    }
    if ((word & 0x8000u) != 0u)
    {
        return (word == 0xffffu) ? 0x0fffu : 0x0f00u;
    }
    return word;
}

float raw_sun_vis(uint word)
{
    uint rw = raw_sun_word(word);
    float root = float(rw & 255u) * asfloat(0x3b808081u);
    return root * root;
}

bool is_sss_kind(uint kind)
{
    return ((0x001c0080u >> kind) & 1u) != 0u;
}

[WaveSize(32)]
[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex)
{
#if SUN_BLUR_AXIS == 0
    const int2 axis = int2(1, 0);
#else
    const int2 axis = int2(0, 1);
#endif
    uint2 pixel = group.xy * 8u + uint2(lane & 7u, lane >> 3u);
    uint view_table = ud[1].x;
    uint pass_table = ud[1].y;

    Texture2D<uint4> words = ResourceDescriptorHeap[table_slot(pass_table, 0x40u)];
    RWTexture2D<float4> words_out = ResourceDescriptorHeap[table_slot(pass_table, 0xa0u)];
    uint word = words.Load(int3(pixel, 0)).x;

    Constants pass = constants_of(table_entry(pass_table, 0x00u), true);
    int2 size = int2(constant2(pass, 0x44u));
    bool on_screen = (int(pixel.x) < size.x) && (int(pixel.y) < size.y);

    Texture2D<float4> kind_tex = ResourceDescriptorHeap[table_slot(view_table, 0x3c0u)];
    uint kind = on_screen ? (31u & uint(255.0f * kind_tex.Load(int3(pixel, 0)).w)) : 0u;
    bool is_sss = on_screen && is_sss_kind(kind);

    bool wave_has_sss = WaveActiveAnyTrue(is_sss);
    if (!wave_has_sss)
    {
#if SUN_BLUR_AXIS == 1
        word = raw_sun_word(word);
#endif
        words_out[pixel] = asfloat(word).xxxx;
        return;
    }

    if (!is_sss)
    {
#if SUN_BLUR_AXIS == 1
        word = raw_sun_word(word);
#endif
        words_out[pixel] = asfloat(word).xxxx;
        return;
    }

    Texture2D<float4> depths = ResourceDescriptorHeap[table_slot(pass_table, 0x60u)];
    float center_depth = depths.Load(int3(pixel, 0)).x;
    if (center_depth == 0.0f)
    {
#if SUN_BLUR_AXIS == 1
        word = raw_sun_word(word);
#endif
        words_out[pixel] = asfloat(word).xxxx;
        return;
    }

    float depth_base = constant(pass, 0x0cu) + 1.0f;
    float inv0 = abs(depth_base - center_depth);
    float to_relative = (inv0 > 1.0e-12f) ? rcp(inv0) : 0.0f;

    Texture2D<float4> normals = ResourceDescriptorHeap[table_slot(view_table, 0x680u)];
    float3 n0 = decode_normal(normals.Load(int3(pixel, 0)));
    Constants view = constants_of(table_entry(pass_table, 0xc0u), false);
    float facing = abs(dot(n0, constant3(view, 0xa0u)));
    float tolerance = max(mad(1.0f - facing, asfloat(0x3b8f5c29u), asfloat(0x3a23d70au)), 0.0015f);

    int2 p = int2(pixel);
    int2 last = max(size - int2(1, 1), int2(0, 0));
    float b1 = inverse_distance(depths, depth_base, clamp(p - axis, int2(0, 0), last)) * to_relative - 1.0f;
    float b2 = inverse_distance(depths, depth_base, clamp(p - 2 * axis, int2(0, 0), last)) * to_relative - 1.0f;
    float a1 = inverse_distance(depths, depth_base, clamp(p + axis, int2(0, 0), last)) * to_relative - 1.0f;
    float a2 = inverse_distance(depths, depth_base, clamp(p + 2 * axis, int2(0, 0), last)) * to_relative - 1.0f;
    bool b_plane = abs(b2 - 2.0f * b1) < tolerance;
    bool a_plane = abs(a2 - 2.0f * a1) < tolerance;
    float slope_b = -0.5f * b2;
    float slope_a = 0.5f * a2;
    float slope = (a_plane && (!b_plane || abs(slope_a) < abs(slope_b))) ? slope_a : (b_plane ? slope_b : 0.0f);

    static const float GAUSS[4] = { 0.90184999f, 0.66151464f, 0.39464787f, 0.19152915f };
    float sum_vis = raw_sun_vis(word);
    float sum_w = 1.0f;

    [unroll]
    for (int dist = 1; dist <= 4; dist++)
    {
        float limit = float(dist) * tolerance;
        float gw = GAUSS[dist - 1];
        [unroll]
        for (int side = -1; side <= 1; side += 2)
        {
            int2 at = p + side * dist * axis;
            if (at.x >= 0 && at.x < size.x && at.y >= 0 && at.y < size.y)
            {
                uint tap_kind = 31u & uint(255.0f * kind_tex.Load(int3(at, 0)).w);
                if (tap_kind == kind)
                {
                    float tap_depth = depths.Load(int3(at, 0)).x;
                    if (tap_depth != 0.0f)
                    {
                        float change = abs(depth_base - tap_depth) * to_relative - 1.0f;
                        float err = min(abs(change), abs(change - float(side * dist) * slope));
                        if (err < limit)
                        {
                            float3 tap_n = decode_normal(normals.Load(int3(at, 0)));
                            float nw = saturate((dot(n0, tap_n) - 0.70f) * 3.3333333f);
                            float w = gw * nw;
                            if (w > 0.0f)
                            {
                                sum_vis = mad(raw_sun_vis(words.Load(int3(at, 0)).x), w, sum_vis);
                                sum_w += w;
                            }
                        }
                    }
                }
            }
        }
    }

    float out_vis = sum_vis / sum_w;
    uint out_word = 0x0f00u | uint(mad(255.0f, sqrt(saturate(out_vis)), 0.5f));
    words_out[pixel] = asfloat(out_word).xxxx;
}
