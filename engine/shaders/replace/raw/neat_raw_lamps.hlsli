// Adapted from NEAT v0.2.0 (clemthohere/NEAT-Xbox-compatibility-layer), GPL-3.0-or-later.
#ifndef RAW_LAMPS_HLSLI
#define RAW_LAMPS_HLSLI

#ifndef LAMP_RAW
#define LAMP_RAW 0
#endif
#ifndef LAMP_EVERY
#define LAMP_EVERY 1
#endif

#if LAMP_RAW
#define LAMP_NOISE(old, pixel, light, frame) lamp_noise_index(pixel, light, frame)
#define LAMP_SPREAD(same, old) ((!(same)) || (old))
#define LAMP_CONST(agree, value, mean, prev, rays) lamp_constant(agree, value, mean, prev, rays)
#else
#define LAMP_NOISE(old, pixel, light, frame) (old)
#define LAMP_SPREAD(same, old) (old)
#define LAMP_CONST(agree, value, mean, prev, rays) (value)
#endif
#if LAMP_RAW && LAMP_EVERY
#define LAMP_PIXEL(p, own) ((((lamp_done >> (p)) & 1u) != 0u) ? ((((lamp_rays >> (p)) & 1u) != 0u) ? 1065353216u : 0u) : (own))
#define LAMP_COUNT countbits(lamp_done)
#else
#define LAMP_PIXEL(p, own) (own)
#define LAMP_COUNT 1u
#endif

uint lamp_noise_index(uint2 pixel, uint light, uint frame)
{
    uint k = frame >> 3u;
    uint x = (pixel.x + k * 97u + light * 59u) & 127u;
    uint y = (pixel.y + k * 73u + light * 37u) & 127u;
    return ((frame & 7u) << 14u) | (y << 7u) | x;
}

uint lamp_prev_value(uint table1, bool casts, uint slot, uint2 tile)
{
    if (!casts || (slot >= 511u))
    {
        return 4294967295u;
    }
    uint bounds = reset_slot(table1, 128u);
    uint offsets = reset_slot(table1, 160u);
    uint x = tile.x << 3u;
    if ((reset_load(bounds, slot << 3u) > x) || (reset_load(bounds, (slot << 3u) + 4u) < x))
    {
        return 4294967295u;
    }
    int px = int(reset_load(offsets, slot << 3u) + x);
    int py = int(reset_load(offsets, (slot << 3u) + 4u) + (tile.y << 3u));
    Texture2D<float4> last = ResourceDescriptorHeap[min(reset_slot(table1, 320u), 999999u)];
    uint w, h;
    last.GetDimensions(w, h);
    int tx = px / 8;
    int ty = py / 8;
    if ((px < 0) || (py < 0) || (uint(tx) >= w) || (uint(ty) >= h))
    {
        return 4294967295u;
    }
    return asuint(last.Load(int3(tx, ty, 0)).x);
}

uint lamp_constant(bool agree, uint value, float mean, uint prev, uint rays)
{
    if (!agree)
    {
        return clamp(uint(mad(mean, 255.0f, 0.5f)), 1u, 254u);
    }
    return value;
}

#endif
