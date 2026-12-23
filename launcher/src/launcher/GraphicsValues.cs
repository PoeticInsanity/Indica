// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed partial class GraphicsSettings {
    static readonly string[] Objects = {"display","audio","title_settings"};

    internal static GraphicsSettings Of(Dictionary<string,object> settings) {
        var s = new GraphicsSettings();
        s.Take(settings);
        return s;
    }
    internal static Dictionary<string,object> Flat(Dictionary<string,object> settings) {
        var flat = new Dictionary<string,object>();
        foreach (var pair in settings ?? new Dictionary<string,object>()) {
            var inner = Objects.Contains(pair.Key) ? pair.Value as Dictionary<string,object> : null;
            if (inner == null) flat[pair.Key] = pair.Value;
            else foreach (var field in inner) flat[pair.Key + "." + field.Key] = field.Value;
        }
        return flat;
    }
    internal static Dictionary<string,object> Nested(IEnumerable<KeyValuePair<string,object>> flat) {
        var settings = new Dictionary<string,object>();
        foreach (var pair in flat) {
            int dot = pair.Key.IndexOf('.');
            if (dot < 0) { settings[pair.Key] = pair.Value; continue; }
            string name = pair.Key.Substring(0,dot);
            var inner = settings.Get(name) as Dictionary<string,object>;
            if (inner == null) settings[name] = inner = new Dictionary<string,object>();
            inner[pair.Key.Substring(dot + 1)] = pair.Value;
        }
        return settings;
    }

    internal object Held(string key) {
        if (key.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal)) {
            object v = TitleSettings.Get(key.Substring(MenuMap.TitlePrefix.Length));
            return v == null ? null : Word(v);
        }
        switch (key) {
            case "frame_rate_cap": return Cap;
            case "upscaler": return Upscaler;
            case "dlss_mode": return DlssMode;
            case "render_scale": return RenderScale;
            case "frame_generation": return FrameGeneration;
            case "reflex": return Reflex;
            case "ray_tracing_mode": return RayTracingMode;
            case "console_request": return ConsoleRequest;
            case "language": return Language;
            case "display.shape": return OutputShapes.ShapeOf(this);
            default: return InForce(key);
        }
    }
    internal void Put(string key,object value) {
        if (key.StartsWith(MenuMap.TitlePrefix,StringComparison.Ordinal)) {
            string name = key.Substring(MenuMap.TitlePrefix.Length);
            SetTitleChoice(name,value == null ? null : Word(value));
            if (name == "frame_rate") rateChosen = true;
            return;
        }
        int dot = key.IndexOf('.');
        if (dot > 0) {
            if (key.StartsWith("display.",StringComparison.Ordinal)) SetDisplay(key.Substring(dot + 1),value);
            else SetAudio(key.Substring(dot + 1),value);
            return;
        }
        object v = value ?? AtRest(key);
        switch (key) {
            case "frame_rate_cap": Cap = Convert.ToInt32(v,CultureInfo.InvariantCulture); rateChosen = true; break;
            case "upscaler": Upscaler = (string)v; break;
            case "dlss_mode": ChooseMode((string)value); break;
            case "render_scale": RenderScale = v == null ? (int?)null : Convert.ToInt32(v,CultureInfo.InvariantCulture); break;
            case "frame_generation": FrameGeneration = (string)v ?? "off"; break;
            case "reflex": Reflex = (string)v; break;
            case "ray_tracing_mode": RayTracingMode = v as string; break;
            case "console_request": ConsoleRequest = v as string; break;
            case "language": Language = Locale.Clean(v as string); break;
            default: SetField(key,value); break;
        }
    }
    static object AtRest(string key) { return key == "upscaler" || key == "reflex" ? Value(key,null) : Absent(key); }
    static string Word(object v) { return v as string ?? Convert.ToString(v,CultureInfo.InvariantCulture); }
    static bool IsNumber(object v) { return v is int || v is long || v is decimal || v is double || v is float; }
    internal static bool SameValue(object a,object b) {
        if (a == null || b == null) return a == null && b == null;
        if (IsNumber(a) && IsNumber(b)) return Math.Abs(Convert.ToDouble(a,CultureInfo.InvariantCulture) - Convert.ToDouble(b,CultureInfo.InvariantCulture)) < 1e-9;
        return a.Equals(b);
    }
}
}
