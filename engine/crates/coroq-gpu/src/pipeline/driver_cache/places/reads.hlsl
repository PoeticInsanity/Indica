// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

Texture3D<float4> block : register(t0);
Texture2D<float4> steps : register(t1);
Texture2D<float> heights : register(t2);
RWByteAddressBuffer told : register(u0);

#define PLAIN(n) SamplerState plain##n : register(s##n);
#define EVERY_PLAIN(F) \
    F(0) F(1) F(2) F(3) F(4) F(5) F(6) F(7) F(8) F(9) F(10) F(11) F(12) \
    F(13) F(14) F(15) F(16) F(17) F(18) F(19) F(20) F(21) F(22) F(23) F(24) F(25)
EVERY_PLAIN(PLAIN)
SamplerComparisonState comparison26 : register(s26);
SamplerComparisonState comparison27 : register(s27);

static const uint READS = 5;
static const float INSIDE = 0.375;
static const float BEYOND = 1.375;
static const float BETWEEN = 0.5625;
static const float BEFORE = -0.125;
static const float LEVEL = 1.375;

void tell(uint place, uint read, float4 value)
{
    told.Store4(16 * (place * READS + read), asuint(value));
}

void sampled(uint place, SamplerState with)
{
    tell(place, 0, block.SampleLevel(with, float3(BEYOND, INSIDE, INSIDE), 0));
    tell(place, 1, block.SampleLevel(with, float3(INSIDE, BEYOND, INSIDE), 0));
    tell(place, 2, block.SampleLevel(with, float3(INSIDE, INSIDE, BEYOND), 0));
    tell(place, 3, block.SampleLevel(with, BETWEEN.xxx, 0));
    float level = block.SampleLevel(with, 0.5.xxx, LEVEL).w;
    float slanted = steps.SampleGrad(with, 0.5.xx, float2(0.5, 0), float2(0, 0.0625)).x;
    tell(place, 4, float4(level, slanted, 0, 0));
}

void compared(uint place, SamplerComparisonState with)
{
    tell(place, 0, heights.SampleCmpLevelZero(with, float2(BETWEEN, INSIDE), 0.5));
    tell(place, 1, heights.SampleCmpLevelZero(with, float2(BEFORE, INSIDE), 0.5));
    tell(place, 2, heights.SampleCmpLevelZero(with, float2(INSIDE, BEFORE), 0.5));
    tell(place, 3, 0);
    tell(place, 4, 0);
}

#define SAMPLED(n) sampled(n, plain##n);

[numthreads(1, 1, 1)]
void main()
{
    EVERY_PLAIN(SAMPLED)
    compared(26, comparison26);
    compared(27, comparison27);
}
