// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Globalization;

namespace Coroq {
internal static class CapFrames {
    internal const string Field = "frame_rate_cap_frames";
    internal const string Env = "COROQ_FPS_CAP_DISPLAYED";
    internal const string ChoiceEnv = "COROQ_FPS_CAP_CHOICE";
    internal const string MenuKey = "menu.cap_frames";
    internal static readonly string[] ChoiceKeys = {"menu.cap_frames.displayed","menu.cap_frames.rendered"};

    internal static bool Offered(string variable) { return variable == null || variable.Trim() != "0"; }
    internal static bool Offered() { return Offered(Environment.GetEnvironmentVariable(ChoiceEnv)); }
    internal static bool? Forced(string value) {
        if (value == null) return null;
        return value.Trim() != "0";
    }
    internal static bool Displayed(GraphicsSettings g) { return g.CapFramesCounted != GraphicsSettings.CapFramesWords[1]; }
    internal static void Set(GraphicsSettings g,bool displayed) { g.CapFramesCounted = GraphicsSettings.CapFramesWords[displayed ? 0 : 1]; }
    internal static bool Effective(GraphicsSettings g,string variable,string choiceVariable) {
        return Forced(variable) ?? (!Offered(choiceVariable) || Displayed(g));
    }
    internal static bool Effective(GraphicsSettings g) {
        return Effective(g,Environment.GetEnvironmentVariable(Env),Environment.GetEnvironmentVariable(ChoiceEnv));
    }
    internal static string Lock(string variable,string forcedText) { return Forced(variable) == null ? null : GameMenu.Format(forcedText,Env); }

    static bool Limit(string rate,out int limit) { limit = 0; return rate != null && Int32.TryParse(rate,NumberStyles.None,CultureInfo.InvariantCulture,out limit) && limit > 0; }
    internal static bool Limited(string rate) { int limit; return Limit(rate,out limit); }
    internal static string Series(string code,string template,string rate,string generation,bool displayed) {
        int limit, n;
        if (!Limit(rate,out limit)) return null;
        if (generation == null || !generation.EndsWith("x",StringComparison.Ordinal)
            || !Int32.TryParse(generation.Substring(0,generation.Length - 1),NumberStyles.None,CultureInfo.InvariantCulture,out n) || n < 2) return null;
        double shown = displayed ? limit : (double)limit * n, rendered = displayed ? (double)limit / n : limit;
        return GameMenu.Format(template,Rate(shown,code),Rate(rendered,code),n.ToString(CultureInfo.InvariantCulture));
    }
    internal static string Rate(double v,string code) {
        double tenths = Math.Round(v * 10,MidpointRounding.AwayFromZero) / 10;
        bool whole = Math.Abs(tenths - Math.Round(tenths)) < 1e-6;
        string text = tenths.ToString(whole ? "0" : "0.0",CultureInfo.InvariantCulture);
        return code == "en" || code == "zh-CN" ? text : text.Replace('.',',');
    }
}
}
