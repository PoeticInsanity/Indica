// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace Coroq {
internal sealed class PastSession {
    public string started { get; set; }
    public long seconds { get; set; }
    public string end { get; set; }
    public int code { get; set; }
    public bool world { get; set; }
    public string console { get; set; }
    public string upscaler { get; set; }
    public string mode { get; set; }
    public string fg { get; set; }
    public string version { get; set; }
    internal DateTime? Started {
        get {
            DateTime at;
            return DateTime.TryParse(started,CultureInfo.InvariantCulture,DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal,out at) ? (DateTime?)at : null;
        }
    }
    internal bool Crashed { get { return end == "crashed"; } }
}

internal static class SessionHistory {
    internal const string FileName = "sessions.json";
    internal const int Kept = 30;
    const long MostBytes = 256 * 1024;
    static readonly string[] Ends = {"ended","crashed"};
    static readonly Regex Word = new Regex(@"^[a-z0-9_.\-]{1,24}$",RegexOptions.CultureInvariant);
    internal static bool Enabled { get { return Product.Enabled("COROQ_SESSION_HISTORY"); } }

    static string Clean(string value) { return value != null && Word.IsMatch(value) ? value : null; }
    internal static bool Sound(PastSession s) {
        if (s == null || !s.Started.HasValue || s.seconds < 0 || s.seconds > 31L * 24 * 3600 || !Ends.Contains(s.end)) return false;
        s.console = Clean(s.console); s.upscaler = Clean(s.upscaler); s.mode = Clean(s.mode); s.fg = Clean(s.fg); s.version = Clean(s.version);
        return true;
    }
    internal static List<PastSession> Read(string titleHome) {
        string file = Path.Combine(titleHome,FileName);
        try {
            if (!File.Exists(file) || new FileInfo(file).Length > MostBytes) return new List<PastSession>();
            string text = File.ReadAllText(file,Encoding.UTF8);
            if (!text.TrimStart().StartsWith("[",StringComparison.Ordinal)) return new List<PastSession>();
            var list = Files.Json.Deserialize<List<PastSession>>(text) ?? new List<PastSession>();
            return list.Where(Sound).OrderByDescending(s => s.Started.Value).Take(Kept).ToList();
        } catch (Exception e) {
            if (e is IOException || e is UnauthorizedAccessException || e is ArgumentException || e is InvalidOperationException) return new List<PastSession>();
            throw;
        }
    }
    internal static void Add(string titleHome,PastSession session) {
        if (!Sound(session)) return;
        var list = Read(titleHome);
        list.Insert(0,session);
        Directory.CreateDirectory(titleHome);
        string file = Path.Combine(titleHome,FileName), temp = Files.Unique(titleHome);
        try {
            File.WriteAllText(temp,Files.Json.Serialize(list.Take(Kept).ToList()),new UTF8Encoding(false));
            Files.Publish(temp,file);
        } finally { if (File.Exists(temp)) File.Delete(temp); }
    }
    internal static PastSession Of(DateTime started,TimeSpan lasted,bool crashed,int code,bool world,string console,GraphicsSettings g) {
        return new PastSession { started = started.ToUniversalTime().ToString("o",CultureInfo.InvariantCulture), seconds = (long)Math.Max(0,lasted.TotalSeconds),
            end = crashed ? "crashed" : "ended", code = code, world = world, console = console,
            upscaler = g == null ? null : g.Upscaler, mode = g == null ? null : g.DlssMode, fg = g == null ? null : g.FrameGeneration, version = Product.Version };
    }
}
}
