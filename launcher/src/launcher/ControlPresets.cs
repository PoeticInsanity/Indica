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
/// layout (GameMenu.DefaultKeys) applied verbatim, except D-pad Down is Down
/// plus Z (Z as an alternative for the map/character wheel), plus only Walk on
/// Left Alt and on_foot.walk_scale = 0.4. The stock action keys are written
/// for every context; legacy Indica-only actions such as Dive stay reference
/// metadata. Old preset-written extras ([keys] Sprint and the aircraft
/// Yaw/Roll/Fire extras) are removed. Unrelated sections and extra bindings
/// stay untouched; on_foot.sprint_mode, mouse and prompts are never written or
/// changed. Values stay off disk until the player picks Indica Classic in the
/// controls page.</summary>
internal static class ControlPresets {
    internal const string ClassicId = "classic";
    internal const string WalkKey = "LAlt", DpadDownKey = "Z", WalkScale = "0.4";
    internal static readonly ControlPreset Classic = new ControlPreset {
        Id = ClassicId, Walk = WalkKey, IsDefault = true };
    internal static readonly ControlPreset[] All = { Classic };
    internal static ControlPreset Default { get { return Classic; } }

    /// <summary>The Classic key map for every context: stock DefaultKeys with
    /// DpadDown = Down, Z (the only approved change to the stock bindings).</summary>
    static int[][] ClassicKeys() {
        int[][] keys = GameMenu.DefaultKeys();
        int down = Array.IndexOf(GameMenu.Actions,"DpadDown");
        keys[down] = new[]{ keys[down][0], GameMenu.ParseKey(DpadDownKey) };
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
    /// touches the disk. The stock Action game key maps (GameMenu.DefaultKeys,
    /// plus the approved DpadDown = Down, Z) are written for every context, the
    /// legacy preset extras are removed, and only [keys] Walk = LAlt and
    /// on_foot.walk_scale = 0.4 are added. Other sections, user extras and
    /// on_foot.sprint_mode stay as they were.</summary>
    internal static string Apply(string before,int which) {
        var preset = Find(which);
        if (preset == null) throw new ArgumentOutOfRangeException("which");
        string text = StripLegacyPresetExtras(before ?? "");
        int[][] stock = ClassicKeys();
        for (int context = 0; context < GameMenu.Contexts.Length; context++) {
            if (Same(GameMenu.ReadContextKeys(text,context),stock)) continue;
            if (context == GameMenu.Aircraft) {
                int[][] noYaw = { new[]{0,0}, new[]{0,0} };
                text = GameMenu.WithContextKeys(text,stock,context,noYaw);
            } else {
                text = GameMenu.WithContextKeys(text,stock,context);
            }
        }
        text = StripLegacyPresetExtras(text);
        // Aircraft context: make the stock X binding explicit so the engine's
        // implicit yaw default (when X is absent) never adds YawLeft.
        text = GameMenu.WithSectionField(text,"keys.aircraft","X",GameMenu.ExtraKeysValue(stock[Array.IndexOf(GameMenu.Actions,"X")]));
        text = GameMenu.WithSectionField(text,"keys","Walk","\"" + preset.Walk + "\"");
        text = GameMenu.WithSectionField(text,"on_foot","walk_scale",WalkScale,
            "# Walk speed: how far the left stick is pushed while the Walk key is held (0.1 to 0.95).");
        return text;
    }

    internal static bool Matches(string overlay,ControlPreset preset) {
        if (preset == null) return false;
        string text = overlay ?? "";
        int[][] stock = ClassicKeys();
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            if (!Same(GameMenu.ReadContextKeys(text,context),stock)) return false;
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
    /// preset's Walk binding show Custom until Indica Classic is picked again.</summary>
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
