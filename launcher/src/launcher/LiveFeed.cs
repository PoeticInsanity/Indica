// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;

namespace Coroq {
internal sealed class LiveFigures {
    internal sealed class Use { internal string Name; internal double Mb; }
    internal sealed class Step { internal string Value, Name, Cost; internal bool Paused; }

    internal long At, FramesEnd;
    internal int Pid;
    internal double[] Frames = new double[0];
    internal double? Displayed, Rendered, FrameMs, Latency, Low1, Low01, Longest, Limit, TargetMs, FullMs;
    internal int? Hitches;
    internal bool LargeRendered, LatencyEstimated;
    internal string Holds;
    internal double? CpuMs, CpuLoad, CpuBusiest;
    internal double? GpuMs, GpuLoad, GpuTemp, GpuClock, GpuPower;
    internal double? VramUsed, VramTotal, RamUsed, RamTotal, RamOwn;
    internal string VramLevel;
    internal readonly List<Use> Uses = new List<Use>();
    internal string Note;
    internal bool NoteWarns;
    internal readonly List<Step> Path = new List<Step>();
    internal string ExtraName, ExtraSaid;
    internal string[] Foot = new string[0];

    internal bool Generating { get { return Displayed.HasValue && Rendered > 0; } }
    internal double? Hero { get { return Generating && LargeRendered ? Rendered : Displayed ?? Rendered; } }
    internal double? Low(double? ofRendered) { return Generating && !LargeRendered ? ofRendered * Displayed / Rendered : ofRendered; }

    static double? Real(object v) {
        if (!(v is int || v is long || v is decimal || v is double)) return null;
        double d = Convert.ToDouble(v,CultureInfo.InvariantCulture);
        return Double.IsNaN(d) || Double.IsInfinity(d) || d < 0 ? null : (double?)d;
    }
    static double? NotZero(object v) { var d = Real(v); return d >= 1 ? d : null; }
    static int? Whole(object v) { var d = Real(v); return d < Int32.MaxValue ? (int?)(int)Math.Round(d.Value) : null; }
    static string Word(object v) {
        var s = v as string;
        return String.IsNullOrWhiteSpace(s) || s.Length > 200 || s.Any(Char.IsControl) ? null : s;
    }
    static string OneOf(object v,params string[] words) { return Array.IndexOf(words,v as string) >= 0 ? (string)v : null; }
    static IEnumerable<object> Many(object v) { var a = v as ArrayList; return a == null ? Enumerable.Empty<object>() : a.Cast<object>(); }

    internal static double? WrittenAt(Dictionary<string,object> doc) { return doc != null && object.Equals(doc.Get("format"),"coroq-live") ? Real(doc.Get("at_ms")) : null; }
    internal static LiveFigures Of(Dictionary<string,object> doc) {
        double? at = WrittenAt(doc);
        if (!at.HasValue) return null;
        int? pid = Whole(doc.Get("pid"));
        var panel = doc.Get("panel") as Dictionary<string,object>;
        if (!pid.HasValue || panel == null) return null;
        Func<string,Dictionary<string,object>> part = key => panel.Get(key) as Dictionary<string,object>;
        Dictionary<string,object> cpu = part("cpu"), gpu = part("gpu"), vram = part("vram"), ram = part("ram"), note = part("note"), extra = part("extra_frames");
        var f = new LiveFigures { At = (long)at.Value, Pid = pid.Value,
            Displayed = Real(panel.Get("displayed_fps")), Rendered = Real(panel.Get("rendered_fps")), FrameMs = Real(panel.Get("frame_ms")), Low1 = Real(panel.Get("low1_fps")),
            Latency = NotZero(panel.Get("latency_ms")), LatencyEstimated = object.Equals(panel.Get("latency_estimated"),true), Low01 = Real(panel.Get("low01_fps")), Longest = Real(panel.Get("longest_ms")), Hitches = Whole(panel.Get("hitches")), Limit = Real(panel.Get("limit_fps")),
            LargeRendered = object.Equals(panel.Get("large_rendered"),true), TargetMs = Real(panel.Get("target_ms")), FullMs = Real(panel.Get("full_ms")), Holds = OneOf(panel.Get("held_by"),"cpu","gpu"),
            CpuMs = Real(cpu.Get("ms")), CpuLoad = Real(cpu.Get("load_percent")), CpuBusiest = Real(cpu.Get("busiest_percent")),
            GpuMs = Real(gpu.Get("ms")), GpuLoad = Real(gpu.Get("load_percent")), GpuTemp = Real(gpu.Get("temp_c")), GpuClock = Real(gpu.Get("clock_mhz")), GpuPower = Real(gpu.Get("power_w")),
            VramUsed = Real(vram.Get("used_mb")), VramTotal = Real(vram.Get("total_mb")), VramLevel = OneOf(vram.Get("level"),"high","full"),
            RamUsed = Real(ram.Get("used_mb")), RamTotal = Real(ram.Get("total_mb")), RamOwn = Real(ram.Get("own_mb")),
            Note = Word(note.Get("text")), NoteWarns = object.Equals(note.Get("warning"),true), ExtraName = Word(extra.Get("name")), ExtraSaid = Word(extra.Get("said")),
            FramesEnd = (long)(Real(panel.Get("frames_end")) ?? 0), Frames = Many(panel.Get("frames_ms")).Select(Real).Where(v => v > 0).Select(v => v.Value).ToArray(),
            Foot = Many(panel.Get("foot")).Select(Word).Where(w => w != null).Take(MostFoot).ToArray() };
        foreach (var use in Many(vram.Get("uses")).OfType<Dictionary<string,object>>().Take(MostUses)) {
            string name = Word(use.Get("name")); double? mb = Real(use.Get("mb"));
            if (name != null && mb.HasValue) f.Uses.Add(new Use { Name = name, Mb = mb.Value });
        }
        foreach (var step in Many(panel.Get("path")).OfType<Dictionary<string,object>>().Take(MostSteps)) {
            string value = Word(step.Get("value")), name = Word(step.Get("name"));
            if (value != null && name != null) f.Path.Add(new Step { Value = value, Name = name, Cost = Word(step.Get("cost")), Paused = object.Equals(step.Get("paused"),true) });
        }
        return f;
    }
    const int MostUses = 3, MostSteps = 8, MostFoot = 12;
}

internal sealed class LiveFeed {
    internal const int KeptMs = 10 * 60 * 1000, StaleMs = 5000;
    const double JoinMs = 400;
    const int TypicalOf = 300;

    internal struct Frame { internal double End; internal float Ms; }

    readonly List<Frame> frames = new List<Frame>();
    long counted;

    internal LiveFigures Now { get; private set; }
    internal double Typical { get; private set; }
    internal IList<Frame> Frames { get { return frames; } }

    internal bool Take(LiveFigures f) {
        if (f == null || (Now != null && f.Pid == Now.Pid && f.At <= Now.At)) return false;
        if (Now != null && f.Pid != Now.Pid) { frames.Clear(); counted = 0; }
        Add(f);
        Now = f;
        return true;
    }
    void Add(LiveFigures f) {
        long unseen = counted > 0 && f.FramesEnd >= counted ? f.FramesEnd - counted : f.Frames.Length;
        bool follows = counted > 0 && f.FramesEnd >= counted && unseen <= f.Frames.Length;
        counted = f.FramesEnd;
        var fresh = f.Frames.Skip(Math.Max(0,f.Frames.Length - (int)Math.Min(unseen,Int32.MaxValue))).ToList();
        if (fresh.Count == 0) return;
        double end = f.At - fresh.Sum(), last = frames.Count > 0 ? frames[frames.Count - 1].End : Double.NegativeInfinity;
        if (follows && Math.Abs(end - last) < JoinMs) end = last;
        end = Math.Max(end,last);
        foreach (double ms in fresh) { end += ms; frames.Add(new Frame { End = end, Ms = (float)ms }); }
        double from = end - KeptMs;
        if (frames[0].End < from - KeptMs / 10) frames.RemoveRange(0,frames.FindIndex(x => x.End >= from));
        var recent = frames.Skip(frames.Count - TypicalOf).Select(x => x.Ms).OrderBy(ms => ms).ToList();
        Typical = recent[recent.Count / 2];
    }

    internal double[] Columns(double endMs,double spanMs,int count,double hitchMs) {
        var worst = new double[count]; var sum = new double[count]; var parts = new int[count];
        double start = endMs - spanMs, step = spanMs / count;
        for (int i = frames.Count - 1; i >= 0 && frames[i].End > start; i--) {
            var f = frames[i];
            int first = (int)Math.Floor((f.End - f.Ms - start) / step), last = (int)Math.Ceiling((f.End - start) / step) - 1;
            for (int c = Math.Max(0,first); c <= Math.Min(count - 1,last); c++) { worst[c] = Math.Max(worst[c],f.Ms); sum[c] += f.Ms; parts[c]++; }
        }
        return Enumerable.Range(0,count).Select(c => parts[c] == 0 ? Double.NaN : worst[c] > hitchMs ? worst[c] : sum[c] / parts[c]).ToArray();
    }
}

internal sealed class LiveReader {
    internal const string WatchName = "watch";
    const int MostBytes = 256 * 1024, SilentMs = 10000;
    static readonly DateTime Epoch = new DateTime(1970,1,1,0,0,0,DateTimeKind.Utc);

    readonly string home;
    DateTime seen, asked = DateTime.MaxValue;
    int engine;

    internal LiveReader(string home) { this.home = home; }
    internal bool Silent { get; private set; }

    internal static string WatchFile(string home) { return Path.Combine(home,CliExtras.LiveFolder,WatchName); }

    internal void Watch() {
        string file = WatchFile(home);
        if (asked == DateTime.MaxValue) asked = CliExtras.Clock();
        try {
            if (File.Exists(file)) File.SetLastWriteTimeUtc(file,DateTime.UtcNow);
            else { Directory.CreateDirectory(Path.GetDirectoryName(file)); File.WriteAllText(file,""); }
        } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    internal void Leave() {
        asked = DateTime.MaxValue;
        try { File.Delete(WatchFile(home)); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }
    internal LiveFigures Read() {
        string file = CliExtras.LiveFile(home);
        try {
            var info = new FileInfo(file);
            if (!info.Exists || info.LastWriteTimeUtc == seen) return null;
            seen = info.LastWriteTimeUtc;
            var doc = Confined.ReadJson(home,file,MostBytes);
            var now = CliExtras.Clock(); double? at = LiveFigures.WrittenAt(doc);
            if (!at.HasValue || Math.Abs((now - Epoch).TotalMilliseconds - at.Value) > LiveFeed.StaleMs) return null;
            var f = LiveFigures.Of(doc);
            Silent = f == null && (now - asked).TotalMilliseconds > SilentMs;
            if (f == null) return null;
            if (f.Pid != engine) { if (!CliExtras.Engines().Contains(f.Pid)) return null; engine = f.Pid; }
            return f;
        } catch (Exception e) { if (Diagnostics.Unavailable(e)) return null; throw; }
    }
}
}
