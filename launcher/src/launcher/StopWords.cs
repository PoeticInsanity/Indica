// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class StopWords {
    internal sealed class Said { internal string Title, Why; }

    sealed class Known {
        internal readonly string Key;
        readonly Regex raw;
        readonly string lacks;
        internal Known(string key,string pattern,string lacks = null) {
            Key = key; this.lacks = lacks;
            raw = new Regex(pattern,RegexOptions.CultureInvariant | RegexOptions.IgnoreCase | RegexOptions.Singleline);
        }
        internal object[] Read(string line) {
            var m = raw.Match(line);
            if (!m.Success) return null;
            if (lacks != null) return new object[] { lacks };
            return new[]{ "a","b","c" }.Where(g => m.Groups[g].Success).Select(g => (object)m.Groups[g].Value).ToArray();
        }
    }
    static readonly Known[] List = {
        new Known("stopWindowsOld",@"^(?<a>Windows.*?) build (?<b>\d+(\.\d+)?) is below (?<c>\d+(\.\d+)?)"),
        new Known("stopRuntime",@"Direct3D 12 runtime .*does not load"),
        new Known("stopBarriersUnread",@"cannot check support for enhanced barriers"),
        new Known("stopCardLacks",@"has no D3D12 enhanced barriers, .*no driver adds them","D3D12 enhanced barriers"),
        new Known("stopDriverLacks",@"does not offer D3D12 enhanced barriers","D3D12 enhanced barriers"),
        new Known("stopDriverLacks",@"does not offer shader model 6\.6","shader model 6.6"),
        new Known("stopDriverLacks",@"does not offer D3D12 resource binding tier 3","D3D12 resource binding tier 3"),
        new Known("stopDirect3D",@"^Direct3D 12 .*does not start on this graphics card"),
        new Known("stopCardHung",@"\(device hung\)|DXGI_ERROR_DEVICE_HUNG"),
        new Known("stopCardReset",@"\(device reset\)|DXGI_ERROR_DEVICE_RESET"),
        new Known("stopDriverError",@"^The graphics driver hit an internal error"),
        new Known("stopCardMemory",@"^The graphics card ran out of memory"),
        new Known("stopCardLost",@"^The graphics device was removed|^The graphics card stopped working"),
        new Known("stopHung",@"nothing moved for (?<a>\d+) seconds"),
        new Known("stopMemory",@"\(os error 1455\)|^The game ran out of memory"),
        new Known("stopDiskFull",@"\(os error (112|39)\)"),
        new Known("stopRefused",@"\(os error 5\)"),
        new Known("stopInUse",@"\(os error (32|33)\)"),
        new Known("stopMissing",@"\(os error (2|3)\)")
    };
    internal static IEnumerable<string> Keys { get { return List.Select(k => k.Key).Distinct(); } }

    internal static string Cause(string raw) {
        string line = (raw ?? "").Trim();
        return List.Where(k => k.Read(line) != null).Select(k => k.Key).FirstOrDefault();
    }
    internal static string Why(Locale l,string raw) {
        if (String.IsNullOrWhiteSpace(raw)) return null;
        string line = raw.Trim();
        foreach (var known in List) {
            var with = known.Read(line);
            if (with != null) return l.T(known.Key,with);
        }
        return null;
    }

    internal static Said Of(Shell.Crash crash,StartObstacle.Finding found,Locale l) {
        string why = Why(l,crash.Summary);
        if (found != null && found.Check != null && !(why != null && found.Check.Key == "preflight")) {
            var said = StartObstacle.Words(found,l,at => "");
            return new Said { Title = said.Title, Why = said.Measure ?? said.Advice };
        }
        if (why != null) return Split(why);
        string reason = l.T(crash.ReasonKey,crash.Status).TrimEnd('.','\u3002');
        return new Said { Title = reason.Substring(0,1).ToUpper(l.Culture) + reason.Substring(1) };
    }
    static Said Split(string text) {
        int latin = text.IndexOf(". ",StringComparison.Ordinal), wide = text.IndexOf('\u3002');
        int at = latin < 0 ? wide : wide < 0 ? latin : Math.Min(latin,wide);
        if (at < 0 || at + 1 >= text.Length) return new Said { Title = text };
        return new Said { Title = text.Substring(0,at), Why = text.Substring(at + 1).Trim() };
    }
}
}
