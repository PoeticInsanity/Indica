// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace Coroq {
internal static class VramFit {
    internal const long MinimumVram = 7680L << 20;
    const long OnePassUpTo = 8192;
    internal static readonly string[] Trims = { "neural_rendering", "ray_reconstruction", "frame_warp", "dlss_preset", "frame_generation" };
    internal const string Experimental = "experimental", Heavy = "heavy";
    internal const string ModelFile = "vram-model.json", ObservedFile = "vram-observed.json";
    internal const double Spread = 0.3, SpreadMeasured = 0.15;

    internal sealed class Model {
        internal long ReservePercent, ReserveMin, ReserveMax, Split, OutputMin, OutputMax, InternalMin, InternalMax, Int8Discount, AlternateGenerator;
        internal long NeuralBase, Warp, WarpWithFg, StreamDivisor, StreamCapMib, StreamX, StreamS, StreamMin, StreamMax, KeptDivisor, KeptMin, KeptMax;
        internal long MarginDivisor, MarginMin, Over;
        internal double OutputPixels, InternalPixels, OutputRate, InternalRate, FeatureRate, NeuralRate, WarpRate, StreamPercent, KeptPercent;
        internal long[] SeriesS, SeriesX, Pro, Amd, TextureOne, TextureTwo, Rr, Fg;
        internal readonly Dictionary<string,double[]> Scales = new Dictionary<string,double[]>();

        internal static Model Parse(string text) {
            var d = Files.Json.DeserializeObject(text) as Dictionary<string,object>;
            if (d == null) throw new InvalidDataException(ModelFile + ": an object expected");
            Func<string,object> field = key => { object v; if (!d.TryGetValue(key,out v)) throw new InvalidDataException(ModelFile + ": " + key + " missing"); return v; };
            Func<string,long> whole = key => Convert.ToInt64(field(key),CultureInfo.InvariantCulture);
            Func<string,double> rate = key => Convert.ToDouble(field(key),CultureInfo.InvariantCulture);
            Func<object,double[]> list = v => ((IEnumerable)v).Cast<object>().Select(n => Convert.ToDouble(n,CultureInfo.InvariantCulture)).ToArray();
            Func<string,int,long[]> tiers = (key,n) => {
                var values = list(field(key)).Select(v => (long)v).ToArray();
                if (values.Length != n) throw new InvalidDataException(ModelFile + ": " + key + " needs " + n + " numbers");
                return values;
            };
            var m = new Model {
                ReservePercent = whole("reserve_percent"), ReserveMin = whole("reserve_min"), ReserveMax = whole("reserve_max"), Split = whole("split"),
                OutputMin = whole("output_min"), OutputMax = whole("output_max"), InternalMin = whole("internal_min"), InternalMax = whole("internal_max"),
                Int8Discount = whole("int8_discount"), AlternateGenerator = whole("alternate_generator"), NeuralBase = whole("neural_base"),
                Warp = whole("warp"), WarpWithFg = whole("warp_with_fg"), StreamDivisor = whole("stream_divisor"), StreamCapMib = whole("stream_cap_mib"),
                StreamX = whole("stream_x"), StreamS = whole("stream_s"), StreamMin = whole("stream_min"), StreamMax = whole("stream_max"),
                KeptDivisor = whole("kept_divisor"), KeptMin = whole("kept_min"), KeptMax = whole("kept_max"),
                MarginDivisor = whole("margin_divisor"), MarginMin = whole("margin_min"), Over = whole("over"),
                OutputPixels = rate("output_pixels"), InternalPixels = rate("internal_pixels"), OutputRate = rate("output_rate"), InternalRate = rate("internal_rate"),
                FeatureRate = rate("feature_rate"), NeuralRate = rate("neural_rate"), WarpRate = rate("warp_rate"),
                StreamPercent = rate("stream_percent"), KeptPercent = rate("kept_percent"),
                SeriesS = tiers("series_s",2), SeriesX = tiers("series_x",2), Pro = tiers("pro",2), Amd = tiers("amd",2),
                TextureOne = tiers("texture_one",2), TextureTwo = tiers("texture_two",2), Rr = tiers("rr",2), Fg = tiers("fg",3) };
            var scales = field("scales") as Dictionary<string,object>;
            if (scales == null) throw new InvalidDataException(ModelFile + ": scales needs an object");
            foreach (var pair in scales) {
                var ratio = list(pair.Value);
                if (ratio.Length != 2 || !(ratio[0] > 0 && ratio[1] >= ratio[0])) throw new InvalidDataException(ModelFile + ": scales." + pair.Key);
                m.Scales[pair.Key] = ratio;
            }
            return m;
        }
        internal long Budget(long dedicated,long observed,long cap) {
            long reserve = Math.Max(ReserveMin,Math.Min(dedicated * ReservePercent / 100,ReserveMax));
            long available = observed > 0 ? observed : Math.Max(0,dedicated - reserve);
            return cap > 0 ? Math.Min(available,cap) : available;
        }
        internal long Margin(long budget) { return Math.Max(budget / MarginDivisor,MarginMin); }
        internal double AutoStream(long budget,long dedicatedBytes,bool x) {
            double physical = dedicatedBytes == 0 ? budget : dedicatedBytes / 1048576.0;
            double available = Math.Min(physical,budget);
            if (available <= 0 || physical >= Split) return x ? StreamX : StreamS;
            return Math.Min(Math.Floor(available * 16 / StreamDivisor) / 16,StreamCapMib);
        }
    }

    static Model calibrated;
    internal static Model Calibrated {
        get {
            if (calibrated != null) return calibrated;
            using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(ModelFile)) {
                if (stream == null) throw new InvalidOperationException(ModelFile + " is not embedded");
                using (var reader = new StreamReader(stream)) calibrated = Model.Parse(reader.ReadToEnd());
            }
            return calibrated;
        }
    }

    internal sealed class Choice {
        internal string Upscaler, DlssMode, DlssPreset, FrameGeneration, FrameGenerator;
        internal bool RayReconstruction, FrameWarp, NeuralRendering, ProDetail;
        internal int TextureDetail;
        internal double NeuralScale = 1;
        internal int NeuralPasses = 1;
        internal static Choice Of(GraphicsSettings g,Gpu gpu) {
            return new Choice { Upscaler = g.Upscaler, DlssMode = g.DlssMode, DlssPreset = g.DlssPreset, FrameGeneration = g.FrameGeneration,
                FrameGenerator = g.FrameGenerator, RayReconstruction = g.RayReconstruction, FrameWarp = g.FrameWarp,
                NeuralRendering = g.SwitchWord("dlss_nr") != "off" && gpu != null && gpu.RtxSeries == 50, TextureDetail = g.TextureDetail,
                NeuralScale = Int32.Parse(g.SwitchWord("dlss_nr_scale"),CultureInfo.InvariantCulture) / 100.0,
                NeuralPasses = Int32.Parse(g.SwitchWord("dlss_nr_passes"),CultureInfo.InvariantCulture),
                ProDetail = Ultra(g,"bvh_quality") && Ultra(g,"vehicle_max_texture_quality") };
        }
        static bool Ultra(GraphicsSettings g,string key) { object v; return g.TitleSettings.TryGetValue(key,out v) && v as string == "ultra"; }
        internal Choice Copy() { return (Choice)MemberwiseClone(); }
    }
    internal sealed class Seen {
        internal string Gpu, Driver;
        internal readonly Dictionary<string,string> Settings = new Dictionary<string,string>();
        internal long Windows, PeakUsedMb, MedianUsedMb, MedianBudgetMb, MaxPressureLevel, OverTargetSamples, TotalSamples;
        internal bool Calm { get { return MaxPressureLevel <= 1 && OverTargetSamples * 100 <= TotalSamples; } }
        internal static Seen Parse(string text) {
            var d = Files.Json.DeserializeObject(text) as Dictionary<string,object>;
            if (d == null) return null;
            object v;
            Func<string,long> whole = key => d.TryGetValue(key,out v) && (v is int || v is long || v is decimal) ? Convert.ToInt64(v,CultureInfo.InvariantCulture) : -1;
            if (whole("schema") != 1) return null;
            var s = new Seen { Gpu = d.TryGetValue("gpu",out v) ? v as string : null, Driver = d.TryGetValue("driverVersion",out v) ? v as string : null,
                Windows = whole("windows"), PeakUsedMb = whole("peakUsedMb"), MedianUsedMb = whole("medianUsedMb"), MedianBudgetMb = whole("medianBudgetMb"),
                MaxPressureLevel = whole("maxPressureLevel"), OverTargetSamples = whole("overTargetSamples"), TotalSamples = whole("totalSamples") };
            var settings = d.TryGetValue("settings",out v) ? v as Dictionary<string,object> : null;
            if (String.IsNullOrEmpty(s.Gpu) || String.IsNullOrEmpty(s.Driver) || settings == null || s.Windows < 3 || s.PeakUsedMb <= 0 || s.MedianBudgetMb <= 0
                || s.MaxPressureLevel < 0 || s.OverTargetSamples < 0 || s.TotalSamples <= 0) return null;
            foreach (var pair in settings) {
                var word = pair.Value as string;
                if (word == null) return null;
                s.Settings[pair.Key] = word;
            }
            return s;
        }
        internal bool Same(IDictionary<string,string> identity) {
            return identity.Count == Settings.Count && identity.All(pair => { string w; return Settings.TryGetValue(pair.Key,out w) && w == pair.Value; });
        }
    }
    internal sealed class Card {
        internal long Vram;
        internal bool Rtx;
        internal int Vendor;
        internal string Arch, Console;
        internal int Width, Height, RenderWidth, RenderHeight;
        internal long CardBudget, StreamMib, ObservedBudget;
        internal Seen Last;
    }
    internal sealed class Result {
        internal string Verdict, Arch, Preset;
        internal long Estimate, Budget, Total;
        internal bool Tight, HeavyPreset, BelowMinimum;
        internal Seen Last;
        internal readonly List<string> Parts = new List<string>();
        internal readonly List<long> Costs = new List<long>();
        internal readonly List<string> Flagged = new List<string>();
        internal double Low { get { return Estimate / 1024.0 - (Last != null ? SpreadMeasured : Spread); } }
        internal double High { get { return Estimate / 1024.0 + (Last != null ? SpreadMeasured : Spread); } }
    }

    static long Round(double v) { return (long)Math.Round(v,MidpointRounding.AwayFromZero); }
    static long Clamp(long v,long low,long high) { return Math.Max(low,Math.Min(v,high)); }
    static double Pixels(int w,int h) { return w >= 1 && w <= 65535 && h >= 1 && h <= 65535 ? (double)w * h : 0; }
    internal static int Multiplier(string mode) { return mode == "dynamic" ? 4 : FrameGen.Multiplier(mode); }
    static double[] RatioOf(string text) {
        if (text == null) return null;
        string[] parts = text.Split('/');
        double a, b;
        if (parts.Length != 2 || !Double.TryParse(parts[0],NumberStyles.Float,CultureInfo.InvariantCulture,out a)
            || !Double.TryParse(parts[1],NumberStyles.Float,CultureInfo.InvariantCulture,out b) || !(a > 0 && b >= a)) return null;
        return new[]{a,b};
    }
    static double[] ScaleOf(Model m,Card c,Choice g,bool enabled) {
        double[] ratio = null;
        if (enabled) {
            string mode = g.DlssMode == "dlaa" ? "native" : g.DlssMode == null ? null : g.DlssMode.Replace('_',' ');
            if (mode != null) m.Scales.TryGetValue(mode,out ratio);
        }
        if (ratio == null) m.Scales.TryGetValue(c.Console != "series-s" ? "performance" : "quality",out ratio);
        return ratio ?? new[]{1.0,1.0};
    }
    internal static string PresetOf(Choice g) {
        switch (g.DlssPreset) {
            case "j": case "k": case "l": case "m": return g.DlssPreset.ToUpperInvariant();
            case "recommended":
                switch (g.DlssMode) {
                    case "dlaa": case "quality": case "balanced": return "K";
                    case "performance": return "M";
                    case "ultra_performance": return "L";
                    default: return null;
                }
            default: return null;
        }
    }
    internal static long StreamTarget(Model m,Card c,string textureBudget,long asked,long? processBytes,long? ram) {
        bool x = c.Console != "series-s";
        long own = x ? m.StreamX : m.StreamS, dedicated = c.Vram >> 20;
        bool third = GraphicsSettings.SwitchValue("COROQ_STREAM_THIRD") != "0", automatic = GraphicsSettings.SwitchValue("COROQ_SMALL_CARD_STREAM") != "0";
        long card = third && c.CardBudget > 0 && dedicated > 0 ? Math.Min(dedicated,c.CardBudget) : dedicated;
        long process = processBytes.HasValue && processBytes.Value > 0 ? processBytes.Value >> 20 : m.Budget(dedicated,0,0);
        bool small = card > 0 && card < 10240;
        string mode = textureBudget ?? (automatic ? "auto" : "game");
        long rule = mode == "reduced" || (mode == "auto" && small) ? Math.Min(card,process) / 3 : 0;
        long target = asked > 0 && (third || (automatic && small)) ? (rule > 0 ? Math.Min(asked,rule) : asked) : asked > 0 ? asked : rule;
        if (target > 0 && target < own) return target;
        bool raise = x && GraphicsSettings.SwitchValue("COROQ_STREAM_POOL_12G") != "0" && dedicated >= 14336 && (!ram.HasValue || ram.Value == 0 || ram.Value >= (24L << 30))
            && (asked == 0 || asked > own) && !(mode == "reduced");
        if (!raise) return 0;
        long pool = asked > own ? Math.Min(Math.Min(asked,16384),dedicated * 3 / 4) : Math.Min(12288,dedicated * 3 / 5);
        if (GraphicsSettings.SwitchValue("COROQ_STREAM_POOL_16G_CAP") != "0" && dedicated < 19968) pool = Math.Min(pool,8192);
        return pool > own ? pool : 0;
    }

    static Result Estimate(Card c,Choice g) {
        var m = Calibrated;
        var r = new Result { Arch = c.Arch ?? "unknown", Last = c.Last };
        Action<string,long> add = (part,cost) => { if (cost <= 0) return; r.Estimate += cost; r.Parts.Add(part); r.Costs.Add(cost); };
        bool x = c.Console != "series-s", nvidia = c.Rtx, amd = c.Vendor == 0x1002 || r.Arch.StartsWith("rdna",StringComparison.Ordinal);
        int multiplier = Multiplier(g.FrameGeneration);
        bool enabled = GraphicsSettings.Upscales(g.Upscaler) || multiplier >= 2;
        bool dlss = nvidia && (GraphicsSettings.DlssChosen(g.Upscaler) || (!GraphicsSettings.Upscales(g.Upscaler) && multiplier >= 2));
        r.Total = (long)Math.Round(Math.Max(0,c.Vram) / 1048576.0,MidpointRounding.AwayFromZero);
        r.Budget = m.Budget(r.Total,c.ObservedBudget,c.CardBudget);
        int tier = r.Budget >= m.Split ? 1 : 0;
        double output = Pixels(c.Width,c.Height);
        double outMp = (output > 0 ? output : m.OutputPixels) / 1e6;
        double rendered = Pixels(c.RenderWidth,c.RenderHeight) / 1e6;
        if (rendered <= 0) { var ratio = ScaleOf(m,c,g,enabled); rendered = outMp * (ratio[0] / ratio[1]) * (ratio[0] / ratio[1]); }
        double delta = outMp - m.OutputPixels / 1e6;
        long outputCost = Clamp(Round(delta * m.OutputRate),m.OutputMin,m.OutputMax);
        long internalCost = Clamp(Round((rendered - m.InternalPixels / 1e6) * m.InternalRate),m.InternalMin,m.InternalMax);
        long baseCost = (x ? m.SeriesX : m.SeriesS)[tier] + Math.Min(outputCost,0) + Math.Min(internalCost,0);
        if (amd) baseCost += m.Amd[tier];
        if (g.TextureDetail == 1) baseCost -= m.TextureOne[tier];
        if (g.TextureDetail == 2) baseCost -= m.TextureTwo[tier];
        double target = c.StreamMib > 0 ? c.StreamMib : (x ? m.StreamX : m.StreamS);
        baseCost += Clamp(Round((target - m.AutoStream(r.Budget,c.Vram,x)) * m.StreamPercent / 100),m.StreamMin,m.StreamMax);
        add("console",baseCost + (g.ProDetail && x ? m.Pro[tier] : 0));
        add("resolution",Math.Max(outputCost,0));
        add("upscaler_mode",Math.Max(internalCost,0));
        long extra = Math.Max(0,Round(delta * m.FeatureRate));
        bool rr = dlss && g.RayReconstruction;
        if (rr) add("ray_reconstruction",m.Rr[tier] + extra);
        if (nvidia && enabled && g.NeuralRendering) {
            double nr = g.NeuralScale > 0 ? Math.Min(g.NeuralScale,1) : 1;
            int passes = r.Total > OnePassUpTo ? Math.Max(g.NeuralPasses,1) : 1;
            add("neural_rendering",(m.NeuralBase + Round(m.NeuralRate * (outMp / (m.OutputPixels / 1e6)) * nr * nr)) * passes);
        }
        bool imported = !nvidia && g.FrameGenerator == "dlss", alternate = imported || g.FrameGenerator == "fsr" || g.FrameGenerator == "xess";
        long fg = enabled && multiplier >= 2 ? m.Fg[imported ? 0 : Math.Min(multiplier - 2,2)] + extra + (alternate ? m.AlternateGenerator : 0) : 0;
        add("frame_generation",fg);
        if (nvidia && enabled && g.FrameWarp && (fg == 0 || !alternate)) add("frame_warp",(fg > 0 ? m.WarpWithFg : m.Warp) + Math.Max(0,Round(delta * m.WarpRate)));
        bool over = r.Budget > 0 && r.Estimate >= r.Budget + m.Over;
        r.Tight = r.Budget > 0 && r.Estimate + m.Margin(r.Budget) >= r.Budget;
        if (r.Tight) {
            r.Flagged.AddRange(r.Parts.Where(p => p != "console" || x));
            if (g.TextureDetail < 2) r.Flagged.Add("texture_detail");
        }
        r.Preset = dlss ? PresetOf(g) : null;
        r.HeavyPreset = r.Budget > 0 && dlss && !rr && (r.Arch == "turing" || r.Arch == "ampere") && (r.Preset == "M" || r.Preset == "L");
        if (r.HeavyPreset) r.Flagged.Add("dlss_preset");
        r.Verdict = over ? "over" : r.Tight || r.HeavyPreset ? "tight" : "fits";
        return r;
    }
    internal static Result Measure(Card c,Choice g) {
        var r = Estimate(c,g);
        r.BelowMinimum = r.Verdict == "over" && c.Vram > 0 && c.Vram < MinimumVram && Reduce(c,g.Copy()).Count == 0;
        return r;
    }
    internal static List<string> Reduce(Card c,Choice g) {
        var done = new List<string>();
        var r = Estimate(c,g);
        foreach (string trim in Trims) {
            if (r.Verdict == "fits") break;
            if (r.Verdict != "over" && trim != "dlss_preset") continue;
            if (!r.Flagged.Contains(trim)) continue;
            Trim(g,trim);
            done.Add(trim);
            r = Estimate(c,g);
        }
        return done;
    }
    internal static void Trim(Choice g,string trim) {
        switch (trim) {
            case "neural_rendering": g.NeuralRendering = false; break;
            case "ray_reconstruction": g.RayReconstruction = false; break;
            case "frame_warp": g.FrameWarp = false; break;
            case "dlss_preset": g.DlssPreset = "default"; break;
            case "frame_generation": g.FrameGeneration = "off"; break;
        }
    }
    internal static void Apply(GraphicsSettings g,string trim) {
        switch (trim) {
            case "neural_rendering": g.SetSwitch("dlss_nr","off"); break;
            case "ray_reconstruction": g.RayReconstruction = false; break;
            case "frame_warp": g.FrameWarp = false; break;
            case "dlss_preset": g.DlssPreset = "default"; break;
            case "frame_generation": g.FrameGeneration = "off"; break;
        }
    }
    static string FieldOf(string trim) {
        switch (trim) {
            case "neural_rendering": return "dlss_nr";
            case "ray_reconstruction": return "dlss_rr";
            default: return trim;
        }
    }
    internal sealed class Before {
        readonly List<string> trims;
        readonly Dictionary<string,object> fields = new Dictionary<string,object>();
        readonly string frameGeneration;
        internal Before(GraphicsSettings g,IEnumerable<string> trims) {
            this.trims = trims.ToList();
            frameGeneration = g.FrameGeneration;
            foreach (string trim in this.trims) if (trim != "frame_generation") fields[FieldOf(trim)] = g.Field(FieldOf(trim));
        }
        internal IList<string> Trims { get { return trims; } }
        internal void Restore(GraphicsSettings g) {
            foreach (string trim in trims) {
                if (trim == "frame_generation") g.FrameGeneration = frameGeneration;
                else g.SetField(FieldOf(trim),fields[FieldOf(trim)]);
            }
        }
    }
    internal static string[] Badges(string key,Choice g,Card c) {
        switch (key) {
            case "ray_reconstruction": case "neural_rendering": case "frame_generation": return new[]{Heavy};
            case "dlss_preset": return g.DlssPreset == "m" || g.DlssPreset == "l" ? new[]{Experimental} : new string[0];
            case "console": return c.Console != "series-s" ? new[]{Heavy} : new string[0];
            case "resolution": return c.Height >= 1440 || (long)c.Width * c.Height >= 2560L * 1440 ? new[]{Heavy} : new string[0];
            default: return new string[0];
        }
    }
    internal static Dictionary<string,string> Identity(Card c,GraphicsSettings g,long streamBudget) {
        Func<bool,string> word = on => on ? "on" : "off";
        string upscaler = g.Upscaler == null || g.Upscaler == GraphicsSettings.Auto ? "default" : g.Upscaler == "native" ? "off" : g.Upscaler;
        string[] details = { "full", "1 level down", "2 levels down" };
        var choice = Choice.Of(g,null);
        return new Dictionary<string,string> {
            {"console", c.Console == "series-s" ? "series-s" : "series-x"},
            {"resolution", Size(c.Width,c.Height)},
            {"render", Size(c.RenderWidth,c.RenderHeight)},
            {"upscaler", upscaler},
            {"frameGeneration", g.FrameGeneration ?? "off"},
            {"frameGenerator", g.FrameGenerator ?? "default"},
            {"textureDetail", details[Math.Max(0,Math.Min(2,g.TextureDetail))]},
            {"rayReconstruction", word(g.RayReconstruction)},
            {"frameWarp", word(g.FrameWarp)},
            {"neuralRendering", word(g.SwitchWord("dlss_nr") != "off")},
            {"dlssPreset", g.DlssPreset ?? "default"},
            {"proDetail", word(choice.ProDetail && c.Console != "series-s")},
            {"textureBudget", g.Field("texture_budget") as string ?? "default"},
            {"streamBudget", streamBudget.ToString(CultureInfo.InvariantCulture)},
            {"cardBudget", c.CardBudget.ToString(CultureInfo.InvariantCulture)},
        };
    }
    static string Size(int w,int h) { return w.ToString(CultureInfo.InvariantCulture) + "x" + h.ToString(CultureInfo.InvariantCulture); }
    static string Gb(long mib) { return (mib / 1024.0).ToString("0.##",CultureInfo.InvariantCulture); }
    internal static string Line(Result r,Card c,Choice g) {
        if (r == null || r.Verdict == "fits") return null;
        var active = new List<string>();
        foreach (string part in r.Parts) {
            switch (part) {
                case "console": active.Add("console=" + (c.Console == "series-s" ? "series-s" : "series-x")); break;
                case "resolution": active.Add("resolution=" + Size(c.Width,c.Height)); break;
                case "upscaler_mode": active.Add("render=" + Size(c.RenderWidth,c.RenderHeight)); break;
                case "frame_generation": active.Add("frame_generation=" + g.FrameGeneration); break;
                default: active.Add(part); break;
            }
        }
        if (r.Flagged.Contains("dlss_preset")) active.Add("dlss_preset=" + r.Preset);
        string last = r.Last == null ? "" : "; last run: peak " + Gb(r.Last.PeakUsedMb) + " GB, " + (r.Last.Calm ? "calm" : "pressure");
        return "Config fit: " + r.Verdict + " (est. " + Gb(r.Estimate) + " / " + Gb(r.Budget) + " GB usable on " + Gb(r.Total) + " GB " + r.Arch
            + "; active: " + String.Join(", ",active) + last + ")";
    }
}

internal sealed partial class Shell {
    string seenPath;
    DateTime seenStamp;
    VramFit.Seen seenRecord;
    VramFit.Seen SeenIn(GameEntry game) {
        if (game == null) return null;
        string file;
        try { file = Path.Combine(TitleFolder(game),VramFit.ObservedFile); }
        catch (ArgumentException) { return null; }
        try {
            if (!File.Exists(file)) { seenPath = null; seenRecord = null; return null; }
            var stamp = File.GetLastWriteTimeUtc(file);
            if (file == seenPath && stamp == seenStamp) return seenRecord;
            var info = new FileInfo(file);
            VramFit.Seen read = null;
            if ((info.Attributes & FileAttributes.ReparsePoint) == 0 && info.Length > 0 && info.Length <= 64 * 1024)
                try { read = VramFit.Seen.Parse(File.ReadAllText(file)); } catch (ArgumentException) { } catch (InvalidOperationException) { }
            seenPath = file; seenStamp = stamp; seenRecord = read;
            return read;
        } catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; return null; }
    }
    long StreamBudgetFor(string console) { return Tuning.Floored(prefs.streamBudget,console); }
    VramFit.Card FitCard(GraphicsSettings g,GameEntry game = null) {
        var gpu = SettingsGpu;
        if (gpu == null || gpu.uma == true || gpu.vram < (2L << 30)) return null;
        var output = OutputOf(g);
        if (output == null) return null;
        string console = NextConsole(g);
        var render = OutputShapes.RenderOf(output,g,console);
        var card = new VramFit.Card { Vram = gpu.vram, Rtx = gpu.Rtx, Vendor = gpu.vendor, Arch = GpuFamily.Architecture(gpu.name), Console = console,
            Width = output[0], Height = output[1], RenderWidth = render == null ? 0 : render[0], RenderHeight = render == null ? 0 : render[1],
            CardBudget = prefs.cardBudget > 0 ? prefs.cardBudget : g.VramLimit };
        long asked = StreamBudgetFor(console);
        card.StreamMib = VramFit.StreamTarget(VramFit.Calibrated,card,g.Field("texture_budget") as string,asked,gpu.budget,hardware == null ? null : hardware.ram);
        var seen = SeenIn(game ?? current);
        if (seen != null && seen.Gpu == gpu.name && seen.Driver == gpu.driver) {
            card.ObservedBudget = seen.MedianBudgetMb;
            if (seen.Same(VramFit.Identity(card,g,asked))) card.Last = seen;
        }
        return card;
    }
    VramFit.Result FitOf(GraphicsSettings g) {
        var card = FitCard(g);
        if (card == null) return null;
        var fit = VramFit.Measure(card,VramFit.Choice.Of(g,SettingsGpu));
        return fit.Budget > 0 ? fit : null;
    }
    string FitPart(string part,VramFit.Card c) {
        switch (part) {
            case "console": return ConsoleName(c.Console);
            case "resolution": return SizeText(new[]{c.Width,c.Height});
            case "upscaler_mode": return GameMenu.Label(Setting("upscaler_mode"),locale.Code,false);
            case "ray_reconstruction": return M("menu.dlss_rr");
            case "neural_rendering": return M("menu.sw.dlss_nr");
            case "frame_warp": return M("menu.frame_warp");
            case "frame_generation": return GameMenu.Label(Setting("frame_generation"),locale.Code,false);
            default: return part;
        }
    }
    List<string> FitWords(VramFit.Result fit) {
        var words = new List<string>();
        if (fit.Verdict == "over") words.Add(T("vramFit_over"));
        else if (fit.Tight) words.Add(T("vramFit_tight"));
        else if (!fit.HeavyPreset) words.Add(T("vramFit_fits"));
        if (fit.BelowMinimum) words.Add(T("vramFitMinimum"));
        if (fit.HeavyPreset) words.Add(T("vramFitPreset",fit.Preset));
        return words;
    }
    string FitGb(double gb) { return Math.Max(0,gb).ToString("0.0",locale.Culture); }
    string FitRange(VramFit.Result fit) { return FitGb(fit.Low) + "–" + FitGb(fit.High); }
    string LastRunWords(VramFit.Result fit) {
        if (fit.Last == null) return null;
        return T(fit.Last.Calm ? "vramFitLast_calm" : "vramFitLast_pressure",FitGb(fit.Last.PeakUsedMb / 1024.0),FitGb(fit.Budget / 1024.0));
    }
    void FitBadges(FrameworkElement row,string key,GraphicsSettings g) {
        var opt = row as OptRow;
        var head = opt == null ? null : opt.Head as Panel;
        if (head == null) return;
        var card = FitCard(g);
        if (card == null) {
            var output = OutputOf(g);
            card = new VramFit.Card { Console = NextConsole(g), Width = output == null ? 0 : output[0], Height = output == null ? 0 : output[1] };
        }
        var badges = VramFit.Badges(key,VramFit.Choice.Of(g,SettingsGpu),card);
        if (badges.Length == 0) return;
        var fit = FitOf(g);
        bool flagged = fit != null && fit.Flagged.Contains(key);
        foreach (string badge in badges) {
            var tag = Badge(T(badge == VramFit.Experimental ? "fgExperimental" : "vramHeavy"),P(flagged ? "AmberSoft" : "Field"),P(flagged ? "Amber" : "Muted"));
            tag.Margin = new Thickness(8,0,0,0);
            if (flagged) tag.ToolTip = String.Join(" ",FitWords(fit));
            head.Children.Add(tag);
        }
    }
    void VramFitRow(Panel panel,GraphicsSettings g,bool edit) {
        var card = FitCard(g);
        if (card == null) return;
        var fit = VramFit.Measure(card,VramFit.Choice.Of(g,SettingsGpu));
        if (fit.Budget <= 0) return;
        Func<long,string> gb = n => FitGb(n / 1024.0);
        var said = FitWords(fit);
        var value = Text(T("vramFitValue",FitRange(fit),gb(fit.Budget)),14,P("Ink"),600);
        value.VerticalAlignment = VerticalAlignment.Center;
        var below = new StackPanel { Margin = new Thickness(0,8,0,0) };
        Brush tone = P(fit.Verdict == "over" ? "Danger" : fit.Verdict == "tight" ? "Amber" : "AccentLine");
        var bar = Theme.ClipRound(new Grid { Height = 4, MaxWidth = 360, HorizontalAlignment = HorizontalAlignment.Left, Width = 360 },"bar");
        bar.Children.Add(new Border { Background = P("Field") });
        double share = Math.Max(0.02,Math.Min(1,(double)fit.Estimate / fit.Budget));
        bar.Children.Add(new Border { Background = tone, RenderTransform = new ScaleTransform(share,1), RenderTransformOrigin = new Point(0,0.5) });
        bar.ToolTip = String.Join("  ·  ",fit.Parts.Select((part,i) => FitPart(part,card) + " " + gb(fit.Costs[i])));
        below.Children.Add(bar);
        foreach (string words in said) { var line = Text(words,13,tone); line.Margin = new Thickness(0,6,0,0); below.Children.Add(line); }
        string last = LastRunWords(fit);
        if (last != null) { var seen = Text(last,13,P("Muted")); seen.Margin = new Thickness(0,6,0,0); seen.TextWrapping = TextWrapping.Wrap; below.Children.Add(seen); }
        if (fit.Verdict == "over" && edit) {
            var trims = VramFit.Reduce(card,VramFit.Choice.Of(g,SettingsGpu));
            if (trims.Count > 0) {
                var reduce = Btn(T("vramFitReduce"),delegate { ReduceToFit(g,trims); },"Button",GlyphOf(0xE74A));
                reduce.HorizontalAlignment = HorizontalAlignment.Left; reduce.Margin = new Thickness(0,10,0,0); reduce.MinHeight = 34;
                below.Children.Add(reduce);
            }
        }
        AutomationProperties.SetName(below,T("vramFit") + ": " + value.Text + ". " + String.Join(" ",said) + (last == null ? "" : " " + last));
        Opt(panel,T("vramFit"),When("vram_limit_mb"),T("vramFitHint"),value,below);
    }
    void ReduceToFit(GraphicsSettings g,List<string> trims) {
        if (g.ReadOnly) return;
        var before = new VramFit.Before(g,trims);
        foreach (string trim in trims) VramFit.Apply(g,trim);
        LogImage("reduced to fit in video memory (" + String.Join(", ",trims) + ")",g);
        SaveGraphics(g);
        if (trims.Contains("frame_generation")) MfgConfigWritten(g);
        var undo = Btn(T("vramFitUndo"),delegate {
            var now = CurrentGraphicsFor(g);
            before.Restore(now);
            LogImage("reduce to fit undone",now);
            SaveGraphics(now);
            if (trims.Contains("frame_generation")) MfgConfigWritten(now);
        },"Button",GlyphOf(0xE7A7));
        Toast(T("vramFitReduced"),TrimWords(trims),"success",undo);
    }
    string TrimWords(IEnumerable<string> trims) { return String.Join(", ",trims.Select(t => T("vramFitTrim_" + t))); }
    GraphicsSettings CurrentGraphicsFor(GraphicsSettings g) { return demo ? g : CurrentGraphics(); }

    readonly HashSet<string> vramClosed = new HashSet<string>();
    sealed class VramTrim { internal string Game, Signature; internal VramFit.Before Before; }
    VramTrim vramTrim;
    static string FitSignature(VramFit.Card c,VramFit.Choice g) {
        return String.Join("|",new object[]{ c.Vram, c.Rtx, c.Arch, c.Console, c.Width, c.Height, c.RenderWidth, c.RenderHeight, c.CardBudget, c.StreamMib, c.ObservedBudget,
            g.Upscaler, g.DlssMode, g.DlssPreset, g.FrameGeneration, g.FrameGenerator ?? "", g.RayReconstruction, g.FrameWarp, g.NeuralRendering, g.TextureDetail, g.ProDetail }
            .Select(o => Convert.ToString(o,CultureInfo.InvariantCulture)));
    }
    FrameworkElement VramStrip(GameEntry g) {
        var settings = GraphicsFor(g);
        var card = FitCard(settings,g);
        if (card == null) return null;
        var choice = VramFit.Choice.Of(settings,SettingsGpu);
        var fit = VramFit.Measure(card,choice);
        if (fit.Budget <= 0) return null;
        string game = TitleKey(g), signature = FitSignature(card,choice);
        if (vramTrim != null && (vramTrim.Game != game || vramTrim.Signature != signature)) vramTrim = null;
        var trimmed = vramTrim;
        if (vramClosed.Contains(game + "|" + signature) || (trimmed == null && fit.Verdict != "over")) return null;
        string title = trimmed != null ? T("vramFitReduced") : T("vramFitOver",FitRange(fit),FitGb(fit.Budget / 1024.0));
        string detail = trimmed != null ? TrimWords(trimmed.Before.Trims) : fit.BelowMinimum ? T("vramFitMinimum") : LastRunWords(fit);
        var strip = new Border { CornerRadius = Theme.Round("notice"), Background = P("AmberSoft"), Padding = new Thickness(16,10,8,10), Margin = new Thickness(0,16,0,0) };
        var dock = new DockPanel();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        bool free = !working && !(playing && playGame == g) && !settings.ReadOnly;
        if (trimmed != null) {
            var undo = Btn(T("vramFitUndo"),delegate {
                Guard(delegate {
                    var now = GraphicsFor(g);
                    if (now.ReadOnly) return;
                    trimmed.Before.Restore(now);
                    SaveFor(g,now);
                    if (trimmed.Before.Trims.Contains("frame_generation")) MfgConfigWrittenIn(TitleHome(g),now);
                    LogImage("reduce to fit undone",now);
                });
                vramTrim = null; RenderPage(false);
            },"Button",GlyphOf(0xE7A7));
            undo.IsEnabled = free; undo.Margin = new Thickness(10,0,0,0);
            buttons.Children.Add(undo);
        } else {
            var trims = VramFit.Reduce(card,choice.Copy());
            if (trims.Count > 0) {
                var reduce = Btn(T("vramFitReduce"),delegate {
                    Guard(delegate {
                        var now = GraphicsFor(g);
                        if (now.ReadOnly) return;
                        var before = new VramFit.Before(now,trims);
                        foreach (string trim in trims) VramFit.Apply(now,trim);
                        SaveFor(g,now);
                        if (trims.Contains("frame_generation")) MfgConfigWrittenIn(TitleHome(g),now);
                        LogImage("reduced to fit in video memory (" + String.Join(", ",trims) + ")",now);
                        var after = FitCard(now,g);
                        vramTrim = after == null ? null : new VramTrim { Game = game, Signature = FitSignature(after,VramFit.Choice.Of(now,SettingsGpu)), Before = before };
                    });
                    RenderPage(false);
                },"Button",GlyphOf(0xE74A));
                reduce.IsEnabled = free; reduce.Margin = new Thickness(10,0,0,0);
                buttons.Children.Add(reduce);
            }
        }
        string closedKey = game + "|" + signature;
        var hide = Btn("",delegate { vramClosed.Add(closedKey); vramTrim = null; RenderPage(false); },"IconStyle",GlyphOf(0xE711));
        hide.ToolTip = T("close"); AutomationProperties.SetName(hide,T("close")); hide.Margin = new Thickness(4,0,0,0);
        buttons.Children.Add(hide);
        DockPanel.SetDock(buttons,Dock.Right); dock.Children.Add(buttons);
        var line = new DockPanel { VerticalAlignment = VerticalAlignment.Center };
        var mark = Glyph(GlyphOf(0xE7BA),15,P("Amber")); mark.VerticalAlignment = VerticalAlignment.Top; mark.Margin = new Thickness(0,2,0,0);
        DockPanel.SetDock(mark,Dock.Left); line.Children.Add(mark);
        var words = new StackPanel { Margin = new Thickness(10,0,0,0) };
        var head = Text(title,14,P("Ink"),600); head.TextWrapping = TextWrapping.Wrap; words.Children.Add(head);
        if (detail != null) { var why = Text(detail,13,P("Muted")); why.TextWrapping = TextWrapping.Wrap; why.Margin = new Thickness(0,2,0,0); words.Children.Add(why); }
        line.Children.Add(words);
        dock.Children.Add(line);
        strip.Child = dock;
        AutomationProperties.SetName(strip,title + (detail == null ? "" : ". " + detail));
        return strip;
    }
    void MfgConfigWrittenIn(string settingsHome,GraphicsSettings g) {
        if (demo) return;
        try { MfgUnlocker.WriteConfig(settingsHome,g,Environment.GetEnvironmentVariable(MfgUnlocker.Env)); }
        catch (Exception e) { if (!Diagnostics.Unavailable(e)) throw; }
    }
    string FitLine() {
        var g = current != null ? GraphicsFor(current) : CurrentGraphics();
        var card = FitCard(g);
        if (card == null) return null;
        var choice = VramFit.Choice.Of(g,SettingsGpu);
        return VramFit.Line(VramFit.Measure(card,choice),card,choice);
    }
}
}
