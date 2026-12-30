// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;

namespace Coroq {
internal static partial class GameMenu {
    internal static readonly string[] Contexts = {"on_foot","vehicle","boat","aircraft","passenger","menu"};
    internal const string ContextComment = "# The keys in this context. An action not listed has the context's default keys.";
    internal static bool ContextsSwitch(string value) {
        if (value == null) return true;
        string v = value.Trim();
        return v != "0" && !String.Equals(v,"off",StringComparison.OrdinalIgnoreCase);
    }
    internal static bool ContextsOn { get { return ContextsSwitch(Environment.GetEnvironmentVariable("COROQ_KEY_CONTEXTS")); } }

    internal const int Menus = 5;
    internal static bool MenuTriggerKeys { get { return (Environment.GetEnvironmentVariable("COROQ_MENU_TRIGGER_KEYS") ?? "").Trim() == "1"; } }
    internal const string RightClickKey = "vehicle_right_click";
    internal static bool RightClickFree = true;

    static readonly int[][] Driving = {
        new[]{0x20,0x0D}, new[]{0x123,0x08}, new[]{0x113,0}, new[]{0x121,0},
        new[]{0x09,0}, new[]{0x01,0x06}, new[]{0x11F,0}, new[]{0x111,0},
        new[]{0x122,0xA0}, new[]{0x12E,0x04}, new[]{0x12F,0}, new[]{0x1B,0x119},
        new[]{0x26,0}, new[]{0x28,0}, new[]{0x25,0x0E}, new[]{0x27,0x0F},
        new[]{0xA0,0xA1}, new[]{0xA2,0xA3}, new[]{0x11E,0}, new[]{0x120,0},
        new[]{0x117,0}, new[]{0x125,0}, new[]{0x124,0}, new[]{0x126,0} };
    static readonly int[][] Flying = {
        new[]{0x0D,0}, new[]{0x08,0}, new[]{0x113,0}, new[]{0x121,0},
        new[]{0x02,0x09}, new[]{0x01,0x20}, new[]{0x11F,0}, new[]{0x111,0},
        new[]{0x122,0}, new[]{0x12E,0x04}, new[]{0x12F,0}, new[]{0x1B,0x119},
        new[]{0x26,0}, new[]{0x28,0}, new[]{0x25,0x0E}, new[]{0x27,0x0F},
        new[]{0xA0,0x68}, new[]{0xA2,0x65}, new[]{0x110,0x64}, new[]{0x112,0x66},
        new[]{0x117,0}, new[]{0x125,0}, new[]{0x124,0}, new[]{0x126,0} };
    internal static int[][] ContextTable(int context,KeyBase given = KeyBase.Action) {
        int[][] table;
        switch (context) {
            case 1: case 2: table = Driving; break;
            case 3: table = Flying; break;
            default: table = Defaults; break;
        }
        var copy = table.Select(pair => pair.ToArray()).ToArray();
        if (table == Driving && !RightClickFree) copy[4] = new[]{0x02,0x09};
        if (context == Menus) {
            copy[4] = new[]{0x110,0x09}; copy[5] = new[]{0x112,0x06};
            if (MenuTriggerKeys) { copy[6] = new[]{0x12C,0x02}; copy[7] = new[]{0x12D,0x01}; }
        }
        if (given == KeyBase.Pc) TakePcKeys(copy,context);
        return copy;
    }
    /// <summary>The stock Coroq 1.5.1 context defaults (legacy baseline and Modern).</summary>
    internal static int[][] StockContextDefaults(int context) {
        return ContextTable(context).Select(pair => new[]{Place(pair[0]),Place(pair[1])}).ToArray();
    }
    internal static int[][] ContextDefaults(int context,KeyBase given = KeyBase.Action) {
        return ContextTable(context,given).Select(pair => new[]{Place(pair[0]),Place(pair[1])}).ToArray();
    }
    /// <summary>The Indica default context keys: Indica on foot, stock context defaults with
    /// vehicle and boat RB = Mouse1, Q, every other context stock.</summary>
    internal static int[][] IndicaContext(int context) {
        if (context == 0) return IndicaKeys();
        int[][] keys = StockContextDefaults(context);
        if (context == 1 || context == 2)
            keys[Array.IndexOf(Actions,"RB")] = new[]{ ParseKey("Mouse1"), ParseKey("Q") };
        return keys;
    }
    internal static char QwertyLetter(int scan) { char c; return Qwerty.TryGetValue(scan,out c) ? c : '\0'; }
    internal static int KeyAtPlace(int scan) { return Place(0x100 + scan); }

    internal const int PadContexts = 4;
    internal const string PadContextComment = "# The controller's buttons in this context, written as in [pad]. Without this section they are those used on foot.";
    internal static bool PadContextsOn { get { return ContextsSwitch(Environment.GetEnvironmentVariable("COROQ_PAD_CONTEXTS")); } }
    internal static int PadContextOfSection(string name) {
        string n = (name ?? "").Trim();
        if (n == "pad") return 0;
        if (!n.StartsWith("pad.",StringComparison.Ordinal)) return -1;
        int context = Array.IndexOf(Contexts,n.Substring(4).Trim());
        return context > 0 && context < PadContexts ? context : -1;
    }
    internal static string WithPad(string before,int[] map,int context) {
        if (context == 0) return WithPad(before,map);
        var nl = ((char)10).ToString();
        var lines = new List<string>();
        int at = -1;
        foreach (string raw in (before ?? "").Replace(((char)13).ToString(),"").Split((char)10)) {
            string clean = raw.Split('#')[0].Trim();
            if (clean.StartsWith("[") && clean.EndsWith("]")) at = PadContextOfSection(clean.Substring(1,clean.Length - 2));
            if (at != context) lines.Add(raw);
        }
        while (lines.Count > 0 && lines[lines.Count - 1].Trim().Length == 0) lines.RemoveAt(lines.Count - 1);
        if (!map.SequenceEqual(ReadPad(before))) {
            if (lines.Count > 0) lines.Add("");
            lines.Add("[pad." + Contexts[context] + "]");
            lines.Add(PadContextComment);
            lines.AddRange(PadLines(map));
        }
        return lines.Count == 0 ? "" : String.Join(nl,lines) + nl;
    }

    internal static string ContextSection(int context) { return context == 0 ? "keys" : "keys." + Contexts[context]; }
    internal static int ContextOfSection(string name) {
        string n = (name ?? "").Trim();
        if (n == "keys") return 0;
        if (!n.StartsWith("keys.",StringComparison.Ordinal)) return -1;
        string word = n.Substring(5).Trim();
        for (int c = 1; c < Contexts.Length; c++) if (Contexts[c] == word) return c;
        return -1;
    }
    internal static int[][] ReadContextKeys(string text,int context) {
        if (context == 0) return ReadKeys(text);
        return RawContextKeys(text,context,IndicaBaseline(text));
    }
    internal static int[][] RawContextKeys(string text,int context,bool indica) {
        if (context == 0) return ReadKeysFrom(text,indica);
        var keys = indica ? IndicaContext(context) : ContextDefaults(context,BaseOf(text));
        string section = "";
        foreach (string raw in (text ?? "").Split((char)10)) {
            string line = raw.Split('#')[0].Trim();
            if (line.StartsWith("[") && line.EndsWith("]")) { section = line.Substring(1,line.Length - 2).Trim(); continue; }
            int eq = line.IndexOf('=');
            if (eq < 0 || ContextOfSection(section) != context) continue;
            string name = line.Substring(0,eq).Trim();
            int action = Array.FindIndex(Actions,a => String.Equals(a,name,StringComparison.OrdinalIgnoreCase));
            if (action < 0) continue;
            var pair = new[]{0,0};
            var words = line.Substring(eq + 1).Trim().Trim('"').Split(',');
            for (int n = 0; n < Math.Min(2,words.Length); n++) { int vk = ParseKey(words[n]); if (vk != 0 && !pair.Contains(vk)) pair[n] = vk; }
            keys[action] = pair;
        }
        if (context == Aircraft) LeaveKeysInUse(keys,text);
        if (context == Menus && MenuTriggerKeys) LeaveMenuKeysInUse(keys,text);
        return keys;
    }
    internal static string ContextText(int[][] keys,int context,string others = "",KeyBase given = KeyBase.Action) {
        if (context == 0) return KeysText(keys,given);
        var nl = ((char)10).ToString();
        var d = ContextDefaults(context,given);
        var t = new StringBuilder();
        for (int a = 0; a < Actions.Length; a++) {
            if (SamePair(keys[a],d[a])) continue;
            t.Append(Actions[a] + " = " + ExtraKeysValue(keys[a]) + nl);
        }
        t.Append(others);
        return t.Length == 0 ? null : "[" + ContextSection(context) + "]" + nl + ContextComment + nl + t.ToString();
    }
    internal static string WithContextKeys(string before,int[][] keys,int context,int[][] yaw = null) {
        if (context == 0) return WithKeys(before,keys);
        var nl = ((char)10).ToString();
        var lines = new List<string>();
        var kept = new List<string>();
        string section = "";
        foreach (string raw in (before ?? "").Replace(((char)13).ToString(),"").Split((char)10)) {
            string clean = raw.Split('#')[0].Trim();
            if (clean.StartsWith("[") && clean.EndsWith("]")) section = clean.Substring(1,clean.Length - 2).Trim();
            if (ContextOfSection(section) == context) { if (OtherKeyLine(clean) && !(context == Aircraft && YawLine(clean))) kept.Add(raw); continue; }
            lines.Add(raw);
        }
        while (lines.Count > 0 && lines[lines.Count - 1].Trim().Length == 0) lines.RemoveAt(lines.Count - 1);
        string others = String.Concat(kept.Select(k => k + nl));
        var given = BaseOf(before);
        if (context == Aircraft) {
            var turns = yaw ?? YawKeys(before);
            if (others.Length > 0 || !SameKeys(turns,YawDefaults()) || !SameKeys(keys,ContextDefaults(context,given))) others = YawText(turns) + others;
        }
        string text = ContextText(keys,context,others,given);
        if (text != null) lines.Add(text);
        string all = String.Join(nl,lines);
        return all.Length == 0 || all.EndsWith(nl) ? all : all + nl;
    }
}
}
