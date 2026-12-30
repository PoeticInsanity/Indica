// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal static partial class OutputShapes {
    internal static readonly string[] Shapes = {"16:9","screen","16:10","21:9","32:9"};
    internal static readonly string[] WideUis = {"edges","centered"};
    internal static readonly HashSet<string> Verified = new HashSet<string> {
        "series-x 3840x2160", "series-s 1920x1080", "series-x 16:9", "series-s 16:9",
        "series-x screen", "series-x 16:10", "series-x 21:9", "series-x 32:9", "series-s screen", "series-s 16:10", "series-s 21:9", "series-s 32:9",
        "series-x 2560x1440", "series-x 1920x1080", "series-x 1664x936", "series-x 1280x720",
        "series-s 3840x2160", "series-s 2560x1440", "series-s 1664x936", "series-s 1280x720",
    };
    internal static bool IsVerified(string console,string value) {
        if (value == null) return true;
        if (console == "series-x" || console == "series-s") return Verified.Contains(console + " " + value);
        return Verified.Contains("series-x " + value) && Verified.Contains("series-s " + value);
    }
    internal static string Untested(string console,string value) {
        if (IsVerified(console,value)) return null;
        if (console == "series-x" || console == "series-s") return console;
        return Verified.Contains("series-x " + value) ? "series-s" : "series-x";
    }
    internal static int[] Parse(string size) {
        if (String.IsNullOrEmpty(size)) return null;
        var p = size.Split('x');
        int w, h;
        return p.Length == 2 && Int32.TryParse(p[0],NumberStyles.None,CultureInfo.InvariantCulture,out w)
            && Int32.TryParse(p[1],NumberStyles.None,CultureInfo.InvariantCulture,out h) && w > 0 && h > 0 ? new[]{w,h} : null;
    }
    internal static int[] ConsoleOutput(string console) { return console == "series-s" ? new[]{1920,1080} : new[]{3840,2160}; }
    internal static string ShapeOf(GraphicsSettings g) {
        string aspect = GraphicsSettings.Known(g.DisplayValue("aspect"),GraphicsSettings.Aspects);
        return GraphicsSettings.Known(g.DisplayValue("shape"),Shapes) ?? (aspect == null ? ShapeDefault(g) : aspect == "screen" ? "screen" : "16:9");
    }
    internal static string ShapeDefault(GraphicsSettings g) { return GraphicsSettings.DisplayModeShown(g.DisplayValue("mode") as string) == "windowed" ? "16:9" : "screen"; }
    internal static void ShapeAgain(GraphicsSettings g) {
        bool stretched = Stretched(g);
        g.SetDisplay("shape",stretched && ShapeDefault(g) == "screen" ? "screen" : null);
        if (!stretched) g.SetDisplay("aspect",null);
    }
    internal static void SetShape(GraphicsSettings g,string shape) { g.SetDisplay("shape",shape); }
    internal static bool Stretched(GraphicsSettings g) { return GraphicsSettings.Known(g.DisplayValue("aspect"),GraphicsSettings.Aspects) == "stretch"; }
    internal static void SetFit(GraphicsSettings g,bool stretched) {
        if (g.DisplayValue("shape") == null && ShapeOf(g) == "screen") SetShape(g,"screen");
        g.SetDisplay("aspect",stretched ? "stretch" : "pillarbox");
    }
    const int Lines = 2160, WidthMost = 7680;
    static bool SameShape(int w,int h,int a,int b) { return Within(w,h,a,b,0.01); }
    static bool Within(int w,int h,int a,int b,double tolerance) { double x = (double)w * b, y = (double)a * h; return Math.Abs(x - y) <= tolerance * y; }
    const double SnapTolerance = 0.03;
    internal static bool SnapWanted() { return (Environment.GetEnvironmentVariable("COROQ_SHAPE_SNAP") ?? "") != "0"; }
    internal static int[] ImposedOutput(int a,int b,int w,int h,bool snap) {
        var near = snap && w > 0 && h > 0 && Within(w,h,a,b,SnapTolerance) ? ScreenOutput(w,h) : null;
        return near ?? ScreenOutput(a,b);
    }
    internal const string TallVariable = "COROQ_SHAPE_TALL";
    internal static bool TallWanted() { return (Environment.GetEnvironmentVariable(TallVariable) ?? "").Trim() != "0"; }
    const int TallLinesLeast = 800, TallLinesDefault = 1600;
    internal static bool Taller(int[] size) { return size != null && size[0] > 0 && (long)size[0] * 9 < (long)size[1] * 16 && !SameShape(size[0],size[1],16,9); }
    internal static int[] ScreenOutput(int w,int h) {
        if (w <= 0 || h <= 0 || SameShape(w,h,16,9)) return null;
        if ((long)w * 9 < (long)h * 16) return SameShape(w,h,16,10) && TallWanted() ? new[]{3840,2400} : null;
        long width = Math.Min(((long)Lines * w + 4L * h) / (8L * h) * 8,WidthMost);
        return new[]{(int)width,Lines};
    }
    internal static bool ScreenHelp(string console,string shape,int monitorWidth,int monitorHeight,OutputPlan plan = null) {
        if (plan != null && plan.Selected && plan.Size[0] == monitorWidth && plan.Size[1] == monitorHeight)
            return false;
        var stage = console == "series-s" && shape != "screen" ? ScreenOutput(monitorWidth,monitorHeight) : null;
        return stage != null && !Taller(stage);
    }
    internal static int[] ShapeOutput(string shape,int monitorWidth,int monitorHeight) {
        switch (shape) {
            case "21:9": return ImposedOutput(21,9,monitorWidth,monitorHeight,SnapWanted());
            case "32:9": return ImposedOutput(32,9,monitorWidth,monitorHeight,SnapWanted());
            case "screen": return ScreenOutput(monitorWidth,monitorHeight);
            case "16:10": return ScreenOutput(16,10);
            default: return null;
        }
    }
    internal static string WideUiOf(GraphicsSettings g) {
        string s = g.DisplayValue("wide_ui") as string;
        return s != null && WideUis.Contains(s.Trim()) ? s.Trim() : WideUis[0];
    }
    internal static void SetWideUi(GraphicsSettings g,string word) { g.SetDisplay("wide_ui",WideUis.Contains(word) ? word : null); }
    internal static bool WideUiApplies(string shape,int monitorWidth,int monitorHeight) {
        var stage = ShapeOutput(shape,monitorWidth,monitorHeight);
        return stage != null && !Taller(stage);
    }
    internal static bool WideLinesWanted() { return (Environment.GetEnvironmentVariable("COROQ_WIDE_LINES") ?? "").Trim() != "0"; }
    internal static int? LinesOf(GraphicsSettings g) {
        object v = g.DisplayValue("lines");
        if (v == null || v is string || v is bool) return null;
        try {
            double d = Convert.ToDouble(v,CultureInfo.InvariantCulture);
            return d == Math.Floor(d) && d >= 720 && d <= 2160 ? (int)d : (int?)null;
        } catch (InvalidCastException) { return null; } catch (FormatException) { return null; } catch (OverflowException) { return null; }
    }
    internal static int[] WideAt(int[] full,int lines) {
        if (Taller(full)) lines = lines <= 0 ? Lines : Math.Max(TallLinesLeast,Math.Min(Lines,lines));
        if (lines <= 0 || lines >= full[1]) return full;
        return new[]{(int)(((long)full[0] * lines + 4L * full[1]) / (8L * full[1]) * 8),lines};
    }
    internal static int[] ShapedAt(int[] full,int? lines) { return WideAt(full,WideLinesWanted() ? lines ?? 0 : 0); }
    internal const int DefaultLines = 1440;
    internal const string DefaultLinesVariable = "COROQ_DEFAULT_LINES";
    internal static bool DefaultLinesWanted() {
        string v = (Environment.GetEnvironmentVariable(DefaultLinesVariable) ?? "").Trim();
        return v != "0" && !String.Equals(v,"console",StringComparison.OrdinalIgnoreCase);
    }
    internal static int? UnchosenLines(int monitorHeight) {
        if (!DefaultLinesWanted()) return null;
        if (monitorHeight > 0 && monitorHeight < 720) return 720;
        return monitorHeight > 0 && monitorHeight < DefaultLines ? monitorHeight : DefaultLines;
    }
    internal static int? UnchosenLines(int[] stage,int roomWidth,int roomHeight,int[] size) {
        if (!Taller(stage)) return UnchosenLines(roomHeight);
        bool wider = (long)roomWidth * 10 > (long)roomHeight * 16 && !SameShape(roomWidth,roomHeight,16,10);
        if (size != null) return wider || !SameShape(size[0],size[1],16,9) ? size[1] : size[0] / 16 * 10;
        if (!DefaultLinesWanted()) return null;
        int shown = Math.Min(roomHeight,roomWidth / 16 * 10);
        return shown <= 0 ? TallLinesDefault : Math.Max(TallLinesLeast,Math.Min(TallLinesDefault,shown));
    }
    internal static int?[] LineChoices(int monitorHeight,bool tall = false) {
        var lines = tall ? new List<int> { 1600, 1200, TallLinesLeast } : new List<int> { 1440, 1080, 720 };
        if (monitorHeight >= lines.Min() && monitorHeight < 2160 && !lines.Contains(monitorHeight)) lines.Add(monitorHeight);
        return new int?[]{null}.Concat(lines.OrderByDescending(n => n).Select(n => (int?)n)).ToArray();
    }
    internal static int[] OutputOf(GraphicsSettings g,string console,int monitorWidth,int monitorHeight) {
        return Plan(g,console,monitorWidth,monitorHeight).Size;
    }
    internal static int[] ScreenFit(string console,int w,int h) {
        var own = ConsoleOutput(console);
        if (w <= 0 || h <= 0) return own;
        var fit = new Tuning { Console = console };
        fit.FitOutput(w,h);
        var size = Parse(fit.Resolution);
        return size != null && (long)size[0] * size[1] < (long)own[0] * own[1] ? size : own;
    }
    internal static int[] RenderOf(int[] output,GraphicsSettings g,string console = null) {
        if (g.Upscaler == null || g.Upscaler == "off") return TitleRender(output,g,console,g.TitleChoice("scaling_mode",TitleScales) ?? TitleScaleFor(console));
        if (!Precedence()) return GraphicsSettings.RenderSizeAt(output[0],output[1],ModePart(g.DlssMode,g.RenderScale));
        return Drawn(output,g,ModePart(g.DlssMode,g.RenderScale));
    }
    const float XessLeast = 0.334f;
    static int[] Drawn(int[] output,GraphicsSettings g,float part) {
        return GraphicsSettings.RenderSizeShown(output[0],output[1],g.Upscaler == "xess" ? Math.Max(part,XessLeast) : part,GraphicsSettings.GridOf(g));
    }
    internal static int[] TitleRender(int[] output,GraphicsSettings g,string console,string scale) {
        if (!Precedence()) return Scaled(output,scale);
        if (InPlaceForFrameGeneration(g) || StandsIn(console)) return GraphicsSettings.RenderSizeShown(output[0],output[1],Part(scale),GraphicsSettings.GridOf(g));
        return console == "series-s" ? Scaled(output,scale) : OnOwnGrid(Scaled(output,scale),output,GraphicsSettings.GridOf(g));
    }
    internal const string PrecedenceVariable = "COROQ_SCALING_PRECEDENCE";
    internal static bool Precedence() {
        string v = (GraphicsSettings.SwitchValue(PrecedenceVariable) ?? "").Trim();
        return v != "0" && !String.Equals(v,"off",StringComparison.OrdinalIgnoreCase);
    }
    internal static int[] ModeRender(int[] output,GraphicsSettings g,string mode) {
        float part = mode == UpscalerModes.Ultra ? UpscalerModes.Percent / 100f : ModePart(mode,g.RenderScale);
        if (!Precedence()) return GraphicsSettings.RenderSizeAt(output[0],output[1],part);
        return Drawn(output,g,part);
    }
    internal static int[] PercentRender(int[] output,GraphicsSettings g,int percent) {
        if (!Precedence()) return GraphicsSettings.RenderSize(output[0],output[1],percent);
        return Drawn(output,g,(float)(percent / 100.0));
    }
    internal const string SeriesSFallbackVariable = "COROQ_S_FALLBACK";
    internal static bool StandsIn(string console) {
        string v = (Environment.GetEnvironmentVariable(SeriesSFallbackVariable) ?? "").Trim();
        return console == "series-s" && (v.Length == 0 || !new[]{"nis","taau","console"}.Contains(v.ToLowerInvariant()));
    }
    internal static readonly string[] StandIns = {"fsr","dlss","xess"};
    internal const string OwnGridVariable = "COROQ_OWN_RENDER_GRID";
    static int[] OnOwnGrid(int[] render,int[] output,int grid) {
        if (grid <= 1 || (Environment.GetEnvironmentVariable(OwnGridVariable) ?? "").Trim() == "0") return render;
        return render.Select((side,i) => Math.Max(side,Math.Min(output[i],(side + grid - 1) / grid * grid))).ToArray();
    }
    static bool InPlaceForFrameGeneration(GraphicsSettings g) {
        return g.FrameGeneration != null && g.FrameGeneration != "off" && g.FrameGenerator != "xess";
    }
    internal static float Part(string scale) {
        var p = (scale ?? TitleScaleDefault).Split('/');
        return Single.Parse(p[0],CultureInfo.InvariantCulture) / Single.Parse(p[1],CultureInfo.InvariantCulture);
    }
    internal const string TitleScaleDefault = "2/3";
    internal static string TitleScaleFor(string console) { return console == "series-x" && !Precedence() ? "1/1" : TitleScaleDefault; }
    internal const string TitleAaVariable = "COROQ_X_TITLE_AA";
    internal static bool TitleAa(GraphicsSettings g,string console,bool dlssByDefault) {
        string asked = (Environment.GetEnvironmentVariable(TitleAaVariable) ?? "").Trim();
        if (asked.Length == 0 && Product.Enabled("COROQ_RESPECT_DLAA")) return false;
        if (asked == "0" || console == "series-s") return false;
        string up = g.Upscaler == GraphicsSettings.Auto || g.Upscaler == null ? (dlssByDefault ? "dlss" : null) : g.Upscaler;
        if (g.DlssMode != "dlaa") return false;
        bool forcedNative = asked == "1" && (up == "fsr" || up == "xess");
        if (up != "dlss" && !forcedNative) return false;
        if (g.FrameGeneration != null && g.FrameGeneration != "off") return false;
        string scale = g.TitleChoice("scaling_mode",TitleScales);
        return scale == null || scale == "1/1";
    }
    internal static int[] Scaled(int[] output,string scale) {
        var p = (scale ?? TitleScaleDefault).Split('/');
        int a = Int32.Parse(p[0],CultureInfo.InvariantCulture), b = Int32.Parse(p[1],CultureInfo.InvariantCulture);
        return new[]{(int)((long)output[0] * a / b),(int)((long)output[1] * a / b)};
    }
    internal static float ModePart(string mode,int? renderScale) {
        switch (mode) {
            case "dlaa": return 1f;
            case "balanced": return 0.58f;
            case "performance": return 0.5f;
            case "ultra_performance": return 1f / 3;
            case "custom": return (renderScale ?? GraphicsSettings.RenderScaleDefault) / 100f;
            default: return 2f / 3;
        }
    }
    internal static int Percent(int[] render,int[] output) { return output[1] > 0 ? (int)Math.Round(render[1] * 100.0 / output[1]) : 100; }
    internal static readonly string[] TitleScales = GraphicsSettings.TitlePicture.First(p => p.Key == "scaling_mode").Value;
    static long Tiles(int w,int h) { return (long)((w + 127) / 128) * ((h + 127) / 128); }
    internal static int UiPoolMiB(int[] output,bool seriesS,bool shaped = false,int[] stage = null) {
        bool listed = GraphicsSettings.Resolutions.Contains(output[0] + "x" + output[1]);
        bool legacy = !shaped && (seriesS || (listed && !(output[0] == 3840 && output[1] == 2160)));
        long surfaces = stage != null ? 2 * Tiles(stage[0],stage[1]) : legacy ? 2 * Tiles(3840,2160) : 0;
        long bytes = (2 * Tiles(output[0],output[1]) + surfaces) * 65536, step = 2L << 20;
        return (int)(((bytes + step - 1) / step * step) >> 20);
    }
}
}
