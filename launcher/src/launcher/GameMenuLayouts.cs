// Copyright (C) 2026 the Coroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
using System;
using System.Collections.Generic;
using System.Linq;

namespace Coroq {
internal enum KeyBase { Action, Pc, Unknown }

internal static partial class GameMenu {
    internal const int ClassicLayout = 0, ActionLayout = 1, PcLayout = 2;
    internal const string BaseField = "layout";
    internal const string BaseComment = "# layout: whose default keys those are, \"pc\" (PC standard) or \"action\" (Action game, also without this line).";

    internal static KeyBase BaseOf(string text) {
        string word = SectionField(text,"keys",BaseField);
        if (word == null || String.Equals(word.Trim(),"action",StringComparison.OrdinalIgnoreCase)) return KeyBase.Action;
        return String.Equals(word.Trim(),"pc",StringComparison.OrdinalIgnoreCase) ? KeyBase.Pc : KeyBase.Unknown;
    }
    static bool BaseLine(string clean) {
        int eq = clean.IndexOf('=');
        return eq > 0 && String.Equals(clean.Substring(0,eq).Trim(),BaseField,StringComparison.OrdinalIgnoreCase);
    }
    static void TakePcKeys(int[][] table,int context) {
        Action<string,int,int> put = (action,first,second) => table[Array.IndexOf(Actions,action)] = new[]{first,second};
        put("View",'M',0x12F);
        if (context == 0 || context == 4) { put("A",0x20,0x0D); put("B",0xA2,0x08); put("Y",0x121,0x112); }
        if (context == 1 || context == 2) put("LS",0x112,0x122);
    }

    internal static int LayoutOf(int[][] keys,KeyBase given = KeyBase.Action) {
        if (given == KeyBase.Unknown) return -1;
        if (given == KeyBase.Pc) return SameKeys(keys,DefaultKeys(given)) ? PcLayout : -1;
        if (SameKeys(keys,ClassicKeys())) return ClassicLayout;
        return SameKeys(keys,DefaultKeys()) ? ActionLayout : -1;
    }
    internal static string WithLayout(string before,int layout) {
        KeyBase from = BaseOf(before), to = layout == PcLayout ? KeyBase.Pc : KeyBase.Action;
        string text = layout == ClassicLayout ? before : WithSectionField(before,"mouse","enabled","true");
        text = WithKeys(text,layout == ClassicLayout ? ClassicKeys() : DefaultKeys(to),to);
        if (from == to) return text;
        foreach (int context in Enumerable.Range(1,Contexts.Length - 1).Where(c => HasContext(before,c)))
            text = WithContextKeys(text,Rebased(before,ReadContextKeys(before,context),context,from,to),context);
        return text;
    }
    static bool HasContext(string text,int context) {
        return (text ?? "").Split((char)10).Select(raw => SectionOf(raw.Split('#')[0].Trim())).Any(name => name != null && ContextOfSection(name) == context);
    }
    internal static int[][] Rebased(string text,int[][] keys,int context,KeyBase from,KeyBase to) {
        int[][] was = ContextDefaults(context,from), now = ContextDefaults(context,to);
        var changed = Enumerable.Range(0,keys.Length).Where(a => !SamePair(keys[a],was[a])).ToList();
        var extras = Shell.FootExtras.Concat(FlightExtras).Where(name => !SamePair(ReadExtraKeys(text,context,name),ReadExtraKeys(null,context,name)))
            .SelectMany(name => ReadExtraKeys(text,context,name)).ToList();
        Func<int[][],int,int[]> left = (defaults,a) => Packed(defaults[a].Where(vk => !extras.Contains(vk) && !changed.Any(by => by != a && keys[by].Contains(vk))));
        Func<int,bool> stays = a => SamePair(was[a],now[a]) || changed.Contains(a) && !SamePair(Packed(keys[a]),left(was,a));
        return Enumerable.Range(0,keys.Length).Select(a => stays(a) ? keys[a].ToArray() : left(now,a)).ToArray();
    }
    static int[] Packed(IEnumerable<int> keys) { return keys.Where(vk => vk != 0).Concat(new[]{0,0}).Take(2).ToArray(); }
    static bool SamePair(int[] a,int[] b) { return a[0] == b[0] && a[1] == b[1]; }
}
}
