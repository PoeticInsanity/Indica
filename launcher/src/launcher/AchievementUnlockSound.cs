// Copyright (C) 2026 the Coroq contributors and Indica contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Threading;

namespace Coroq {
// Plays the private achievement unlock sound embedded in coroq-desktop.exe.
// The resource is the exact user-supplied 20,826-byte MP3; nothing is read
// from Downloads or from a loose file at runtime. A fresh, accepted, dated
// unlock from the confirmed bridge dispatches asynchronously once per event
// and only for the active launch session. Achievement/notice opt-outs, quiet
// sync, duplicates and failures stay silent; the visual notice is independent.
internal static class AchievementUnlockSound {
    internal const int ExpectedSize = 20826;
    internal const string ExpectedSha256 = "fc91ac82495869b191e70a3bf555f7f5b44ef63704da0bae4106414bb1f40bae";
    internal const string ResourceName = "indica-achievement-unlock.mp3";

    static readonly object Gate = new object();
    static readonly HashSet<string> Played = new HashSet<string>(StringComparer.Ordinal);
    static byte[] embedded;
    static bool embeddedRead;
    static int aliases;
    internal static Action<byte[]> Player;

    static AchievementUnlockSound() {
        Player = DefaultPlayer();
    }

    static Action<byte[]> DefaultPlayer() {
#if COROQ_DESKTOP_TESTS
        return null;
#else
        return PlayAsync;
#endif
    }

    internal static byte[] EmbeddedBytes() {
        lock (Gate) {
            if (embeddedRead) return embedded;
            embeddedRead = true;
            try {
                using (Stream stream = typeof(AchievementUnlockSound).Assembly.GetManifestResourceStream(ResourceName)) {
                    if (stream == null || stream.Length != ExpectedSize) return embedded = null;
                    byte[] bytes = new byte[ExpectedSize];
                    int at = 0;
                    while (at < bytes.Length) {
                        int read = stream.Read(bytes, at, bytes.Length - at);
                        if (read <= 0) return embedded = null;
                        at += read;
                    }
                    if (stream.ReadByte() != -1) return embedded = null;
                    using (SHA256 sha = SHA256.Create()) {
                        byte[] hash = sha.ComputeHash(bytes);
                        var text = new System.Text.StringBuilder(hash.Length * 2);
                        for (int i = 0; i < hash.Length; i++) text.Append(hash[i].ToString("x2", CultureInfo.InvariantCulture));
                        if (!String.Equals(text.ToString(), ExpectedSha256, StringComparison.Ordinal)) return embedded = null;
                    }
                    embedded = bytes;
                    return embedded;
                }
            } catch (Exception e) {
                if (e is OutOfMemoryException) throw;
                return embedded = null;
            }
        }
    }

    internal static bool OnUnlock(Preferences prefs, string sessionId, string eventId) {
        if (prefs == null || !AchievementsUiHost.NoticesEnabled(prefs)) return false;
        string active = AchievementsIntegration.ActiveSession;
        if (String.IsNullOrEmpty(active) || !String.Equals(active, sessionId, StringComparison.Ordinal)) return false;
        if (String.IsNullOrEmpty(eventId)) return false;
        byte[] bytes = EmbeddedBytes();
        if (bytes == null) return false;
        Action<byte[]> player = Player;
        if (player == null) return false;
        lock (Gate) {
            if (!Played.Add(eventId)) return false;
        }
        try {
            player(bytes);
            return true;
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
            return false;
        }
    }

    internal static void ResetForTests() {
        lock (Gate) {
            Played.Clear();
            embedded = null;
            embeddedRead = false;
        }
        Player = DefaultPlayer();
    }

    static void PlayAsync(byte[] bytes) {
        var worker = new Thread(delegate() { PlayOnWorker(bytes); });
        worker.IsBackground = true;
        worker.Name = "Indica achievement sound";
        worker.Start();
    }

    static void PlayOnWorker(byte[] bytes) {
        string alias = "indica_ach_" + Process.GetCurrentProcess().Id.ToString(CultureInfo.InvariantCulture)
            + "_" + Interlocked.Increment(ref aliases).ToString(CultureInfo.InvariantCulture);
        string path = Path.Combine(Path.GetTempPath(), alias + ".mp3");
        try {
            using (var stream = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None)) {
                stream.Write(bytes, 0, bytes.Length);
                stream.Flush(true);
            }
            string open = "open \"" + path + "\" type mpegvideo alias " + alias;
            if (mciSendString(open, IntPtr.Zero, 0, IntPtr.Zero) == 0) {
                mciSendString("play " + alias + " wait", IntPtr.Zero, 0, IntPtr.Zero);
                mciSendString("close " + alias, IntPtr.Zero, 0, IntPtr.Zero);
            }
        } catch (Exception e) {
            if (e is OutOfMemoryException) throw;
        } finally {
            try { if (File.Exists(path)) File.Delete(path); }
            catch (Exception e) { if (e is OutOfMemoryException) throw; }
        }
    }

    [DllImport("winmm.dll", CharSet = CharSet.Unicode)]
    static extern int mciSendString(string command, IntPtr returnValue, int returnLength, IntPtr hwndCallback);
}
}
