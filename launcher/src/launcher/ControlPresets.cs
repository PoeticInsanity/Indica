// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed class ControlPreset {
    internal string Id, Walk;
    internal bool IsDefault;
}

/// <summary>Indica and Modern are the two keyboard and mouse control presets.
/// Indica (the default) is the stock Coroq 1.5.1 "Action game" layout with only:
/// [keys] Walk = "LAlt", DpadDown = "Down, Z", LS = "LShift, CapsLock",
/// RS = "C, CapsLock"; [on_foot] walk_scale = 0.4; [keys.vehicle] and
/// [keys.boat] RB = "Mouse1, Q"; [mouse] enabled = true. Every other context
/// and field stays the stock Action default. Modern is the unmodified stock
/// Coroq 1.5.1 Action game defaults (no Indica overrides) written explicitly so
/// it stays Modern even though Indica is the engine's default layout. Both
/// presets remove old Indica preset extras ([keys] Sprint and the aircraft
/// Yaw/Roll/Fire extras and comments); unrelated sections, other mouse/prompts
/// fields, controller maps and extra user bindings stay untouched;
/// on_foot.sprint_mode is never written or changed. Apply never touches disk;
/// reading or matching an overlay never writes it.</summary>
internal static class ControlPresets {
    internal const string IndicaId = "indica", ModernId = "modern";
    internal const string WalkKey = "LAlt", DpadDownKey = "Z", CapsLockKey = "CapsLock", WalkScale = "0.4";
    internal static readonly ControlPreset Indica = new ControlPreset {
        Id = IndicaId, Walk = WalkKey, IsDefault = true };
    internal static readonly ControlPreset Modern = new ControlPreset {
        Id = ModernId, Walk = "", IsDefault = false };
    internal static readonly ControlPreset[] All = { Indica, Modern };
    internal static ControlPreset Default { get { return Indica; } }

    static readonly string[] LegacyAircraftExtras = {"YawLeft","YawRight","RollLeft","RollRight","AircraftFire"};
    const string LegacyAircraftComment = "# Extra flight keys of the selected Indica control preset.";

    internal static string WalkOf(ControlPreset preset) { return preset == null ? null : preset.Walk; }
    internal static string WalkScaleOf(ControlPreset preset) { return WalkScale; }
    internal static ControlPreset Find(int which) { return which >= 0 && which < All.Length ? All[which] : null; }

    static bool IsModern(ControlPreset preset) { return preset == Modern; }
    static string KeyValue(int[] pair) {
        if (pair[0] == 0) return "\"\"";
        return GameMenu.ExtraKeysValue(pair[1] != 0 ? pair : new[]{ pair[0] });
    }

    /// <summary>The expected key map of one context for the preset: Indica
    /// (GameMenu.IndicaContext) or unmodified stock Coroq Action defaults
    /// (GameMenu.ContextDefaults).</summary>
    static int[][] ExpectedKeys(int context,bool modern) {
        return modern ? GameMenu.ContextDefaults(context) : GameMenu.IndicaContext(context);
    }

    static string StripLegacyPresetExtras(string text) {
        var lines = (text ?? "").Replace("\r","").Split('\n');
        var kept = new List<string>();
        string section = "";
        bool changed = false;
        foreach (string raw in lines) {
            string clean = raw.Split('#')[0].Trim();
            if (clean.StartsWith("[") && clean.EndsWith("]")) {
                section = clean.Substring(1,clean.Length - 2).Trim();
                kept.Add(raw);
                continue;
            }
            if (section == "keys") {
                int eq = clean.IndexOf('=');
                if (eq > 0 && String.Equals(clean.Substring(0,eq).Trim(),"Sprint",StringComparison.OrdinalIgnoreCase)) { changed = true; continue; }
            } else if (section == "keys.aircraft") {
                string trimmed = raw.Trim();
                if (trimmed == LegacyAircraftComment || GameMenu.YawComment.Contains(trimmed)) { changed = true; continue; }
                int eq = clean.IndexOf('=');
                if (eq > 0 && LegacyAircraftExtras.Contains(clean.Substring(0,eq).Trim(),StringComparer.OrdinalIgnoreCase)) { changed = true; continue; }
            }
            kept.Add(raw);
        }
        return changed ? String.Join("\n",kept) : text;
    }

    static string DropEmptySections(string text,params string[] sections) {
        var lines = (text ?? "").Replace("\r","").Split('\n').ToList();
        while (lines.Count > 0 && lines[lines.Count - 1].Trim().Length == 0) lines.RemoveAt(lines.Count - 1);
        var kept = new List<string>();
        int at = 0;
        while (at < lines.Count) {
            string clean = lines[at].Split('#')[0].Trim();
            if (clean.StartsWith("[") && clean.EndsWith("]")
                && sections.Contains(clean.Substring(1,clean.Length - 2).Trim(),StringComparer.OrdinalIgnoreCase)) {
                int end = at + 1;
                bool hasField = false;
                while (end < lines.Count) {
                    string next = lines[end].Split('#')[0].Trim();
                    if (next.StartsWith("[") && next.EndsWith("]")) break;
                    if (next.IndexOf('=') > 0) { hasField = true; break; }
                    end++;
                }
                if (!hasField) {
                    int after = at + 1;
                    while (after < lines.Count) {
                        string next = lines[after].Split('#')[0].Trim();
                        if (next.StartsWith("[") && next.EndsWith("]")) break;
                        after++;
                    }
                    at = after;
                    continue;
                }
            }
            kept.Add(lines[at]);
            at++;
        }
        return kept.Count == 0 ? "" : String.Join("\n",kept) + "\n";
    }

    /// <summary>Value-based legacy extras check, matching the engine: Sprint and
    /// aircraft Roll/Fire are legacy only when assigned a key, and YawLeft/YawRight
    /// only when their effective values differ from the stock A/D defaults.
    /// Explicit stock-valued fields are allowed.</summary>
    internal static bool HasLegacyPresetExtras(string text) {
        int[] sprint = GameMenu.RawExtraKeys(text,0,"Sprint",false);
        if (sprint[0] != 0 || sprint[1] != 0) return true;
        foreach (string name in new[]{"RollLeft","RollRight","AircraftFire"}) {
            int[] pair = GameMenu.RawExtraKeys(text,GameMenu.Aircraft,name,false);
            if (pair[0] != 0 || pair[1] != 0) return true;
        }
        int[][] yaw = GameMenu.YawKeys(text), want = GameMenu.YawDefaults();
        for (int side = 0; side < 2; side++)
            if (yaw[side][0] != want[side][0] || yaw[side][1] != want[side][1]) return true;
        return false;
    }

    /// <summary>Returns the overlay text with the preset applied; it never
    /// touches the disk. Preset-owned keys and fields are written explicitly
    /// (so an Indica file is self-describing and a Modern file keeps the stock
    /// values even though Indica is the engine default). All six contexts are
    /// set to the preset maps (aircraft yaw stays A/D), legacy preset extras
    /// are removed, and unrelated fields, user extras and on_foot.sprint_mode
    /// stay as they were.</summary>
    internal static string Apply(string before,int which) {
        var preset = Find(which);
        if (preset == null) throw new ArgumentOutOfRangeException("which");
        bool modern = IsModern(preset);
        // Choosing Indica or Modern over an internal PC-standard file clears its
        // marker and returns it to the Action baseline before the preset fields are written.
        if (GameMenu.BaseOf(before) == KeyBase.Pc) {
            string plain = GameMenu.WithoutFields(before ?? "",k => k == "keys.layout");
            before = plain.Replace(GameMenu.BaseComment + "\r\n","").Replace(GameMenu.BaseComment + "\n","");
        }
        string text = StripLegacyPresetExtras(before ?? "");
        for (int context = 0; context < GameMenu.Contexts.Length; context++) {
            int[][] want = ExpectedKeys(context,modern);
            if (context == GameMenu.Aircraft) {
                if (!Same(GameMenu.ReadContextKeys(text,context),want) || !Same(GameMenu.YawKeys(text),GameMenu.YawDefaults()))
                    text = GameMenu.WithContextKeys(text,want,context,GameMenu.YawDefaults());
                continue;
            }
            if (Same(GameMenu.ReadContextKeys(text,context),want)) continue;
            text = GameMenu.WithContextKeys(text,want,context);
        }
        text = DropEmptySections(text,"keys.aircraft");
        int[][] foot = ExpectedKeys(0,modern);
        int rb = Array.IndexOf(GameMenu.Actions,"RB");
        text = GameMenu.WithSectionField(text,"keys","DpadDown",KeyValue(foot[Array.IndexOf(GameMenu.Actions,"DpadDown")]));
        text = GameMenu.WithSectionField(text,"keys","LS",KeyValue(foot[Array.IndexOf(GameMenu.Actions,"LS")]));
        text = GameMenu.WithSectionField(text,"keys","RS",KeyValue(foot[Array.IndexOf(GameMenu.Actions,"RS")]));
        text = GameMenu.WithSectionField(text,"keys","Walk",modern ? "\"\"" : "\"" + WalkKey + "\"");
        text = GameMenu.WithSectionField(text,"keys.vehicle","RB",KeyValue(ExpectedKeys(1,modern)[rb]),GameMenu.ContextComment);
        text = GameMenu.WithSectionField(text,"keys.boat","RB",KeyValue(ExpectedKeys(2,modern)[rb]),GameMenu.ContextComment);
        if (modern) {
            text = GameMenu.WithoutFields(text,k => k == "on_foot.walk_scale" || k == "mouse.enabled");
            text = DropEmptySections(text,"on_foot","mouse");
        } else {
            text = GameMenu.WithSectionField(text,"on_foot","walk_scale",WalkScale,
                "# Walk speed: how far the left stick is pushed while the Walk key is held (0.1 to 0.95).");
            text = GameMenu.WithSectionField(text,"mouse","enabled","true");
        }
        return text;
    }

    internal static bool Matches(string overlay,ControlPreset preset) {
        if (preset == null) return false;
        bool modern = IsModern(preset);
        string text = overlay ?? "";
        bool indicaBaseline = GameMenu.IndicaBaseline(text);
        if (modern) {
            if (indicaBaseline || !GameMenu.HasPresetKeyFields(text)) return false;
        } else if (!indicaBaseline) return false;
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            if (!Same(GameMenu.ReadContextKeys(text,context),ExpectedKeys(context,modern))) return false;
        if (HasLegacyPresetExtras(text)) return false;
        int[] walk = GameMenu.ReadExtraKeys(text,0,"Walk");
        int wantWalk = modern ? 0 : GameMenu.ParseKey(WalkKey);
        if (walk[0] != wantWalk || walk[1] != 0) return false;
        string scale = GameMenu.SectionField(text,"on_foot","walk_scale");
        if (scale != null) {
            double value;
            if (!Double.TryParse(scale.Trim(),NumberStyles.Float,CultureInfo.InvariantCulture,out value)
                || Double.IsNaN(value) || Double.IsInfinity(value)
                || Math.Abs(value - Double.Parse(WalkScale,CultureInfo.InvariantCulture)) > 0.005) return false;
        }
        string mouse = GameMenu.SectionField(text,"mouse","enabled");
        if (mouse != null && !GameMenu.Truthy(mouse,false)) return false;
        return true;
    }

    static bool Same(int[][] a,int[][] b) {
        if (a == null || b == null || a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++)
            for (int s = 0; s < 2; s++) if (a[i][s] != b[i][s]) return false;
        return true;
    }

    /// <summary>0 Indica, 1 Modern, -1 custom. A missing or empty overlay has
    /// the Indica default layout (the engine's default profile), so it selects
    /// Indica. A non-empty legacy/sparse overlay without explicit Indica fields
    /// keeps the stock Action baseline and is Custom unless it carries the full
    /// explicit Modern signature; Modern needs its explicit stock overrides.</summary>
    internal static int Selected(string overlay) {
        if (Matches(overlay,Indica)) return 0;
        if (Matches(overlay,Modern)) return 1;
        return -1;
    }
    internal static string SelectedId(string overlay) {
        int at = Selected(overlay);
        return at < 0 ? "" : All[at].Id;
    }
}
}
