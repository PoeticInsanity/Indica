// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class GpuFamily {
    internal static int Series(int engine,int? device,string name) {
        if (engine >= 20) return engine;
        int byDevice = device.HasValue ? OfDevice(device.Value) : 0;
        if (byDevice > 0) return byDevice;
        int byName = OfName(name);
        return byName > 0 ? byName : 20;
    }
    internal static int OfDevice(int device) {
        if (device >= 0x1E00 && device <= 0x1FFF || device >= 0x2180 && device <= 0x21FF) return 20;
        if (device >= 0x2200 && device <= 0x22FF || device >= 0x2400 && device <= 0x25FF) return 30;
        if (device >= 0x2680 && device <= 0x28FF) return 40;
        if (device >= 0x2900 && device <= 0x29FF || device >= 0x2B80 && device <= 0x2FFF) return 50;
        return 0;
    }
    internal static int OfName(string name) {
        string n = name ?? "";
        const RegexOptions i = RegexOptions.IgnoreCase | RegexOptions.CultureInvariant;
        if (Regex.IsMatch(n,@"\bQuadro\s+RTX\b",i)) return 20;
        if (Regex.IsMatch(n,@"\bRTX\s+A\d{3,4}\b",i)) return 30;
        if (Regex.IsMatch(n,@"\bAda\b",i)) return 40;
        if (Regex.IsMatch(n,@"\bBlackwell\b",i)) return 50;
        if (Regex.IsMatch(n,@"\bRTX\s+PRO\b",i)) return 0;
        var m = Regex.Match(n,@"\bRTX\s*([2-9])0\d{2}\b",i);
        return m.Success ? (m.Groups[1].Value[0] - '0') * 10 : 0;
    }
    internal static int OfTier(string tier) {
        int s;
        return tier != null && tier.StartsWith("rtx",StringComparison.Ordinal) && Int32.TryParse(tier.Substring(3),out s) && s >= 20 ? s : 0;
    }

    static readonly string[][] Families = {
        new[]{"titanrtx","turing"}, new[]{"rtxa","ampere"}, new[]{"rtx2050","ampere"}, new[]{"rtx20","turing"}, new[]{"gtx16","turing"},
        new[]{"rtx30","ampere"}, new[]{"rtx40","ada"}, new[]{"rtx50","blackwell"}, new[]{"intel(r)arc","arc"}, new[]{"intelarc","arc"},
    };
    internal static string Architecture(string adapter) {
        var chars = (adapter ?? "").TrimEnd('\0').ToCharArray();
        for (int i = 0; i < chars.Length; i++) if (chars[i] >= 'A' && chars[i] <= 'Z') chars[i] = (char)(chars[i] + 32);
        string lower = new string(chars);
        if (lower.Contains("rtx")) {
            foreach (string word in lower.Split(new[]{' ','\t','\n','\f','\r'},StringSplitOptions.RemoveEmptyEntries)) {
                if (word == "blackwell") return "blackwell";
                if (word == "ada") return "ada";
                if (word == "quadro") return "turing";
            }
        }
        int rx = lower.IndexOf("rx",StringComparison.Ordinal);
        if (rx >= 0) {
            string model = lower.Substring(rx + 2).TrimStart();
            int digits = 0;
            while (digits < model.Length && model[digits] >= '0' && model[digits] <= '9') digits++;
            if (digits == 4) return model[0] == '6' ? "rdna2" : model[0] == '7' ? "rdna3" : model[0] == '9' ? "rdna4" : "unknown";
        }
        string name = lower.Replace(" ","");
        foreach (var family in Families) if (name.Contains(family[0])) return family[1];
        return "unknown";
    }
}
}
