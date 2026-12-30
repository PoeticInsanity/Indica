// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;

namespace Coroq {
internal static class ShaderKeys {
    internal const string Nvidia = "nvidia", Amd = "amd", Intel = "intel";

    internal static string Maker(Gpu gpu) {
        if (gpu == null) return null;
        return gpu.Nvidia ? Nvidia : gpu.Amd ? Amd : gpu.vendor == 0x8086 ? Intel : null;
    }
    internal static string Maker(Hardware machine) { return machine == null ? null : Maker(machine.Preferred); }
    internal static string Of(Product.Receipt package,string maker) {
        if (package == null) return null;
        string own = null;
        if (maker != null && package.cache_digests != null) package.cache_digests.TryGetValue(maker,out own);
        if (String.IsNullOrEmpty(own)) own = package.cache_digest;
        return String.IsNullOrEmpty(own) ? null : own;
    }
    internal static bool In(Product.Receipt package,string key) {
        if (package == null || String.IsNullOrEmpty(key)) return false;
        return key == package.cache_digest || (package.cache_digests != null && package.cache_digests.ContainsValue(key));
    }
}
}
