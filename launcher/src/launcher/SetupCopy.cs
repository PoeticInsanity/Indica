// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.IO;
using System.Text.RegularExpressions;

namespace Coroq {
internal static class SetupCopy {
    static readonly Regex Ours = new Regex(@"\ACoroqSetup-[0-9a-f]{8}\.exe\z",RegexOptions.CultureInvariant);

    internal static string New(string folder) {
        return Path.Combine(folder,"CoroqSetup-" + Guid.NewGuid().ToString("N").Substring(0,8) + ".exe");
    }

    internal static List<string> Clean(string folder,string running) {
        var gone = new List<string>();
        string self = Path.GetFileName(running);
        try {
            foreach (var file in new DirectoryInfo(folder).GetFiles("CoroqSetup-????????.exe")) {
                if (!Ours.IsMatch(file.Name) || String.Equals(file.Name,self,StringComparison.OrdinalIgnoreCase) || (file.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                try { file.Delete(); gone.Add(file.Name); } catch (IOException) {} catch (UnauthorizedAccessException) {}
            }
        } catch (Exception e) { if (!TempFolder.Refused(e)) throw; }
        return gone;
    }
}
}
