// Copyright (C) 2026 the Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Linq;
using System.Numerics;
using System.Security.Cryptography;

namespace Coroq {
// Managed Ed25519 verification for signed Indica update feeds.
// The launcher only verifies with the embedded public key; Sign is an
// internal helper used by the self-tests with throwaway test keys.
internal static class Ed25519 {
    static readonly BigInteger P = (BigInteger.One << 255) - 19;
    static readonly BigInteger L = (BigInteger.One << 252) + BigInteger.Parse("27742317777372353535851937790883648493");
    static readonly BigInteger D = Mod(-121665 * Inverse(121666));
    static readonly BigInteger TwoD = Mod(2 * D);
    static readonly BigInteger SqrtMinusOne = BigInteger.ModPow(2, (P - 1) / 4, P);

    struct Point {
        internal BigInteger X, Y, Z, T;
    }

    static readonly Point Identity = new Point { X = BigInteger.Zero, Y = BigInteger.One, Z = BigInteger.One, T = BigInteger.Zero };
    static readonly Point Base = MakeBase();

    static Point MakeBase() {
        BigInteger by = Mod(4 * Inverse(5));
        BigInteger bx = BigInteger.Parse("15112221349535400772501151409588531511454012693041857206046113283949847762202");
        return new Point { X = bx, Y = by, Z = BigInteger.One, T = Mod(bx * by) };
    }
    static BigInteger Mod(BigInteger value) {
        BigInteger r = value % P;
        return r.Sign < 0 ? r + P : r;
    }
    static BigInteger Inverse(BigInteger value) { return BigInteger.ModPow(Mod(value), P - 2, P); }
    static BigInteger ModL(BigInteger value) {
        BigInteger r = value % L;
        return r.Sign < 0 ? r + L : r;
    }
    static Point Add(Point p, Point q) {
        BigInteger a = Mod((p.Y - p.X) * (q.Y - q.X));
        BigInteger b = Mod((p.Y + p.X) * (q.Y + q.X));
        BigInteger c = Mod(p.T * TwoD * q.T);
        BigInteger d = Mod(p.Z * 2 * q.Z);
        BigInteger e = Mod(b - a), f = Mod(d - c), g = Mod(d + c), h = Mod(b + a);
        return new Point { X = Mod(e * f), Y = Mod(g * h), T = Mod(e * h), Z = Mod(f * g) };
    }
    static Point Multiply(Point p, BigInteger scalar) {
        Point result = Identity;
        if (scalar.Sign < 0) throw new ArgumentOutOfRangeException("scalar");
        byte[] bits = scalar.ToByteArray();
        for (int i = bits.Length * 8 - 1; i >= 0; i--) {
            result = Add(result, result);
            if (((bits[i >> 3] >> (i & 7)) & 1) != 0) result = Add(result, p);
        }
        return result;
    }
    static bool Same(Point p, Point q) {
        return Mod(p.X * q.Z - q.X * p.Z).IsZero && Mod(p.Y * q.Z - q.Y * p.Z).IsZero;
    }
    static bool SmallOrder(Point p) { return Same(Multiply(p, 8), Identity); }
    static byte[] Hash(byte[] data) { using (var sha = SHA512.Create()) return sha.ComputeHash(data); }
    static BigInteger Little(byte[] data, int offset, int count) {
        var copy = new byte[count + 1];
        Array.Copy(data, offset, copy, 0, count);
        return new BigInteger(copy);
    }
    static byte[] Bytes32(BigInteger value) {
        byte[] raw = value.ToByteArray();
        var result = new byte[32];
        Array.Copy(raw, result, Math.Min(raw.Length, result.Length));
        return result;
    }
    static bool Decompress(byte[] data, int offset, out Point point) {
        point = Identity;
        var yBytes = new byte[32];
        Array.Copy(data, offset, yBytes, 0, 32);
        bool sign = (yBytes[31] & 0x80) != 0;
        yBytes[31] &= 0x7f;
        BigInteger y = Little(yBytes, 0, 32);
        if (y >= P) return false;
        BigInteger y2 = Mod(y * y);
        BigInteger u = Mod(y2 - 1);
        BigInteger v = Mod(D * y2 + 1);
        if (v.IsZero) return false;
        BigInteger a = Mod(u * Inverse(v));
        BigInteger x = BigInteger.ModPow(a, (P + 3) / 8, P);
        if (Mod(x * x) != a) x = Mod(x * SqrtMinusOne);
        if (Mod(x * x) != a) return false;
        if (x.IsZero && sign) return false;
        if (((x & 1) != 0) != sign) x = Mod(-x);
        point = new Point { X = x, Y = y, Z = BigInteger.One, T = Mod(x * y) };
        return true;
    }
    static byte[] Compress(Point p) {
        BigInteger zinv = Inverse(p.Z);
        BigInteger x = Mod(p.X * zinv), y = Mod(p.Y * zinv);
        byte[] bytes = Bytes32(y);
        if ((x & 1) != 0) bytes[31] |= 0x80;
        return bytes;
    }

    internal static byte[] PublicKey(byte[] seed) {
        if (seed == null || seed.Length != 32) throw new ArgumentException("seed");
        byte[] h = Hash(seed);
        var scalar = new byte[32];
        Array.Copy(h, scalar, 32);
        scalar[0] &= 248; scalar[31] &= 127; scalar[31] |= 64;
        return Compress(Multiply(Base, Little(scalar, 0, 32)));
    }

    // Strict Ed25519 verification. Verification inputs are public (public key, feed bytes,
    // signature); curve arithmetic below uses fixed-size 16x16-bit limbs and branch-free
    // select/add/multiply/reduce loops ported from the public-domain TweetNaCl reference,
    // with RFC 8032 strict checks added (canonical S and y, small-order A/R refused).
    internal static bool Verify(byte[] publicKey, byte[] message, byte[] signature) {
        if (publicKey == null || publicKey.Length != 32 || message == null || signature == null || signature.Length != 64) return false;
        if (!StrictY(publicKey,0) || !StrictY(signature,0) || !StrictS(signature,32)) return false;
        var q = new long[4][];
        for (int i = 0; i < 4; i++) q[i] = NewGf();
        if (!UnpackNeg(q,publicKey)) return false;
        if (SmallOrder(q)) return false;
        var negR = new long[4][];
        for (int i = 0; i < 4; i++) negR[i] = NewGf();
        if (!UnpackNeg(negR,signature)) return false;
        if (SmallOrder(negR)) return false;
        var p = new long[4][];
        for (int i = 0; i < 4; i++) p[i] = NewGf();
        var hashInput = new byte[64 + message.Length];
        Array.Copy(signature,0,hashInput,0,32);
        Array.Copy(publicKey,0,hashInput,32,32);
        Array.Copy(message,0,hashInput,64,message.Length);
        byte[] h = TweetHash(hashInput);
        Reduce(h);
        ScalarMult(p,q,h);
        var basePoint = new long[4][];
        for (int i = 0; i < 4; i++) basePoint[i] = NewGf();
        ScalarBase(basePoint,signature,32);
        Add(p,basePoint);
        var encoded = new byte[32];
        Pack(encoded,p);
        return EqualBytes(encoded,0,signature,0,32);
    }

    static long[] NewGf() { return new long[16]; }
    static readonly long[] CtD = { 0x78a3, 0x1359, 0x4dca, 0x75eb, 0xd8ab, 0x4141, 0x0a4d, 0x0070, 0xe898, 0x7779, 0x4079, 0x8cc7, 0xfe73, 0x2b6f, 0x6cee, 0x5203 };
    static readonly long[] CtD2 = { 0xf159, 0x26b2, 0x9b94, 0xebd6, 0xb156, 0x8283, 0x149a, 0x00e0, 0xd130, 0xeef3, 0x80f2, 0x198e, 0xfce7, 0x56df, 0xd9dc, 0x2406 };
    static readonly long[] CtX = { 0xd51a, 0x8f25, 0x2d60, 0xc956, 0xa7b2, 0x9525, 0xc760, 0x692c, 0xdc5c, 0xfdd6, 0xe231, 0xc0a4, 0x53fe, 0xcd6e, 0x36d3, 0x2169 };
    static readonly long[] CtY = { 0x6658, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666 };
    static readonly long[] CtI = { 0xa0b0, 0x4a0e, 0x1b27, 0xc4ee, 0xe478, 0xad2f, 0x1806, 0x2f43, 0xd7a7, 0x3dfb, 0x0099, 0x2b4d, 0xdf0b, 0x4fc1, 0x2480, 0x2b83 };
    static readonly byte[] CtL = { 0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10 };
    static readonly byte[] CtIdentity = { 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 };
    static readonly byte[] CtP = { 0xed, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f };

    static void SetGf(long[] r,long[] a) { for (int i = 0; i < 16; i++) r[i] = a[i]; }
    static void SetSmall(long[] r,long value) { for (int i = 0; i < 16; i++) r[i] = 0; r[0] = value; }
    static void Car(long[] o) {
        for (int i = 0; i < 16; i++) {
            o[i] += (1L << 16);
            long c = o[i] >> 16;
            o[(i + 1) * (i < 15 ? 1 : 0)] += c - 1 + 37 * (c - 1) * (i == 15 ? 1 : 0);
            o[i] -= c << 16;
        }
    }
    static void Sel(long[] p,long[] q,int b) {
        long c = ~((long)b - 1);
        for (int i = 0; i < 16; i++) {
            long t = c & (p[i] ^ q[i]);
            p[i] ^= t; q[i] ^= t;
        }
    }
    static void Pack25519(byte[] o,int oOffset,long[] n) {
        var m = NewGf(); var t = NewGf();
        for (int i = 0; i < 16; i++) t[i] = n[i];
        Car(t); Car(t); Car(t);
        for (int j = 0; j < 2; j++) {
            m[0] = t[0] - 0xffed;
            for (int i = 1; i < 15; i++) {
                m[i] = t[i] - 0xffff - ((m[i - 1] >> 16) & 1);
                m[i - 1] &= 0xffff;
            }
            m[15] = t[15] - 0x7fff - ((m[14] >> 16) & 1);
            int b = (int)((m[15] >> 16) & 1);
            m[14] &= 0xffff;
            Sel(t,m,1 - b);
        }
        for (int i = 0; i < 16; i++) {
            o[oOffset + 2 * i] = (byte)(t[i] & 0xff);
            o[oOffset + 2 * i + 1] = (byte)(t[i] >> 8);
        }
    }
    static bool EqualBytes(byte[] a,int ao,byte[] b,int bo,int n) {
        int d = 0;
        for (int i = 0; i < n; i++) d |= a[ao + i] ^ b[bo + i];
        return d == 0;
    }
    static bool Neq25519(long[] a,long[] b) {
        var c = new byte[32]; var d = new byte[32];
        Pack25519(c,0,a); Pack25519(d,0,b);
        return !EqualBytes(c,0,d,0,32);
    }
    static int Par25519(long[] a) { var d = new byte[32]; Pack25519(d,0,a); return d[0] & 1; }
    static void Unpack25519(long[] o,byte[] n,int offset) {
        for (int i = 0; i < 16; i++) o[i] = (long)n[offset + 2 * i] + ((long)n[offset + 2 * i + 1] << 8);
        o[15] &= 0x7fff;
    }
    static void A(long[] o,long[] a,long[] b) { for (int i = 0; i < 16; i++) o[i] = a[i] + b[i]; }
    static void Z(long[] o,long[] a,long[] b) { for (int i = 0; i < 16; i++) o[i] = a[i] - b[i]; }
    static void M(long[] o,long[] a,long[] b) {
        var t = new long[31];
        for (int i = 0; i < 16; i++) for (int j = 0; j < 16; j++) t[i + j] += a[i] * b[j];
        for (int i = 0; i < 15; i++) t[i] += 38 * t[i + 16];
        for (int i = 0; i < 16; i++) o[i] = t[i];
        Car(o); Car(o);
    }
    static void S(long[] o,long[] a) { M(o,a,a); }
    static void Inv25519(long[] o,long[] input) {
        var c = NewGf(); SetGf(c,input);
        for (int a = 253; a >= 0; a--) { S(c,c); if (a != 2 && a != 4) M(c,c,input); }
        SetGf(o,c);
    }
    static void Pow2523(long[] o,long[] input) {
        var c = NewGf(); SetGf(c,input);
        for (int a = 250; a >= 0; a--) { S(c,c); if (a != 1) M(c,c,input); }
        SetGf(o,c);
    }
    static void Add(long[][] p,long[][] q) {
        var a = NewGf(); var b = NewGf(); var c = NewGf(); var d = NewGf(); var t = NewGf();
        var e = NewGf(); var f = NewGf(); var g = NewGf(); var h = NewGf();
        Z(a,p[1],p[0]); Z(t,q[1],q[0]); M(a,a,t);
        A(b,p[0],p[1]); A(t,q[0],q[1]); M(b,b,t);
        M(c,p[3],q[3]); M(c,c,CtD2);
        M(d,p[2],q[2]); A(d,d,d);
        Z(e,b,a); Z(f,d,c); A(g,d,c); A(h,b,a);
        M(p[0],e,f); M(p[1],h,g); M(p[2],g,f); M(p[3],e,h);
    }
    static void CSwap(long[][] p,long[][] q,int b) { for (int i = 0; i < 4; i++) Sel(p[i],q[i],b); }
    static void Pack(byte[] r,long[][] p) {
        var tx = NewGf(); var ty = NewGf(); var zi = NewGf();
        Inv25519(zi,p[2]); M(tx,p[0],zi); M(ty,p[1],zi);
        Pack25519(r,0,ty);
        r[31] ^= (byte)(Par25519(tx) << 7);
    }
    static void ScalarMult(long[][] p,long[][] q,byte[] s) {
        SetSmall(p[0],0); SetSmall(p[1],1); SetSmall(p[2],1); SetSmall(p[3],0);
        for (int i = 255; i >= 0; i--) {
            int b = (s[i >> 3] >> (i & 7)) & 1;
            CSwap(p,q,b);
            Add(q,p);
            Add(p,p);
            CSwap(p,q,b);
        }
    }
    static void ScalarBase(long[][] p,byte[] s,int offset) {
        var q = new long[4][];
        for (int i = 0; i < 4; i++) q[i] = NewGf();
        SetGf(q[0],CtX); SetGf(q[1],CtY); SetSmall(q[2],1); M(q[3],CtX,CtY);
        var copy = new byte[32]; Array.Copy(s,offset,copy,0,32);
        ScalarMult(p,q,copy);
    }
    static bool UnpackNeg(long[][] r,byte[] p) {
        var t = NewGf(); var chk = NewGf(); var num = NewGf(); var den = NewGf();
        var den2 = NewGf(); var den4 = NewGf(); var den6 = NewGf();
        SetSmall(r[2],1);
        Unpack25519(r[1],p,0);
        S(num,r[1]); M(den,num,CtD); Z(num,num,r[2]); A(den,r[2],den);
        S(den2,den); S(den4,den2); M(den6,den4,den2); M(t,den6,num); M(t,t,den);
        Pow2523(t,t); M(t,t,num); M(t,t,den); M(t,t,den); M(r[0],t,den);
        S(chk,r[0]); M(chk,chk,den); if (Neq25519(chk,num)) M(r[0],r[0],CtI);
        S(chk,r[0]); M(chk,chk,den); if (Neq25519(chk,num)) return false;
        if (Par25519(r[0]) == (p[31] >> 7)) Z(r[0],new long[16],r[0]);
        M(r[3],r[0],r[1]);
        return true;
    }
    static bool SmallOrder(long[][] p) {
        var t = new long[4][];
        for (int i = 0; i < 4; i++) { t[i] = NewGf(); SetGf(t[i],p[i]); }
        Add(t,t); Add(t,t); Add(t,t);
        var enc = new byte[32]; Pack(enc,t);
        return EqualBytes(enc,0,CtIdentity,0,32);
    }
    static byte[] TweetHash(byte[] data) { using (var sha = SHA512.Create()) return sha.ComputeHash(data); }
    static void ModL(byte[] r,long[] x) {
        for (int i = 63; i >= 32; --i) {
            long carry = 0;
            for (int j = i - 32; j < i - 12; ++j) {
                x[j] += carry - 16L * x[i] * (long)CtL[j - (i - 32)];
                carry = (x[j] + 128) >> 8;
                x[j] -= carry << 8;
            }
            x[i - 12] += carry;
            x[i] = 0;
        }
        long carry2 = 0;
        for (int j = 0; j < 32; j++) {
            x[j] += carry2 - (x[31] >> 4) * (long)CtL[j];
            carry2 = x[j] >> 8;
            x[j] &= 255;
        }
        for (int j = 0; j < 32; j++) x[j] -= carry2 * (long)CtL[j];
        for (int i = 0; i < 32; i++) {
            x[i + 1] += x[i] >> 8;
            r[i] = (byte)(x[i] & 255);
        }
    }
    static void Reduce(byte[] r) {
        var x = new long[64];
        for (int i = 0; i < 64; i++) x[i] = r[i];
        for (int i = 0; i < 64; i++) r[i] = 0;
        ModL(r,x);
    }
    static bool StrictY(byte[] data,int offset) {
        // Reject y >= 2^255-19 (little-endian, high bit is the x sign).
        var y = new byte[32];
        Array.Copy(data,offset,y,0,32);
        y[31] &= 0x7f;
        for (int i = 31; i >= 0; i--) {
            if (y[i] < CtP[i]) return true;
            if (y[i] > CtP[i]) return false;
        }
        return false;
    }
    static bool StrictS(byte[] signature,int offset) {
        for (int i = 31; i >= 0; i--) {
            byte s = signature[offset + i];
            if (s < CtL[i]) return true;
            if (s > CtL[i]) return false;
        }
        return false;
    }

    // Test helper only; production code never calls this.
    internal static byte[] Sign(byte[] seed, byte[] message) {
        if (seed == null || seed.Length != 32) throw new ArgumentException("seed");
        if (message == null) throw new ArgumentNullException("message");
        byte[] h = Hash(seed);
        var scalarBytes = new byte[32];
        Array.Copy(h, scalarBytes, 32);
        scalarBytes[0] &= 248; scalarBytes[31] &= 127; scalarBytes[31] |= 64;
        BigInteger scalar = Little(scalarBytes, 0, 32);
        byte[] publicKey = Compress(Multiply(Base, scalar));
        var prefix = new byte[32];
        Array.Copy(h, 32, prefix, 0, 32);
        var rInput = new byte[32 + message.Length];
        Array.Copy(prefix, 0, rInput, 0, 32); Array.Copy(message, 0, rInput, 32, message.Length);
        BigInteger r = ModL(Little(Hash(rInput), 0, 64));
        byte[] encodedR = Compress(Multiply(Base, r));
        var kInput = new byte[64 + message.Length];
        Array.Copy(encodedR, 0, kInput, 0, 32); Array.Copy(publicKey, 0, kInput, 32, 32); Array.Copy(message, 0, kInput, 64, message.Length);
        BigInteger k = ModL(Little(Hash(kInput), 0, 64));
        BigInteger s = ModL(r + k * scalar);
        var signature = new byte[64];
        Array.Copy(encodedR, 0, signature, 0, 32);
        Array.Copy(Bytes32(s), 0, signature, 32, 32);
        return signature;
    }
}
}
