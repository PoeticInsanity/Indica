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

/// <summary>Indica Classic is the stock Coroq "Action game" keyboard and mouse
/// layout (GameMenu.DefaultKeys) applied verbatim, with only the approved
/// additions/overrides: [keys] Walk = "LAlt", DpadDown = "Down, Z",
/// LS = "LShift, CapsLock" and RS = "C, CapsLock"; [on_foot] walk_scale = 0.4;
/// [keys.vehicle] and [keys.boat] RB = "Mouse1, Q"; and [mouse] enabled = true.
/// Every other context stays at its stock Coroq context defaults. Legacy
/// Indica-only actions such as Dive stay reference metadata. Old preset-written
/// extras ([keys] Sprint and the aircraft Yaw/Roll/Fire extras and old custom
/// context maps) are removed when Indica Classic is applied. Unrelated sections,
/// other mouse/prompts fields and extra user bindings stay untouched;
/// on_foot.sprint_mode is never written or changed. Values stay off disk until
/// the player picks Indica Classic in the controls page.</summary>
internal static class ControlPresets {
    internal const string ClassicId = "classic";
    internal const string WalkKey = "LAlt", DpadDownKey = "Z", CapsLockKey = "CapsLock", WalkScale = "0.4";
    internal static readonly ControlPreset Classic = new ControlPreset {
        Id = ClassicId, Walk = WalkKey, IsDefault = true };
    internal static readonly ControlPreset[] All = { Classic };
    internal static ControlPreset Default { get { return Classic; } }

    /// <summary>The on-foot Classic map: stock DefaultKeys with DpadDown = Down, Z,
    /// LS = LShift, CapsLock and RS = C, CapsLock; all other actions are stock.</summary>
    static int[][] BaseKeys() {
        int[][] keys = GameMenu.DefaultKeys();
        int down = Array.IndexOf(GameMenu.Actions,"DpadDown");
        int ls = Array.IndexOf(GameMenu.Actions,"LS");
        int rs = Array.IndexOf(GameMenu.Actions,"RS");
        int caps = GameMenu.ParseKey(CapsLockKey);
        keys[down] = new[]{ keys[down][0], GameMenu.ParseKey(DpadDownKey) };
        keys[ls] = new[]{ keys[ls][0], caps };
        keys[rs] = new[]{ keys[rs][0], caps };
        return keys;
    }

    /// <summary>The expected Classic key map for a context: the on-foot map for
    /// context 0, stock context defaults otherwise, with only the vehicle and
    /// boat RB = Mouse1, Q override.</summary>
    static int[][] ExpectedKeys(int context) {
        if (context == 0) return BaseKeys();
        int[][] keys = GameMenu.ContextDefaults(context);
        if (context == 1 || context == 2)
            keys[Array.IndexOf(GameMenu.Actions,"RB")] = new[]{ GameMenu.ParseKey("Mouse1"), GameMenu.ParseKey("Q") };
        return keys;
    }

    static readonly string[] LegacyAircraftExtras = {"YawLeft","YawRight","RollLeft","RollRight","AircraftFire"};
    const string LegacyAircraftComment = "# Extra flight keys of the selected Indica control preset.";

    internal static string WalkOf(ControlPreset preset) { return preset.Walk; }
    internal static string WalkScaleOf(ControlPreset preset) { return WalkScale; }
    internal static ControlPreset Find(int which) { return which >= 0 && which < All.Length ? All[which] : null; }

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

    static bool HasLegacyPresetExtras(string text) {
        if (GameMenu.SectionField(text,"keys","Sprint") != null) return true;
        foreach (string name in LegacyAircraftExtras)
            if (GameMenu.SectionField(text,"keys.aircraft",name) != null) return true;
        return false;
    }

    /// <summary>Returns the overlay text with Indica Classic applied; it never
    /// touches the disk. [keys] becomes the stock Action game map plus the three
    /// approved key changes and Walk = LAlt; [on_foot] walk_scale = 0.4;
    /// [keys.vehicle]/[keys.boat] become stock context defaults with RB = Mouse1, Q;
    /// other contexts return to stock context defaults; [mouse] enabled = true.
    /// Legacy preset extras are removed and unrelated fields, user extras and
    /// on_foot.sprint_mode stay as they were.</summary>
    internal static string Apply(string before,int which) {
        var preset = Find(which);
        if (preset == null) throw new ArgumentOutOfRangeException("which");
        string text = StripLegacyPresetExtras(before ?? "");
        for (int context = 0; context < GameMenu.Contexts.Length; context++) {
            int[][] want = ExpectedKeys(context);
            if (Same(GameMenu.ReadContextKeys(text,context),want)) continue;
            if (context == GameMenu.Aircraft) text = GameMenu.WithContextKeys(text,want,context,GameMenu.YawDefaults());
            else text = GameMenu.WithContextKeys(text,want,context);
        }
        text = StripLegacyPresetExtras(text);
        text = GameMenu.WithSectionField(text,"keys","Walk","\"" + preset.Walk + "\"");
        text = GameMenu.WithSectionField(text,"on_foot","walk_scale",WalkScale,
            "# Walk speed: how far the left stick is pushed while the Walk key is held (0.1 to 0.95).");
        text = GameMenu.WithSectionField(text,"mouse","enabled","true");
        return text;
    }

    internal static bool Matches(string overlay,ControlPreset preset) {
        if (preset == null) return false;
        string text = overlay ?? "";
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            if (!Same(GameMenu.ReadContextKeys(text,context),ExpectedKeys(context))) return false;
        if (HasLegacyPresetExtras(text)) return false;
        int[] walk = GameMenu.ReadExtraKeys(text,0,"Walk");
        if (walk[0] != GameMenu.ParseKey(preset.Walk) || walk[1] != 0) return false;
        string scale = GameMenu.SectionField(text,"on_foot","walk_scale");
        if (scale != null) {
            double value;
            if (!Double.TryParse(scale.Trim(),NumberStyles.Float,CultureInfo.InvariantCulture,out value)
                || Double.IsNaN(value) || Double.IsInfinity(value)
                || Math.Abs(value - Double.Parse(WalkScale,CultureInfo.InvariantCulture)) > 0.005) return false;
        }
        string mouse = GameMenu.SectionField(text,"mouse","enabled");
        if (mouse == null || !GameMenu.Truthy(mouse,false)) return false;
        return true;
    }

    static bool Same(int[][] a,int[][] b) {
        if (a == null || b == null || a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++)
            for (int s = 0; s < 2; s++) if (a[i][s] != b[i][s]) return false;
        return true;
    }

    /// <summary>0 Classic, -1 custom. A missing overlay (a new install) selects
    /// the default Classic layout without writing any file. Overlays without the
    /// preset's fields show Custom until Indica Classic is picked again.</summary>
    internal static int Selected(string overlay) {
        if (Matches(overlay,Classic)) return 0;
        if (String.IsNullOrWhiteSpace(overlay)) return 0;
        return -1;
    }
    internal static string SelectedId(string overlay) {
        int at = Selected(overlay);
        return at < 0 ? "" : All[at].Id;
    }
}
}
