// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.Reflection;
using System.Text.RegularExpressions;

namespace Coroq {
// Display / semantic version ordering for Indica releases. Numeric file versions can be equal
// between RC builds (0.3.0.0 for RC.1 and RC.2), so they are never used as identity.
internal sealed class SetupVersion {
    internal readonly int Major, Minor, Patch, Revision;
    internal readonly bool ExplicitRevision;
    internal readonly string Pre;
    internal readonly int PreNumber;

    SetupVersion(int major,int minor,int patch,int revision,bool explicitRevision,string pre,int preNumber) {
        Major = major; Minor = minor; Patch = patch; Revision = revision; ExplicitRevision = explicitRevision; Pre = pre; PreNumber = preNumber;
    }

    static int Rank(string pre) {
        if (String.IsNullOrEmpty(pre)) return 5;
        switch (pre.ToLowerInvariant()) {
            case "test": return 1;
            case "alpha": return 2;
            case "beta": return 3;
            case "rc": return 4;
            default: return 0;
        }
    }

    static readonly Regex Shape = new Regex(@"\A(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})(?:\.([0-9]{1,9}))?(?:[ -]([A-Za-z]{1,10})\.?([0-9]{1,6}))?\z",RegexOptions.CultureInvariant);

    internal static SetupVersion Parse(string text) {
        if (text == null) return null;
        text = text.Trim();
        if (text.Length == 0 || text.Length > 48) return null;
        var m = Shape.Match(text);
        if (!m.Success) return null;
        int major = Int32.Parse(m.Groups[1].Value,CultureInfo.InvariantCulture);
        int minor = Int32.Parse(m.Groups[2].Value,CultureInfo.InvariantCulture);
        int patch = Int32.Parse(m.Groups[3].Value,CultureInfo.InvariantCulture);
        bool explicitRevision = m.Groups[4].Success;
        int revision = explicitRevision ? Int32.Parse(m.Groups[4].Value,CultureInfo.InvariantCulture) : 0;
        string pre = m.Groups[5].Success ? m.Groups[5].Value.ToLowerInvariant() : null;
        int preNumber = m.Groups[6].Success ? Int32.Parse(m.Groups[6].Value,CultureInfo.InvariantCulture) : 0;
        if (pre != null && Rank(pre) == 0) return null;
        return new SetupVersion(major,minor,patch,revision,explicitRevision,pre,preNumber);
    }

    // A four-part numeric version (the Windows FileVersion, 0.3.0.0) cannot tell RC builds apart.
    internal bool IsNumericOnly { get { return Pre == null && ExplicitRevision; } }

    internal static bool Same(string left,string right) {
        var a = Parse(left); var b = Parse(right);
        if (a != null && b != null) {
            if (a.IsNumericOnly || b.IsNumericOnly) return false;
            return a.CompareTo(b) == 0;
        }
        if (a != null || b != null) return false;
        return String.Equals((left ?? "").Trim(),(right ?? "").Trim(),StringComparison.OrdinalIgnoreCase);
    }

    internal int CompareTo(SetupVersion other) {
        if (other == null) return 1;
        int c = Major.CompareTo(other.Major); if (c != 0) return c;
        c = Minor.CompareTo(other.Minor); if (c != 0) return c;
        c = Patch.CompareTo(other.Patch); if (c != 0) return c;
        c = Revision.CompareTo(other.Revision); if (c != 0) return c;
        c = Rank(Pre).CompareTo(Rank(other.Pre)); if (c != 0) return c;
        return PreNumber.CompareTo(other.PreNumber);
    }

    // Ordering of display/semantic versions only; null when either is unreadable or numeric-only.
    internal static int? Order(string left,string right) {
        var a = Parse(left); var b = Parse(right);
        if (a == null || b == null || a.IsNumericOnly || b.IsNumericOnly) return null;
        return a.CompareTo(b);
    }

    // Whether two observations describe the same existing installation (for Recheck); numeric-only
    // versions compare by their parts here, while Same() still refuses to call them up to date.
    internal static bool SameExisting(string left,string right) {
        if (Same(left,right)) return true;
        var a = Parse(left); var b = Parse(right);
        if (a == null || b == null || !(a.IsNumericOnly || b.IsNumericOnly)) return false;
        return a.CompareTo(b) == 0;
    }

    internal static bool IsOlder(string candidate,string current) {
        int? order = Order(candidate,current);
        return order.HasValue && order.Value < 0;
    }

    internal static string Shown(string version,string fallback = null) {
        var v = Parse(version);
        if (v == null) return String.IsNullOrEmpty(version) ? (fallback ?? "?") : version;
        if (v.Pre == "rc") return v.Major + "." + v.Minor + "." + v.Patch + " RC." + v.PreNumber.ToString(CultureInfo.InvariantCulture);
        if (v.Pre == null) return v.Major + "." + v.Minor + "." + v.Patch;
        return v.Major + "." + v.Minor + "." + v.Patch + "-" + v.Pre + "." + v.PreNumber.ToString(CultureInfo.InvariantCulture);
    }

    internal static string AssemblyDisplay {
        get {
            var info = (AssemblyInformationalVersionAttribute)Attribute.GetCustomAttribute(Assembly.GetExecutingAssembly(),typeof(AssemblyInformationalVersionAttribute));
            if (info != null && !String.IsNullOrEmpty(info.InformationalVersion)) return Shown(info.InformationalVersion);
            return Assembly.GetExecutingAssembly().GetName().Version.ToString(3);
        }
    }
}
}
