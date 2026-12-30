// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;

namespace Coroq {
internal static class TempFolder {
    internal const string Switch = "COROQ_TEMP_FALLBACK";
    internal static readonly string[] Names = { "TEMP", "TMP" };

    internal static bool Refused(Exception e) {
        return e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is NotSupportedException || e is System.Security.SecurityException;
    }
    static bool Works(string folder) {
        try {
            Directory.CreateDirectory(folder);
            string file = Path.Combine(folder,"coroq-" + Guid.NewGuid().ToString("N") + ".tmp");
            using (new FileStream(file,FileMode.CreateNew,FileAccess.Write,FileShare.None,1,FileOptions.DeleteOnClose)) return true;
        } catch (Exception e) { if (!Refused(e)) throw; return false; }
    }

    internal static string Settle() {
        if (Environment.GetEnvironmentVariable(Switch) == "0") return null;
        string said = "";
        try { said = Path.GetTempPath(); if (Works(said)) return null; }
        catch (Exception e) { if (!Refused(e)) throw; }
        string usual = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Temp");
        if (!Works(usual)) return null;
        foreach (string name in Names) Environment.SetEnvironmentVariable(name,usual);
        return said;
    }
}
}
