// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.Threading;

namespace Coroq {
internal static class RunDateChecks {
    internal static void Run() {
        Action<bool,string> need = (ok,what) => { if (!ok) throw new InvalidOperationException("runDates: " + what); };
        var before = Thread.CurrentThread.CurrentCulture;
        try {
            DateTime now = new DateTime(2026,12,21,23,30,0,DateTimeKind.Local), evening = new DateTime(2026,12,21,20,8,0), earlier = new DateTime(2026,12,11,16,3,0), past = new DateTime(2025,12,11,16,3,0);
            Func<string,DateTime,string> said = (code,at) => new Locale(code,code).RunDate(DateTime.SpecifyKind(at,DateTimeKind.Local).ToUniversalTime(),now);
            foreach (string windows in new[]{ "fr-FR", "en-US" }) {
                Thread.CurrentThread.CurrentCulture = new CultureInfo(windows,false);
                string late = windows == "en-US" ? "8:08 PM" : "20:08", four = windows == "en-US" ? "4:03 PM" : "16:03";
                need(said("en",evening) == "Today,\u00A0" + late,"today: " + said("en",evening));
                need(said("en",earlier) == "Dec\u00A011,\u00A0" + four,"this year: " + said("en",earlier));
                need(said("en",past) == "Dec\u00A011, 2025,\u00A0" + four,"another year: " + said("en",past));
                foreach (string code in Locale.Codes) {
                    string today = said(code,evening), day = said(code,earlier), year = said(code,past);
                    need(today.EndsWith(late,StringComparison.Ordinal) && day.Contains("11") && day.EndsWith(four,StringComparison.Ordinal) && year.Contains("2025") && !day.Contains("2026") && today != day,
                        code + ": " + today + " | " + day + " | " + year);
                }
            }
        } finally { Thread.CurrentThread.CurrentCulture = before; }
        Console.WriteLine("runDates: today, this year, another year, " + Locale.Codes.Length + " languages, the hour on Windows' own clock");
    }
}
}
