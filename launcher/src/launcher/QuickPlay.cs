// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
/// <summary>Quick Play "New game": a fresh, isolated data profile under
/// %LOCALAPPDATA%\Indica\quickplay, never the player's saves or profiles.
/// The launch hook swaps only the effective copy of Preferences handed to
/// the engine, so prefs.data, prefs.profile and all saves stay untouched.</summary>
internal static class QuickPlay {
    internal const string FolderName = "quickplay";
    internal const int Keep = 5;
    internal sealed class PendingNew {
        internal string GamePath, DataDir;
    }
    internal static PendingNew Pending;

    internal static bool SafeKey(string key) {
        return !String.IsNullOrEmpty(key) && key.Length <= 64 && key.All(c => (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-');
    }
    internal static string BaseFolder(string localRoot = null) {
        string local = String.IsNullOrEmpty(localRoot) ? Product.Local : localRoot;
        if (String.IsNullOrEmpty(local)) throw new InvalidOperationException("local app data folder unavailable");
        return Path.Combine(local,"Indica",FolderName);
    }
    internal static string CreateNewGame(string gameKey,DateTime now,string localRoot = null) {
        if (!SafeKey(gameKey)) throw new ArgumentException("quick play game key");
        string parent = Path.Combine(BaseFolder(localRoot),gameKey);
        Directory.CreateDirectory(parent);
        string stamp = now.ToUniversalTime().ToString("yyyyMMdd-HHmmss-fff",CultureInfo.InvariantCulture) + "-" + Guid.NewGuid().ToString("N").Substring(0,8);
        string profile = Path.Combine(parent,stamp);
        Directory.CreateDirectory(profile);
        string data = Path.Combine(profile,"data");
        Directory.CreateDirectory(data);
        try {
            string[] old = Directory.GetDirectories(parent).Where(d => !String.Equals(Path.GetFileName(d),stamp,StringComparison.OrdinalIgnoreCase))
                .OrderByDescending(d => Path.GetFileName(d),StringComparer.Ordinal).Skip(Keep - 1).ToArray();
            foreach (string gone in old) {
                if ((File.GetAttributes(gone) & FileAttributes.ReparsePoint) != 0) continue;
                try { Directory.Delete(gone,true); } catch (IOException) {} catch (UnauthorizedAccessException) {}
            }
        } catch (IOException) {} catch (UnauthorizedAccessException) {}
        return data;
    }
    internal static void BeginNewGame(GameEntry game,string dataDir) {
        if (game == null || String.IsNullOrEmpty(game.path) || String.IsNullOrEmpty(dataDir)) throw new ArgumentException("quick play pending");
        Pending = new PendingNew { GamePath = game.path, DataDir = dataDir };
    }
    internal static bool IsPending(GameEntry game) {
        return Pending != null && game != null && String.Equals(Pending.GamePath,game.path,StringComparison.OrdinalIgnoreCase);
    }
    internal static string TakeNewGame(GameEntry game) {
        if (!IsPending(game)) return null;
        string data = Pending.DataDir;
        Pending = null;
        return data;
    }
    internal static void ClearPending() { Pending = null; }

    /// <summary>Applies a pending New game profile to the effective copy
    /// of preferences used for one launch. Returns true when applied.</summary>
    internal static bool ApplyPending(GameEntry game,Preferences effective) {
        string fresh = TakeNewGame(game);
        if (fresh == null || effective == null) return false;
        effective.data = fresh;
        effective.profile = null;
        return true;
    }
}
}
