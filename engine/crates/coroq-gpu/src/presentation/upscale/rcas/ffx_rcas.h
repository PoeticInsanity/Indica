// This file is part of the FidelityFX SDK.
//
// Copyright (C) 2026 Advanced Micro Devices, Inc.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files(the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and /or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions :
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

typedef float FfxFloat32;
typedef float2 FfxFloat32x2;
typedef float3 FfxFloat32x3;
typedef float4 FfxFloat32x4;
typedef uint FfxUInt32;
typedef uint2 FfxUInt32x2;
typedef uint4 FfxUInt32x4;
typedef int2 FfxInt32x2;

FfxUInt32 ffxAsUInt32(FfxFloat32 x) { return asuint(x); }
FfxFloat32 ffxAsFloat(FfxUInt32 x) { return asfloat(x); }
FfxFloat32 ffxMin(FfxFloat32 x, FfxFloat32 y) { return min(x, y); }
FfxFloat32 ffxMin3(FfxFloat32 x, FfxFloat32 y, FfxFloat32 z) { return min(x, min(y, z)); }
FfxFloat32 ffxMax3(FfxFloat32 x, FfxFloat32 y, FfxFloat32 z) { return max(x, max(y, z)); }
FfxFloat32 ffxSaturate(FfxFloat32 x) { return saturate(x); }
FfxFloat32 ffxReciprocal(FfxFloat32 x) { return rcp(x); }
FfxFloat32 ffxApproximateReciprocalMedium(FfxFloat32 value)
{
#ifdef FSR_RCAS_EXACT
    return rcp(value);
#else
    FfxFloat32 b = ffxAsFloat(FfxUInt32(0x7ef19fff) - ffxAsUInt32(value));
    return b * (-b * value + FfxFloat32(2.0));
#endif
}

FfxUInt32 ffxBitfieldExtract(FfxUInt32 src, FfxUInt32 off, FfxUInt32 bits)
{
    FfxUInt32 mask = (1u << bits) - 1;
    return (src >> off) & mask;
}
FfxUInt32 ffxBitfieldInsertMask(FfxUInt32 src, FfxUInt32 ins, FfxUInt32 bits)
{
    FfxUInt32 mask = (1u << bits) - 1;
    return (ins & mask) | (src & (~mask));
}
FfxUInt32x2 ffxRemapForQuad(FfxUInt32 a)
{
    return FfxUInt32x2(ffxBitfieldExtract(a, 1u, 3u), ffxBitfieldInsertMask(ffxBitfieldExtract(a, 3u, 3u), a, 1u));
}

#define FSR_RCAS_LIMIT (0.25 - (1.0 / 16.0))

void FsrRcasF(out FfxFloat32 pixR,
              out FfxFloat32 pixG,
              out FfxFloat32 pixB,
#ifdef FSR_RCAS_PASSTHROUGH_ALPHA
              out FfxFloat32 pixA,
#endif
              FfxUInt32x2 ip,
              FfxUInt32x4 con)
{
    FfxInt32x2   sp = FfxInt32x2(ip);
    FfxFloat32x3 b  = FsrRcasLoadF(sp + FfxInt32x2(0, -1)).rgb;
    FfxFloat32x3 d  = FsrRcasLoadF(sp + FfxInt32x2(-1, 0)).rgb;
#ifdef FSR_RCAS_PASSTHROUGH_ALPHA
    FfxFloat32x4 ee = FsrRcasLoadF(sp);
    FfxFloat32x3 e  = ee.rgb;
    pixA            = ee.a;
#else
    FfxFloat32x3 e = FsrRcasLoadF(sp).rgb;
#endif
    FfxFloat32x3 f = FsrRcasLoadF(sp + FfxInt32x2(1, 0)).rgb;
    FfxFloat32x3 h = FsrRcasLoadF(sp + FfxInt32x2(0, 1)).rgb;
    FfxFloat32 bR = b.r;
    FfxFloat32 bG = b.g;
    FfxFloat32 bB = b.b;
    FfxFloat32 dR = d.r;
    FfxFloat32 dG = d.g;
    FfxFloat32 dB = d.b;
    FfxFloat32 eR = e.r;
    FfxFloat32 eG = e.g;
    FfxFloat32 eB = e.b;
    FfxFloat32 fR = f.r;
    FfxFloat32 fG = f.g;
    FfxFloat32 fB = f.b;
    FfxFloat32 hR = h.r;
    FfxFloat32 hG = h.g;
    FfxFloat32 hB = h.b;
    FsrRcasInputF(bR, bG, bB);
    FsrRcasInputF(dR, dG, dB);
    FsrRcasInputF(eR, eG, eB);
    FsrRcasInputF(fR, fG, fB);
    FsrRcasInputF(hR, hG, hB);
    FfxFloat32 bL = bB * FfxFloat32(0.5) + (bR * FfxFloat32(0.5) + bG);
    FfxFloat32 dL = dB * FfxFloat32(0.5) + (dR * FfxFloat32(0.5) + dG);
    FfxFloat32 eL = eB * FfxFloat32(0.5) + (eR * FfxFloat32(0.5) + eG);
    FfxFloat32 fL = fB * FfxFloat32(0.5) + (fR * FfxFloat32(0.5) + fG);
    FfxFloat32 hL = hB * FfxFloat32(0.5) + (hR * FfxFloat32(0.5) + hG);
    FfxFloat32 nz = FfxFloat32(0.25) * bL + FfxFloat32(0.25) * dL + FfxFloat32(0.25) * fL + FfxFloat32(0.25) * hL - eL;
    nz            = ffxSaturate(abs(nz) * ffxApproximateReciprocalMedium(ffxMax3(ffxMax3(bL, dL, eL), fL, hL) - ffxMin3(ffxMin3(bL, dL, eL), fL, hL)));
    nz            = FfxFloat32(-0.5) * nz + FfxFloat32(1.0);
    FfxFloat32 mn4R = ffxMin(ffxMin3(bR, dR, fR), hR);
    FfxFloat32 mn4G = ffxMin(ffxMin3(bG, dG, fG), hG);
    FfxFloat32 mn4B = ffxMin(ffxMin3(bB, dB, fB), hB);
    FfxFloat32 mx4R = max(ffxMax3(bR, dR, fR), hR);
    FfxFloat32 mx4G = max(ffxMax3(bG, dG, fG), hG);
    FfxFloat32 mx4B = max(ffxMax3(bB, dB, fB), hB);
    FfxFloat32x2 peakC = FfxFloat32x2(1.0, -1.0 * 4.0);
    const FfxFloat32 lowerLimiterMultiplier = ffxSaturate(eL / ffxMin(ffxMin3(bL, dL, fL), hL));
    FfxFloat32 hitMinR = mn4R * ffxReciprocal(FfxFloat32(4.0) * mx4R) * lowerLimiterMultiplier;
    FfxFloat32 hitMinG = mn4G * ffxReciprocal(FfxFloat32(4.0) * mx4G) * lowerLimiterMultiplier;
    FfxFloat32 hitMinB = mn4B * ffxReciprocal(FfxFloat32(4.0) * mx4B) * lowerLimiterMultiplier;
    FfxFloat32 hitMaxR = (peakC.x - mx4R) * ffxReciprocal(FfxFloat32(4.0) * mn4R + peakC.y);
    FfxFloat32 hitMaxG = (peakC.x - mx4G) * ffxReciprocal(FfxFloat32(4.0) * mn4G + peakC.y);
    FfxFloat32 hitMaxB = (peakC.x - mx4B) * ffxReciprocal(FfxFloat32(4.0) * mn4B + peakC.y);
    FfxFloat32 lobeR   = max(-hitMinR, hitMaxR);
    FfxFloat32 lobeG   = max(-hitMinG, hitMaxG);
    FfxFloat32 lobeB   = max(-hitMinB, hitMaxB);
    FfxFloat32 lobe    = max(FfxFloat32(-FSR_RCAS_LIMIT), ffxMin(ffxMax3(lobeR, lobeG, lobeB), FfxFloat32(0.0))) * ffxAsFloat(con.x);
#ifdef FSR_RCAS_DENOISE
    lobe *= nz;
#endif
    FfxFloat32 rcpL = ffxApproximateReciprocalMedium(FfxFloat32(4.0) * lobe + FfxFloat32(1.0));
    pixR            = (lobe * bR + lobe * dR + lobe * hR + lobe * fR + eR) * rcpL;
    pixG            = (lobe * bG + lobe * dG + lobe * hG + lobe * fG + eG) * rcpL;
    pixB            = (lobe * bB + lobe * dB + lobe * hB + lobe * fB + eB) * rcpL;
    return;
}
