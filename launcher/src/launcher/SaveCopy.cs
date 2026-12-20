// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;
using System.Linq;

namespace Coroq {
internal static class SaveCopy {
    internal const int Kept = 10;
    internal const string Prefix = "Coroq-saves-";

    internal static string Put(string snapshot,string folder) {
        if (String.IsNullOrEmpty(folder) || !Mods.FullPath(folder) || String.IsNullOrEmpty(snapshot) || !File.Exists(snapshot)) return null;
        try {
            Directory.CreateDirectory(folder);
            string stamp = Prefix + DateTime.Now.ToString("yyyyMMdd-HHmmss",System.Globalization.CultureInfo.InvariantCulture);
            string dest = Path.Combine(folder,stamp + ".zip");
            for (int n = 2; File.Exists(dest); n++) dest = Path.Combine(folder,stamp + "-" + n.ToString(System.Globalization.CultureInfo.InvariantCulture) + ".zip");
            string temp = dest + ".part";
            File.Copy(snapshot,temp,true);
            File.Move(temp,dest);
            File.SetLastWriteTimeUtc(dest,DateTime.UtcNow);
            foreach (string old in Directory.GetFiles(folder,Prefix + "*.zip").OrderByDescending(f => File.GetLastWriteTimeUtc(f)).ThenByDescending(f => f,StringComparer.Ordinal).Skip(Kept))
                File.Delete(old);
            return dest;
        } catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException || e is NotSupportedException || e is ArgumentException) return null;
            throw;
        }
    }
}
}
