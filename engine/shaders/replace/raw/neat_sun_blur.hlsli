// Adapted from NEAT v0.2.0 (clemthohere/NEAT-Xbox-compatibility-layer), GPL-3.0-or-later.
#ifndef SUN_BLUR_CONSOLE
#define SUN_BLUR_CONSOLE 0
#endif

#ifndef SUN_BLUR_KEEP_COUNT
#define SUN_BLUR_KEEP_COUNT 0
#endif

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };

ByteAddressBuffer table_lists : register(t252, space1);
ByteAddressBuffer view_shifts : register(t253, space1);

SamplerState samp0 : register(s0, space0);

static const uint NULL_SLOT = 999999u;
static const uint HEAP_VIEW_SLOT = 606783u;

uint table_entry(uint table, uint b) { return table_lists.Load(((table + b) >> 5u) << 2u); }
uint table_slot(uint table, uint b) { return min(table_entry(table, b), NULL_SLOT); }

struct Constants { uint slot; uint first; };
Constants constants_of(uint entry, bool structured)
{
    bool placed = (entry >> 31u) != 0u;
    Constants c;
    c.slot = min(placed ? HEAP_VIEW_SLOT : entry, NULL_SLOT);
    c.first = placed ? (entry << 4u) : 0u;
    if (structured && !placed)
    {
        c.first = view_shifts.Load(min(entry, 2097151u) << 2u);
    }
    return c;
}
float constant(Constants c, uint off)
{
    ByteAddressBuffer b = ResourceDescriptorHeap[c.slot];
    return asfloat(b.Load(c.first + off));
}
float2 constant2(Constants c, uint off)
{
    ByteAddressBuffer b = ResourceDescriptorHeap[c.slot];
    return asfloat(b.Load2(c.first + off));
}
float3 constant3(Constants c, uint off)
{
    ByteAddressBuffer b = ResourceDescriptorHeap[c.slot];
    return asfloat(b.Load3(c.first + off));
}

float3 decode_normal(float4 texel)
{
    uint3 b = uint3(255.0f * texel.gba);
    uint bits = b.x | (b.y << 8u) | (b.z << 16u);
    float2 e = float2(bits & 0xfffu, (bits >> 12u) & 0xfffu) * asfloat(0x39800801u) * 2.0f - 1.0f;
    float z = 1.0f - abs(e.x) - abs(e.y);
    float t = saturate(-z);
    e.x += e.x >= 0.0f ? -t : t;
    e.y += e.y >= 0.0f ? -t : t;
    float3 n = float3(e, z);
    return n * rsqrt(dot(n, n));
}

float axis_radius(float wide, float3 normal, float3 image_axis)
{
    float c = abs(dot(normal, image_axis));
    float series = mad(-asfloat(0x3e593484u), c, asfloat(0x3fc90da4u));
    series = mad(asfloat(0x3d981627u), c * c, series);
    series = mad(-asfloat(0x3c996e30u), c * (c * c), series);
    float angle = sqrt(saturate(1.0f - c)) * series;
    float narrowed = wide * (asfloat(0x3f22f983u) * angle);
    return mad(0.25f, wide - narrowed, narrowed);
}

float inverse_distance(Texture2D<float4> depths, float base, int2 at) { return abs(base - depths.Load(int3(at, 0)).x); }

struct Sum
{
    float weight;
    float light;
    float count;
    float least_count;
    float weight_count0;
};

void add_tap(inout Sum sum, uint value, float weight, bool may_reset)
{
    float root = float(value & 255u) * asfloat(0x3b808081u);
    float light = root * root;
    float count = float((value >> 8u) & 15u);
    sum.weight += weight;
    sum.light = mad(light, weight, sum.light);
    sum.count = mad(count, weight, sum.count);
    if (may_reset)
    {
        sum.least_count = min(sum.least_count, count);
    }
    sum.weight_count0 += count == 0.0f ? weight : 0.0f;
}

struct Blur
{
    uint2 pixel;
    bool on_screen;
    bool blurred;
    float mean;
    float widest;
};

Blur sun_blur(uint2 pixel)
{
#if SUN_BLUR_AXIS == 0
    const int2 axis = int2(1, 0);
#else
    const int2 axis = int2(0, 1);
#endif
    uint view_table = ud[1].x;
    uint pass_table = ud[1].y;

    Blur result;
    result.pixel = pixel;
    result.blurred = false;
    result.mean = 0.0f;
    result.widest = 0.0f;

    Constants pass = constants_of(table_entry(pass_table, 0x00u), true);
    float2 uv = (float2(pixel) + 0.5f) * constant2(pass, 0x4cu);
    result.on_screen = uv.x >= 0.0f && uv.x < 1.0f && uv.y >= 0.0f && uv.y < 1.0f;
    if (!result.on_screen)
    {
        return result;
    }

    Texture2D<uint4> values = ResourceDescriptorHeap[table_slot(pass_table, 0x40u)];
    uint value = values.Load(int3(pixel, 0)).x;

    Texture2D<float4> radius_map = ResourceDescriptorHeap[table_slot(pass_table, 0x20u)];
    float wide = 48.0f * radius_map.SampleLevel(samp0, uv, 0.0f).x;

    Constants view = constants_of(table_entry(pass_table, 0xc0u), false);
    float radius = 0.0f;
    float facing = 0.0f;
    if (wide >= 0.5f)
    {
        Texture2D<float4> normals = ResourceDescriptorHeap[table_slot(view_table, 0x680u)];
        float3 normal = decode_normal(normals.Load(int3(pixel, 0)));
        facing = abs(dot(normal, constant3(view, 0xa0u)));
#if SUN_BLUR_AXIS == 0
        radius = axis_radius(wide, normal, constant3(view, 0x80u));
#else
        radius = axis_radius(wide, normal, constant3(view, 0x90u));
        result.widest = max(axis_radius(wide, normal, constant3(view, 0x80u)), radius);
#endif
    }

    if (radius >= 0.5f)
    {
        result.blurred = true;
        radius = min(48.0f, radius);
        int reach = int(ceil(radius));

        Texture2D<float4> depths = ResourceDescriptorHeap[table_slot(pass_table, 0x60u)];
        float depth_base = constant(pass, 0x0cu) + 1.0f;
        float to_relative = rcp(inverse_distance(depths, depth_base, pixel));
        float tolerance = mad(1.0f - facing, asfloat(0x3b8f5c29u), asfloat(0x3a23d70au));

        float slope = 0.0f;
        float plane_radius = 0.0f;
#if !SUN_BLUR_CONSOLE
        if (reach > 1)
        {
            int2 p = int2(pixel);
            float behind1 = inverse_distance(depths, depth_base, p - axis) * to_relative - 1.0f;
            float behind2 = inverse_distance(depths, depth_base, p - 2 * axis) * to_relative - 1.0f;
            float ahead1 = inverse_distance(depths, depth_base, p + axis) * to_relative - 1.0f;
            float ahead2 = inverse_distance(depths, depth_base, p + 2 * axis) * to_relative - 1.0f;
            bool behind_is_plane = abs(behind2 - 2.0f * behind1) < tolerance;
            bool ahead_is_plane = abs(ahead2 - 2.0f * ahead1) < tolerance;
            float slope_behind = -0.5f * behind2;
            float slope_ahead = 0.5f * ahead2;
            bool use_ahead = ahead_is_plane && (!behind_is_plane || abs(slope_ahead) < abs(slope_behind));
            slope = use_ahead ? slope_ahead : slope_behind;

            if (behind_is_plane || ahead_is_plane)
            {
#if SUN_BLUR_AXIS == 0
                float projection = constant(view, 0x40u);
                float half_size = 0.5f * constant(pass, 0x44u);
                float screen = uv.x * 2.0f - 1.0f;
#else
                float projection = constant(view, 0x54u);
                float half_size = 0.5f * constant(pass, 0x48u);
                float screen = uv.y * 2.0f - 1.0f;
#endif
                float d = slope * half_size * projection;
                float d_s = slope * half_size * screen;
                plane_radius = min(radius, wide * rsqrt(d * d + (1.0f - d_s) * (1.0f - d_s)));
            }
        }
#endif
        int console_spacing = radius < 4.0f ? 1 : (radius < 16.0f ? 2 : 3);
#if SUN_BLUR_CONSOLE
        int spacing = console_spacing;
#else
        const int spacing = 1;
#endif

        Sum sum = (Sum)0;
        sum.least_count = 15.0f;
        add_tap(sum, value, saturate(radius), true);
        int console_next = console_spacing;
        for (int distance = spacing; distance < reach; distance += spacing)
        {
            float limit = float(distance) * tolerance;
            float weight = saturate(radius - float(distance));
            float plane_weight = saturate(plane_radius - float(distance));
            bool console_place = distance == console_next;
            console_next += console_place ? console_spacing : 0;
            [unroll]
            for (int side = -1; side <= 1; side += 2)
            {
                int2 at = int2(pixel) + side * distance * axis;
                float change = inverse_distance(depths, depth_base, at) * to_relative - 1.0f;
                float tap_weight = weight;
                bool may_reset = console_place;
                if (!(abs(change) < limit))
                {
                    may_reset = false;
                    tap_weight = abs(change - float(side * distance) * slope) < limit ? plane_weight : 0.0f;
                }
                if (tap_weight > 0.0f)
                {
                    add_tap(sum, values.Load(int3(at, 0)).x, tap_weight, may_reset);
                }
            }
        }

        float scale = rcp(sum.weight);
        result.mean = sum.light * scale;
        uint average = uint(mad(sum.count, scale, 0.5f));
#if SUN_BLUR_KEEP_COUNT
        bool restart = ((value >> 8u) & 15u) == 0u || sum.weight_count0 > 0.25f * sum.weight;
        uint count = restart ? 0u : max(1u, average);
#else
        uint count = sum.least_count == 0.0f ? 0u : max(1u, average);
#endif
        value = uint(mad(255.0f, sqrt(result.mean), 0.5f)) | (min(15u, count) << 8u);
    }

    RWTexture2D<float4> blurred_values = ResourceDescriptorHeap[table_slot(pass_table, 0xa0u)];
    blurred_values[pixel] = asfloat(value).xxxx;
    return result;
}
