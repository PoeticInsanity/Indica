// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed class ReleaseNumber : IComparable<ReleaseNumber> {
    internal readonly Version Core;
    internal readonly string Pre;
    internal readonly int PreNumber;
    ReleaseNumber(Version core,string pre,int preNumber) { Core = core; Pre = pre; PreNumber = preNumber; }

    internal static ReleaseNumber Parse(string text) {
        if (text == null || text.Length > 33) return null;
        var m = Regex.Match(text,@"\A(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})(?:-([a-z]{1,10})\.(0|[1-9][0-9]{0,5}))?\z");
        if (!m.Success) return null;
        var core = new Version(Int32.Parse(m.Groups[1].Value,CultureInfo.InvariantCulture),Int32.Parse(m.Groups[2].Value,CultureInfo.InvariantCulture),
            Int32.Parse(m.Groups[3].Value,CultureInfo.InvariantCulture));
        return m.Groups[4].Success ? new ReleaseNumber(core,m.Groups[4].Value,Int32.Parse(m.Groups[5].Value,CultureInfo.InvariantCulture))
                                   : new ReleaseNumber(core,null,0);
    }
    internal static ReleaseNumber Current { get { return Parse(Product.Version); } }

    public int CompareTo(ReleaseNumber other) {
        if (other == null) return 1;
        int c = Core.CompareTo(other.Core);
        if (c != 0) return c;
        if (Pre == null || other.Pre == null) return Pre == null ? (other.Pre == null ? 0 : 1) : -1;
        c = String.CompareOrdinal(Pre,other.Pre);
        return c != 0 ? c : PreNumber.CompareTo(other.PreNumber);
    }
    static int Compare(ReleaseNumber a,ReleaseNumber b) { return a == null ? (b == null ? 0 : -1) : a.CompareTo(b); }
    public static bool operator <(ReleaseNumber a,ReleaseNumber b) { return Compare(a,b) < 0; }
    public static bool operator >(ReleaseNumber a,ReleaseNumber b) { return Compare(a,b) > 0; }
    public static bool operator <=(ReleaseNumber a,ReleaseNumber b) { return Compare(a,b) <= 0; }
    public static bool operator >=(ReleaseNumber a,ReleaseNumber b) { return Compare(a,b) >= 0; }
    public static bool operator <(ReleaseNumber a,Version b) { return Compare(a,b == null ? null : new ReleaseNumber(b,null,0)) < 0; }
    public static bool operator >(ReleaseNumber a,Version b) { return Compare(a,b == null ? null : new ReleaseNumber(b,null,0)) > 0; }
    public override string ToString() { return Core.ToString(3) + (Pre == null ? "" : "-" + Pre + "." + PreNumber.ToString(CultureInfo.InvariantCulture)); }
}

internal static class Release {
    internal static ReleaseNumber Number(string tag) {
        if (tag == null || tag.Length > 34 || !tag.StartsWith("v")) return null;
        return ReleaseNumber.Parse(tag.Substring(1));
    }
}

internal sealed class UpdateFile {
    public string path { get; set; }
    public long size { get; set; }
    public string sha256 { get; set; }
}

internal sealed class UpdateManifest {
    public int format { get; set; }
    public string product { get; set; }
    public string channel { get; set; }
    public string version { get; set; }
    public List<UpdateFile> files { get; set; }

    internal const string FileList = ProductNames.FileList;
    internal const int MaxText = 4 * 1024 * 1024, MostFiles = 20000;
    internal const long MostFile = 8L << 30, MostTotal = 32L << 30;
    internal string Tag { get { return "v" + version; } }
    static readonly Regex Hex = new Regex(@"\A[0-9a-f]{64}\z");

    internal static UpdateManifest Open(string text,string version) {
        if (ReleaseNumber.Parse(version) == null || text == null || text.Length > MaxText) throw Unreadable();
        UpdateManifest m;
        try { m = Files.Json.Deserialize<UpdateManifest>(text); }
        catch (Exception e) { if (e is ArgumentException || e is InvalidOperationException) throw Unreadable(); throw; }
        if (m == null || !m.Valid() || m.version != version) throw Unreadable();
        return m;
    }
    static Problem Unreadable() { return new Problem("updateUntrusted"); }

    internal bool Valid() {
        if (format != 1 || !ProductNames.IsProduct(product) || (channel != "stable" && channel != "beta" && channel != "testers")) return false;
        var number = Release.Number("v" + version);
        if (number == null || (number.Pre != null && number.Pre != "rc" && channel != "testers")) return false;
        if (files == null || files.Count == 0 || files.Count > MostFiles) return false;
        var seen = new HashSet<string>(Files.Names);
        long total = 0;
        foreach (var f in files) {
            if (f == null || !SafePath(f.path) || !seen.Add(f.path) || f.sha256 == null || !Hex.IsMatch(f.sha256)) return false;
            if (f.size < 0 || f.size > MostFile) return false;
            total += f.size;
        }
        if (total > MostTotal) return false;
        foreach (var required in ProductNames.Required) if (!seen.Contains(required)) return false;
        return true;
    }
    internal static bool SafePath(string path) {
        if (String.IsNullOrEmpty(path) || path.Length > 240 || path.Contains("\\") || path.Contains(":") || path.StartsWith("/")) return false;
        var parts = path.Split('/');
        if (ProductNames.IsMarker(parts[0])) return false;
        try { foreach (var part in parts) { if (part == "." || part == "..") return false; Files.ValidPart(part); } }
        catch (Problem) { return false; }
        return true;
    }
    internal static string Local(string path) { return path.Replace('/','\\'); }
}
}
