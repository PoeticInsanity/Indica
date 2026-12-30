// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.IO;

namespace Coroq {
internal static class ProfileFolder {
    internal const string Variable = "COROQ_PROFILE_DIR";
    internal static string Said { get { return Environment.GetEnvironmentVariable(Variable); } }
    internal static string Refused { get { return Refuses(Said) ? Said : null; } }
    internal static bool Refuses(string said) { return said != null && From(said) == null; }
    internal static string From(string dir) {
        if (String.IsNullOrWhiteSpace(dir)) return null;
        dir = dir.Trim();
        bool absolute = dir.Length > 2 && ((Char.IsLetter(dir[0]) && dir[1] == ':' && (dir[2] == '\\' || dir[2] == '/')) || dir.StartsWith(@"\\",StringComparison.Ordinal));
        if (!absolute) return null;
        try { return Path.GetFullPath(dir).TrimEnd('\\'); }
        catch (Exception e) { if (e is ArgumentException || e is NotSupportedException || e is PathTooLongException || e is System.Security.SecurityException) return null; throw; }
    }
}
}
