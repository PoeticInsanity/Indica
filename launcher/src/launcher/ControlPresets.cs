// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;

namespace Coroq {
internal sealed class ControlPreset {
    internal string Id, LabelKey, Dive, SprintMode, Walk;
    internal bool IsDefault;
}

/// <summary>The two keyboard-and-mouse layouts offered by the launcher. Only the
/// shared keyboard/mouse/prompts/on-foot sections are applied (the six context key
/// maps, mouse camera/invert, prompts style, sprint mode, the shared Walk key and
/// its 40% walk speed, Sprint on Left Shift, and A on Space/Enter with X on X);
/// legacy Indica-only actions such as Dive stay reference metadata. Classic and
/// Modern share the same keys and differ only in on_foot.sprint_mode (hold on
/// Shift/left stick for Classic, click on left stick for Modern; never gamepad A). New 1.5.0 settings such as
/// steering.gas_ramp and per-context [pad.*] sections are never touched. Values
/// stay off disk until the player picks a preset in the controls page.</summary>
internal static class ControlPresets {
    internal const string ClassicId = "classic", ModernId = "modern";
    internal const string WalkKey = "LAlt", SprintKey = "LShift", WalkScale = "0.4";
    internal static readonly ControlPreset Classic = new ControlPreset {
        Id = ClassicId, LabelKey = "menu.keys.preset.classic", Dive = "Z", SprintMode = "hold", Walk = WalkKey, IsDefault = true };
    internal static readonly ControlPreset Modern = new ControlPreset {
        Id = ModernId, LabelKey = "menu.keys.preset.modern", Dive = "Ctrl", SprintMode = "click", Walk = WalkKey, IsDefault = false };
    internal static readonly ControlPreset[] All = { Classic, Modern };
    internal static ControlPreset Default { get { return Classic; } }

    static readonly string[][] Base = {
        new[]{"A","Space","Enter"}, new[]{"B","R","Backspace"}, new[]{"X","X"}, new[]{"Y","F"},
        new[]{"LB","Tab"}, new[]{"RB","Q","Mouse5"}, new[]{"LT","Mouse2"}, new[]{"RT","Mouse1"},
        new[]{"LS","Ctrl"}, new[]{"RS","C","Mouse3"}, new[]{"View","V"}, new[]{"Menu","Esc"},
        new[]{"DpadUp","Up"}, new[]{"DpadDown","Down"}, new[]{"DpadLeft","Left"}, new[]{"DpadRight","E","Right"},
        new[]{"MoveUp","W"}, new[]{"MoveDown","S"}, new[]{"MoveLeft","A"}, new[]{"MoveRight","D"},
        new[]{"LookUp","I"}, new[]{"LookDown","K"}, new[]{"LookLeft","J"}, new[]{"LookRight","L"} };
    static readonly string[] AircraftOverrides = {"MoveUp","Numpad8","MoveDown","Numpad5","MoveLeft","","MoveRight",""};
    internal static readonly KeyValuePair<string,string>[] AircraftExtras = {
        new KeyValuePair<string,string>("YawLeft","A"), new KeyValuePair<string,string>("YawRight","D"),
        new KeyValuePair<string,string>("RollLeft","Numpad4"), new KeyValuePair<string,string>("RollRight","Numpad6"),
        new KeyValuePair<string,string>("AircraftFire","Mouse1") };

    static string[] Pair(string name,int context) {
        if (context == GameMenu.Aircraft) {
            for (int i = 0; i + 1 < AircraftOverrides.Length; i += 2)
                if (AircraftOverrides[i] == name) return AircraftOverrides[i + 1].Length == 0 ? new string[0] : new[]{AircraftOverrides[i + 1]};
        }
        for (int i = 0; i < Base.Length; i++) if (Base[i][0] == name) return Base[i].Skip(1).ToArray();
        return new string[0];
    }
    internal static string PairText(int context,string name) { return String.Join(", ",Pair(name,context)); }

    /// <summary>The shared key map of one context. Aircraft keeps the Indica
    /// pitch/yaw/roll layout; every other context (on foot, vehicle, boat,
    /// passenger, menu) uses the same Indica Classic/Modern map.</summary>
    internal static int[][] Keys(int context) {
        var table = new int[GameMenu.Actions.Length][];
        for (int a = 0; a < table.Length; a++) {
            table[a] = new int[2];
            var words = Pair(GameMenu.Actions[a],context);
            for (int n = 0; n < Math.Min(2,words.Length); n++) {
                int vk = GameMenu.ParseKey(words[n]);
                if (vk != 0 && !table[a].Contains(vk)) table[a][n] = vk;
            }
        }
        return table;
    }
    internal static string DiveOf(ControlPreset preset) { return preset.Dive; }
    internal static string SprintModeOf(ControlPreset preset) { return preset.SprintMode; }
    internal static string WalkOf(ControlPreset preset) { return preset.Walk; }
    internal static string WalkScaleOf(ControlPreset preset) { return WalkScale; }
    internal static ControlPreset Find(int which) { return which >= 0 && which < All.Length ? All[which] : null; }

    /// <summary>Returns the overlay text with the preset's shared sections
    /// applied; it never touches the disk. Both presets write the shared key
    /// maps, mouse camera/invert, prompts style, sprint mode, the on-foot Walk
    /// key (Left Alt), its 40% walk speed and Sprint on Left Shift. Classic and
    /// Modern share these keys and differ only in on_foot.sprint_mode (hold vs
    /// click, both left-stick based and never gamepad A). steering.gas_ramp/key_ramp and every [pad.*] section (on foot,
    /// vehicle, boat, aircraft) stay exactly as they were; legacy Dive and other
    /// pre-1.5 actions are reference metadata only and are never written.</summary>
    internal static string Apply(string before,int which) {
        var preset = Find(which);
        if (preset == null) throw new ArgumentOutOfRangeException("which");
        string text = before ?? "";
        int[][] yaw = { new[]{GameMenu.ParseKey("A"),0}, new[]{GameMenu.ParseKey("D"),0} };
        for (int context = 0; context < GameMenu.Contexts.Length; context++) {
            int[][] want = Keys(context);
            bool sameYaw = context != GameMenu.Aircraft || Same(GameMenu.YawKeys(text),yaw);
            if (Same(GameMenu.ReadContextKeys(text,context),want) && sameYaw) continue;
            text = GameMenu.WithContextKeys(text,want,context,context == GameMenu.Aircraft ? yaw : null);
        }
        foreach (var pair in AircraftExtras.Where(p => p.Key != "YawLeft" && p.Key != "YawRight"))
            text = GameMenu.WithSectionField(text,"keys.aircraft",pair.Key,"\"" + pair.Value + "\"",
                new[]{"# Extra flight keys of the selected Indica control preset."});
        text = GameMenu.WithSectionField(text,"mouse","vehicle_camera","\"free\"",
            "# auto (returns after 3 s), free (stays), console (goes back at once).");
        text = GameMenu.WithSectionField(text,"mouse","invert_y","false");
        text = GameMenu.WithSectionField(text,"prompts","style","\"auto\"");
        text = GameMenu.WithSectionField(text,"on_foot","sprint_mode","\"" + preset.SprintMode + "\"",
            "# What the Sprint key (Left Shift) does while moving: hold (hold left stick), click (click left stick); never gamepad A.");
        text = GameMenu.WithSectionField(text,"keys","Walk","\"" + preset.Walk + "\"");
        text = GameMenu.WithSectionField(text,"keys","Sprint","\"" + SprintKey + "\"");
        text = GameMenu.WithSectionField(text,"on_foot","walk_scale",WalkScale,
            "# Walk speed: how far the left stick is pushed while the Walk key is held (0.1 to 0.95).");
        return text;
    }

    static bool Same(int[][] a,int[][] b) {
        if (a == null || b == null || a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++)
            for (int s = 0; s < 2; s++) if (a[i][s] != b[i][s]) return false;
        return true;
    }
    internal static bool Matches(string overlay,ControlPreset preset) {
        if (preset == null) return false;
        for (int context = 0; context < GameMenu.Contexts.Length; context++)
            if (!Same(GameMenu.ReadContextKeys(overlay ?? "",context),Keys(context))) return false;
        int[][] wantYaw = { new[]{GameMenu.ParseKey("A"),0}, new[]{GameMenu.ParseKey("D"),0} };
        if (!Same(GameMenu.YawKeys(overlay ?? ""),wantYaw)) return false;
        foreach (var pair in AircraftExtras.Where(p => p.Key != "YawLeft" && p.Key != "YawRight")) {
            int want = GameMenu.ParseKey(pair.Value);
            var got = GameMenu.ReadExtraKeys(overlay ?? "",GameMenu.Aircraft,pair.Key);
            if (got[0] != want || got[1] != 0) return false;
        }
        string mode = GameMenu.SectionField(overlay ?? "","on_foot","sprint_mode");
        string effectiveMode = String.IsNullOrWhiteSpace(mode) ? "" : mode.Trim().Trim('"').ToLowerInvariant();
        if (effectiveMode != preset.SprintMode) return false;
        string walk = GameMenu.SectionField(overlay ?? "","keys","Walk");
        if (walk == null) return false;
        int[] walkKeys = GameMenu.ReadExtraKeys(overlay ?? "",0,"Walk");
        if (walkKeys[0] != GameMenu.ParseKey(preset.Walk) || walkKeys[1] != 0) return false;
        int[] sprintKeys = GameMenu.ReadExtraKeys(overlay ?? "",0,"Sprint");
        if (sprintKeys[0] != GameMenu.ParseKey(SprintKey) || sprintKeys[1] != 0) return false;
        string scale = GameMenu.SectionField(overlay ?? "","on_foot","walk_scale");
        if (scale != null) {
            double value;
            if (!Double.TryParse(scale.Trim(),NumberStyles.Float,CultureInfo.InvariantCulture,out value)
                || Double.IsNaN(value) || Double.IsInfinity(value) || Math.Abs(value - Double.Parse(WalkScale,CultureInfo.InvariantCulture)) > 0.005) return false;
        }
        return true;
    }
    /// <summary>0 Classic, 1 Modern, -1 custom. A missing overlay (a new install) selects
    /// the default Classic layout without writing any file. Overlays that lack the
    /// preset's Walk binding show Custom until Classic or Modern is picked again.</summary>
    internal static int Selected(string overlay) {
        if (Matches(overlay,Classic)) return 0;
        if (Matches(overlay,Modern)) return 1;
        if (String.IsNullOrWhiteSpace(overlay)) return 0;
        return -1;
    }
    internal static string SelectedId(string overlay) {
        int at = Selected(overlay);
        return at < 0 ? "" : All[at].Id;
    }
}
}
