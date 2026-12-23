// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Text.RegularExpressions;
using System.Threading;

namespace Coroq {
internal static class RegionalFormatChecks {
    static readonly string[] Formats = { "tr-TR", "ar-SA", "fa-IR", "th-TH", "ja-JP", "hu-HU", "fr-FR", "en-US" };
    internal static void Run(string root) {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("regionalFormats: " + what); };
        string home = Path.Combine(root,"regional"), data = Path.Combine(home,"data"), history = Path.Combine(home,"history");
        Directory.CreateDirectory(data); File.WriteAllText(Path.Combine(data,"save.bin"),"save");
        var day = new DateTime(2026,12,24,3,5,0);
        var before = Thread.CurrentThread.CurrentCulture;
        try {
            foreach (string format in Formats) {
                Thread.CurrentThread.CurrentCulture = CultureInfo.GetCultureInfo(format);
                DateTime from = DateTime.UtcNow.AddSeconds(-1), made;
                string copy = Path.GetFileName(Archives.Write(data,history,"build","manual",format));
                need(DateTime.TryParseExact(copy.Substring(0,23),"yyyyMMdd-HHmmss-fffffff",CultureInfo.InvariantCulture,DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,out made)
                    && made >= from && made <= DateTime.UtcNow,format + ", the name of a copy: " + copy);
                need(SaveFiles.DayStamp(day) == "20261224" && SaveFiles.MinuteStamp(day) == "20261224-0305",format + ", the names proposed for an export: " + SaveFiles.DayStamp(day) + ", " + SaveFiles.MinuteStamp(day));
                var fault = Shell.Crash.PrimaryFrom("0xC0000005 (an access violation) at XINPUT1_4.DLL+0x1F2C");
                need(fault != null && fault.Module == "XINPUT1_4.DLL" && fault.Offset == 0x1f2c,format + ", the program a stop names: " + (fault == null ? "none" : fault.Module + "+" + fault.Offset));
                need(EngineErrors.Shown("AUTHORIZATION: x") == "[private]",format + ", a private line shown: " + EngineErrors.Shown("AUTHORIZATION: x"));
            }
        } finally { Thread.CurrentThread.CurrentCulture = before; }
        var loose = typeof(RegionalFormatChecks).Assembly.GetTypes().Where(t => !t.ContainsGenericParameters)
            .SelectMany(t => t.GetFields(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly)).Where(f => f.FieldType == typeof(Regex))
            .Where(f => { var r = (Regex)f.GetValue(null); return r != null && ((r.Options & RegexOptions.IgnoreCase) != 0 || r.ToString().Contains("(?i")) && (r.Options & RegexOptions.CultureInvariant) == 0; })
            .Select(f => f.DeclaringType.Name + "." + f.Name).OrderBy(n => n,StringComparer.Ordinal).ToList();
        need(loose.Count == 0,"patterns that change with the format of Windows: " + String.Join(", ",loose));
        Console.WriteLine("regionalFormats: names of copies and exports, stops and private lines read alike in " + Formats.Length + " formats; no pattern follows the format of Windows");
    }
}
}
